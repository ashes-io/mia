//! Everything that waits for the user, and below it what is in progress.

use std::collections::{HashMap, HashSet};

use gpui_kit::{component::StyledExt as _, prelude::*, *};
use jiff::tz::TimeZone;
use mia_domain::{SessionId, Work};

use super::{beside_each_other, head, page};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Measures as _, Surfaces as _, empty_state, pt,
    section_label,
    window::{PageHeader, desk::Desk, entries},
};

pub fn open(desk: &Entity<Desk>, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        let view = cx.entity_id();
        cx.on_release(move |inbox: &mut Inbox, cx| {
            let desk = inbox.desk.clone();
            desk.update(cx, |desk, cx| desk.oversee(view, Default::default(), cx));
        })
        .detach();
        Inbox {
            desk: desk.clone(),
            at_work: HashMap::new(),
        }
    })
    .into()
}

struct Inbox {
    desk: Entity<Desk>,
    /// The sessions in progress, whose agents say what they are doing.
    at_work: HashMap<SessionId, Subscription>,
}

impl Inbox {
    /// Looks closely at those who are at work, and at nobody else.
    fn follow(&mut self, works: &[Work], cx: &mut Context<Self>) {
        let sessions = works.iter().flat_map(|work| match work {
            Work::Session(session) => vec![session.id],
            Work::Item { workers, .. } => workers.iter().map(|worker| worker.id).collect(),
        });
        let sessions: HashSet<_> = sessions.collect();
        self.at_work.retain(|session, _| sessions.contains(session));
        let desk = self.desk.clone();
        let view = cx.entity_id();
        desk.update(cx, |desk, cx| desk.oversee(view, sessions.clone(), cx));
        for session in sessions {
            self.at_work.entry(session).or_insert_with(|| {
                let closeup = desk.update(cx, |desk, cx| desk.closeup(session, cx));
                cx.observe(&closeup, |_, _, cx| cx.notify())
            });
        }
    }
}

/// From twice that on, in points, two questions stand beside each other.
const NARROWEST: f32 = 428.;

/// What the window needs beside the questions, in points.
const AROUND: f32 = 90.;

/// Rows that belong together, with the name for them all.
fn group(
    name: &str,
    count: usize,
    entries: Vec<Vec<AnyElement>>,
    cx: &App,
) -> impl IntoElement + use<> {
    let line = cx.palette().line;
    let mut card = div().v_flex().p(pt(4.)).card(cx);
    for (nth, rows) in entries.into_iter().enumerate() {
        if nth > 0 {
            card = card.child(div().h(pt(1.)).mx(pt(8.)).bg(line));
        }
        card = card.children(rows);
    }
    div()
        .v_flex()
        .child(section_label(name.to_owned(), count, cx))
        .child(card)
}

/// A piece of work with those who are at it.
fn rows(desk: &Entity<Desk>, work: &Work, cx: &App) -> Vec<AnyElement> {
    let row = match work {
        Work::Session(session) => entries::session(desk, session.id, cx)
            .map(|row| entries::in_motion(row, desk, session.id, cx)),
        Work::Item { item, workers } => {
            let only = match &workers[..] {
                [worker] => Some(worker.id),
                _ => None,
            };
            let row = entries::item(desk, item.id, only, cx);
            match only {
                Some(worker) => row.map(|row| entries::in_motion(row, desk, worker, cx)),
                None => row,
            }
        }
    };
    let several = match work {
        Work::Item { workers, .. } if workers.len() > 1 => &workers[..],
        _ => &[],
    };
    let several = several.iter().filter_map(|worker| {
        let row = entries::worker(desk, worker.id, cx)?;
        let row = entries::in_motion(row, desk, worker.id, cx);
        Some(div().pl(pt(26.)).child(row).into_any_element())
    });
    let row = row.map(IntoElement::into_any_element);
    row.into_iter().chain(several).collect()
}

impl Render for Inbox {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let (workbench, now) = {
            let state = self.desk.read(cx);
            (state.workbench().clone(), state.now())
        };
        let overview = workbench.overview(None, now);
        let (needs, works) = (&overview.needs_you, &overview.in_progress);
        self.follow(works, cx);
        let desk = &self.desk;
        let now = now.to_zoned_datetime(TimeZone::system());
        let today = now.start_of_day().unwrap_or(now).timestamp();
        let decided = workbench.decided(today);
        if needs.is_empty() && works.is_empty() && decided.is_empty() {
            return div()
                .v_flex()
                .size_full()
                .child(PageHeader::new(desk, l.waits_for_you()))
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .child(empty_state(l.all_quiet(), l.what_shows_up_here(), cx).size_full()),
                )
                .into_any_element();
        }
        let cards: Vec<_> = (needs.iter())
            .filter_map(|need| entries::need(desk, need, window, cx))
            .map(|card| div().child(card.wide()))
            .collect();
        let how = l.needs_you(needs.len());
        let is_in_mission = |work: &&Work| match work {
            Work::Session(session) => workbench
                .mission_of(session.id)
                .is_some_and(|mission| !mission.is_over()),
            Work::Item { item, .. } => workbench
                .mission_with(item)
                .is_some_and(|mission| mission.terms.goal != item.id),
        };
        let works: Vec<_> = works.iter().filter(|work| !is_in_mission(work)).collect();
        let in_progress: Vec<_> = works.iter().map(|work| rows(desk, work, cx)).collect();
        let in_progress =
            (!works.is_empty()).then(|| group(l.in_progress(), works.len(), in_progress, cx));
        let decisions = decided.iter().enumerate();
        let decisions: Vec<_> = decisions
            .map(|(nth, it)| vec![entries::decided(desk, nth, it, cx).into_any_element()])
            .collect();
        let decided =
            (!decided.is_empty()).then(|| group(l.decided_today(), decided.len(), decisions, cx));
        let room = cx.points(window.viewport_size().width) - AROUND;
        let narrowest = pt(NARROWEST.min(room));
        let below = div()
            .gap(pt(12.))
            .child(beside_each_other(cards, narrowest, 2))
            .children(in_progress)
            .children(decided);
        page("inbox", head(l.waits_for_you(), how, desk), below).into_any_element()
    }
}
