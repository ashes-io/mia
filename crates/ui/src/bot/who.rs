use gpui_kit::{
    component::{
        StyledExt as _,
        input::{InputState, Textarea, TextareaState},
    },
    prelude::*,
    *,
};
use mia_domain::{Eyes, Face, Refused};

use super::{face_picker, portrait};
use crate::{ActiveLanguage as _, ActivePalette as _, TextSize as _, problem_note, text_field};

/// Who a bot is.
pub struct Who<'a> {
    pub face: Face,
    pub eyes: Eyes,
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
            div().v_flex().gap(px(4.)).child(name)
        };
        let words = div()
            .v_flex()
            .min_w_0()
            .gap(px(12.))
            .child(
                line(name)
                    .child(text_field(self.name, name, cx).h(px(34.)))
                    .children(problem.map(|problem| problem_note(problem, cx))),
            )
            .child(line(job).child(Textarea::new(self.job).aria_label(job).name().bg(p.raised)))
            .children(below);
        let portrait =
            portrait(self.face, self.eyes, cx).child(face_picker(self.face, on_face, cx));
        if wide {
            return div()
                .id("who")
                .v_flex()
                .flex_none()
                .w(px(320.))
                .h_full()
                .overflow_y_scroll()
                .gap(px(18.))
                .p(px(20.))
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
            .gap(px(20.))
            .child(portrait.flex_basis(px(260.)).flex_grow(1.))
            .child(words.flex_basis(px(260.)).flex_grow(1.5))
            .into_any_element()
    }
}
