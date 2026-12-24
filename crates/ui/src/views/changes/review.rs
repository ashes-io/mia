//! A walk through the changes of one session: its files, and one of them line by line.

use std::collections::HashSet;

use gpui_kit::{
    base::{Tree, TreeEntry, TreeEntryState, TreeEvent, TreeState},
    component::{StyledExt as _, scroll::ScrollableElement as _},
    prelude::*,
    *,
};
use mia_domain::{
    self as domain, ChangeKind, ChangedFile, Content, Fate, Hurdle, LandingState, Refused,
    SessionId, Snapshot, Standing, Worktree,
};

use super::{
    comments::Writing,
    files::{self, Files},
    landing::{Doing, Form},
    lines::Lines,
    notes::Notes,
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Icon, Language, Measures as _, Palette, STRONG,
    TextSize as _, empty_state, height, icon_button, line_counts,
    link::open_link,
    pt, radius, spoken,
    terminal::FindText,
    theme::focus_ring,
    window::{
        desk::{Desk, Steps},
        words::joined,
    },
};

actions!(
    review,
    [
        /// Marks the file as seen, or as not seen, and goes on.
        See,
        /// Moves the keyboard from the files to the lines.
        Read,
        /// Writes about the selected lines.
        Comment,
    ]
);

/// Among the lines, but not where a comment is written between them.
const LINES: &str = "(Review > Diff) && !Input";

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("space", See, Some("Review > Tree")),
        KeyBinding::new("space", See, Some(LINES)),
        KeyBinding::new("enter", Read, Some("Review > Tree")),
        KeyBinding::new("c", Comment, Some(LINES)),
    ]);
}

/// From this width on the files stand beside the lines instead of above them.
const WIDE: f32 = 720.;
const FILES_WIDTH: Rems = pt(260.);

pub struct Review {
    pub(super) desk: Entity<Desk>,
    pub(super) session: SessionId,
    following: Option<Task<()>>,
    /// `None` until mia has looked for the first time.
    known: Option<Result<domain::Review, Refused>>,
    pub(super) files: Files,
    /// How many of the files the user has seen as they are now.
    seen: usize,
    tree: Entity<TreeState>,
    /// The folders whose files the user does not want to see.
    folded: HashSet<SharedString>,
    pub(super) notes: Notes,
    pub(super) lines: Lines,
    pub(super) writing: Option<Writing>,
    pub(super) form: Option<Form>,
    pub(super) doing: Doing,
    /// The room there is.
    size: Size<Pixels>,
}

impl Review {
    pub fn new(session: SessionId, desk: &Entity<Desk>, cx: &mut Context<Self>) -> Self {
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        cx.subscribe(desk, |this, _, Steps(steps), cx| {
            if this.following.is_some() {
                this.step(*steps, cx);
            }
        })
        .detach();
        let tree = cx.new(|cx| TreeState::new(cx));
        cx.observe(&tree, |this, tree, cx| {
            let selected = tree.read(cx).selected_item().map(|entry| entry.id.clone());
            if let Some(file) = selected.and_then(|id| this.files.get(&id).cloned()) {
                this.read(file, cx);
            }
            cx.notify();
        })
        .detach();
        cx.subscribe(&tree, |this, _, event, _| match event {
            TreeEvent::Expanded(folder) => drop(this.folded.remove(folder)),
            TreeEvent::Collapsed(folder) => drop(this.folded.insert(folder.clone())),
        })
        .detach();
        Self {
            desk: desk.clone(),
            session,
            following: None,
            known: None,
            files: Files::default(),
            seen: 0,
            tree,
            folded: HashSet::new(),
            notes: Notes::of(session, desk.read(cx)),
            lines: Lines::new(cx),
            writing: None,
            form: None,
            doing: Doing::default(),
            size: Size::default(),
        }
    }

    /// Hears of every change for as long as the user is here.
    pub fn follow(&mut self, is_here: bool, cx: &mut Context<Self>) {
        if is_here == self.following.is_some() {
            return;
        }
        self.following = is_here.then(|| {
            let this = cx.weak_entity();
            let tell = move |known, cx: &mut App| {
                this.update(cx, |this, cx| this.hear(known, cx)).ok();
            };
            let host = self.desk.read(cx).host().clone();
            host.follow_review(self.session, Box::new(tell), cx)
        });
    }

