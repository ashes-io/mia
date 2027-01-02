//! How items and sessions appear in lists: as a card while they need the user, as a row
//! otherwise.

use gpui_kit::{prelude::*, *};
use jiff::tz::TimeZone;
use mia_domain::{
    Answer, AutomationId, Bot, ChainId, Decided, Item, ItemId, ItemState, MessageId, Mission,
    MissionId, Mode, Need, Party, Presence, Role, Session, SessionId, SessionState, Wish,
    Workbench,
};
use mia_language::{Answers, Asker, Asks, Way};

use super::{
    desk::{Desk, Shown},
    pane::{Content, Ghost, Held},
    words::joined,
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Called, DecisionCard, Icon, Language, Row, Sign,
    Tones,
    asking::{self, Asked},
    declared::steps_bar,
    mission::{MissionStands, Progress, progress_bar},
    portrait, pt, sign,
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
        Need::Session(session) => dialog(desk, session.id, window, cx),
        Need::Proposal(it) => proposal(desk, it.id, cx),
        _ => asked(desk, need, Shown::InList, cx),
    }
}

/// Something that takes only the answers there are.
fn asked(desk: &Entity<Desk>, need: &Need, shown: Shown, cx: &App) -> Option<DecisionCard> {
    let state = desk.read(cx);
    let asks = Asks::of(
        need,
        state.workbench(),
        state.agents().read(cx).all(),
        state.now(),
        &TimeZone::system(),
        *cx.language(),
    )?;
    let id = match need {
        Need::Decision { item, .. } => ElementId::Uuid(item.id.into()),
        Need::Changes { worker: it, .. } | Need::Session(it) => ElementId::Uuid(it.id.into()),
        Need::Automation { automation, .. } => ElementId::Uuid(automation.id.into()),
        Need::Chain { chain, .. } => ElementId::Uuid(chain.id.into()),
        Need::Mission { mission, .. } => ElementId::Uuid(mission.id.into()),
        Need::Proposal(proposal) => ElementId::Uuid(proposal.id.into()),
        Need::Unconfirmed { messages, .. } => {
            ElementId::NamedInteger("unconfirmed".into(), messages[0].id.0)
        }
        Need::CutOff(_) => "cut-off".into(),
        Need::Page { session, request } => {
            ElementId::Name(format!("{:?} {:?}", session.id, request.wish).into())
        }
    };
    let card = card(desk, id, &asks, cx);
    Some(match shown {
        Shown::InList => headed(card, desk, &asks, cx),
        Shown::InPlace => card,
    })
}

/// The question an item has for the user, unless it has none.
pub fn decision(
    desk: &Entity<Desk>,
    item: &Item,
    shown: Shown,
    window: &mut Window,
    cx: &mut App,
) -> Option<DecisionCard> {
    let asks = Asks::item(item, desk.read(cx).workbench(), *cx.language())?;
    let id = ElementId::Uuid(item.id.into());
    let card = answerable(desk, id, Asked::ByItem(item.id), &asks, window, cx);
    Some(match shown {
        Shown::InList => headed(card, desk, &asks, cx),
        Shown::InPlace => card.wide(),
    })
}

/// What a session needs the user for.
pub fn dialog(
    desk: &Entity<Desk>,
    session: SessionId,
    window: &mut Window,
    cx: &mut App,
) -> Option<DecisionCard> {
    let state = desk.read(cx);
    let workbench = state.workbench();
    let known = workbench.session(session)?;
    let closeup = state.close_look(session);
    let inquiry = closeup.and_then(|it| it.read(cx).live().inquiries.first().cloned());
    let who = state.who(known, cx);
    let asks = Asks::session(known, inquiry.as_ref(), &who, workbench, *cx.language())?;
    let card = match &inquiry {
        Some(inquiry) => asking::asked(desk, session, inquiry, &asks, Shown::InList, window, cx)
            .setting(asking::permission(desk, session, inquiry, cx)),
        None => card(desk, ElementId::Uuid(session.into()), &asks, cx),
    };
    Some(headed(card, desk, &asks, cx))
}

/// Asks what becomes of the changes of a worker.
pub fn changes(desk: &Entity<Desk>, worker: SessionId, cx: &App) -> Option<DecisionCard> {
    let worker = desk.read(cx).workbench().session(worker)?;
    let landing = worker.landing.as_ref()?;
    asked(desk, &Need::Changes { worker, landing }, Shown::InList, cx)
}

