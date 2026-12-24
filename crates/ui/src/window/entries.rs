//! How items and sessions appear in lists: as a card while they need the user, as a row
//! otherwise.

use gpui_kit::{assets::IconName, component::Icon, prelude::*, *};
use jiff::{Timestamp, tz::TimeZone};
use mia_domain::{
    Answer, AutomationCommand, AutomationId, Bot, BotId, ChainCommand, ChainId, Dialog, Eyes, Item,
    ItemId, ItemState, Limit, MessageCommand, MessageId, Mode, Outcome, Party, Session,
    SessionCommand, SessionId, SessionState, Wish, Workbench,
};

use super::{
    desk::{Asked, Desk, Shown},
    landing,
    words::joined,
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, BotFace, DecisionCard, Language, Row, asking,
    language::amid,
};

/// How large the picture before an entry is.
pub const PICTURE: Pixels = px(26.);

/// The question an item has for the user, unless it has none.
pub fn decision(
    desk: &Entity<Desk>,
    item: &Item,
    shown: Shown,
    window: &mut Window,
    cx: &mut App,
) -> Option<DecisionCard> {
    let ItemState::NeedsYou(decision) = item.state() else {
        return None;
    };
    let id = item.id;
    let asked = Asked::ByItem(id);
    let is_answered = desk.read(cx).is_answered(&asked);
    let reply = desk.update(cx, |desk, cx| {
        desk.reply(asked, shown, std::slice::from_ref(decision), window, cx)
    });
    let card = DecisionCard::questions(ElementId::Uuid(id.into()), &reply)
        .since(item.since())
        .disabled(is_answered);
    let card = landing::with_changes(card, desk, item, cx);
    if shown == Shown::InPlace {
        return Some(card.wide());
    }
    let state = desk.read(cx);
    let workbench = state.workbench();
    let bot = workbench.bot(item.owner).filter(|_| state.bot().is_none());
    let bot = bot.map(|bot| cx.language().bot(bot));
    let about = joined(bot.into_iter().chain([item.title.clone().into()]));
    let picture = owner(item.owner, Eyes::NeedsYou, workbench);
    let desk = desk.clone();
    Some(
        card.asker(picture, about)
            .on_open(move |_, cx| desk.update(cx, |desk, cx| desk.open_item(id, cx))),
    )
}

/// What a session needs the user for.
pub fn dialog(
    desk: &Entity<Desk>,
    session: SessionId,
    window: &mut Window,
    cx: &mut App,
) -> Option<DecisionCard> {
    let workbench = desk.read(cx).workbench().clone();
    let session = workbench.session(session)?;
    let id = session.id;
    let l = cx.language();
    let open = {
        let desk = desk.clone();
        move |cx: &mut App| desk.update(cx, |desk, cx| desk.open(id, cx))
    };
    let title = l.session(session, &workbench);
    let bot = bot_beside(&title, session, desk.read(cx), l);
    let about = joined(bot.into_iter().chain([title]));
    let picture = portrait(session, &workbench, PICTURE, cx);

    let closeup = desk.read(cx).close_look(id);
    let inquiry = closeup.and_then(|it| it.read(cx).live().inquiries.first().cloned());
    if let Some(inquiry) = inquiry {
        let card = asking::card(desk, id, &inquiry, Shown::InList, window, cx);
        let card = card.since(session.since).asker(picture, about);
        return Some(card.on_open(move |_, cx| open(cx)));
    }
    let who = desk.read(cx).who(session, cx);
    let (question, look, detail) = match &session.state {
        SessionState::Asking(Dialog::Approval) => {
            (l.may_use_a_tool(&who), l.pick("Look at it", "去看看"), None)
        }
        SessionState::Asking(Dialog::Question) => {
            (l.has_a_question(&who), l.pick("Answer it", "去回答"), None)
        }
        SessionState::Idle(Some(Outcome::Failed { reason, .. })) => (
            l.pick("The last turn failed", "上一回合失败了").into(),
            l.pick("Look at it", "去看看"),
            Some(reason.clone().into()),
        ),
        SessionState::CannotStart(obstacle) => (
            l.pick("The agent cannot start", "agent 启动不了").into(),
            l.pick("Look at it", "去看看"),
            Some(l.obstacle(obstacle)),
        ),
        _ => return None,
    };
    let card = DecisionCard::choice(ElementId::Uuid(id.into()), question, answers(&[look]), {
        let open = open.clone();
        move |_, _, cx| open(cx)
    })
    .since(session.since)
    .asker(picture, about)
    .on_open(move |_, cx| open(cx));
    Some(match detail {
        Some(detail) => card.detail(detail),
        None => card,
    })
}

