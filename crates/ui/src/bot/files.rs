use std::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

use gpui_kit::{
    component::{Disableable as _, StyledExt as _, button::ButtonVariants as _},
    prelude::*,
    *,
};
use mia_domain::{BotCommand, BotFile, BotId, ChangeKind, FileChange, Hunk, Refused};

use super::Paper;
use crate::{
    ActiveLanguage as _, ActivePalette as _, Host, Language, TextSize as _, button, diff, spoken,
};

/// The files of a bot, and what the user is writing into them.
///
/// The bot may change them at any time, and so may the user with an editor of their own. What the
/// user writes here therefore says which text it was made from. If the file holds another one by
/// then, both stay until the user has decided.
pub struct Files {
    host: Rc<dyn Host>,
    bot: BotId,
    sheets: BTreeMap<BotFile, Sheet>,
    /// Why the files cannot be read, or the last thing could not be written.
    problem: Option<Refused>,
    /// There is at most one of each, and the later one gives up the earlier.
    reading: Option<Task<()>>,
    saving: Option<Task<()>>,
}

/// One file.
struct Sheet {
    paper: Entity<Paper>,
    /// What the text on the paper was made from. `None` if there was no such file.
    seen: Option<String>,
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
    pub fn new(host: Rc<dyn Host>, bot: BotId, cx: &mut Context<Self>) -> Self {
        let mut files = Self {
            host,
            bot,
            sheets: BTreeMap::new(),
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

    pub fn topics(&self) -> impl Iterator<Item = &str> {
        self.sheets.keys().filter_map(|file| match file {
            BotFile::Topic(topic) => Some(&**topic),
            _ => None,
        })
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
        let files = self.host.files(self.bot, cx);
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

    fn follow(&mut self, mut files: BTreeMap<BotFile, String>, cx: &mut Context<Self>) {
        let l = cx.language();
        let always = [BotFile::Identity, BotFile::Memory];
        let all: BTreeSet<_> = files.keys().cloned().chain(always).collect();
        for file in &all {
            self.sheets.entry(file.clone()).or_insert_with(|| Sheet {
                paper: cx.new(|cx| Paper::new(l.file(file), "", cx)),
                seen: None,
                other: None,
            });
        }
        for (file, sheet) in &mut self.sheets {
            sheet.follow(files.remove(file), cx);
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
            sheet.paper.update(cx, |paper, cx| paper.replace(text, cx));
        }
        self.look(cx);
        cx.notify();
    }

    fn save(&mut self, file: &BotFile, cx: &mut Context<Self>) {
        let Some(sheet) = self.sheets.get(file) else {
            return;
        };
        let text = sheet.paper.read(cx).text(cx).to_string();
        let command = BotCommand::Write {
            bot: self.bot,
            file: file.clone(),
            seen: sheet.seen.clone(),
            text: text.clone(),
        };
        let written = self.host.send(command.into(), cx);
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
            Way::TakeOther => sheet
                .paper
                .update(cx, |paper, cx| paper.replace(theirs, cx)),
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
            .gap(px(8.));
        let button = |id: &'static str, name: &'static str| {
            button(id, name).accessibility_label(l.with_file(name, file))
        };
        if !paper.is_edited() {
            let name = match self.holds(file, cx) {
                true => l.pick("Change", "修改"),
                false => l.pick("Write", "动手写"),
            };
            let edit = act(|this, file, window, cx| this.edit(file, window, cx));
            return Some(row.child(button("edit", name).on_click(edit)));
        }
        let discard = act(|this, file, _, cx| this.discard(file, cx));
        if sheet.is_unchanged(cx) {
            let done = button("done", l.pick("Done", "完成"));
            return Some(row.child(done.on_click(discard)));
        }
        let save = act(|this, file, _, cx| this.save(file, cx));
        Some(
            row.child(button("discard", l.pick("Discard", "放弃修改")).on_click(discard))
                .child(
                    button("save", l.pick("Save", "保存"))
                        .primary()
                        .disabled(sheet.other.is_some() || self.saving.is_some())
                        .on_click(save),
                ),
        )
    }

    /// The text of a file, or where it is written, below what has to be decided first.
    pub fn text(&self, file: &BotFile, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let sheet = self.sheets.get(file)?;
        let by_key = file.clone();
        Some(
            div()
                .id((ElementId::from("text"), cx.language().file(file)))
                .v_flex()
                .gap(px(10.))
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
                .child(sheet.paper.clone()),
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
        let title = l.pick(
            "The file has changed while you were writing",
            "你写的时候，文件被改过了",
        );
        Some(
            div()
                .id("difference")
                .role(Role::Group)
                .aria_label(title)
                .test_support()
                .v_flex()
                .gap(px(10.))
                .p(px(14.))
                .rounded(px(10.))
                .border_1()
                .border_color(p.line)
                .bg(p.canvas)
                .child(spoken(title).name().font_weight(FontWeight::MEDIUM))
                .child(
                    spoken(l.pick(
                        "Lines with a plus are only in your version, lines with a minus only in \
                         the file.",
                        "带加号的只在你写的这份里，带减号的只在文件里。",
                    ))
                    .list()
                    .text_color(p.soft),
                )
                .child(diff(&[change], 200, cx))
                .child(
                    div()
                        .h_flex()
                        .flex_wrap()
                        .gap(px(8.))
                        .child(way(
                            "mine",
                            l.pick("Keep my version", "保留我写的"),
                            Way::KeepMine,
                        ))
                        .child(way(
                            "other",
                            l.pick("Take the one in the file", "用文件里的"),
                            Way::TakeOther,
                        ))
                        .child(way(
                            "both",
                            l.pick("Put both in the editor", "两份都放进编辑框"),
                            Way::PutTogether,
                        )),
                ),
        )
    }
}

impl Sheet {
    fn is_unchanged(&self, cx: &App) -> bool {
        self.paper.read(cx).text(cx) == self.seen.as_deref().unwrap_or_default()
    }

    /// The file holds what was on the paper when it was saved. The user may have gone on writing.
    fn settle(&mut self, text: String, cx: &mut App) {
        if self.paper.read(cx).text(cx) == text {
            self.paper
                .update(cx, |paper, cx| paper.replace(text.clone(), cx));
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
        self.paper.update(cx, |paper, cx| paper.replace(text, cx));
    }
}

impl Language {
    /// What a button is for, to someone who does not see what it stands beside.
    fn with_file(self, deed: &str, file: &BotFile) -> String {
        let file = self.file(file);
        match self {
            Self::English => format!("{deed} {file}"),
            Self::Chinese => format!("{deed}{file}"),
        }
    }

    fn file(self, file: &BotFile) -> SharedString {
        match file {
            BotFile::Identity => self.pick("Identity", "身份").into(),
            BotFile::Memory => self.pick("Memory", "记忆").into(),
            BotFile::Topic(topic) => topic.clone().into(),
        }
    }
}
