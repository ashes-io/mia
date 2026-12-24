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
        desk::{Desk, Panel, Place},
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

    /// Follows the changes of the current session for as long as they are on screen.
    fn look(&mut self, cx: &mut Context<Self>) {
        let desk = self.desk.read(cx);
        let open: Vec<_> = desk.tabs().map(|session| session.id).collect();
        self.reviews.retain(|session, _| open.contains(session));
        let current = desk.current().filter(|it| it.worktree.is_some());
        let current = current.map(|session| session.id);
        let is_on_screen =
            desk.side() == Some(Panel::Changes) && !matches!(desk.place(), Place::Page(_));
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

    /// What there is to say about a session that has no changes of its own.
    fn elsewhere(&self, session: Option<&Session>, cx: &App) -> AnyElement {
        let l = cx.language();
        let workbench = self.desk.read(cx).workbench();
        let home = session.and_then(|session| match session.role {
            Part::Home(bot) => Some(bot),
            _ => None,
        });
        let Some(space) = home else {
            let title = l.pick("Nothing to look through", "没有可以查看的改动");
            let hint = l.pick(
                "This session works right in the folder of the project. What it changes is there.",
                "这个会话直接在项目文件夹里工作，改动就在那里。",
            );
            return empty_state(title, hint, cx).size_full().into_any_element();
        };
        let workers = workbench.sessions.iter().filter(|session| {
            session.is_worker() && session.space() == Some(space) && session.worktree.is_some()
        });
        let workers: Vec<_> = workers.map(|worker| worker.id).collect();
        if workers.is_empty() {
            let title = l.pick("No changes", "没有改动");
            let hint = l.pick(
                "What the workers of this bot change can be looked through here.",
                "这个 bot 的 worker 改了什么，都可以在这里查看。",
            );
            return empty_state(title, hint, cx).size_full().into_any_element();
        }
        div()
            .id("workers")
            .size_full()
            .overflow_y_scroll()
            .v_flex()
            .px(pt(4.))
            .child(section_label(
                l.pick("Changes of workers", "worker 的改动"),
                workers.len(),
                cx,
            ))
            .children(
                workers
                    .into_iter()
                    .filter_map(|worker| entries::session(&self.desk, worker, cx)),
            )
            .into_any_element()
    }
}

impl Render for Changes {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let session = self.desk.read(cx).current().cloned();
        let review = session.as_ref().and_then(|it| self.reviews.get(&it.id));
        match review {
            Some(review) => review.clone().into_any_element(),
            None => self.elsewhere(session.as_ref(), cx),
        }
    }
}