    fn hear(&mut self, known: Result<domain::Review, Refused>, cx: &mut Context<Self>) {
        let files = known.as_ref().map(|it| it.changes.files.as_slice());
        let files = files.unwrap_or_default();
        if files != self.files.all {
            self.files = Files::new(files);
            // The user stays with the file they read, for as long as there is something to it.
            let open = self.lines.file().map(files::id);
            let open = open.and_then(|id| self.files.get(&id));
            let first = || self.files.get(self.files.first()?);
            match open.or_else(first).cloned() {
                Some(file) => self.read(file, cx),
                None => self.lines.close(cx),
            }
            self.list(cx);
        }
        self.known = Some(known);
        cx.notify();
    }

    /// Opens the form of a pull request if the user has asked for that elsewhere.
    fn follow_wish(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_known = matches!(self.known, Some(Ok(_)));
        let session = self.session;
        if is_known && (self.desk).update(cx, |desk, _| desk.take_proposal(session)) {
            cx.defer_in(window, Self::propose);
        }
    }

    /// Draws up the tree. The file that is open stays selected.
    pub(super) fn list(&mut self, cx: &mut Context<Self>) {
        let l = cx.language();
        let seen = self.files.all.iter().filter(|it| self.notes.is_seen(it));
        self.seen = seen.count();
        let entries =
            (self.files).tree(&self.folded, |file| l.entry(file, self.notes.is_seen(file)));
        let open = self.lines.file().map(files::id);
        self.tree.update(cx, |tree, cx| {
            tree.set_items(entries, cx);
            let selected = open.and_then(|id| tree.index_of(&id));
            tree.set_selected_index(selected, cx);
        });
    }

    /// Selects a file in the tree, which opens it.
    pub(super) fn select(&self, id: &SharedString, cx: &mut Context<Self>) {
        self.tree.update(cx, |tree, cx| {
            tree.reveal_item(id, ScrollStrategy::Nearest, cx);
            tree.set_selected_index(tree.index_of(id), cx);
        });
    }

    /// Goes to the next group of changed lines, or the one before.
    pub(super) fn step(&mut self, steps: isize, cx: &mut Context<Self>) {
        if self.lines.step(steps, cx) {
            return;
        }
        let open = self.lines.file().map(files::id);
        let next = open.and_then(|id| self.files.next(&id, steps).cloned());
        if let Some(next) = next {
            self.lines.enter_from(steps);
            self.select(&next, cx);
        }
    }

    /// What is on screen now.
    pub(super) fn snapshot(&self) -> Option<Snapshot> {
        let review = self.known.as_ref()?.as_ref().ok()?;
        Some(review.changes.snapshot.clone())
    }

    pub(super) fn is_seen(&self) -> bool {
        self.lines.file().is_some_and(|it| self.notes.is_seen(it))
    }

    /// Marks the open file as seen and goes on to the next one, or takes the mark off again.
    pub(super) fn see(&mut self, cx: &mut Context<Self>) {
        let Some(file) = self.lines.file().cloned() else {
            return;
        };
        let seen = !self.notes.is_seen(&file);
        self.notes.see(&file, seen);
        self.notes.keep(self.session, &self.desk, cx);
        self.list(cx);
        if seen && let Some(next) = self.files.next(&files::id(&file), 1).cloned() {
            self.select(&next, cx);
        }
        cx.notify();
    }

    /// Finds room for everything.
    fn arrange(&mut self, size: Size<Pixels>, cx: &mut Context<Self>) {
        if self.size != size {
            self.size = size;
            self.lines.arrange(self.room_for_lines(cx), cx);
            cx.notify();
        }
    }

    fn is_wide(&self, cx: &App) -> bool {
        cx.points(self.size.width) >= WIDE
    }

    fn room_for_lines(&self, cx: &App) -> Pixels {
        match self.is_wide(cx) {
            true => self.size.width - cx.pixels(FILES_WIDTH),
            false => self.size.width,
        }
    }

