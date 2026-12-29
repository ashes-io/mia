//! The texts that a bot keeps: who it is, and what it has noted. The user reads and changes them.

use std::collections::BTreeSet;

use gpui_kit::{base, component::StyledExt as _, prelude::*, *};
use mia_domain::{BotFile, BotId, Space, Workbench};

use super::section;
use crate::{
    ActiveLanguage as _, ActivePalette as _, Icon, KeyboardRing as _, Surfaces as _, TextSize as _,
    bot::{Files, show_instructions},
    button, form_name, height, problem_note, pt, radius, spoken,
    window::{desk::Desk, words::joined},
};

/// Those of the bot to which the current session belongs, in the side panel.
pub fn open(desk: &Entity<Desk>, _: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        Panel {
            desk: desk.clone(),
            shown: None,
        }
    })
    .into()
}

struct Panel {
    desk: Entity<Desk>,
    shown: Option<(Space, Entity<BotFiles>)>,
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let space = self.desk.read(cx).space();
        self.shown.take_if(|(shown, _)| Some(*shown) != space);
        if let (None, Some(space)) = (&self.shown, space) {
            let files = cx.new(|cx| BotFiles::new(space, &self.desk, cx));
            self.shown = Some((space, files));
        }
        let files = self.shown.as_ref().map(|(_, files)| files.clone());
        div()
            .id("files")
            .test_support()
            .size_full()
            .overflow_y_scroll()
            .p(pt(12.))
            .children(files)
    }
}

/// All texts of a bot in one of its spaces.
pub struct BotFiles {
    desk: Entity<Desk>,
    space: Space,
    files: Entity<Files>,
    _changes: Subscription,
    /// Whether this view stands in the active session's side panel rather than on a profile page.
    in_panel: bool,
    /// The topics of the memory that are shown in full.
    unfolded: BTreeSet<String>,
}

/// The project space of a bot when it belongs to one, or its projectless space otherwise.
fn profile_space(bot: BotId, workbench: &Workbench) -> Space {
    workbench
        .spaces_of(bot)
        .find(|space| space.project.is_some())
        .unwrap_or_else(|| Space::without_project(bot))
}

impl BotFiles {
    pub fn new(space: Space, desk: &Entity<Desk>, cx: &mut Context<Self>) -> Self {
        let files = desk.update(cx, |desk, cx| desk.files(space, cx));
        files.update(cx, Files::look);
        Self {
            desk: desk.clone(),
            space,
            _changes: cx.observe(&files, |_, _, cx| cx.notify()),
            files,
            in_panel: true,
            unfolded: BTreeSet::new(),
        }
    }

    /// Those of a bot on its profile page: its project space when it works in a project, or its
    /// projectless space otherwise.
    pub fn for_profile(bot: BotId, desk: &Entity<Desk>, cx: &mut Context<Self>) -> Self {
        let space = profile_space(bot, desk.read(cx).workbench());
        Self {
            in_panel: false,
            ..Self::new(space, desk, cx)
        }
    }

    /// Reads them again, because the bot writes them too.
    pub fn look(&mut self, cx: &mut Context<Self>) {
        if !self.in_panel {
            let wanted = profile_space(self.space.bot, self.desk.read(cx).workbench());
            if wanted != self.space {
                return self.go_to(wanted, cx);
            }
        }
        match self.desk.read(cx).workbench().has_space(self.space) {
            true => self.files.update(cx, Files::look),
            false => self.go_to(Space::without_project(self.space.bot), cx),
        }
    }

    fn go_to(&mut self, space: Space, cx: &mut Context<Self>) {
        *self = Self {
            in_panel: self.in_panel,
            ..Self::new(space, &self.desk.clone(), cx)
        };
        cx.notify();
    }

