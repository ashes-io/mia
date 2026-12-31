//! What the current session has changed, to be looked through line by line.

mod comments;
mod files;
mod landing;
mod lines;
mod notes;
mod review;

use std::collections::HashMap;

use gpui_kit::{component::StyledExt as _, prelude::*, *};
use mia_domain::{Role as Part, Session, SessionId};

use self::review::Review;
use crate::{
    ActiveLanguage as _, empty_state, pt, section_label,
    window::{
        desk::{Desk, Panel},
        entries,
    },
};

pub use self::review::init;

pub fn open(desk: &Entity<Desk>, _: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| Changes::new(desk, cx)).into()
}

struct Changes {
    desk: Entity<Desk>,
    /// Kept while a session is open, so that its review is found as it was left.
    reviews: HashMap<SessionId, Entity<Review>>,
}

impl Changes {
    fn new(desk: &Entity<Desk>, cx: &mut Context<Self>) -> Self {
        cx.observe(desk, |this, _, cx| {
            this.look(cx);
            cx.notify();
        })
        .detach();
        let mut this = Self {
            desk: desk.clone(),
            reviews: HashMap::new(),
        };
        this.look(cx);
        this
    }

    /// Follows the changes of the current session or mission for as long as they are on screen.
    fn look(&mut self, cx: &mut Context<Self>) {
        let desk = self.desk.read(cx);
        let active = desk.changes_session().map(|session| session.id);
        self.reviews
            .retain(|session, _| desk.is_open(*session) || active == Some(*session));
        // What has become of changes that are gone is told in their place.
        let current = desk
            .changes_session()
            .filter(|it| it.has_place_for_changes() || it.landing.is_some());
        let current = current.map(|session| session.id);
        let is_on_screen = desk.side() == Some(Panel::Changes) && desk.page().is_none();
        let shown = current.filter(|_| is_on_screen);
        if let Some(session) = shown {
            let review = || cx.new(|cx| Review::new(session, &self.desk, cx));
            self.reviews.entry(session).or_insert_with(review);
        }
        for (session, review) in &self.reviews {
            let is_shown = shown == Some(*session);
            review.update(cx, |review, cx| review.follow(is_shown, cx));
        }
    }

    /// The workers of a bot's session that have changes. `None` if there are none.
    fn workers(&self, session: &Session, cx: &App) -> Option<Stateful<Div>> {
        let workbench = self.desk.read(cx).workbench();
        let workers: Vec<_> = workbench
            .workers_of_session(session.id)
            .filter(|worker| session.is_home() && worker.worktree.is_some())
            .map(|worker| worker.id)
            .collect();
        let label = section_label(cx.language().changes_of_workers(), workers.len(), cx);
        let count = workers.len();
        let rows = workers
            .into_iter()
            .filter_map(|worker| entries::session(&self.desk, worker, cx));
        (count > 0).then(|| {
            div()
                .id("workers")
                .overflow_y_scroll()
                .v_flex()
                .px(pt(4.))
                .child(label)
                .children(rows)
        })
    }

    /// Why there is nothing to look through.
    fn nothing(&self, session: Option<&Session>, cx: &App) -> Div {
        let l = cx.language();
        let hint = match session.map(|session| session.role) {
            Some(Part::Home(_)) => l.where_changes_of_workers_are(),
            Some(Part::Worker { .. }) => l.changes_appear_here(),
            Some(Part::Run { .. } | Part::Direct) | None => l.session_has_no_project(),
        };
        empty_state(l.no_changes(), hint, cx).size_full()
    }
}

impl Render for Changes {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let session = self.desk.read(cx).changes_session();
        let review = session.and_then(|it| self.reviews.get(&it.id)).cloned();
        let workers = session.and_then(|it| self.workers(it, cx));
        match (workers, review) {
            (Some(workers), Some(review)) => div()
                .v_flex()
                .size_full()
                .child(workers.flex_none().max_h(relative(0.4)).pb(pt(6.)))
                .child(div().flex_1().min_h_0().child(review))
                .into_any_element(),
            (Some(workers), None) => workers.size_full().into_any_element(),
            (None, Some(review)) => review.into_any_element(),
            (None, None) => self.nothing(session, cx).into_any_element(),
        }
    }
}
