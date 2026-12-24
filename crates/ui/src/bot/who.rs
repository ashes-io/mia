use gpui_kit::{
    component::{
        StyledExt as _,
        input::{InputState, Textarea, TextareaState},
    },
    prelude::*,
    *,
};
use mia_domain::{Portrait, Refused};

use super::portrait_picker;
use crate::{
    ActiveLanguage as _, ActivePalette as _, Banner, Stands, TextSize as _, height, problem_note,
    pt, text_field,
};

/// Who a bot is.
pub struct Who<'a> {
    pub portrait: Portrait,
    pub name: &'a Entity<InputState>,
    /// What is wrong with the name.
    pub problem: Option<&'a Refused>,
    pub job: &'a Entity<TextareaState>,
}

impl Who<'_> {
    /// Its portrait, its name and what it is for, all of which can be changed, with `below` under
    /// them. If the page is `wide`, this is what stands at its left.
    pub fn show(
        self,
        below: impl IntoIterator<Item = AnyElement>,
        wide: bool,
        on_portrait: impl Fn(Portrait, &mut Window, &mut App) + 'static,
        cx: &App,
    ) -> AnyElement {
        let l = cx.language();
        let p = cx.palette();
        let name = l.name();
        let job = l.what_it_is_for();
        let problem = self.problem.map(|problem| match problem {
            Refused::NameTaken => l.another_bot_has_this_name(),
            _ => l.bot_needs_a_name(),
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
        let portrait = div()
            .v_flex()
            .gap(pt(12.))
            // The head leans out over the banner.
            .pt(pt(30.))
            .child(Banner::new(self.portrait.tones(), pt(112.), Stands::Right))
            .child(portrait_picker(self.portrait, on_portrait, cx));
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