/// Whether to go on with an automation that fails.
pub fn automation(desk: &Entity<Desk>, automation: AutomationId, cx: &App) -> Option<DecisionCard> {
    let automation = desk.read(cx).workbench().automation(automation)?;
    let setback = automation.complaint()?;
    let need = Need::Automation {
        automation,
        setback,
    };
    asked(desk, &need, Shown::InList, cx)
}

/// Whether a chain that has reached a limit may go on.
pub fn chain(desk: &Entity<Desk>, chain: ChainId, shown: Shown, cx: &App) -> Option<DecisionCard> {
    let state = desk.read(cx);
    let chain = state.workbench().chains.iter().find(|it| it.id == chain)?;
    let limit = chain.paused()?;
    let need = Need::Chain { chain, limit };
    asked(desk, &need, shown, cx)
}

/// What to do about a mission that does not get on. If the user has stopped it, they are asked
/// only where they look at it.
pub fn mission(
    desk: &Entity<Desk>,
    mission: MissionId,
    shown: Shown,
    cx: &App,
) -> Option<DecisionCard> {
    let workbench = desk.read(cx).workbench();
    let mission = workbench.mission(mission)?;
    let asks = Asks::mission(mission, workbench, *cx.language())?;
    let card = card(desk, ElementId::Uuid(mission.id.into()), &asks, cx);
    match shown {
        Shown::InList if mission.standstill().is_none() => None,
        Shown::InList => Some(headed(card, desk, &asks, cx)),
        Shown::InPlace => Some(card.wide()),
    }
}

/// Whether a mission that a bot has proposed may begin.
pub fn proposal(desk: &Entity<Desk>, proposal: MissionId, cx: &App) -> Option<DecisionCard> {
    let state = desk.read(cx);
    let workbench = state.workbench();
    let proposal = workbench.proposal(proposal)?;
    let wanted = state.wanted(proposal);
    let asks = Asks::proposal(proposal, wanted, workbench, *cx.language());
    let card = card(desk, ElementId::Uuid(proposal.id.into()), &asks, cx);
    Some(headed(card, desk, &asks, cx))
}

/// Whether to send messages again that may or may not have reached someone.
pub fn unconfirmed(
    desk: &Entity<Desk>,
    to: Party,
    messages: &[MessageId],
    cx: &App,
) -> Option<DecisionCard> {
    let workbench = desk.read(cx).workbench();
    let messages = messages.iter().map(|id| workbench.message(*id));
    let messages = messages.collect::<Option<_>>()?;
    asked(desk, &Need::Unconfirmed { to, messages }, Shown::InList, cx)
}

/// Whether workers may go on that were cut off when mia ended.
pub fn cut_off(desk: &Entity<Desk>, workers: &[SessionId], cx: &App) -> Option<DecisionCard> {
    let workbench = desk.read(cx).workbench();
    let workers = workers.iter().map(|id| workbench.session(*id));
    asked(
        desk,
        &Need::CutOff(workers.collect::<Option<_>>()?),
        Shown::InList,
        cx,
    )
}

/// What an agent needs the user for in the browser.
pub fn page(
    desk: &Entity<Desk>,
    session: SessionId,
    wish: &Wish,
    cx: &App,
) -> Option<DecisionCard> {
    let session = desk.read(cx).workbench().session(session)?;
    let mut requests = session.page_requests.open().iter();
    let request = requests.find(|request| request.wish == *wish)?;
    asked(desk, &Need::Page { session, request }, Shown::InList, cx)
}

/// Draws what the user is asked with the answers there are, and not who asks.
fn card(desk: &Entity<Desk>, id: ElementId, asks: &Asks, cx: &App) -> DecisionCard {
    let (answers, on_answer) = ways(desk, asks.ways());
    let card = DecisionCard::choice(id, asks.question.clone(), answers, on_answer);
    with_help(card, desk, asks, cx)
}

