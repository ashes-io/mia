use gpui_kit::{
    component::{
        StyledExt as _,
        input::{InputState, Textarea, TextareaState},
    },
    prelude::*,
    *,
};
use mia_domain::{Face, Presence, Refused};

use super::{face_picker, portrait};
use crate::{
    ActiveLanguage as _, ActivePalette as _, TextSize as _, height, problem_note, pt, text_field,
};

/// Who a bot is.
pub struct Who<'a> {
    pub face: Face,
    pub presence: Presence,
    pub name: &'a Entity<InputState>,
    /// What is wrong with the name.
    pub problem: Option<&'a Refused>,
    pub job: &'a Entity<TextareaState>,
}

impl Who<'_> {
    /// Its face, its name and what it is for, all of which can be changed, with `below` under
    /// them. If the page is `wide`, this is what stands at its left.
    pub fn show(
        self,
        below: impl IntoIterator<Item = AnyElement>,
        wide: bool,
        on_face: impl Fn(Face, &mut Window, &mut App) + 'static,
        cx: &App,
    ) -> AnyElement {
        let l = cx.language();
        let p = cx.palette();
        let name = l.pick("Name", "名字");
        let job = l.pick("What it is for", "负责什么");
        let problem = self.problem.map(|problem| match problem {
            Refused::NameTaken => l.pick("Another bot has this name", "已经有 bot 叫这个名字了"),
            _ => l.pick("It needs a name to be called by", "得先有个名字，才好叫它"),
        });
        // The fields say their names themselves.
        let line = |name: &'static str| {
            let name = div().label().text_color(p.soft).child(name);
            div().v_flex().gap(pt(4.)).child(name)
        };
        let words = div()
            .v_flex()
            .min_w_0()
            .gap(pt(10.))
            .child(
                line(name)
                    .child(text_field(self.name, name, cx).h(height::ROW))
                    .children(problem.map(|problem| problem_note(problem, cx))),
            )
            .child(line(job).child(Textarea::new(self.job).aria_label(job).list().bg(p.card)))
            .children(below);
        let portrait =
            portrait(self.face, self.presence, cx).child(face_picker(self.face, on_face, cx));
        if wide {
            return div()
                .id("who")
                .v_flex()
                .flex_none()
                .w(pt(264.))
                .h_full()
                .overflow_y_scroll()
                .gap(pt(14.))
                .p(pt(16.))
                .border_r_1()
                .border_color(p.line)
                .child(portrait)
                .child(words)
                .into_any_element();
        }
        div()
            .flex()
            .flex_wrap()
            .items_start()
            .gap(pt(16.))
            .child(portrait.flex_basis(pt(216.)).flex_grow(1.))
            .child(words.flex_basis(pt(216.)).flex_grow(1.5))
            .into_any_element()
    }
}
