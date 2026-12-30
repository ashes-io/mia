use std::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
    time::Duration,
};

use gpui_kit::{
    base::SelectableText,
    component::{Disableable as _, StyledExt as _, WindowExt as _, button::ButtonVariants as _},
    prelude::*,
    *,
};
use jiff::Timestamp;
use mia_domain::{
    BotCommand, BotFile, ChangeKind, Command, FileChange, Hunk, MemoryTier, ProjectCommand,
    ProjectId, Refused, SessionId, SessionInstructions, Space, Written,
};

use super::Paper;
use crate::{
    ActiveLanguage as _, ActivePalette as _, Host, Icon, Language, Measures as _, STRONG,
    Surfaces as _, TextSize as _, agent_tile, button, diff, problem_note, pt, small_button, spoken,
    window::{desk::Desk, words::joined},
};

/// Read-only files longer than this fold behind a quiet "Show all" toggle so later sections stay
/// in sight. Long lines count by how they wrap across the narrow side panel.
const PREVIEW_LINES: usize = 8;
const PREVIEW_COLS: usize = 44;

/// Emitted when a project-scoped memory file is saved so sibling views in the same project
/// refresh their cached sheets immediately.
pub struct ProjectMemorySaved(pub ProjectId);

impl EventEmitter<ProjectMemorySaved> for Files {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum FilesSource {
    Space(Space),
    Project(ProjectId),
}

impl FilesSource {
    fn project(self) -> Option<ProjectId> {
        match self {
            Self::Space(space) => space.project,
            Self::Project(project) => Some(project),
        }
    }
}

/// The files of a bot in one of its spaces (or of a project directly), and what the user is
/// writing into them.
///
/// The bot may change them at any time, and so may the user with an editor of their own. What the
/// user writes here therefore says which text it was made from. If the file holds another one by
/// then, both stay until the user has decided.
pub struct Files {
    host: Rc<dyn Host>,
    source: FilesSource,
    sheets: BTreeMap<BotFile, Sheet>,
    unfolded: BTreeSet<BotFile>,
    /// Why the files cannot be read, or the last thing could not be written.
    problem: Option<Refused>,
    /// There is at most one of each, and the later one gives up the earlier.
    reading: Option<Task<()>>,
    saving: Option<Task<()>>,
}

/// One file.
struct Sheet {
    paper: Entity<Paper>,
    preview: Entity<Paper>,
    has_more: bool,
    /// What the text on the paper was made from. `None` if there was no such file.
    seen: Option<String>,
    changed_at: Option<Timestamp>,
    /// What the file holds instead, once that turns out while the user is writing.
    other: Option<Option<String>>,
}

/// How the user wants to go on when a file has changed under their hands.
#[derive(Clone, Copy)]
enum Way {
    KeepMine,
    TakeOther,
    PutTogether,
}

impl Files {
    pub fn new(host: Rc<dyn Host>, space: Space, cx: &mut Context<Self>) -> Self {
        Self::with_source(host, FilesSource::Space(space), cx)
    }

    pub fn for_project(host: Rc<dyn Host>, project: ProjectId, cx: &mut Context<Self>) -> Self {
        Self::with_source(host, FilesSource::Project(project), cx)
    }

    fn with_source(host: Rc<dyn Host>, source: FilesSource, cx: &mut Context<Self>) -> Self {
        let mut files = Self {
            host,
            source,
            sheets: BTreeMap::new(),
            unfolded: BTreeSet::new(),
            problem: None,
            reading: None,
            saving: None,
        };
        files.look(cx);
        files
    }

    /// Whether everything the user has written is in the files.
    pub fn is_settled(&self, cx: &App) -> bool {
        self.sheets
            .values()
            .all(|sheet| !sheet.paper.read(cx).is_edited())
    }

    /// Whether there is something in the file, or about to be.
    pub fn holds(&self, file: &BotFile, cx: &App) -> bool {
        let sheet = self.sheets.get(file);
        sheet.is_some_and(|sheet| !sheet.paper.read(cx).text(cx).trim().is_empty())
    }