    fn files_and_lines(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let p = cx.palette();
        let line = p.line;
        let files = self.files(window, cx).flex_none().border_color(line);
        let lines = self.open_file(cx).flex_1().min_w_0().min_h_0();
        let both = div().flex_1().min_h_0();
        let both = if self.is_wide(cx) {
            both.flex()
                .child(files.w(FILES_WIDTH).h_full().border_r_1())
                .child(lines.h_full())
        } else {
            // Few files take little room, and many leave most of it to the lines.
            let tree = self.tree.read(cx);
            let row = cx.pixels(height::ROW);
            let most = (self.size.height * 0.35).max(row * 3.);
            let count = (0..100)
                .take_while(|nth| tree.entry(*nth).is_some())
                .count();
            let height = (row * count as f32 + cx.pixels(pt(9.))).min(most);
            both.v_flex()
                .child(files.w_full().h(height).border_b_1())
                .child(lines.w_full())
        };
        both.into_any_element()
    }

    /// Why there is nothing to look at.
    fn nothing(&self, refused: &Refused, cx: &App) -> Div {
        let l = cx.language();
        let workbench = self.desk.read(cx).workbench();
        let session = workbench.session(self.session);
        let landing = session.and_then(|session| session.landing.as_ref());
        let fate = landing.filter(|landing| landing.is_over());
        let (title, hint) = match (refused, fate.map(|landing| landing.state)) {
            (Refused::Landing(Hurdle::Gone), Some(LandingState::Decided(Fate::Merged))) => (
                l.pick("These changes are merged", "这些改动已经合并"),
                SharedString::default(),
            ),
            (Refused::Landing(Hurdle::Gone), Some(_)) => (
                l.pick("These changes are discarded", "这些改动已经丢弃"),
                SharedString::default(),
            ),
            (Refused::Landing(Hurdle::Gone), None) => {
                (l.pick("No changes", "没有改动"), SharedString::default())
            }
            _ => (
                l.pick("The changes cannot be shown", "看不到改动"),
                l.refused(refused).into(),
            ),
        };
        empty_state(title, hint, cx).size_full()
    }

    /// What the changes are and where they can go.
    fn head(&self, review: &domain::Review, cx: &App) -> impl IntoElement + use<> {
        let l = cx.language();
        let p = cx.palette();
        let workbench = self.desk.read(cx).workbench();
        let session = workbench.session(self.session);
        let worktree = session.and_then(|session| session.worktree.as_ref());
        let extent = review.changes.extent();
        let seen = (self.seen > 0).then(|| l.seen(self.seen, extent.files));
        let summary = joined([Some(l.extent(&extent)), seen].into_iter().flatten());
        let standing = worktree.map(|it| l.where_it_stands(&review.standing, it));
        let landing = session.and_then(|session| session.landing.as_ref());
        let pull_request = landing.and_then(|landing| landing.pull_request.as_ref());
        let left_out = worktree.map(|it| it.left_out).filter(|count| *count > 0);
        div()
            .v_flex()
            .flex_none()
            .gap(pt(2.))
            .px(pt(14.))
            .py(pt(10.))
            .border_b_1()
            .border_color(p.line)
            .child(
                div()
                    .h_flex()
                    .justify_between()
                    .gap(pt(8.))
                    .child(spoken(summary).list().font_weight(STRONG))
                    .child(self.widen(cx)),
            )
            .children(standing.map(|text| spoken(text).label().text_color(p.soft)))
            .children(pull_request.map(|it| {
                let url = it.url.clone();
                let name = l.pick("Open on GitHub", "在 GitHub 上打开");
                let open = icon_button("open-pull-request", Icon::Open, name);
                div()
                    .h_flex()
                    .gap(pt(4.))
                    .child(spoken(l.pull_request(it)).label().text_color(p.soft))
                    .child(open.on_click(move |_, _, cx| open_link(&url, cx)))
            }))
            .children(left_out.map(|count| spoken(l.left_out(count)).label().text_color(p.faint)))
    }

