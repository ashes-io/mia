//! How items and sessions appear in lists: as a card while they need the user, as a row
//! otherwise.

use gpui_kit::{prelude::*, *};
use jiff::tz::TimeZone;
use mia_domain::{
    Answer, AutomationCommand, AutomationId, Bot, ChainCommand, ChainId, Decided, Dialog, Halt,
    Item, ItemId, ItemState, Limit, MessageCommand, MessageId, Mission, MissionCommand, MissionId,
    MissionState, Mode, Need, NeedsApproval, Outcome, Party, Presence, ProposalCommand, Role,
    Session, SessionCommand, SessionId, SessionState, Space, Standstill, Wish, Words, Workbench,
};

use super::{
    desk::{Desk, Shown},
    landing,
    pane::{Content, Ghost, Held},
    words::joined,
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Called, DecisionCard, Icon, Language, Row, Sign,
    Tones,
    asking::{self, Asked},
    declared::steps_bar,
    mission::{MissionStands, Progress},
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
        Need::Changes { worker, .. } => landing::changes(desk, worker.id, cx),
        Need::Session(session) => dialog(desk, session.id, window, cx),
        Need::Automation { automation: it, .. } => automation(desk, it.id, cx),
        Need::Chain { chain: it, .. } => chain(desk, it.id, Shown::InList, cx),
        Need::Mission { mission: it, .. } => mission(desk, it.id, Shown::InList, cx),
        Need::Proposal(it) => proposal(desk, it.id, cx),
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
        desk.reply(asked, std::slice::from_ref(decision), window, cx)
    });
    let now = desk.read(cx).now();
    let card = DecisionCard::questions(ElementId::Uuid(id.into()), &reply)
        .since(item.since(), now)
        .disabled(is_answered);
    let card = landing::with_changes(card, desk, item, cx);
    if shown == Shown::InPlace {
        return Some(card.wide());
    }
    let state = desk.read(cx);
    let title = item.title.clone();
    let card = asked_by(card, Some(item.owner), title, state, cx.language());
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
    let asked = |card, cx: &App| asked_by(card, session.space(), title, desk.read(cx), l);

    let closeup = desk.read(cx).close_look(id);
    let inquiry = closeup.and_then(|it| it.read(cx).live().inquiries.first().cloned());
    if let Some(inquiry) = inquiry {
        let card = asking::card(desk, id, &inquiry, Shown::InList, window, cx);
        let card = card.setting(asking::permission(desk, id, &inquiry, cx));
        let now = desk.read(cx).now();
        let card = asked(card.since(session.since, now), cx);
        return Some(card.on_open(move |_, cx| open(cx)));
    }
    let who = desk.read(cx).who(session, cx);
    let (question, look, detail): (SharedString, _, _) = match &session.state {
        SessionState::Asking(Dialog::Approval) => {
            (l.may_use_a_tool(&who).into(), l.have_a_look(), None)
        }
        SessionState::Asking(Dialog::Question) => {
            (l.has_a_question(&who).into(), l.answer_it(), None)
        }
        SessionState::Idle(Some(Outcome::Failed { reason, .. })) => (
            l.turn_has_failed().into(),
            l.have_a_look(),
            Some(reason.clone()),
        ),
        SessionState::Unresponsive => (
            l.agent_does_not_respond().into(),
            l.have_a_look(),
            Some(l.it_may_be_asking().into()),
        ),
        SessionState::CannotStart(obstacle) => (
            l.cannot_start().into(),
            l.have_a_look(),
            Some(l.obstacle(obstacle)),
        ),
        _ => return None,
    };
    let card = DecisionCard::choice(ElementId::Uuid(id.into()), question, answers(&[look]), {
        let open = open.clone();
        move |_, _, cx| open(cx)
    })
    .since(session.since, desk.read(cx).now())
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
    let answers = answers(&[l.run_it_now(), l.pause()]);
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
    let now = state.now();
    let detail = match automation.is_running() {
        true => l.tries_again_now().into(),
        false => l.tried(setback, now, &TimeZone::system()),
    };
    let name = automation.plan.name.clone();
    let card = asked_by(card, Some(automation.space), name, state, l);
    let desk = desk.clone();
    Some(
        card.since(setback.since, now)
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
        Limit::Hops => l.one_leads_to_the_next(),
        Limit::Pair => l.many_within_minutes(),
        Limit::Turns => l.many_turns_without_you(),
        Limit::Tokens => l.tokens_are_used_up(),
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
        answers(&[l.keep_going(), l.stop()]),
        on_answer,
    );
    let card = card.since(chain.since(), state.now()).detail(detail);
    if shown == Shown::InPlace {
        return Some(card);
    }
    let first = workbench.bots_in(id).first().copied();
    let all = l.bots_in(id, workbench);
    let card = match first.and_then(|bot| workbench.bot(bot)) {
        Some(bot) if !state.is_about_one_bot() => card.asker(Some(bot.portrait), all, None),
        _ => card.about(all),
    };
    Some(card.on_open(to_chain(desk, id)))
}