/// Whether to go on with an automation that fails.
pub fn automation(desk: &Entity<Desk>, automation: AutomationId, cx: &App) -> Option<DecisionCard> {
    let state = desk.read(cx);
    let workbench = state.workbench();
    let automation = workbench.automation(automation)?;
    let setback = automation.complaint()?;
    let l = cx.language();
    let id = automation.id;
    let bot = workbench.bot(automation.bot);
    let bot = bot.filter(|_| state.bot().is_none()).map(|bot| l.bot(bot));
    let name = automation.plan.name.clone().into();
    let about = joined(bot.into_iter().chain([name]));
    let answers = answers(&[l.pick("Run it now", "现在运行"), l.pick("Pause", "暂停")]);
    let on_answer = {
        let desk = desk.clone();
        move |nth, _: &mut Window, cx: &mut App| {
            let command = match nth {
                0 => AutomationCommand::RunNow(id),
                _ => AutomationCommand::Pause {
                    automation: id,
                    paused: true,
                },
            };
            desk.update(cx, |desk, cx| desk.send(command, cx));
        }
    };
    let card = DecisionCard::choice(
        ElementId::Uuid(id.into()),
        l.failure(&setback.failure),
        answers,
        on_answer,
    );
    let detail = match automation.is_running() {
        true => l.pick("It tries again now.", "正在重试。").into(),
        false => l.tried(setback, Timestamp::now(), &TimeZone::system()),
    };
    let desk = desk.clone();
    Some(
        card.since(setback.since)
            .asker(owner(automation.bot, Eyes::Failed, workbench), about)
            .detail(detail)
            .disabled(automation.is_running())
            .on_open(move |_, cx| desk.update(cx, |desk, cx| desk.open_automation(id, cx))),
    )
}

/// Whether a chain that has reached a limit may go on.
pub fn chain(desk: &Entity<Desk>, chain: ChainId, shown: Shown, cx: &App) -> Option<DecisionCard> {
    let state = desk.read(cx);
    let workbench = state.workbench();
    let chain = workbench.chains.iter().find(|it| it.id == chain)?;
    let l = cx.language();
    let detail = match chain.paused()? {
        Limit::Hops => l.pick(
            "One message has led to the next, again and again.",
            "一条消息引出下一条，已经接连很多次。",
        ),
        Limit::Pair => l.pick(
            "One of them has sent many messages to another within minutes.",
            "短时间内，其中一个给另一个发了很多消息。",
        ),
        Limit::Turns => l.pick(
            "The agents have worked many turns since you last said something.",
            "从你上次说话到现在，agent 已经工作了很多回合。",
        ),
        Limit::Tokens => l.pick(
            "A bot has used up its tokens for today.",
            "有 bot 用完了今天的 token。",
        ),
    };
    let id = chain.id;
    let on_answer = {
        let desk = desk.clone();
        move |nth, _: &mut Window, cx: &mut App| {
            let command = match nth {
                0 => ChainCommand::Continue(id),
                _ => ChainCommand::Stop(id),
            };
            desk.update(cx, |desk, cx| desk.send(command, cx));
        }
    };
    let card = DecisionCard::choice(
        ElementId::Uuid(id.into()),
        l.at_limit(),
        answers(&[l.pick("Continue", "继续"), l.pick("Stop", "停止")]),
        on_answer,
    );
    let card = card.since(chain.since()).detail(detail);
    if shown == Shown::InPlace {
        return Some(card);
    }
    let picture = workbench.bots_in(id).first().copied();
    let picture = picture.map(|bot| owner(bot, Eyes::NeedsYou, workbench));
    Some(
        card.asker(div().children(picture), l.bots_in(id, workbench))
            .on_open(to_chain(desk, id)),
    )
}

