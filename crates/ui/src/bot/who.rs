use gpui_kit::{
    component::{
        StyledExt as _,
        input::{Textarea, TextareaState},
    },
    prelude::*,
    *,
};
use mia_domain::{Portrait, Refused};

use super::looks::looks;
use crate::{
    ActiveLanguage as _, ActivePalette as _, Banner, Stands, TextSize, problem_note, pt, radius,
    window::desk::Desk,
};

/// Collapses line breaks and runs of blanks into single spaces.
pub fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Who a bot is.
pub struct Who<'a> {
    pub desk: &'a Entity<Desk>,
    pub portrait: Portrait,
    /// The portraits of all other bots.
    pub others: Vec<Portrait>,
    pub name: &'a Entity<TextareaState>,
    /// What is wrong with the name.
    pub problem: Option<&'a Refused>,
    pub position: &'a Entity<TextareaState>,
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
        let has_problem = self.problem.is_some();
        let name_empty = self.name.read(cx).value().trim().is_empty();
        // Fields look like what they say, while subtle borders and hover reveal they can be edited.
        let name = Textarea::new(self.name)
            .aria_label(name)
            .appearance(false)
            .heading();
        let position = Textarea::new(self.position)
            .aria_label(l.position())
            .appearance(false)
            .text_color(p.soft);
        // The library has a list of its own for a field.
        let position = TextSize::list(position);
        let job = Textarea::new(self.job)
            .aria_label(job)
            .appearance(false)
            .reading()
            .text_color(p.soft);
        let editable = |border: Option<Rgba>| {
            let color: Hsla = border.map_or_else(transparent_black, Into::into);
            div()
                .rounded(radius::CONTROL)
                .border_1()
                .border_color(color)
                .hover(|field| field.bg(p.hover).border_color(p.line))
        };
        let name_border = if has_problem {
            Some(p.coral.sign)
        } else if name_empty {
            Some(p.line)
        } else {
            None
        };
        let words = div()
            .v_flex()
            .min_w_0()
            .gap(pt(2.))
            .child(editable(name_border).child(name))
            .children(problem.map(|problem| problem_note(problem, cx)))
            .child(editable(None).child(position))
            .child(editable(None).child(job))
            .child(
                div()
                    .v_flex()
                    .gap(pt(12.))
                    .px(pt(10.))
                    .pt(pt(10.))
                    .children(below),
            );
        // It opens beside the banner, on which one sees what is picked.
        let looks = looks(self.desk, self.portrait, self.others, on_portrait, cx);
        let looks = looks.when(wide, |it| it.ml(pt(72.)));
        let banner = Banner::new(self.portrait, pt(164.), Stands::Middle);
        let portrait = div().child(banner.child(looks));
        if wide {
            return div()
                .id("who")
                .v_flex()
                .flex_none()
                .w(pt(332.))
                .h_full()
                .overflow_y_scroll()
                .gap(pt(8.))
                .px(pt(16.))
                .pb(pt(16.))
                .child(portrait)
                .child(words)
                .into_any_element();
        }
        div()
            .flex()
            .flex_wrap()
            .items_start()
            .gap(pt(12.))
            .child(portrait.flex_basis(pt(240.)).flex_grow(1.))
            .child(words.flex_basis(pt(240.)).flex_grow(1.5))
            .into_any_element()
    }
}