/// What to do about a mission that does not get on. If the user has stopped it, they are asked
/// only where they look at it.
pub fn mission(
    desk: &Entity<Desk>,
    mission: MissionId,
    shown: Shown,
    cx: &App,
) -> Option<DecisionCard> {
    let state = desk.read(cx);
    let workbench = state.workbench();
    let mission = workbench.mission(mission)?;
    let why = match (mission.standstill(), mission.state(), shown) {
        (Some(why), _, _) => Some(why),
        (None, MissionState::Stopped(Halt::User), Shown::InPlace) => None,
        _ => return None,
    };
    let l = cx.language();
    let id = mission.id;
    let primary_panel = match mission.terms.formation {
        mia_domain::Formation::Teamwork => super::desk::Panel::Brief,
        mia_domain::Formation::Workflow => super::desk::Panel::Script,
        _ => super::desk::Panel::Items,
    };
    let recovery = match why {
        Some(Standstill::Limit(_)) => Some((l.change_limits(), primary_panel)),
        Some(
            Standstill::NoJudge | Standstill::NoLead | Standstill::Silence | Standstill::NotPassed,
        ) => Some((l.change_team(), primary_panel)),
        Some(Standstill::Script(_)) => Some((l.read_the_script(), super::desk::Panel::Script)),
        _ => None,
    };
    let has_recovery = recovery.map(|(_, panel)| panel);
    let on_answer = {
        let desk = desk.clone();
        move |nth, _: &mut Window, cx: &mut App| {
            desk.update(cx, |desk, cx| match (nth, has_recovery) {
                (0, _) => desk.send(MissionCommand::Continue(id), cx),
                (1, Some(panel)) => {
                    desk.open(id, cx);
                    desk.open_side(panel, cx);
                }
                _ => desk.send(MissionCommand::Cancel(id), cx),
            });
        }
    };
    let go_on = match why {
        Some(Standstill::Hurdle { .. }) => l.try_again(),
        _ => l.let_the_mission_go_on(),
    };
    let since = match why {
        Some(why) => Need::Mission { mission, why }.since(),
        None => mission.since(),
    };
    let mut labels = vec![go_on];
    if let Some((label, _)) = recovery {
        labels.push(label);
    }
    labels.push(l.end_the_mission());
    let card = DecisionCard::choice(
        ElementId::Uuid(id.into()),
        l.mission_needs_you(mission, workbench),
        answers(&labels),
        on_answer,
    )
    .since(since, state.now());
    let card = match why {
        Some(why) => card.detail(l.standstill(why)),
        None => card,
    };
    if shown == Shown::InPlace {
        return Some(card.wide());
    }
    let title = l.mission(mission, workbench);
    let card = asked_by(card, Some(mission.space), title, state, l);
    let desk = desk.clone();
    Some(card.on_open(move |_, cx| desk.update(cx, |desk, cx| desk.open(id, cx))))
}

