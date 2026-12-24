//! What the user can do with a worker's changes, wherever mia asks them about it.

use std::path::{Path, PathBuf};

use gpui_kit::*;
use mia_domain::{
    Answer, Deed, Extent, Failure, Hurdle, Item, ItemState, Landing, Obstacle, Presence, Session,
    SessionId, Verdict,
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
        let about = joined([
            SharedString::from(worker.title.clone()),
            l.extent(&landing.extent),
        ]);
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
    /// What mia asks once the job of a worker is over.
    pub fn what_becomes(self, worker: &Session) -> &'static str {
        match worker.verdict {
            Some(Verdict::Succeeded) => self.pick(
                "The work is done. What becomes of the changes?",
                "活干完了，这些改动怎么处理？",
            ),
            _ => self.pick(
                "The work ended before it was done. What becomes of the changes?",
                "活没干完就停了，已有的改动怎么处理？",
            ),
        }
    }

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
    pub fn extent(self, extent: &Extent) -> SharedString {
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

    /// Why changes did not get where the user wants them.
    pub fn hurdle(self, hurdle: &Hurdle) -> SharedString {
        let (english, chinese) = match hurdle {
            Hurdle::Changed => (
                "the changes are others by now, so look at them once more".into(),
                "改动已经变了，请再看一遍".into(),
            ),
            Hurdle::Gone => (
                "the changes are no longer there".into(),
                "这些改动已经不在了".into(),
            ),
            Hurdle::NotTrusted => return self.obstacle(&Obstacle::NotTrusted),
            Hurdle::Conflicts(files) => {
                let files = self.files(files);
                (
                    format!("both sides have changed {files}"),
                    format!("两边都改了 {files}，有冲突"),
                )
            }
            Hurdle::InTheWay { folder, files } => {
                let (files, folder) = (self.files(files), name(folder));
                (
                    format!("your own changes to {files} in {folder} are not committed"),
                    format!("你在 {folder} 里对 {files} 的改动还没有提交"),
                )
            }
            Hurdle::NoTarget => (
                "the branch to merge into no longer exists".into(),
                "要合并到的分支已经不在了".into(),
            ),
            Hurdle::NoRemote => (
                "the project has no remote to push to".into(),
                "项目没有可以推送的远程仓库".into(),
            ),
            Hurdle::NotInstalled(program) => {
                return self.obstacle(&Obstacle::NotInstalled(program.clone()));
            }
            Hurdle::SignedOut => return self.failure(&Failure::SignedOut),
            Hurdle::Failed(reason) => return reason.clone().into(),
        };
        SharedString::from(match self {
            Self::English => english,
            Self::Chinese => chinese,
        })
    }

    /// The first of these files, and how many more there are.
    pub fn files(self, files: &[PathBuf]) -> String {
        const NAMED: usize = 3;
        let named: Vec<_> = files.iter().take(NAMED).map(|file| name(file)).collect();
        let named = named.join(self.pick(", ", "、"));
        match (files.len().saturating_sub(NAMED), self) {
            (0, _) => named,
            (more, Self::English) => format!("{named} and {more} more"),
            (_, Self::Chinese) => format!("{named} 等 {} 个文件", files.len()),
        }
    }
}

fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}
