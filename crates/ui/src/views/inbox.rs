//! Everything that waits for the user, and below it what is in progress.

use gpui_kit::{component::StyledExt as _, prelude::*, *};
use jiff::{Timestamp, tz::TimeZone};
use mia_domain::Work;

use super::{beside_each_other, head, page};
use crate::{
    ActiveLanguage as _, Measures as _, Surfaces as _, empty_state, pt, section_label,
    window::{desk::Desk, entries},
};

pub fn open(desk: &Entity<Desk>, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        Inbox(desk.clone())
    })
    .into()
}

struct Inbox(Entity<Desk>);

/// From twice that on, in points, two questions stand beside each other.
const NARROWEST: f32 = 428.;

/// What the window needs beside the questions, in points.
const AROUND: f32 = 90.;

/// Rows that belong together, with the name for them all.
fn group(name: &str, count: usize, rows: Vec<AnyElement>, cx: &App) -> impl IntoElement + use<> {
    div()
        .v_flex()
        .child(section_label(name.to_owned(), count, cx))
        .child(div().v_flex().p(pt(4.)).card(cx).children(rows))
}

/// A piece of work with those who are at it.
fn rows(desk: &Entity<Desk>, work: &Work, cx: &App) -> Vec<AnyElement> {
    let row = match work {
        Work::Session(session) => entries::session(desk, session.id, cx),
        Work::Item { item, workers } => {
            let only = match &workers[..] {
                [worker] => Some(worker.id),
                _ => None,
            };
            entries::item(desk, item.id, only, cx)
        }
    };
    let several = match work {
        Work::Item { workers, .. } if workers.len() > 1 => &workers[..],
        _ => &[],
    };
    let several = several.iter().filter_map(|worker| {
        let row = entries::worker(desk, worker.id, cx)?;
        Some(div().pl(pt(26.)).child(row).into_any_element())
    });
    let row = row.map(IntoElement::into_any_element);
    row.into_iter().chain(several).collect()
}

impl Render for Inbox {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let desk = &self.0;
        let workbench = desk.read(cx).workbench().clone();
        let overview = workbench.overview(None, Timestamp::now());
        let (needs, works) = (&overview.needs_you, &overview.in_progress);
        let now = Timestamp::now().to_zoned_datetime(TimeZone::system());
        let today = now.start_of_day().unwrap_or(now).timestamp();
        let decided = workbench.decided(today);
        if needs.is_empty() && works.is_empty() && decided.is_empty() {
            return empty_state(l.all_quiet(), l.what_shows_up_here(), cx)
                .size_full()
                .into_any_element();
        }
        let cards: Vec<_> = (needs.iter())
            .filter_map(|need| entries::need(desk, need, window, cx))
            .map(|card| div().child(card.wide()))
            .collect();
        let how = l.needs_you(needs.len());
        let in_progress: Vec<_> = works.iter().flat_map(|work| rows(desk, work, cx)).collect();
        let in_progress =
            (!works.is_empty()).then(|| group(l.in_progress(), works.len(), in_progress, cx));
        let decisions = decided.iter().enumerate();
        let decisions: Vec<_> = decisions
            .map(|(nth, it)| entries::decided(desk, nth, it, cx).into_any_element())
            .collect();
        let decided =
            (!decided.is_empty()).then(|| group(l.decided_today(), decided.len(), decisions, cx));
        let room = cx.points(window.viewport_size().width) - AROUND;
        let narrowest = pt(NARROWEST.min(room));
        let below = div()
            .child(beside_each_other(cards, narrowest, 2))
            .children(in_progress)
            .children(decided);
        page("inbox", head(l.waits_for_you(), how, cx), below).into_any_element()
    }
}