    /// One of the two files that every bot has.
    fn file(
        &self,
        file: &BotFile,
        name: impl Into<SharedString>,
        about: &'static str,
        nothing: &'static str,
        cx: &mut Context<Self>,
    ) -> Div {
        let holds = self.files.read(cx).holds(file, cx);
        let (buttons, text) = self.files.update(cx, |files, cx| {
            (files.buttons(file, cx), files.text(file, cx))
        });
        let is_shown = holds || text.is_none();
        let buttons = div().h_flex().gap(pt(6.)).children(buttons);
        section(name, about, Some(buttons), cx).children(text.map(|text| match is_shown {
            true => sheet(text, cx),
            false => sheet(text, cx).child(spoken(nothing).list().text_color(cx.palette().faint)),
        }))
    }

    /// What the bot has noted about larger subjects, folded.
    fn topics(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let l = cx.language();
        let p = cx.palette();
        let topics: Vec<_> = self.files.read(cx).topics().map(str::to_owned).collect();
        if topics.is_empty() {
            return None;
        }
        let mut list = div().v_flex().card(cx);
        for (nth, topic) in topics.into_iter().enumerate() {
            if nth > 0 {
                list = list.child(div().h(pt(1.)).bg(p.line));
            }
            let is_open = self.unfolded.contains(&topic);
            let icon = match is_open {
                true => Icon::Down,
                false => Icon::Forward,
            };
            let file = BotFile::Topic(topic.clone());
            let toggle = {
                let topic = topic.clone();
                cx.listener(move |this, _: &ClickEvent, _, cx| {
                    if !this.unfolded.remove(&topic) {
                        this.unfolded.insert(topic.clone());
                    }
                    cx.notify();
                })
            };
            let (buttons, text) = match is_open {
                true => self.files.update(cx, |files, cx| {
                    (files.buttons(&file, cx), files.text(&file, cx))
                }),
                false => (None, None),
            };
            let head = base::Button::new(ElementId::Name(topic.clone().into()))
                .accessibility_label(topic.clone())
                .aria_expanded(is_open)
                .keyboard_ring(cx)
                .on_click(toggle)
                .flex_1()
                .min_w_0()
                .justify_start()
                .gap(pt(6.))
                .h(height::SMALL)
                .rounded(radius::CONTROL)
                .child(icon.regular().text_color(p.faint))
                .child(div().list().truncate().child(topic));
            list = list.child(
                div()
                    .v_flex()
                    .px(pt(12.))
                    .py(pt(6.))
                    .gap(pt(6.))
                    .child(div().h_flex().gap(pt(6.)).child(head).children(buttons))
                    .children(text.map(|text| text.pl(pt(18.)).pb(pt(6.)))),
            );
        }
        let about = l.what_topics_are();
        Some(
            div()
                .v_flex()
                .gap(pt(8.))
                .child(form_name(l.topics(), Some(about), cx))
                .child(list),
        )
    }
}

fn sheet(text: Stateful<Div>, cx: &App) -> Stateful<Div> {
    text.px(pt(14.)).py(pt(12.)).card(cx)
}

impl Render for BotFiles {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let active_session = self
            .in_panel
            .then(|| self.desk.read(cx).current().map(|session| session.id))
            .flatten();
        let instructions = active_session.map(|session| {
            let desk = self.desk.clone();
            let open = button("view-instructions", l.view_instructions()).on_click(
                move |_, window, cx| {
                    show_instructions(&desk, session, window, cx);
                },
            );
            section(l.instructions(), l.what_instructions_are(), Some(open), cx)
        });
        let identity = self.file(
            &BotFile::Identity,
            l.identity(),
            l.what_an_identity_is(),
            l.nothing_yet(),
            cx,
        );
        let project = self
            .desk
            .read(cx)
            .workbench()
            .project_name(self.space.project);
        let memory = self.file(
            &BotFile::Memory,
            joined([l.memory().to_owned()].into_iter().chain(project)),
            l.what_a_memory_is(),
            l.nothing_noted_yet(),
            cx,
        );
        let topics = self.topics(cx);
        let problem = self.files.read(cx).problem().map(|it| l.refused(it));
        div()
            .v_flex()
            .gap(pt(12.))
            .children(problem.map(|problem| problem_note(problem, cx)))
            .children(instructions)
            .child(identity)
            .child(memory)
            .children(topics)
    }
}
