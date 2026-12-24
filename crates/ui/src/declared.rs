//! The steps into which an agent itself has divided its work, and how far it is. Nothing is counted
//! that the agent has not said.

use gpui_kit::{component::StyledExt as _, prelude::*, *};
use mia_domain::{Step, StepState};

use crate::{ActiveLanguage as _, ActivePalette as _, Surfaces as _, TextSize as _, Tones, pt};

/// Where an agent is among its steps.
#[derive(Debug, PartialEq)]
struct Position<'a> {
    /// The one it is at, or else the next one, or else the last.
    step: &'a Step,
    /// Which one that is, counted from one.
    nth: usize,
    count: usize,
    /// How much of the way is behind it. A step that it is at counts as half.
    share: f32,
}

impl<'a> Position<'a> {
    /// `None` if the agent has not named any steps.
    fn of(steps: &'a [Step]) -> Option<Self> {
        let count = steps.len();
        let at = |state| steps.iter().position(|step| step.state == state);
        let now = at(StepState::Now);
        let nth = now.or_else(|| at(StepState::Ahead));
        let nth = nth.or(count.checked_sub(1))?;
        let is_done = |step: &&Step| step.state == StepState::Done;
        let done = steps.iter().filter(is_done).count() as f32;
        let begun = if now.is_some() { 0.5 } else { 0. };
        Some(Self {
            step: &steps[nth],
            nth: nth + 1,
            count,
            share: ((done + begun) / count as f32).min(1.),
        })
    }

    fn spoken(&self, cx: &App) -> String {
        cx.language()
            .is_at_step(self.count, self.nth, &self.step.text)
    }
}

/// A card for a conversation, with the step the agent is at and a bar in the colour of its bot.
pub fn steps_card(
    steps: &[Step],
    tones: Option<Tones>,
    cx: &App,
) -> Option<impl IntoElement + use<>> {
    let position = Position::of(steps)?;
    let head = head(&position, cx).list();
    let card = named(&position, cx)
        .v_flex()
        .gap(pt(8.))
        .px(pt(12.))
        .pt(pt(9.))
        .pb(pt(11.))
        .card(cx);
    Some(card.child(head).child(bar(position.share, tones, cx)))
}

/// The same without a card of its own, for where it stands among other things.
pub fn steps_line(
    steps: &[Step],
    tones: Option<Tones>,
    cx: &App,
) -> Option<impl IntoElement + use<>> {
    let position = Position::of(steps)?;
    let head = head(&position, cx).detail().text_color(cx.palette().soft);
    let line = named(&position, cx).v_flex().gap(pt(6.)).child(head);
    Some(line.child(bar(position.share, tones, cx)))
}

/// Only the bar, with what it says in words.
pub fn steps_bar(steps: &[Step], tones: Option<Tones>, cx: &App) -> Option<(String, Div)> {
    let position = Position::of(steps)?;
    Some((position.spoken(cx), bar(position.share, tones, cx)))
}

/// The step, and which one of how many it is.
fn head(position: &Position, cx: &App) -> Div {
    let step = position.step.text.clone();
    let step = div().flex_1().min_w_0().truncate().child(step);
    div()
        .h_flex()
        .gap(pt(8.))
        .child(step)
        .child(count(position, cx))
}

fn named(position: &Position, cx: &App) -> impl IntoElement + Styled + ParentElement + use<> {
    div()
        .id("declared")
        .role(Role::Group)
        .aria_label(position.spoken(cx))
        .test_support()
}

fn count(position: &Position, cx: &App) -> Div {
    div()
        .flex_none()
        .second()
        .text_color(cx.palette().faint)
        .child(format!("{} / {}", position.nth, position.count))
}

/// As thin as a line, so that it says how far it is and no more.
fn bar(share: f32, tones: Option<Tones>, cx: &App) -> Div {
    let p = cx.palette();
    let color = tones.map_or(p.blue.sign, |tones| tones.bar);
    let thick = pt(3.);
    let done = div().h_full().w(relative(share)).rounded(thick).bg(color);
    div()
        .w_full()
        .h(thick)
        .rounded(thick)
        .bg(p.track)
        .child(done)
}

#[cfg(test)]
mod tests {
    use mia_domain::{Step, StepState};

    use super::Position;

    fn steps(states: &[StepState]) -> Vec<Step> {
        let step = |(nth, state): (usize, &StepState)| Step {
            text: format!("Step {}", nth + 1),
            state: *state,
        };
        states.iter().enumerate().map(step).collect()
    }

    #[test]
    fn a_position_is_what_the_agent_has_declared() {
        use StepState::{Ahead, Done, Now};
        for (states, nth, share) in [
            (&[Now, Ahead][..], 1, 0.25),
            (&[Done, Now, Ahead, Ahead], 2, 0.375),
            // Between two steps it is at the next one.
            (&[Done, Ahead], 2, 0.5),
            (&[Done, Done], 2, 1.),
        ] {
            let steps = steps(states);
            let position = Position::of(&steps).unwrap();
            assert_eq!((position.nth, position.share), (nth, share), "{states:?}");
            assert_eq!(position.step.text, format!("Step {nth}"));
        }
        assert_eq!(Position::of(&[]), None);
    }
}
