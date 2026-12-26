//! What the user can do with a worker's changes, wherever mia asks them about it.

use gpui_kit::*;
use mia_domain::{Answer, Deed, Extent, Item, ItemState, Landing, Session, SessionId, Verdict};

use super::{desk::Desk, entries::asked_by, words::joined};
use crate::{ActiveLanguage as _, DecisionCard, Language};

/// What the user can choose without looking further.
#[derive(Clone, Copy)]
enum Choice {
    Merge,
    Show,
    Propose,
    PutOff,
}

/// Asks what becomes of the changes of a worker.
pub fn changes(desk: &Entity<Desk>, worker: SessionId, cx: &App) -> Option<DecisionCard> {
    let state = desk.read(cx);
    let workbench = state.workbench();
    let session = workbench.session(worker)?;
    let landing = session.landing.as_ref()?;
    let l = cx.language();
    let landed_mission = workbench.landed_mission(worker);
    let question = match landed_mission {
        Some(mission) => l.what_becomes_of_mission(mission, workbench),
        None => l.what_becomes(session),
    };
    let message = match landed_mission {
        Some(mission) => l.mission_commit_message(mission, workbench),
        None => session.title.clone(),
    };
    let choices = choices(session);
    let answers = choices.iter().map(|choice| l.choice(*choice, session));
    let opened = desk.clone();
    let mission_id = landed_mission.map(|mission| mission.id);
    let card = DecisionCard::choice(
        ElementId::Uuid(worker.into()),
        question,
        answers.collect(),
        decide(desk, session.id, landing, message, choices),
    );
    let card =
        match landed_mission.and_then(|mission| crate::mission::report(mission, workbench, cx)) {
            Some(summary) => card.evidence(summary),
            None => card,
        };
    let card = asked_by(
        card,
        session.space(),
        l.session(session, workbench),
        state,
        l,
    )
    .detail(l.extent(&landing.extent))
    .since(landing.since, state.now())
    .on_open(move |_, cx| {
        opened.update(cx, |desk, cx| match mission_id {
            Some(mission) => desk.open(mission, cx),
            None => desk.open(worker, cx),
        })
    });
    Some(card)
}

/// Adds to the question of an item what the user can do with the changes of its workers. mia
/// recommends nothing if the bot already does.
pub fn with_changes(
    card: DecisionCard,
    desk: &Entity<Desk>,
    item: &Item,
    cx: &App,
) -> DecisionCard {
    let l = cx.language();
    let is_advised = match item.state() {
        ItemState::NeedsYou(decision) => decision.answers.iter().any(|it| it.recommended),
        _ => false,
    };
    let workbench = desk.read(cx).workbench().clone();
    let workers = workbench.workers(item.id);
    let undecided = workers.filter(|worker| worker.is_undecided());
    undecided.fold(card, |card, worker| {
        let Some(landing) = &worker.landing else {
            return card;
        };
        let landed_mission = workbench.landed_mission(worker.id);
        let choices = choices(worker);
        let answers = choices.iter().map(|choice| {
            let answer = l.choice(*choice, worker);
            Answer {
                recommended: answer.recommended && !is_advised,
                ..answer
            }
        });
        let message = match landed_mission {
            Some(mission) => l.mission_commit_message(mission, &workbench),
            None => worker.title.clone(),
        };
        let card = match landed_mission
            .and_then(|mission| crate::mission::report(mission, &workbench, cx))
        {
            Some(summary) => card.evidence(summary),
            None => card,
        };
        let about = joined([worker.title.clone(), l.extent(&landing.extent)]);
        let decide = decide(desk, worker.id, landing, message, choices.clone());
        card.also(about, answers.collect(), decide)
    })
}

fn choices(worker: &Session) -> Vec<Choice> {
    let target = worker.worktree.as_ref().and_then(|it| it.target.as_ref());
    let merge = target.map(|_| Choice::Merge);
    let others = [Choice::Show, Choice::Propose, Choice::PutOff];
    merge.into_iter().chain(others).collect()
}

fn decide(
    desk: &Entity<Desk>,
    id: SessionId,
    landing: &Landing,
    message: String,
    choices: Vec<Choice>,
) -> impl Fn(usize, &mut Window, &mut App) + 'static {
    let desk = desk.clone();
    let seen = landing.extent.snapshot.clone();
    move |nth, _, cx| {
        let (seen, message) = (seen.clone(), message.clone());
        desk.update(cx, |desk, cx| match choices[nth] {
            Choice::Merge => desk.land(id, Deed::Merge { seen, message }, cx),
            Choice::Show => desk.show_changes(id, cx),
            Choice::Propose => desk.propose(id, cx),
            Choice::PutOff => desk.land(id, Deed::PutOff, cx),
        });
    }
}

impl Language {
    fn choice(self, choice: Choice, worker: &Session) -> Answer {
        let target = worker.worktree.as_ref().and_then(|it| it.target.as_deref());
        let target = target.unwrap_or_default();
        let text = match choice {
            Choice::Merge => self.merge_into(target),
            Choice::Show => self.show_changes().into(),
            Choice::Propose => self.open_a_pull_request().into(),
            Choice::PutOff => self.put_the_changes_off().into(),
        };
        let is_done = worker.verdict == Some(Verdict::Succeeded);
        Answer {
            text,
            detail: None,
            recommended: is_done && matches!(choice, Choice::Merge),
        }
    }

    /// How large changes are.
    pub fn extent(self, extent: &Extent) -> String {
        let Extent {
            files,
            added,
            removed,
            ..
        } = extent;
        joined([
            self.count_of_files(*files),
            self.lines_added_and_removed(*added, *removed),
        ])
    }
}