    /// Gives the panel all the room, or puts it back to the side.
    fn widen(&self, cx: &App) -> impl IntoElement + use<> {
        let l = cx.language();
        let (icon, name) = match self.desk.read(cx).is_side_wide() {
            true => (Icon::Shrink, l.pick("Back to the side", "缩回侧边")),
            false => (Icon::Enlarge, l.pick("Enlarge", "放大")),
        };
        let desk = self.desk.clone();
        icon_button("widen-side", icon, name)
            .on_click(move |_, _, cx| desk.update(cx, Desk::toggle_side_width))
    }

    fn files(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + Styled + use<> {
        let l = cx.language();
        let tree = self.tree.read(cx);
        let focus = tree.focus_handle(cx);
        let is_focused = focus.is_focused(window);
        let has_keyboard = is_focused && window.last_input_was_keyboard();
        let scroll = tree.scroll_handle().clone();
        let this = cx.weak_entity();
        let row =
            move |_, entry: &TreeEntry, state: TreeEntryState, _: &mut Window, cx: &mut App| {
                let row = this.read_with(cx, |this, cx| {
                    this.row(entry, state.is_selected(), has_keyboard, cx)
                });
                row.map_or_else(|_| div().into_any_element(), IntoElement::into_any_element)
            };
        div()
            .id("files")
            .role(Role::Group)
            .aria_label(l.pick("Changed files", "改动的文件"))
            .test_support()
            // The tree itself cannot be reached with Tab.
            .when(!is_focused, |files| {
                files.track_focus(&focus.tab_stop(true))
            })
            .relative()
            .p(pt(4.))
            .child(
                Tree::new(&self.tree)
                    .item(row)
                    .list_style(StyleRefinement::default().size_full())
                    .size_full(),
            )
            .vertical_scrollbar(&scroll)
    }

    /// A folder or a file in the tree.
    fn row(&self, entry: &TreeEntry, is_selected: bool, has_keyboard: bool, cx: &App) -> Div {
        let p = cx.palette();
        let file = self.files.get(&entry.item().id);
        let is_seen = file.is_some_and(|file| self.notes.is_seen(file));
        let (icon, color) = match file {
            Some(file) => sign(&file.kind, p),
            None if entry.is_expanded() => (Icon::Down, p.faint),
            None => (Icon::Forward, p.faint),
        };
        let name = match file {
            Some(file) => name(file),
            None => entry.item().label.clone(),
        };
        let counts = file.map(|file| match file.content {
            Content::Text { added, removed } => line_counts((added, removed), cx),
            _ => div(),
        });
        div()
            .h_flex()
            .h(height::ROW)
            .gap(pt(6.))
            .pl(pt(6. + 14. * entry.depth() as f32))
            .pr(pt(8.))
            .rounded(radius::CONTROL)
            .list()
            .text_color(if file.is_none() || is_seen {
                p.faint
            } else {
                p.ink
            })
            .map(|row| match is_selected {
                true => row.bg(p.quiet),
                false => row.hover(|row| row.bg(p.hover)),
            })
            .when(is_selected && has_keyboard, |row| {
                row.shadow(focus_ring(cx))
            })
            .child(icon.regular().flex_none().text_color(color))
            .child(div().flex_1().min_w_0().truncate().child(name))
            .children(counts)
            .children(is_seen.then(|| {
                let check = Icon::Done.regular();
                check.flex_none().text_color(p.green.sign)
            }))
    }
}

/// How a file is marked in the tree. The colour never tells more than the sign.
fn sign(kind: &ChangeKind, p: &Palette) -> (Icon, Rgba) {
    match kind {
        ChangeKind::Created => (Icon::Add, p.green.sign),
        ChangeKind::Edited => (Icon::Edited, p.amber.sign),
        ChangeKind::Deleted => (Icon::Remove, p.red.sign),
        ChangeKind::Moved { .. } => (Icon::Arrow, p.faint),
    }
}

/// The name of a file without its folder.
pub(super) fn name(file: &ChangedFile) -> SharedString {
    let name = file.path.file_name().unwrap_or(file.path.as_os_str());
    name.to_string_lossy().into_owned().into()
}

impl Focusable for Review {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.tree.focus_handle(cx)
    }
}

