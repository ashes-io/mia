//! How items and sessions appear in lists: as a card while they need the user, as a row
//! otherwise.

use gpui_kit::{prelude::*, *};
use jiff::{Timestamp, tz::TimeZone};
use mia_domain::{
    Answer, AutomationCommand, AutomationId, Bot, BotId, ChainCommand, ChainId, Decided, Dialog,
    Item, ItemId, ItemState, Limit, MessageCommand, MessageId, Mode, Need, Outcome, Party,
    Presence, Session, SessionCommand, SessionId, SessionState, Wish, Workbench,
};

use super::{
    desk::{Asked, Desk, Shown},
    landing,
    pane::{Ghost, Held},
    words::joined,
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, DecisionCard, Icon, Language, Row, Sign, asking,
    language::amid, portrait, pt, sign,
};

/// How large the picture before an entry is.
pub const PICTURE: Rems = pt(26.);

/// What the user is needed for, to be dealt with on the spot. `None` if that is over by now.
pub fn need(
    desk: &Entity<Desk>,
    need: &Need,
    window: &mut Window,
    cx: &mut App,
) -> Option<DecisionCard> {
    match need {
        Need::Decision { item, .. } => decision(desk, item, Shown::InList, window, cx),
        Need::Changes { worker, .. } => landing::changes(desk, worker.id, cx),
        Need::Session(session) => dialog(desk, session.id, window, cx),
        Need::Automation { automation: it, .. } => automation(desk, it.id, cx),
        Need::Chain { chain: it, .. } => chain(desk, it.id, Shown::InList, cx),
        Need::Unconfirmed { to, messages } => {
            let messages: Vec<_> = messages.iter().map(|message| message.id).collect();
            unconfirmed(desk, *to, &messages, cx)
        }
        Need::CutOff(workers) => {
            let workers: Vec<_> = workers.iter().map(|worker| worker.id).collect();
            cut_off(desk, &workers, cx)
        }
        Need::Page { session, request } => page(desk, session.id, &request.wish, cx),
    }
}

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
    let title = item.title.clone();
    let card = asked_by(card, Some(item.owner.bot), title, state, cx.language());
    let desk = desk.clone();
    Some(card.on_open(move |_, cx| desk.update(cx, |desk, cx| desk.open_item(id, cx))))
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
    let asked = |card, cx: &App| asked_by(card, session.bot(), title, desk.read(cx), l);

    let closeup = desk.read(cx).close_look(id);
    let inquiry = closeup.and_then(|it| it.read(cx).live().inquiries.first().cloned());
    if let Some(inquiry) = inquiry {
        let card = asking::card(desk, id, &inquiry, Shown::InList, window, cx);
        let card = asked(card.since(session.since), cx);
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
            Some(reason.clone()),
        ),
        SessionState::Unresponsive => (
            l.agent_does_not_respond().into(),
            l.have_a_look(),
            Some(l.it_may_be_asking().into()),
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
    .on_open(move |_, cx| open(cx));
    let card = asked(card, cx);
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
    let name = automation.plan.name.clone();
    let card = asked_by(card, Some(automation.space.bot), name, state, l);
    let desk = desk.clone();
    Some(
        card.since(setback.since)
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
    let first = workbench.bots_in(id).first().copied();
    let all = l.bots_in(id, workbench);
    let card = match first.and_then(|bot| workbench.bot(bot)) {
        Some(bot) if state.bot().is_none() => card.asker(Some(bot.portrait), all, None),
        _ => card.about(all),
    };
    Some(card.on_open(to_chain(desk, id)))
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
    let card = DecisionCard::choice(
        ElementId::NamedInteger("unconfirmed".into(), first.id.0),
        l.did_it_arrive(messages.len(), &receiver),
        answers,
        on_answer,
    );
    let card = asked_by(card, workbench.bot_of(to), receiver, state, l);
    Some(card.detail(detail).on_open(to_chain(desk, first.chain)))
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
    let question = l.cut_off(workers.len(), &l.session(first, workbench));
    let id = first.id;
    let card = DecisionCard::choice("cut-off", question, answers(&[answer]), on_answer);
    let card = asked_by(card, first.bot(), joined(titles), state, l);
    let desk = desk.clone();
    Some(card.on_open(move |_, cx| desk.update(cx, |desk, cx| desk.open(id, cx))))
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
    let card = DecisionCard::choice(
        ElementId::Name(format!("{id:?} {wish:?}").into()),
        l.wish(wish),
        answers,
        on_answer,
    );
    let title = l.session(session, workbench);
    let card = asked_by(card, session.bot(), title, state, l);
    let desk = desk.clone();
    let page = match wish {
        Wish::Page { page, .. } => Some(*page),
        Wish::Permit(_) => None,
    };
    Some(
        card.since(since)
            .detail(l.about_wish(wish))
            .on_open(move |_, cx| {
                desk.update(cx, |desk, cx| match page {
                    Some(page) => desk.open_page(id, page, cx),
                    None => desk.open(id, cx),
                });
            }),
    )
}

/// Says on a card who asks and about what. Where everything around belongs to one bot, what it is
/// about is enough.
pub fn asked_by(
    card: DecisionCard,
    bot: Option<BotId>,
    about: impl Into<SharedString>,
    desk: &Desk,
    l: Language,
) -> DecisionCard {
    let about = about.into();
    if desk.bot().is_some() {
        return card.about(about);
    }
    match bot.and_then(|bot| desk.workbench().bot(bot)) {
        Some(bot) => {
            let name = l.bot(bot);
            // The Home of a bot has the name of the bot.
            let about = (about != *name).then_some(about);
            card.asker(Some(bot.portrait), name, about)
        }
        None => card.asker(None, about, None),
    }
}

/// Begins a row with the portrait of its bot and ends it with how it stands. Where everything
/// around belongs to one bot, how it stands takes the place of the portrait.
fn pictured(row: Row, picture: AnyElement, state: Option<Sign>, desk: &Desk, cx: &App) -> Row {
    match state {
        Some(state) if desk.bot().is_some() => row.icon(before(sign(state, pt(14.), cx))),
        _ => row.icon(picture).sign(state),
    }
}

/// Something small in the place before an entry.
fn before(picture: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(PICTURE)
        .child(picture)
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

/// An item that goes on without the user, together with the one worker that is on it. The worker
/// can be put into a pane like any other session.
pub fn item(desk: &Entity<Desk>, item: ItemId, worker: Option<SessionId>, cx: &App) -> Option<Row> {
    let state = desk.read(cx);
    let workbench = state.workbench();
    let item = workbench.item(item)?;
    let worker = worker.and_then(|worker| workbench.session(worker));
    let l = cx.language();
    let bot = workbench
        .bot(item.owner.bot)
        .filter(|_| state.bot().is_none());
    let news = match (item.state(), worker) {
        (ItemState::Waiting { on }, _) => Some(l.waiting_for(on)),
        (ItemState::InProgress, Some(worker)) if worker.state != SessionState::Working => {
            Some(l.progress(worker, Timestamp::now()))
        }
        (ItemState::Canceled, _) => Some(l.pick("Canceled", "已取消").into()),
        _ => None,
    };
    let number = format!("#{}", item.number);
    let details = [Some(number), bot.map(|bot| l.bot(bot)), news];
    // What its workers do says more than that it goes on.
    let workers = match item.state() {
        ItemState::InProgress | ItemState::Waiting { .. } => workbench
            .workers(item.id)
            .map(|worker| Presence::of(&worker.state, Timestamp::now()))
            .max(),
        _ => None,
    };
    let stands = workers.and_then(Sign::of).unwrap_or(item.state().into());
    let id = item.id;
    let session = worker.map(|worker| worker.id);
    let row = {
        let desk = desk.clone();
        let open = move |event: &ClickEvent, _: &mut Window, cx: &mut App| {
            let beside = session.filter(|_| event.modifiers().secondary(cx));
            desk.update(cx, |desk, cx| match beside {
                Some(session) => desk.open_beside(session, cx),
                None => desk.open_item(id, cx),
            });
        };
        Row::new(ElementId::Uuid(id.into()), item.title.clone(), open)
    };
    let row = match session {
        Some(session) => draggable(row, session, desk),
        None => row,
    };
    let picture = owner(workbench.bot(item.owner.bot)).into_any_element();
    Some(
        pictured(row, picture, Some(stands), state, cx)
            .detail(joined(details.into_iter().flatten()))
            .time(l.elapsed(Timestamp::now().duration_since(item.since())))
            .selected(worker.is_some_and(|worker| state.is_current(worker.id))),
    )
}

/// Something that the user has decided, the `nth` of several. It leads to its item.
pub fn decided(desk: &Entity<Desk>, nth: usize, decided: &Decided, cx: &App) -> Row {
    let workbench = desk.read(cx).workbench();
    let l = cx.language();
    let item = decided.item;
    let bot = workbench.bot(item.owner.bot).map(|bot| l.bot(bot));
    let answer = l.your_answer(decided.answer);
    let id = item.id;
    let picture = owner(workbench.bot(item.owner.bot)).into_any_element();
    let row = {
        let desk = desk.clone();
        Row::new(
            ElementId::named_usize("decided", nth),
            decided.decision.question.clone(),
            move |_, _, cx| desk.update(cx, |desk, cx| desk.open_item(id, cx)),
        )
    };
    pictured(row, picture, Some(Sign::Done), desk.read(cx), cx)
        .detail(joined(bot.into_iter().chain([answer])))
        .time(l.elapsed(Timestamp::now().duration_since(decided.at)))
}

/// A session that a click opens, with `Ctrl` in a pane of its own, and that can be dragged into
/// the content area.
pub fn session(desk: &Entity<Desk>, session: SessionId, cx: &App) -> Option<Row> {
    let row = session_that(desk, session, opens(desk, session), cx)?;
    Some(draggable(row, session, desk))
}

/// What a click on something that stands for a session does: it opens it, with `Ctrl` in a pane
/// beside the others.
pub fn opens(
    desk: &Entity<Desk>,
    session: SessionId,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + use<> {
    let desk = desk.clone();
    move |event, _, cx| {
        desk.update(cx, |desk, cx| match event.modifiers().secondary(cx) {
            true => desk.open_beside(session, cx),
            false => desk.open(session, cx),
        });
    }
}

/// Lets the user drag the session that a row stands for into the content area.
fn draggable(row: Row, session: SessionId, desk: &Entity<Desk>) -> Row {
    let desk = desk.clone();
    row.on_drag(Held::Content(session.into()), move |grip, _, cx| {
        Ghost::new(&desk, Some(session.into()), None, grip.x, cx)
    })
}

/// A session with something that a click does.
pub fn session_that(
    desk: &Entity<Desk>,
    session: SessionId,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Option<Row> {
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
        project.map(|project| project.name.clone()),
        Some(l.progress(session, Timestamp::now())),
    ];
    let id = session.id;
    let row = Row::new(ElementId::Uuid(id.into()), title, on_click);
    let picture = picture(session, workbench, PICTURE, cx);
    let stands = Sign::of(Presence::of(&session.state, Timestamp::now()));
    Some(
        pictured(row, picture, stands, state, cx)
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
    let title = l.talk_with(&l.session(known, workbench));
    Some(session(desk, home, cx)?.title(title))
}

/// One of several workers on an item, below that item, which already says the rest.
pub fn worker(desk: &Entity<Desk>, worker: SessionId, cx: &App) -> Option<Row> {
    let known = desk.read(cx).workbench().session(worker)?;
    let progress = cx.language().progress(known, Timestamp::now());
    Some(session(desk, worker, cx)?.detail(progress))
}

/// The bot of a session, unless what is around says already which one it is.
fn bot_beside(title: &str, session: &Session, desk: &Desk, l: Language) -> Option<String> {
    let bot = desk.workbench().bot(session.bot()?)?;
    let name = l.bot(bot);
    (desk.bot().is_none() && name != title).then_some(name)
}

/// The portrait of whoever owns something.
pub fn owner(bot: Option<&Bot>) -> impl IntoElement + use<> {
    let portrait = bot.map(|bot| portrait(bot.portrait, PICTURE));
    div().flex_none().size(PICTURE).children(portrait)
}

/// The portrait of the bot a session belongs to, or for a session without one an icon for its
/// mode.
pub fn picture(session: &Session, workbench: &Workbench, size: Rems, cx: &App) -> AnyElement {
    if let Some(bot) = session.bot().and_then(|bot| workbench.bot(bot)) {
        return portrait(bot.portrait, size).into_any_element();
    }
    let icon = match session.mode {
        Mode::Chat => Icon::Chat,
        Mode::Terminal => Icon::Terminal,
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(size)
        .child(icon.regular().text_color(cx.palette().faint))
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

    pub fn waiting_for(self, event: &str) -> String {
        match self {
            Self::English => format!("Waits for {event}"),
            Self::Chinese => format!("等 {event}"),
        }
    }
}