/// Whether to send messages again that may or may not have reached someone.
pub fn unconfirmed(
    desk: &Entity<Desk>,
    to: Party,
    messages: &[MessageId],
    cx: &App,
) -> Option<DecisionCard> {
    let state = desk.read(cx);
    let workbench = state.workbench();
    let first = workbench.message(messages[0])?;
    let l = cx.language();
    let receiver = l.party(to, workbench);
    let detail = format!(
        "{}{}{}\n{}",
        l.party(first.from, workbench),
        l.pick(": ", "："),
        first.text.lines().next().unwrap_or_default(),
        l.risk_of_twice(),
    );
    let answers = answers(&[
        l.pick("Send again", "再发一次"),
        l.pick("Do not send", "不发了"),
    ]);
    let on_answer = {
        let (desk, messages) = (desk.clone(), messages.to_vec());
        move |nth, _: &mut Window, cx: &mut App| {
            let command = match nth {
                0 => MessageCommand::SendAgain(messages.clone()),
                _ => MessageCommand::TakeBack(messages.clone()),
            };
            desk.update(cx, |desk, cx| desk.send(command, cx));
        }
    };
    let bot = workbench.bot_of(to)?;
    Some(
        DecisionCard::choice(
            ElementId::NamedInteger("unconfirmed".into(), first.id.0),
            l.unconfirmed(&receiver, messages.len()),
            answers,
            on_answer,
        )
        .asker(owner(bot, Eyes::NeedsYou, workbench), receiver)
        .detail(detail)
        .on_open(to_chain(desk, first.chain)),
    )
}

fn to_chain(desk: &Entity<Desk>, chain: ChainId) -> impl Fn(&mut Window, &mut App) + use<> {
    let desk = desk.clone();
    move |_, cx| desk.update(cx, |desk, cx| desk.open_chain(chain, cx))
}

/// Whether workers may go on that were cut off when mia ended.
pub fn cut_off(desk: &Entity<Desk>, workers: &[SessionId], cx: &App) -> Option<DecisionCard> {
    let state = desk.read(cx);
    let workbench = state.workbench();
    let first = workbench.session(workers[0])?;
    let l = cx.language();
    let titles = workers
        .iter()
        .filter_map(|worker| workbench.session(*worker));
    let titles = titles.map(|worker| l.session(worker, workbench));
    let answer = match workers {
        [_] => l.pick("Let it go on", "让它继续"),
        _ => l.pick("Let them go on", "让它们继续"),
    };
    let on_answer = {
        let (desk, workers) = (desk.clone(), workers.to_vec());
        move |_, _: &mut Window, cx: &mut App| {
            desk.update(cx, |desk, cx| {
                for worker in &workers {
                    desk.send(SessionCommand::Resume(*worker), cx);
                }
            });
        }
    };
    let question = l.cut_off(&l.session(first, workbench), workers.len());
    let id = first.id;
    let picture = owner(first.bot()?, Eyes::NeedsYou, workbench);
    let desk = desk.clone();
    Some(
        DecisionCard::choice("cut-off", question, answers(&[answer]), on_answer)
            .asker(picture, joined(titles))
            .on_open(move |_, cx| desk.update(cx, |desk, cx| desk.open(id, cx))),
    )
}

