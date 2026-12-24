//! Tells the desktop when something begins to need the user while mia is not in front, or has no
//! window. Nothing else is worth calling them for.

use std::{sync::Arc, time::Duration};

use gpui_kit::*;
use jiff::Timestamp;
use mia_domain::{BotId, Need, Session, Workbench};

use super::{desk::Place, palette::Goal, words::joined};
use crate::{ActiveLanguage as _, Language};

/// What begins to need the user within this time is told at once.
const TOGETHER: Duration = Duration::from_secs(2);

/// How long after a notice there is no other.
const PAUSE: Duration = Duration::from_secs(30);

/// How many of several things a notice names.
const NAMED: usize = 3;

/// Calls the user for as long as mia runs, whether it has a window or not.
pub struct Notices {
    workbench: Arc<Workbench>,
    /// What needed the user when they last looked at mia, and what they have been told of since.
    known: Vec<(Goal, Timestamp)>,
    /// Where each notice leads. Its place here is its tag.
    goals: Vec<Goal>,
    telling: Option<Task<()>>,
}

impl Notices {
    /// `workbench` is what mia knows when it starts. Whoever starts it looks at that.
    pub fn new(workbench: Arc<Workbench>) -> Self {
        Self {
            known: needs(&workbench),
            workbench,
            goals: Vec::new(),
            telling: None,
        }
    }

    /// Takes in what mia knows now.
    pub fn show(&mut self, workbench: Arc<Workbench>, cx: &mut Context<Self>) {
        self.workbench = workbench;
        self.look(cx);
    }

    /// Where the notice with this tag leads.
    pub fn goal(&self, tag: &str) -> Option<&Goal> {
        self.goals.get(tag.parse::<usize>().ok()?)
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        let needs = needs(&self.workbench);
        if cx.active_window().is_some() {
            self.known = needs;
            return;
        }
        if self.telling.is_some() || needs.iter().all(|need| self.known.contains(need)) {
            return;
        }
        self.telling = Some(cx.spawn(async move |notices, cx| {
            cx.background_executor().timer(TOGETHER).await;
            let is_told = notices.update(cx, |notices, cx| notices.tell(cx));
            if is_told.unwrap_or_default() {
                cx.background_executor().timer(PAUSE).await;
            }
            notices
                .update(cx, |notices, cx| {
                    notices.telling = None;
                    notices.look(cx);
                })
                .ok();
        }));
    }

    /// Tells what is new, if it still is and the user has not come to see it.
    fn tell(&mut self, cx: &mut Context<Self>) -> bool {
        if cx.active_window().is_some() {
            return false;
        }
        let l = cx.language();
        let workbench = self.workbench.clone();
        let mut new = workbench.overview(None, Timestamp::now()).needs_you;
        new.retain(|need| !self.known.contains(&(Goal::of(need), need.since())));
        let (goal, (title, about)) = match &new[..] {
            [] => return false,
            [need] => (Goal::of(need), l.notice(need, &workbench)),
            several => (Goal::Go(Place::Inbox), l.notices(several, &workbench)),
        };
        cx.show_system_notification(SystemNotification {
            tag: self.goals.len().to_string().into(),
            title,
            body: plain(&about).into(),
            actions: Vec::new(),
        });
        self.goals.push(goal);
        self.known = needs(&workbench);
        true
    }
}

/// What needs the user, and since when.
fn needs(workbench: &Workbench) -> Vec<(Goal, Timestamp)> {
    let needs = workbench.overview(None, Timestamp::now()).needs_you;
    let needs = needs.iter().map(|need| (Goal::of(need), need.since()));
    needs.collect()
}

/// A desktop takes the text below the title of a notice for markup, and agents write in it.
fn plain(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;")
}

impl Language {
    /// What one thing needs the user for, and what it belongs to.
    fn notice(self, need: &Need, workbench: &Workbench) -> (SharedString, SharedString) {
        let bot = |bot: BotId| workbench.bot(bot).map(|bot| self.bot(bot));
        let whose = |session: &Session| {
            let title = self.session(session, workbench);
            let bot = session.bot().and_then(bot).filter(|name| *name != title);
            joined(bot.into_iter().chain([title]))
        };
        match need {
            Need::Decision { item, decision } => {
                let title = format!("#{} {}", item.number, item.title);
                let about = joined(bot(item.owner).into_iter().chain([title.into()]));
                (decision.question.clone().into(), about)
            }
            Need::Changes { worker, .. } => (self.what_becomes(worker).into(), whose(worker)),
            Need::Session(session) => {
                (self.doing(&session.state, Timestamp::now()), whose(session))
            }
            Need::Automation {
                automation,
                setback,
            } => {
                let name = automation.plan.name.clone().into();
                let about = joined(bot(automation.bot).into_iter().chain([name]));
                (self.failure(&setback.failure), about)
            }
            Need::Chain { chain, .. } => {
                (self.at_limit().into(), self.bots_in(chain.id, workbench))
            }
            Need::Unconfirmed { to, messages } => {
                let to = self.party(*to, workbench);
                let about = self.bots_in(messages[0].chain, workbench);
                (self.unconfirmed(&to, messages.len()), about)
            }
            Need::CutOff(workers) => {
                let titles = workers.iter().map(|it| self.session(it, workbench));
                let what = self.cut_off(&workers[0].title, workers.len());
                (what, joined(titles.take(NAMED)))
            }
            Need::Page { session, request } => (self.wish(&request.wish), whose(session)),
        }
    }

    /// How many things need the user, and what the first of them belong to.
    fn notices(self, needs: &[Need], workbench: &Workbench) -> (SharedString, SharedString) {
        let count = needs.len();
        let title = match self {
            Self::English => format!("{count} things need you"),
            Self::Chinese => format!("有 {count} 件事需要你"),
        };
        let named = needs.iter().take(NAMED);
        let mut lines: Vec<_> = named
            .map(|need| self.notice(need, workbench).1.to_string())
            .collect();
        if let Some(more) = count.checked_sub(NAMED).filter(|more| *more > 0) {
            lines.push(match self {
                Self::English => format!("and {more} more"),
                Self::Chinese => format!("还有 {more} 件"),
            });
        }
        (title.into(), lines.join("\n").into())
    }
}