/// Whether a mission that a bot has proposed may begin. What the user has to approve for that, they
/// have to see, and that is where it was proposed.
pub fn proposal(desk: &Entity<Desk>, proposal: MissionId, cx: &App) -> Option<DecisionCard> {
    let state = desk.read(cx);
    let workbench = state.workbench();
    let proposal = workbench.proposal(proposal)?;
    let l = cx.language();
    let id = proposal.id;
    let wanted = state.wanted(proposal);
    let formation = wanted.terms.formation;
    let done_means = wanted.done_means.clone();
    let needed = formation.arrangement().needs_approval;
    let first = match needed {
        None => l.begin_the_mission(),
        Some(NeedsApproval::Brief) => l.read_the_brief(),
        Some(NeedsApproval::Script) => l.read_the_script(),
    };
    let on_answer = {
        let (desk, proposal) = (desk.clone(), proposal.clone());
        move |nth, _: &mut Window, cx: &mut App| {
            desk.update(cx, |desk, cx| match nth {
                0 if needed.is_some() => desk.read_proposal(&proposal, cx),
                0 => desk.send(wanted.clone().begin(id), cx),
                _ => {
                    let words = Words::default();
                    let proposal = id;
                    desk.send(ProposalCommand::Dismiss { proposal, words }, cx);
                }
            });
        }
    };
    let card = DecisionCard::choice(
        ElementId::Uuid(id.into()),
        l.proposal(proposal, workbench),
        answers(&[first, l.dismiss_the_proposal()]),
        on_answer,
    );
    let from = l.party(Party::Bot(proposal.space), workbench);
    let card = asked_by(card, Some(proposal.space), from, state, l);
    let detail = match workbench.hurdle_of(proposal) {
        Some(hurdle) => l.before_it_can_begin(&l.hurdle(&hurdle)),
        None => {
            let formation = l.formation(formation).to_owned();
            let done_means = Some(done_means).filter(|it| !it.is_empty());
            l.row(
                &[formation]
                    .into_iter()
                    .chain(done_means)
                    .collect::<Vec<_>>(),
            )
        }
    };
    let card = card.since(proposal.since, state.now()).detail(detail);
    let (desk, proposal) = (desk.clone(), proposal.clone());
    let read = move |_: &mut Window, cx: &mut App| {
        desk.update(cx, |desk, cx| desk.read_proposal(&proposal, cx));
    };
    Some(card.on_open(read))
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
    let words = first.text.lines().next().unwrap_or_default();
    let detail = format!(
        "{}\n{}",
        l.words_of(&l.party(first.from, workbench), words),
        l.risk_of_twice(),
    );
    let answers = answers(&[l.send_it_again(), l.do_not_send()]);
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
    let card = asked_by(card, workbench.space_of(to), receiver, state, l);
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
        [_] => l.let_it_go_on(),
        _ => l.let_them_go_on(),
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
    let card = asked_by(card, first.space(), joined(titles), state, l);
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
    let now = state.now();
    let title = l.session(session, workbench);
    let card = asked_by(card, session.space(), title, state, l);
    let desk = desk.clone();
    let page = match wish {
        Wish::Page { page, .. } => Some(*page),
        Wish::Permit(_) => None,
    };
    Some(
        card.since(since, now)
            .detail(l.about_wish(wish))
            .on_open(move |_, cx| {
                desk.update(cx, |desk, cx| match page {
                    Some(page) => desk.open_page(id, page, cx),
                    None => desk.open(id, cx),
                });
            }),
    )
}

/// Says on a card who asks, about what and for which project. Where everything around belongs to
/// one bot, what it is about is enough.
pub fn asked_by(
    card: DecisionCard,
    space: Option<Space>,
    about: impl Into<SharedString>,
    desk: &Desk,
    l: Language,
) -> DecisionCard {
    let about = about.into();
    if desk.is_about_one_bot() {
        return card.about(about);
    }
    let workbench = desk.workbench();
    match space.and_then(|space| workbench.bot(space.bot)) {
        Some(bot) => {
            // The Home of a bot has the name of the bot.
            let about = (about != *l.bot(bot)).then_some(about);
            let project = space.and_then(|space| workbench.project_name(space.project));
            let about = joined(about.into_iter().chain(project.map(Into::into)));
            let about = (!about.is_empty()).then(|| about.into());
            card.asker(Some(bot.portrait), Called::bot(bot, l), about)
        }
        None => card.asker(None, about, None),
    }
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
        let stands = MissionStands::of(mission, workbench, l);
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
            true => row.way(l.parts_done(progress.all, progress.done), progress.bar(cx)),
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
    let activity = l.activity(&activity).to_string();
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
    let title = Called::session(session, workbench, l);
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
    let stands = MissionStands::of(mission, workbench, l);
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
            Called::home_bot(bot, session.template.as_deref(), l)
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