/// What an agent needs the user for in the browser.
pub fn page(
    desk: &Entity<Desk>,
    session: SessionId,
    wish: &Wish,
    cx: &App,
) -> Option<DecisionCard> {
    let state = desk.read(cx);
    let workbench = state.workbench();
    let session = workbench.session(session)?;
    let mut requests = session.page_requests.open().iter();
    let since = requests.find(|request| request.wish == *wish)?.since;
    let l = cx.language();
    let id = session.id;
    let (answers, commands) = match wish {
        Wish::Permit(permit) => {
            let command = |allowed| SessionCommand::Permit {
                session: id,
                permit: permit.clone(),
                allowed,
            };
            let texts = [l.allow(), l.do_not_allow()];
            (answers(&texts), vec![command(true), command(false)])
        }
        Wish::Page { page, .. } => {
            let command = SessionCommand::HandBack {
                session: id,
                page: *page,
            };
            (answers(&[l.give_page_back()]), vec![command])
        }
    };
    let on_answer = {
        let desk = desk.clone();
        move |nth: usize, _: &mut Window, cx: &mut App| {
            desk.update(cx, |desk, cx| desk.send(commands[nth].clone(), cx));
        }
    };
    let title = l.session(session, workbench);
    let bot = bot_beside(&title, session, state, l);
    let desk = desk.clone();
    Some(
        DecisionCard::choice(
            ElementId::Name(format!("{id:?} {wish:?}").into()),
            l.wish(wish),
            answers,
            on_answer,
        )
        .since(since)
        .asker(
            portrait(session, workbench, PICTURE, cx),
            joined(bot.into_iter().chain([title])),
        )
        .detail(l.about_wish(wish))
        .on_open(move |_, cx| desk.update(cx, |desk, cx| desk.open(id, cx))),
    )
}

/// Answers to choose from. mia itself would take the first.
fn answers(texts: &[&str]) -> Vec<Answer> {
    let answers = texts.iter().enumerate().map(|(nth, text)| Answer {
        text: (*text).into(),
        recommended: nth == 0,
        ..Answer::default()
    });
    answers.collect()
}

/// An item that goes on without the user, together with the one worker that is on it.
pub fn item(desk: &Entity<Desk>, item: ItemId, worker: Option<SessionId>, cx: &App) -> Option<Row> {
    let state = desk.read(cx);
    let workbench = state.workbench();
    let item = workbench.item(item)?;
    let worker = worker.and_then(|worker| workbench.session(worker));
    let l = cx.language();
    let bot = workbench.bot(item.owner).filter(|_| state.bot().is_none());
    let news = match (item.state(), worker) {
        (ItemState::Waiting { on }, _) => Some(l.waiting_for(on)),
        (ItemState::InProgress, Some(worker)) if worker.state != SessionState::Working => {
            Some(l.progress(worker, Timestamp::now()))
        }
        (ItemState::Canceled, _) => Some(l.pick("Canceled", "已取消").into()),
        _ => None,
    };
    let number = SharedString::from(format!("#{}", item.number));
    let details = [Some(number), bot.map(|bot| l.bot(bot)), news];
    let eyes = match item.state() {
        ItemState::InProgress | ItemState::Waiting { .. } => workbench
            .workers(item.id)
            .map(|worker| Eyes::of(&worker.state, Timestamp::now()))
            .max(),
        _ => None,
    };
    let picture = owner(item.owner, eyes.unwrap_or(Eyes::Idle), workbench);
    let id = item.id;
    let desk = desk.clone();
    Some(
        Row::new(
            ElementId::Uuid(id.into()),
            item.title.clone(),
            move |_, _, cx| desk.update(cx, |desk, cx| desk.open_item(id, cx)),
        )
        .icon(picture)
        .detail(joined(details.into_iter().flatten()))
        .time(l.elapsed(Timestamp::now().duration_since(item.since())))
        .selected(worker.is_some_and(|worker| state.is_current(worker.id))),
    )
}