/// The same where the user may also write an answer. They answer only once.
pub fn answerable(
    desk: &Entity<Desk>,
    id: ElementId,
    asked: Asked,
    asks: &Asks,
    window: &mut Window,
    cx: &mut App,
) -> DecisionCard {
    let is_answered = desk.read(cx).is_answered(&asked);
    let card = match &asks.answers {
        Answers::Ways(_) => card(desk, id, asks, cx),
        Answers::Words(questions) => {
            let reply = desk.update(cx, |desk, cx| desk.reply(asked, questions, window, cx));
            with_help(DecisionCard::questions(id, &reply), desk, asks, cx)
        }
    };
    card.disabled(is_answered)
}

/// Adds what helps to decide, and what can be decided on the same occasion.
fn with_help(card: DecisionCard, desk: &Entity<Desk>, asks: &Asks, cx: &App) -> DecisionCard {
    let state = desk.read(cx);
    let workbench = state.workbench();
    let report = asks.report.and_then(|mission| workbench.mission(mission));
    let report = report.and_then(|mission| crate::mission::report(mission, workbench, cx));
    let card = card
        .disabled(asks.is_under_way)
        .when_some(asks.since, |card, since| card.since(since, state.now()))
        .when_some(asks.detail.clone(), DecisionCard::detail)
        .when_some(asks.command.clone(), DecisionCard::command)
        .when_some(report, DecisionCard::evidence);
    asks.also.iter().fold(card, |card, also| {
        let (answers, on_answer) = ways(desk, &also.ways);
        card.also(also.about.clone(), answers, on_answer)
    })
}

/// The answers to choose from, and what comes of each.
fn ways(
    desk: &Entity<Desk>,
    ways: &[Way],
) -> (Vec<Answer>, impl Fn(usize, &mut Window, &mut App) + use<>) {
    let (answers, does): (Vec<_>, Vec<_>) = ways
        .iter()
        .cloned()
        .map(|Way { answer, does }| (answer, does))
        .unzip();
    let desk = desk.clone();
    let on_answer = move |nth: usize, _: &mut Window, cx: &mut App| {
        desk.update(cx, |desk, cx| desk.carry_out(does[nth].clone(), cx));
    };
    (answers, on_answer)
}

/// Says on a card who asks, about what and for which project, and lets the user look at it. Where
/// everything around belongs to one bot, what it is about is enough.
fn headed(card: DecisionCard, desk: &Entity<Desk>, asks: &Asks, cx: &App) -> DecisionCard {
    let asker = asks.asker.clone();
    let card = match asker.filter(|_| !desk.read(cx).is_about_one_bot()) {
        Some(Asker {
            portrait,
            name,
            about,
        }) => card.asker(portrait, name, about.map(Into::into)),
        None => card.about(asks.about.clone()),
    };
    let (desk, look) = (desk.clone(), asks.look);
    card.on_open(move |_, cx| desk.update(cx, |desk, cx| desk.look(look, cx)))
}