    /// Whether any non-identity memory file holds text.
    pub fn has_any_memory(&self, cx: &App) -> bool {
        self.sheets.iter().any(|(file, sheet)| {
            *file != BotFile::Identity && !sheet.paper.read(cx).text(cx).trim().is_empty()
        })
    }

    pub fn topics(&self) -> impl Iterator<Item = &str> {
        self.sheets.keys().filter_map(|file| match file {
            BotFile::Topic(topic) => Some(&**topic),
            _ => None,
        })
    }

    pub fn project_topics(&self) -> impl Iterator<Item = &str> {
        self.sheets.keys().filter_map(|file| match file {
            BotFile::ProjectTopic(topic) => Some(&**topic),
            _ => None,
        })
    }

    pub fn unfold(&mut self, file: &BotFile, cx: &mut Context<Self>) {
        if self.unfolded.insert(file.clone()) {
            cx.notify();
        }
    }

    pub fn problem(&self) -> Option<&Refused> {
        self.problem.as_ref()
    }

    /// Finds out what the files hold now.
    pub fn look(&mut self, cx: &mut Context<Self>) {
        // What is about to be written would look like a change of somebody else.
        if self.reading.is_some() || self.saving.is_some() {
            return;
        }
        let files = match self.source {
            FilesSource::Space(space) => self.host.files(space, cx),
            FilesSource::Project(project) => self.host.project_files(project, cx),
        };
        self.reading = Some(cx.spawn(async move |this, cx| {
            let files = files.await;
            this.update(cx, |this, cx| {
                this.reading = None;
                match files {
                    Ok(files) => {
                        this.problem = None;
                        this.follow(files, cx);
                    }
                    Err(refused) => this.problem = Some(refused),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn follow(&mut self, mut files: BTreeMap<BotFile, Written>, cx: &mut Context<Self>) {
        let l = cx.language();
        let always: Vec<BotFile> = match self.source {
            FilesSource::Space(space) => {
                let mut list = vec![BotFile::Identity, BotFile::Memory];
                if space.project.is_some() {
                    list.push(BotFile::ProjectMemory);
                }
                list
            }
            FilesSource::Project(_) => vec![BotFile::ProjectMemory],
        };
        let all: BTreeSet<_> = files.keys().cloned().chain(always).collect();
        for file in &all {
            self.sheets.entry(file.clone()).or_insert_with(|| Sheet {
                paper: cx.new(|cx| Paper::new(l.file(file), "", cx)),
                preview: cx.new(|cx| Paper::new(l.file(file), "", cx)),
                has_more: false,
                seen: None,
                changed_at: None,
                other: None,
            });
        }
        for (file, sheet) in &mut self.sheets {
            let written = files.remove(file);
            sheet.changed_at = written.as_ref().and_then(|it| it.changed_at);
            sheet.follow(written.map(|it| it.text), cx);
        }
        self.sheets
            .retain(|file, sheet| all.contains(file) || sheet.paper.read(cx).is_edited());
    }

    fn edit(&mut self, file: &BotFile, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(sheet) = self.sheets.get(file) {
            sheet.paper.update(cx, |paper, cx| paper.edit(window, cx));
        }
        cx.notify();
    }

    fn discard(&mut self, file: &BotFile, cx: &mut Context<Self>) {
        if let Some(sheet) = self.sheets.get_mut(file) {
            sheet.other = None;
            let text = sheet.seen.clone().unwrap_or_default();
            sheet.replace_text(text, cx);
        }
        self.look(cx);
        cx.notify();
    }

    fn save(&mut self, file: &BotFile, cx: &mut Context<Self>) {
        let Some(sheet) = self.sheets.get(file) else {
            return;
        };
        let text = sheet.paper.read(cx).text(cx).to_string();
        let command: Command = match self.source {
            FilesSource::Space(space) => BotCommand::Write {
                space,
                file: file.clone(),
                seen: sheet.seen.clone(),
                text: text.clone(),
            }
            .into(),
            FilesSource::Project(project) => {
                let (tier, topic) = match file {
                    BotFile::ProjectShortTermMemory => (MemoryTier::ShortTerm, None),
                    BotFile::ProjectTopic(topic) => (MemoryTier::LongTerm, Some(topic.clone())),
                    _ => (MemoryTier::LongTerm, None),
                };
                ProjectCommand::WriteMemory {
                    project,
                    tier,
                    topic,
                    seen: sheet.seen.clone(),
                    text: text.clone(),
                }
                .into()
            }
        };
        let project_shared = matches!(
            file,
            BotFile::ProjectMemory | BotFile::ProjectShortTermMemory | BotFile::ProjectTopic(_)
        )
        .then(|| self.source.project())
        .flatten();
        let written = self.host.send(command, cx);
        let file = file.clone();
        self.reading = None;
        self.saving = Some(cx.spawn(async move |this, cx| {
            let written = written.await;
            this.update(cx, |this, cx| {
                this.saving = None;
                match written {
                    Ok(()) => {
                        if let Some(sheet) = this.sheets.get_mut(&file) {
                            sheet.settle(text, cx);
                        }
                        if let Some(project) = project_shared {
                            cx.emit(ProjectMemorySaved(project));
                        }
                    }
                    // What it holds now comes to light in a moment.
                    Err(Refused::Changed) => {}
                    Err(refused) => {
                        this.problem = Some(refused);
                        return cx.notify();
                    }
                }
                this.look(cx);
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn decide(&mut self, file: &BotFile, way: Way, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sheet) = self.sheets.get_mut(file) else {
            return;
        };
        let Some(other) = sheet.other.take() else {
            return;
        };
        let theirs = other.clone().unwrap_or_default();
        sheet.seen = other;
        match way {
            Way::KeepMine => self.save(file, cx),
            Way::TakeOther => sheet.replace_text(theirs, cx),
            Way::PutTogether => sheet.paper.update(cx, |paper, cx| {
                let mine = paper.text(cx);
                paper.replace(format!("{}\n\n{mine}", theirs.trim_end()), cx);
                paper.edit(window, cx);
            }),
        }
        cx.notify();
    }

    /// What can be done with a file now.
    pub fn buttons(&self, file: &BotFile, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let l = cx.language();
        let sheet = self.sheets.get(file)?;
        let paper = sheet.paper.read(cx);
        let act = |act: fn(&mut Self, &BotFile, &mut Window, &mut Context<Self>)| {
            let file = file.clone();
            cx.listener(move |this, _: &ClickEvent, window, cx| act(this, &file, window, cx))
        };
        let row = div()
            .id((ElementId::from("buttons"), l.file(file)))
            .h_flex()
            .flex_none()
            .gap(pt(6.));
        let button = |id: &'static str, name: &'static str| {
            button(id, name).accessibility_label(l.with_file(name, file))
        };
        if !paper.is_edited() {
            let name = match self.holds(file, cx) {
                true => l.change_this(),
                false => l.write_the_file(),
            };
            let edit = act(|this, file, window, cx| this.edit(file, window, cx));
            let changed = sheet.changed_at.map(|at| {
                let ago = l.elapsed(self.host.now().duration_since(at));
                spoken(ago).label().text_color(cx.palette().faint)
            });
            let edit = button("edit", name).on_click(edit);
            return Some(row.children(changed).child(edit));
        }
        let discard = act(|this, file, _, cx| this.discard(file, cx));
        if sheet.is_unchanged(cx) {
            let done = button("done", l.done_with_the_file());
            return Some(row.child(done.on_click(discard)));
        }
        let save = act(|this, file, _, cx| this.save(file, cx));
        Some(
            row.child(button("discard", l.discard()).on_click(discard))
                .child(
                    button("save", l.save())
                        .primary()
                        .disabled(sheet.other.is_some() || self.saving.is_some())
                        .on_click(save),
                ),
        )
    }

    /// The text of a file, or where it is written, below what has to be decided first.
    pub fn text(&self, file: &BotFile, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let l = cx.language();
        let sheet = self.sheets.get(file)?;
        let by_key = file.clone();
        let can_fold = sheet.has_more && !sheet.paper.read(cx).is_edited() && sheet.other.is_none();
        let is_unfolded = self.unfolded.contains(file);
        let shown_paper = match can_fold && !is_unfolded {
            true => sheet.preview.clone(),
            false => sheet.paper.clone(),
        };
        let toggle = can_fold.then(|| {
            let label = match is_unfolded {
                false => l.show_all(),
                true => l.show_less(),
            };
            let target = file.clone();
            div().h_flex().child(
                button((ElementId::from("rest"), l.file(file)), label)
                    .ghost()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.unfolded.remove(&target) {
                            this.unfolded.insert(target.clone());
                        }
                        cx.notify();
                    })),
            )
        });
        Some(
            div()
                .id((ElementId::from("text"), l.file(file)))
                .v_flex()
                .gap(pt(8.))
                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                    let key = &event.keystroke;
                    let is_edited =
                        |it: &Sheet| it.paper.read(cx).is_edited() && it.other.is_none();
                    if key.modifiers.secondary(cx)
                        && key.key == "s"
                        && this.sheets.get(&by_key).is_some_and(is_edited)
                    {
                        this.save(&by_key, cx);
                    }
                }))
                .children(self.difference(file, sheet, cx))
                .child(shown_paper)
                .children(toggle),
        )
    }

    /// Both versions, and the ways to go on.
    fn difference(
        &self,
        file: &BotFile,
        sheet: &Sheet,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let l = cx.language();
        let p = cx.palette();
        let other = sheet.other.as_ref()?.clone().unwrap_or_default();
        let mine = sheet.paper.read(cx).text(cx);
        let change = FileChange {
            path: l.file(file).into(),
            kind: ChangeKind::Edited,
            hunks: Hunk::between(&other, &mine),
        };
        let way = |id: &'static str, name: &'static str, way: Way| {
            let file = file.clone();
            button(id, name).on_click(cx.listener(move |this, _, window, cx| {
                this.decide(&file, way, window, cx);
            }))
        };
        let title = l.file_changed_while_you_wrote();
        Some(
            div()
                .id("difference")
                .role(Role::Group)
                .aria_label(title)
                .test_support()
                .v_flex()
                .gap(pt(8.))
                .p(pt(12.))
                .well(cx)
                .child(spoken(title).list().font_weight(STRONG))
                .child(spoken(l.how_versions_differ()).list().text_color(p.soft))
                .child(diff(&[change], 200, cx))
                .child(
                    div()
                        .h_flex()
                        .flex_wrap()
                        .gap(pt(6.))
                        .child(way("mine", l.keep_my_version(), Way::KeepMine))
                        .child(way("other", l.take_that_of_the_file(), Way::TakeOther))
                        .child(way("both", l.put_both_in_the_editor(), Way::PutTogether)),
                ),
        )
    }
}

impl Sheet {
    fn is_unchanged(&self, cx: &App) -> bool {
        self.paper.read(cx).text(cx) == self.seen.as_deref().unwrap_or_default()
    }

    fn replace_text(&mut self, text: String, cx: &mut App) {
        match excerpt(&text) {
            Some(short) => {
                self.has_more = true;
                self.preview
                    .update(cx, |preview, cx| preview.replace(short, cx));
            }
            None => {
                self.has_more = false;
                self.preview
                    .update(cx, |preview, cx| preview.replace("", cx));
            }
        }
        self.paper.update(cx, |paper, cx| paper.replace(text, cx));
    }

    /// The file holds what was on the paper when it was saved. The user may have gone on writing.
    fn settle(&mut self, text: String, cx: &mut App) {
        if self.paper.read(cx).text(cx) == text {
            self.replace_text(text.clone(), cx);
        }
        self.seen = Some(text);
    }

    /// Takes in what the file holds now.
    fn follow(&mut self, now: Option<String>, cx: &mut App) {
        if now == self.seen {
            self.other = None;
            return;
        }
        let text = now.clone().unwrap_or_default();
        let (is_edited, is_same) = {
            let paper = self.paper.read(cx);
            (paper.is_edited(), paper.text(cx) == text)
        };
        if is_edited && !is_same && !self.is_unchanged(cx) {
            self.other = Some(now);
            return;
        }
        self.other = None;
        self.seen = now;
        self.replace_text(text, cx);
    }
}

fn excerpt(text: &str) -> Option<String> {
    let mut head = Vec::new();
    let mut visual_lines = 0usize;
    let mut truncated = false;

    for line in text.lines() {
        if visual_lines >= PREVIEW_LINES {
            truncated = true;
            break;
        }
        let needed = visual_cols(line).max(1).div_ceil(PREVIEW_COLS);
        let left = PREVIEW_LINES - visual_lines;
        if needed <= left {
            head.push(line.to_owned());
            visual_lines += needed;
        } else {
            head.push(shorten_line(line, left * PREVIEW_COLS));
            truncated = true;
            break;
        }
    }
    if !truncated {
        return None;
    }
    let mut preview = head.join("\n");
    let fences = preview
        .lines()
        .filter(|line| line.trim_start().starts_with("```"))
        .count();
    if fences % 2 == 1 {
        preview.push_str("\n```");
    }
    Some(preview)
}

fn visual_cols(line: &str) -> usize {
    line.chars()
        .map(|ch| if ch.is_ascii() { 1 } else { 2 })
        .sum()
}

fn shorten_line(line: &str, max_cols: usize) -> String {
    let mut cols = 0usize;
    let mut end = line.len();
    for (idx, ch) in line.char_indices() {
        cols += if ch.is_ascii() { 1 } else { 2 };
        if cols > max_cols {
            end = idx;
            break;
        }
    }
    let prefix = &line[..end];
    let cut = prefix
        .rfind(char::is_whitespace)
        .filter(|&idx| idx > end / 2)
        .unwrap_or(end);
    format!("{}…", line[..cut].trim_end())
}

/// Opens a dialog showing the exact raw startup instructions and Mia MCP tools of `session`.
pub fn show_instructions(
    desk: &Entity<Desk>,
    session: SessionId,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(known) = desk.read(cx).workbench().session(session).cloned() else {
        return;
    };
    let who = desk.read(cx).who(&known, cx);
    let view = cx.new(|cx| InstructionsDialog::new(desk, session, cx));
    window.open_dialog(cx, move |dialog, _, cx| {
        let l = cx.language();
        let title: SharedString = match who.trim().is_empty() {
            true => l.instructions().into(),
            false => l.instructions_of(&who).into(),
        };
        dialog
            .w(cx.pixels(pt(640.)))
            .title(title)
            .child(view.clone())
    });
}

struct InstructionsDialog {
    desk: Entity<Desk>,
    session: SessionId,
    loaded: Option<Result<SessionInstructions, Refused>>,
    copied: bool,
    _loading: Task<()>,
    _reset_copied: Option<Task<()>>,
}

impl InstructionsDialog {
    fn new(desk: &Entity<Desk>, session: SessionId, cx: &mut Context<Self>) -> Self {
        let host = desk.read(cx).host().clone();
        let fetched = host.instructions(session, cx);
        let loading = cx.spawn(async move |this, cx| {
            let outcome = fetched.await;
            this.update(cx, |this, cx| {
                this.loaded = Some(outcome);
                cx.notify();
            })
            .ok();
        });
        Self {
            desk: desk.clone(),
            session,
            loaded: None,
            copied: false,
            _loading: loading,
            _reset_copied: None,
        }
    }

    fn copy(&mut self, text: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.copied = true;
        self._reset_copied = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1500))
                .await;
            this.update(cx, |this, cx| {
                this.copied = false;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn metadata(&self, cx: &App) -> Div {
        let p = cx.palette();
        let state = self.desk.read(cx);
        let workbench = state.workbench();
        let Some(known) = workbench.session(self.session) else {
            return div();
        };
        let profile = state.agents().read(cx).profile(&known.agent.agent).cloned();
        let agent_name = profile
            .as_ref()
            .map_or_else(|| known.agent.agent.0.clone(), |it| it.name.clone());
        let parts = [Some(agent_name)]
            .into_iter()
            .chain([known.agent.selection.model.clone()])
            .chain([workbench.project_name(known.project)])
            .flatten();
        div()
            .h_flex()
            .min_w_0()
            .gap(pt(6.))
            .children(profile.map(|it| agent_tile(it.tile, pt(16.))))
            .child(spoken(joined(parts)).detail().truncate().text_color(p.soft))
    }
}

impl Render for InstructionsDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let p = cx.palette();
        let raw_text = match &self.loaded {
            Some(Ok(instructions)) => instructions.text.clone(),
            _ => String::new(),
        };
        let tools = match &self.loaded {
            Some(Ok(instructions)) => instructions.tools.clone(),
            _ => Vec::new(),
        };
        let (copy_icon, copy_label) = match self.copied {
            false => (Icon::Copy, l.copy()),
            true => (Icon::Done, l.copied_instructions()),
        };
        let text_to_copy = raw_text.clone();
        let copy = small_button("copy-instructions", copy_label)
            .icon(copy_icon)
            .accessibility_label(l.copy())
            .disabled(raw_text.is_empty())
            .on_click(cx.listener(move |this, _, _, cx| {
                this.copy(text_to_copy.clone(), cx);
            }));

        let tools_section = (!tools.is_empty()).then(|| {
            let chips = tools.into_iter().map(|tool| {
                div()
                    .px(pt(6.))
                    .py(pt(2.))
                    .rounded(pt(5.))
                    .bg(p.quiet)
                    .code()
                    .text_color(p.soft)
                    .child(spoken(tool))
            });
            div()
                .v_flex()
                .gap(pt(5.))
                .child(spoken(l.mia_tools()).label().text_color(p.faint))
                .child(div().h_flex().flex_wrap().gap(pt(4.)).children(chips))
        });

        let body = match &self.loaded {
            None => div().into_any_element(),
            Some(Err(refused)) => problem_note(l.refused(refused), cx).into_any_element(),
            Some(Ok(instructions)) if instructions.text.trim().is_empty() => {
                spoken(l.no_instructions_for_session())
                    .list()
                    .text_color(p.faint)
                    .into_any_element()
            }
            Some(Ok(instructions)) => div()
                .id("raw-instructions-text")
                .role(Role::Label)
                .aria_label(instructions.text.clone())
                .test_support()
                .code()
                .line_height(relative(1.55))
                .text_color(p.ink)
                .child(
                    SelectableText::new("raw-instructions", instructions.text.clone())
                        .in_paint_order(),
                )
                .into_any_element(),
        };

        div()
            .id("session-instructions")
            .test_support()
            .v_flex()
            .gap(pt(10.))
            .child(
                div()
                    .h_flex()
                    .items_center()
                    .justify_between()
                    .gap(pt(8.))
                    .child(self.metadata(cx))
                    .child(copy.flex_none()),
            )
            .children(tools_section)
            .child(
                div()
                    .id("raw-instructions-well")
                    .max_h(pt(420.))
                    .overflow_y_scroll()
                    .p(pt(12.))
                    .well(cx)
                    .child(body),
            )
    }
}

impl Language {
    /// What a button is for, to someone who does not see what it stands beside.
    fn with_file(self, button: &str, file: &BotFile) -> String {
        self.button_of_file(button, &self.file(file))
    }

    fn file(self, file: &BotFile) -> SharedString {
        self.bot_file(file).into()
    }
}
