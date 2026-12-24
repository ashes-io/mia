//! What the user can do with a worker's changes, wherever mia asks them about it.

use gpui_kit::*;
use mia_domain::{
    Answer, Deed, Extent, Item, ItemState, Landing, Presence, Session, SessionId, Verdict,
};

use super::{desk::Desk, entries::owner, words::joined};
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
    let bot = session.bot()?;
    let name = workbench.bot(bot).filter(|_| state.bot().is_none());
    let name = name.map(|bot| l.bot(bot));
    let about = joined(name.into_iter().chain([l.session(session, workbench)]));
    let choices = choices(session);
    let answers = choices.iter().map(|choice| l.choice(*choice, session));
    let opened = desk.clone();
    let card = DecisionCard::choice(
        ElementId::Uuid(worker.into()),
        l.what_becomes(session),
        answers.collect(),
        decide(desk, session, landing, choices),
    );
    let card = card
        .detail(l.extent(&landing.extent))
        .since(landing.since)
        .asker(owner(bot, Presence::NeedsYou, workbench), about)
        .on_open(move |_, cx| opened.update(cx, |desk, cx| desk.open(worker, cx)));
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
    let workers = desk.read(cx).workbench().workers(item.id);
    let undecided = workers.filter(|worker| worker.is_undecided());
    undecided.fold(card, |card, worker| {
        let Some(landing) = &worker.landing else {
            return card;
        };
        let choices = choices(worker);
        let answers = choices.iter().map(|choice| {
            let answer = l.choice(*choice, worker);
            Answer {
                recommended: answer.recommended && !is_advised,
                ..answer
            }
        });
        let about = joined([worker.title.clone(), l.extent(&landing.extent)]);
        let decide = decide(desk, worker, landing, choices.clone());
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
    worker: &Session,
    landing: &Landing,
    choices: Vec<Choice>,
) -> impl Fn(usize, &mut Window, &mut App) + 'static {
    let (desk, id) = (desk.clone(), worker.id);
    let (seen, message) = (landing.extent.snapshot.clone(), worker.title.clone());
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
        let text = match (choice, self) {
            (Choice::Merge, Self::English) => format!("Merge into {target}"),
            (Choice::Merge, Self::Chinese) => format!("合并到 {target}"),
            (Choice::Show, _) => self.pick("Show changes", "看看改动").into(),
            (Choice::Propose, _) => self.pick("Open a pull request", "提 PR").into(),
            (Choice::PutOff, _) => self.pick("Not yet", "先放着").into(),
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
        let files = match (self, files) {
            (Self::English, 1) => "1 file".into(),
            (Self::English, _) => format!("{files} files"),
            (Self::Chinese, _) => format!("{files} 个文件"),
        };
        joined([files, format!("+{added} \u{2212}{removed}")])
    }
}