pub fn session(desk: &Entity<Desk>, session: SessionId, cx: &App) -> Option<Row> {
    let state = desk.read(cx);
    let workbench = state.workbench();
    let session = workbench.session(session)?;
    let l = cx.language();
    let title = l.session(session, workbench);
    let bot = bot_beside(&title, session, state, l);
    let project = session
        .project
        .and_then(|project| workbench.project(project));
    let details = [
        bot,
        project.map(|project| project.name.clone().into()),
        Some(l.progress(session, Timestamp::now())),
    ];
    let id = session.id;
    let desk = desk.clone();
    Some(
        Row::new(ElementId::Uuid(id.into()), title, move |_, _, cx| {
            desk.update(cx, |desk, cx| desk.open(id, cx))
        })
        .icon(portrait(session, workbench, PICTURE, cx))
        .detail(joined(details.into_iter().flatten()))
        .time(l.elapsed(Timestamp::now().duration_since(session.since)))
        .selected(state.is_current(id)),
    )
}

/// The Home of a bot, below the name of that bot.
pub fn home(desk: &Entity<Desk>, home: SessionId, cx: &App) -> Option<Row> {
    let workbench = desk.read(cx).workbench();
    let l = cx.language();
    let known = workbench.session(home)?;
    let row = session(desk, home, cx)?.title(l.talk_with(&l.session(known, workbench)));
    let has_begun = known.native_id.is_some() || known.state.is_running();
    if has_begun || known.state != (SessionState::Stopped { interrupted: false }) {
        return Some(row);
    }
    Some(row.detail(l.pick("Waits for your first word", "等你说第一句话")))
}

/// One of several workers on an item, below that item, which already says the rest.
pub fn worker(desk: &Entity<Desk>, worker: SessionId, cx: &App) -> Option<Row> {
    let known = desk.read(cx).workbench().session(worker)?;
    let progress = cx.language().progress(known, Timestamp::now());
    Some(session(desk, worker, cx)?.detail(progress))
}

/// The bot of a session, unless what is around says already which one it is.
fn bot_beside(title: &str, session: &Session, desk: &Desk, l: Language) -> Option<SharedString> {
    let bot = desk.workbench().bot(session.bot()?)?;
    let name = l.bot(bot);
    (desk.bot().is_none() && name != title).then_some(name)
}

/// The face of whoever owns something.
pub fn owner(bot: BotId, eyes: Eyes, workbench: &Workbench) -> impl IntoElement + use<> {
    let face = |bot: &Bot| BotFace::new("face", bot.face, eyes, PICTURE);
    let face = workbench.bot(bot).map(face);
    div().flex_none().size(PICTURE).children(face)
}

/// The face of the bot a session belongs to, or for a session without one a sign of its mode.
pub fn portrait(session: &Session, workbench: &Workbench, size: Pixels, cx: &App) -> AnyElement {
    if let Some(bot) = session.bot().and_then(|bot| workbench.bot(bot)) {
        let eyes = Eyes::of(&session.state, Timestamp::now());
        return BotFace::new("face", bot.face, eyes, size).into_any_element();
    }
    let icon = match session.mode {
        Mode::Chat => IconName::MessageSquare,
        Mode::Terminal => IconName::SquareTerminal,
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(size)
        .child(Icon::new(icon).size(px(16.)).text_color(cx.palette().faint))
        .into_any_element()
}

impl Language {
    fn may_use_a_tool(self, who: &str) -> SharedString {
        match self {
            Self::English => format!("May {who} use a tool?"),
            Self::Chinese => format!("可以让{}用一个工具吗？", amid(who)),
        }
        .into()
    }

    fn has_a_question(self, who: &str) -> SharedString {
        match self {
            Self::English => format!("{who} has a question for you"),
            Self::Chinese => format!("{}有问题问你", amid(who).trim_start()),
        }
        .into()
    }

    fn talk_with(self, bot: &str) -> String {
        match self {
            Self::English => format!("Talk with {bot}"),
            Self::Chinese => format!("和{}对话", amid(bot)),
        }
    }

    pub fn waiting_for(self, event: &str) -> SharedString {
        match self {
            Self::English => format!("Waits for {event}"),
            Self::Chinese => format!("等 {event}"),
        }
        .into()
    }
}