/// Begins a row with the portrait of its bot and ends it with how it stands. Where all rows
/// belong to one bot, how it stands takes the place of the portrait.
fn pictured(
    row: Row,
    picture: AnyElement,
    state: Option<Sign>,
    are_of_one_bot: bool,
    cx: &App,
) -> Row {
    match state {
        Some(state) if are_of_one_bot => row.icon(before(sign(state, pt(14.), cx))),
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

/// An item that goes on without the user, together with the one worker that is on it. The worker
/// can be put into a pane like any other session.
pub fn item(desk: &Entity<Desk>, item: ItemId, worker: Option<SessionId>, cx: &App) -> Option<Row> {
    item_among(desk, item, worker, desk.read(cx).is_about_one_bot(), cx)
}

/// An item among those of every bot, wherever the user is.
pub fn item_of_any(desk: &Entity<Desk>, item: ItemId, cx: &App) -> Option<Row> {
    item_among(desk, item, None, false, cx)
}

fn item_among(
    desk: &Entity<Desk>,
    item: ItemId,
    worker: Option<SessionId>,
    are_of_one_bot: bool,
    cx: &App,
) -> Option<Row> {
    let state = desk.read(cx);
    let now = state.now();
    let workbench = state.workbench();
    let item = workbench.item(item)?;
    let worker = worker.and_then(|worker| workbench.session(worker));
    let l = cx.language();
    let bot = workbench.bot(item.owner.bot).filter(|_| !are_of_one_bot);
    let news = match (item.state(), worker) {
        (ItemState::Waiting { on }, _) => Some(l.waiting_for(on)),
        (ItemState::InProgress, Some(worker)) if worker.state != SessionState::Working => {
            Some(l.progress(worker, now))
        }
        (ItemState::Canceled, _) => Some(l.canceled().into()),
        _ => None,
    };
    let number = format!("#{}", item.number);
    let project = workbench.project_name(item.owner.project);
    if let Some(mission) = workbench
        .mission_with(item)
        .filter(|mission| mission.terms.goal == item.id)
    {
        let stands = MissionStands::of(mission, workbench, *l);
        let progress = Progress::of(mission, workbench);
        let details = [
            Some(number),
            bot.map(|bot| l.bot(bot)),
            project,
            Some(l.formation(mission.terms.formation).into()),
            Some(stands.words),
        ];
        let content: Content = mission.id.into();
        let row = Row::new(
            ElementId::Uuid(item.id.into()),
            item.title.clone(),
            opens(desk, content),
        );
        let row = draggable_content(row, content, desk);
        let row = match progress.all > 0 {
            true => row.way(
                l.parts_done(progress.all, progress.done),
                progress_bar(progress, cx),
            ),
            false => row,
        };
        let picture = owner(workbench.bot(item.owner.bot)).into_any_element();
        return Some(
            pictured(row, picture, Some(stands.sign), are_of_one_bot, cx)
                .detail(joined(details.into_iter().flatten()))
                .time(l.time_of_mission(mission, now))
                .selected(state.shown() == Some(content)),
        );
    }
    let details = [Some(number), bot.map(|bot| l.bot(bot)), project, news];
    // What its workers do says more than that it goes on.
    let workers = match item.state() {
        ItemState::InProgress | ItemState::Waiting { .. } => workbench
            .workers(item.id)
            .map(|worker| Presence::of(&worker.state, now))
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
        pictured(row, picture, Some(stands), are_of_one_bot, cx)
            .detail(joined(details.into_iter().flatten()))
            .time(l.elapsed(now.duration_since(item.since())))
            .selected(worker.is_some_and(|worker| state.is_current(worker.id))),
    )
}

/// Something that the user has decided, the `nth` of several. It leads to its item.
pub fn decided(desk: &Entity<Desk>, nth: usize, decided: &Decided, cx: &App) -> Row {
    let state = desk.read(cx);
    let workbench = state.workbench();
    let now = state.now();
    let l = cx.language();
    let item = decided.item;
    let bot = workbench.bot(item.owner.bot).map(|bot| l.bot(bot));
    let answer = l.you_decided(decided.answer);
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
    let are_of_one_bot = state.is_about_one_bot();
    pictured(row, picture, Some(Sign::Done), are_of_one_bot, cx)
        .detail(joined(bot.into_iter().chain([answer])))
        .time(l.elapsed(now.duration_since(decided.at)))
}

/// A session that a click opens, with `Ctrl` in a pane of its own, and that can be dragged into
/// the content area.
pub fn session(desk: &Entity<Desk>, session: SessionId, cx: &App) -> Option<Row> {
    let row = session_that(desk, session, opens(desk, session.into()), cx)?;
    Some(draggable(row, session, desk))
}

/// The same with what the agent is doing right now and how far it is, if it says so. Whoever shows
/// this has to look closely at that session.
pub fn in_motion(row: Row, desk: &Entity<Desk>, session: SessionId, cx: &App) -> Row {
    let state = desk.read(cx);
    let workbench = state.workbench();
    let known = workbench.session(session);
    let known = known.filter(|session| session.state == SessionState::Working);
    let Some((session, closeup)) = known.zip(state.close_look(session)) else {
        return row;
    };
    let l = cx.language();
    let live = closeup.read(cx).live();
    let bot = session.bot().and_then(|bot| workbench.bot(bot));
    let tones = bot.map(|bot| Tones::of(bot.portrait.tones(), cx.palette()));
    let row = match steps_bar(&live.steps, tones, cx) {
        Some((words, bar)) => row.way(words, bar),
        None => row,
    };
    let Some(activity) = live.activity() else {
        return row;
    };
    let project = || workbench.project_name(session.project);
    let whose = bot.map(|bot| l.bot(bot)).or_else(project);
    let activity = l.activity(&activity);
    row.detail(joined(whose.into_iter().chain([activity])))
}

/// What a click on something that stands for a session or a mission does: it opens it, with `Ctrl`
/// in a pane beside the others.
pub fn opens(
    desk: &Entity<Desk>,
    content: Content,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + use<> {
    let desk = desk.clone();
    move |event, _, cx| {
        desk.update(cx, |desk, cx| match event.modifiers().secondary(cx) {
            true => desk.open_beside(content, cx),
            false => desk.open(content, cx),
        });
    }
}

/// Lets the user drag the session that a row stands for into the content area.
fn draggable(row: Row, session: SessionId, desk: &Entity<Desk>) -> Row {
    draggable_content(row, session.into(), desk)
}

fn draggable_content(row: Row, content: Content, desk: &Entity<Desk>) -> Row {
    let desk = desk.clone();
    row.on_drag(Held::Content(content), move |grip, _, cx| {
        Ghost::new(&desk, Some(content), None, grip.x, cx)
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
    let now = state.now();
    let workbench = state.workbench();
    let session = workbench.session(session)?;
    let l = cx.language();
    let title = Called::session(session, workbench, *l);
    let bot = bot_beside(session, state, l);
    let details = [
        bot,
        workbench.project_name(session.project),
        Some(l.progress(session, now)),
    ];
    let id = session.id;
    let row = Row::new(ElementId::Uuid(id.into()), title, on_click);
    let picture = picture(session, workbench, PICTURE, cx);
    let stands = Sign::of(Presence::of(&session.state, now));
    Some(
        pictured(row, picture, stands, state.is_about_one_bot(), cx)
            .detail(joined(details.into_iter().flatten()))
            .time(l.elapsed(now.duration_since(session.stirred())))
            .selected(state.is_current(id)),
    )
}

/// A mission with something that a click does.
pub fn mission_that(
    desk: &Entity<Desk>,
    mission: &Mission,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Row {
    let state = desk.read(cx);
    let workbench = state.workbench();
    let l = cx.language();
    let stands = MissionStands::of(mission, workbench, *l);
    let title = l.mission(mission, workbench);
    let row = Row::new(ElementId::Uuid(mission.id.into()), title, on_click);
    let picture = owner(workbench.bot(mission.space.bot)).into_any_element();
    pictured(row, picture, Some(stands.sign), false, cx)
        .detail(joined([l.about_mission(mission, workbench), stands.words]))
        .time(l.time_of_mission(mission, state.now()))
}

/// One of several workers on an item, below that item, which already says the rest.
pub fn worker(desk: &Entity<Desk>, worker: SessionId, cx: &App) -> Option<Row> {
    let state = desk.read(cx);
    let known = state.workbench().session(worker)?;
    let progress = cx.language().progress(known, state.now());
    Some(session(desk, worker, cx)?.detail(progress))
}

/// The bot of a session, unless the session has its name or what is around says already which
/// one it is.
fn bot_beside(session: &Session, desk: &Desk, l: Language) -> Option<String> {
    if desk.is_about_one_bot() {
        return None;
    }
    let bot = desk.workbench().bot(session.bot()?)?;
    match session.role {
        Role::Home(_) => l.home_task_title(session, bot).map(|_| {
            Called::home_bot(bot, session.template.as_deref(), *l)
                .spoken()
                .to_string()
        }),
        _ => Some(l.bot(bot)),
    }
}

/// The portrait of whoever owns something.
pub fn owner(bot: Option<&Bot>) -> impl IntoElement + use<> {
    let portrait = bot.map(|bot| portrait(bot.portrait, PICTURE));
    div().flex_none().size(PICTURE).children(portrait)
}

/// The portrait of the member whose session it is, or of the bot it belongs to, or for a session
/// without either an icon for its mode.
pub fn picture(session: &Session, workbench: &Workbench, size: Rems, cx: &App) -> AnyElement {
    let mission = workbench.mission_of(session.id);
    let member = mission.and_then(|mission| mission.member(session.id));
    let bot = session.bot().and_then(|bot| workbench.bot(bot));
    let whose = session
        .portrait
        .or_else(|| member.map(|member| member.portrait))
        .or_else(|| bot.map(|bot| bot.portrait));
    if let Some(whose) = whose {
        return portrait(whose, size).into_any_element();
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
