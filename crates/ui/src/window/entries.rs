//! How items and sessions appear in lists: as a card while they need the user, as a row
//! otherwise.

use gpui_kit::{assets::IconName, component::Icon, prelude::*, *};
use jiff::Timestamp;
use mia_domain::{
    Answer, AutomationId, Bot, BotId, Dialog, Eyes, Item, ItemId, ItemState, Mode, Outcome,
    Session, SessionId, SessionState, Workbench,
};

use super::{
    desk::{Asked, Desk, Page, Place, Shown},
    words::joined,
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, BotFace, DecisionCard, Language, Row, asking,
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
    if shown == Shown::InPlace {
        return Some(card);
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
    let (question, look, detail) = match &session.state {
        SessionState::Asking(Dialog::Approval) => (
            l.pick("May the agent use a tool?", "agent 想用一个工具，可以吗？"),
            l.pick("Look at it", "去看看"),
            None,
        ),
        SessionState::Asking(Dialog::Question) => (
            l.pick("The agent has a question for you", "agent 有问题问你"),
            l.pick("Answer it", "去回答"),
            None,
        ),
        SessionState::Idle(Some(Outcome::Failed { reason, .. })) => (
            l.pick("The last turn failed", "上一回合失败了"),
            l.pick("Look at it", "去看看"),
            Some(reason.clone().into()),
        ),
        SessionState::CannotStart(obstacle) => (
            l.pick("The agent cannot start", "agent 启动不了"),
            l.pick("Look at it", "去看看"),
            Some(l.obstacle(obstacle)),
        ),
        _ => return None,
    };
    let answer = Answer {
        text: look.into(),
        recommended: true,
        ..Answer::default()
    };
    let card = DecisionCard::choice(ElementId::Uuid(id.into()), question, vec![answer], {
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

/// An automation that fails, and why.
pub fn automation(desk: &Entity<Desk>, automation: AutomationId, cx: &App) -> Option<Row> {
    let workbench = desk.read(cx).workbench();
    let automation = workbench.automation(automation)?;
    let setback = automation.complaint()?;
    let l = cx.language();
    let picture = owner(automation.bot, Eyes::Failed, workbench);
    let desk = desk.clone();
    Some(
        Row::new(
            ElementId::Uuid(automation.id.into()),
            automation.plan.name.clone(),
            move |_, _, cx| {
                desk.update(cx, |desk, cx| desk.go(Place::Page(Page::Automations), cx));
            },
        )
        .icon(picture)
        .detail(l.failure(&setback.failure))
        .time(l.elapsed(Timestamp::now().duration_since(setback.since))),
    )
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
            Some(l.doing(&worker.state, Timestamp::now()))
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
        Some(l.doing(&session.state, Timestamp::now())),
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
    let bot = l.session(workbench.session(home)?, workbench);
    Some(session(desk, home, cx)?.title(l.talk_with(&bot)))
}

/// One of several workers on an item, below that item, which already says the rest.
pub fn worker(desk: &Entity<Desk>, worker: SessionId, cx: &App) -> Option<Row> {
    let doing = &desk.read(cx).workbench().session(worker)?.state;
    Some(session(desk, worker, cx)?.detail(cx.language().doing(doing, Timestamp::now())))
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
    fn talk_with(self, bot: &str) -> String {
        match self {
            Self::English => format!("Talk with {bot}"),
            Self::Chinese => format!("和{bot}对话"),
        }
    }

    fn waiting_for(self, event: &str) -> SharedString {
        match self {
            Self::English => format!("Waits for {event}"),
            Self::Chinese => format!("等 {event}"),
        }
        .into()
    }
}