impl Render for Review {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.follow_wish(window, cx);
        let l = cx.language();
        let content = match &self.known {
            None => empty_state(l.pick("Looking at the changes", "正在查看改动"), "", cx)
                .size_full()
                .into_any_element(),
            Some(Err(refused)) => self.nothing(refused, cx).into_any_element(),
            Some(Ok(review)) => {
                let head = self.head(review, cx).into_any_element();
                let is_empty = review.changes.files.is_empty();
                let rest = if is_empty {
                    let title = l.pick("No changes", "没有改动");
                    let hint = l.pick(
                        "What the worker changes appears here at once.",
                        "worker 一改动文件，这里就会出现。",
                    );
                    empty_state(title, hint, cx).flex_1().into_any_element()
                } else {
                    self.files_and_lines(window, cx)
                };
                let foot = self.foot(review, cx);
                let content = div().v_flex().size_full();
                let content = content.child(head).child(rest).children(foot);
                content.into_any_element()
            }
        };
        let this = cx.weak_entity();
        let measure = canvas(
            move |bounds, window, cx| {
                let measured = bounds.size;
                window.defer(cx, move |_, cx| {
                    this.update(cx, |this, cx| this.arrange(measured, cx)).ok();
                });
            },
            |_, (), _, _| {},
        );
        div()
            .key_context("Review")
            .relative()
            .size_full()
            .on_action(cx.listener(|this, _: &See, _, cx| this.see(cx)))
            .on_action(cx.listener(|this, _: &Read, window, cx| {
                window.focus(&this.lines.focus_handle(cx), cx);
            }))
            .on_action(cx.listener(|this, _: &Comment, window, cx| this.comment_here(window, cx)))
            .on_action(cx.listener(|this, _: &FindText, window, cx| this.open_find(window, cx)))
            .child(measure.absolute().size_full())
            .child(content)
    }
}

impl Language {
    /// A file in the tree as it is read out: also whether the user has seen it.
    fn entry(self, file: &ChangedFile, is_seen: bool) -> SharedString {
        let what = self.change(&file.kind);
        let words = match file.content {
            Content::Text { added, removed } => {
                self.changed_file(&name(file), what.as_deref(), added, removed)
            }
            _ => [Some(name(file)), what]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(", "),
        };
        match is_seen {
            true => words + self.pick(", seen", "，已看"),
            false => words,
        }
        .into()
    }

    fn seen(self, seen: usize, count: usize) -> String {
        match self {
            Self::English => format!("{seen} of {count} seen"),
            Self::Chinese => format!("已看 {seen}/{count}"),
        }
    }

    fn left_out(self, count: usize) -> SharedString {
        match (self, count) {
            (Self::English, 1) => {
                "1 file you had changed but not committed when it began is not in here".into()
            }
            (Self::English, _) => format!(
                "{count} files you had changed but not committed when it began are not in here"
            ),
            (Self::Chinese, _) => {
                format!("开工时你有 {count} 个文件改了没提交，这里不包含那些改动")
            }
        }
        .into()
    }

    /// Whether the changes fit into the branch they are for.
    fn where_it_stands(self, standing: &Standing, worktree: &Worktree) -> SharedString {
        let target = worktree.target.as_deref().unwrap_or_default();
        match (standing, self) {
            (Standing::Nothing, Self::English) => format!("Nothing new for {target}"),
            (Standing::Nothing, Self::Chinese) => format!("没有要合并到 {target} 的内容"),
            (Standing::Contained, Self::English) => format!("{target} has all of it already"),
            (Standing::Contained, Self::Chinese) => format!("{target} 里已经都有了"),
            (Standing::Clean { target_has_moved }, Self::English) => match target_has_moved {
                false => format!("Fits into {target}"),
                true => format!("{target} has moved on, and this still fits into it"),
            },
            (Standing::Clean { target_has_moved }, Self::Chinese) => match target_has_moved {
                false => format!("可以合并到 {target}"),
                true => format!("{target} 有了新提交，仍然可以合并"),
            },
            (Standing::Conflicts(files), Self::English) => {
                format!("Conflicts with {target} in {}", self.files(files))
            }
            (Standing::Conflicts(files), Self::Chinese) => {
                format!("和 {target} 有冲突：{}", self.files(files))
            }
            (Standing::NoTarget, _) => self
                .pick("There is no branch to merge into", "没有可以合并到的分支")
                .into(),
        }
        .into()
    }
}
