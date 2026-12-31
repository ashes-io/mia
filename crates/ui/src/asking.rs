//! What an agent or an item asks of the user, the one shared draft reply for each open question,
//! and the cards that show it in lists and above a session's field.

use std::collections::HashMap;

use gpui_kit::{base::SelectableText, prelude::*, *};
use mia_domain::{
    Answer, Approval, Command, Decision, Effect, Inquiry, InquiryId, ItemCommand, ItemId,
    ItemState, MissionCommand, Response, SessionCommand, SessionId, Subject, ToolCall, ToolKind,
    Words,
};

use crate::{
    ActiveLanguage as _, DecisionCard, Language, Replied, Reply, Surfaces as _, TextSize as _,
    album::in_text,
    controls::diff,
    pt,
    setup::{permission_choice, permission_of_members},
    window::{
        desk::{Desk, Shown},
        entries,
    },
};

/// What fits on a card in a list, in lines and characters.
const IN_A_LIST: (usize, usize) = (6, 300);
/// What is enough where there is room.
const IN_PLACE: (usize, usize) = (400, 40_000);

/// Something that waits for an answer from the user.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Asked {
    ByItem(ItemId),
    BySession(SessionId, InquiryId),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SentAnswer {
    InFlight,
    Delivered,
}

/// The user's draft replies and sent answers across all views of the window.
#[derive(Default)]
pub(crate) struct Asking {
    replies: HashMap<Asked, (Entity<Reply>, Subscription)>,
    answered: HashMap<Asked, SentAnswer>,
}

impl Asking {
    pub(crate) fn clear_answered(&mut self) {
        self.answered.clear();
    }

    pub(crate) fn on_workbench(&mut self) {
        self.answered.retain(|asked, state| {
            !matches!((asked, *state), (Asked::ByItem(_), SentAnswer::Delivered))
        });
    }

    pub(crate) fn retain(&mut self, mut is_open: impl FnMut(&Asked) -> bool) {
        self.replies.retain(|asked, _| is_open(asked));
        self.answered.retain(|asked, _| is_open(asked));
    }
}

/// The card standing above `session`'s field when the agent has stopped for an answer.
pub fn in_session(
    desk: &Entity<Desk>,
    session: SessionId,
    window: &mut Window,
    cx: &mut App,
) -> Option<DecisionCard> {
    match desk.read(cx).question(session, cx)? {
        Asked::BySession(session, id) => {
            let closeup = desk.read(cx).close_look(session)?;
            let inquiry = closeup.read(cx).inquiry(&id).cloned()?;
            Some(card(desk, session, &inquiry, Shown::InPlace, window, cx))
        }
        Asked::ByItem(item) => {
            let item = desk.read(cx).workbench().item(item).cloned()?;
            entries::decision(desk, &item, Shown::InPlace, window, cx)
        }
    }
}

pub fn card(
    desk: &Entity<Desk>,
    session: SessionId,
    inquiry: &Inquiry,
    shown: Shown,
    window: &mut Window,
    cx: &mut App,
) -> DecisionCard {
    let l = cx.language();
    let state = desk.read(cx);
    let who = state.workbench().session(session);
    let who = who.map_or_else(SharedString::default, |it| state.who(it, cx));
    let id = ElementId::Name(inquiry.id.0.clone().into());
    let asked = Asked::BySession(session, inquiry.id.clone());
    let is_answered = state.is_answered(&asked);
    let card = match &inquiry.subject {
        Subject::Tool {
            call,
            reason,
            approvals,
        } => {
            let answers = approvals.iter().map(|it| l.approval(it, call)).collect();
            let ids: Vec<_> = approvals.iter().map(|it| it.id.clone()).collect();
            let (desk, inquiry_id) = (desk.clone(), inquiry.id.clone());
            let on_answer = move |nth: usize, _: &mut Window, cx: &mut App| {
                let response = Response::Approval(ids[nth].clone());
                desk.update(cx, |desk, cx| {
                    desk.respond(session, &inquiry_id, response, cx).detach()
                });
            };
            let card = DecisionCard::choice(id, question(inquiry, &who, l), answers, on_answer);
            let card = match names_only_what_changes(call) {
                true => card,
                false => card.command(call.title.clone()),
            };
            let card = match reason {
                Some(reason) => card.detail(reason.clone()),
                None => card,
            };
            match evidence(call, shown, cx) {
                Some(evidence) => card.evidence(evidence),
                None => card,
            }
        }
        Subject::Decisions(decisions) => {
            let reply = desk.update(cx, |desk, cx| desk.reply(asked, decisions, window, cx));
            DecisionCard::questions(id, &reply)
        }
        Subject::Elsewhere { words, .. } => {
            let answer = Answer {
                text: l.go_there().into(),
                recommended: true,
                ..Answer::default()
            };
            let desk = desk.clone();
            let question = question(inquiry, &who, l);
            let card = DecisionCard::choice(id, question, vec![answer], move |_, _, cx| {
                desk.update(cx, |desk, cx| desk.open(session, cx));
            });
            match words {
                Some(words) => card.detail(words.clone()),
                None => card,
            }
        }
    };
    let card = card.disabled(is_answered);
    match shown {
        Shown::InList => card,
        Shown::InPlace => card.wide(),
    }
}

/// What whoever asks may do without asking, for the user to change where the question stands: for
/// all members of a mission at once, or else for this session.
pub fn permission(
    desk: &Entity<Desk>,
    session: SessionId,
    inquiry: &Inquiry,
    cx: &App,
) -> Option<AnyElement> {
    if !matches!(inquiry.subject, Subject::Tool { .. }) {
        return None;
    }
    let state = desk.read(cx);
    let workbench = state.workbench();
    let session = workbench.session(session)?;
    let desk = desk.clone();
    if let Some(mission) = workbench.mission_of(session.id) {
        let (id, terms) = (mission.id, &mission.terms);
        let chosen = workbench.permission_of_members(terms, mission.space, mission.session);
        let set = move |permission, cx: &mut App| {
            let command = MissionCommand::SetPermission(id, permission);
            desk.update(cx, |desk, cx| desk.send(command, cx));
        };
        return Some(permission_of_members(chosen, set, cx));
    }
    let agents = state.agents().read(cx);
    let known = agents.profile(&session.agent.agent)?;
    let offered = known.capabilities(session.mode)?.permissions.clone();
    let (id, selection) = (session.id, session.agent.selection.clone());
    let set = move |permission, cx: &mut App| {
        let command = SessionCommand::Change {
            session: id,
            selection: selection.clone(),
            permission,
        };
        desk.update(cx, |desk, cx| desk.send(command, cx));
    };
    Some(permission_choice(
        session.permission,
        offered,
        None,
        set,
        cx,
    ))
}

impl Desk {
    /// The questions with what the user is about to answer, shared wherever the question is shown
    /// until there is nothing more to answer.
    pub fn reply(
        &mut self,
        asked: Asked,
        questions: &[Decision],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Reply> {
        if let Some((reply, _)) = self.asking.replies.get(&asked)
            && reply.read(cx).is_to(questions)
        {
            return reply.clone();
        }
        let host = self.host().clone();
        let reply = cx.new(|cx| Reply::new(questions.to_vec(), &host, window, cx));
        let target = asked.clone();
        let given = cx.subscribe(&reply, move |desk, _, replied, cx| {
            match (replied, &target) {
                (Replied::Refused(refused), _) => desk.refuse(refused.clone(), cx),
                (Replied::Answers(answers), Asked::ByItem(item)) => {
                    desk.decide(*item, together(answers.concat()), cx).detach();
                }
                (Replied::Answers(answers), Asked::BySession(session, inquiry)) => {
                    desk.answer(*session, inquiry, answers.clone(), cx).detach();
                }
            }
        });
        self.asking.replies.insert(asked, (reply.clone(), given));
        reply
    }

    /// Sends the user's decision, once: until mia has taken notice, the item counts as decided.
    pub(crate) fn decide(
        &mut self,
        item: ItemId,
        words: Words,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        self.send_once(Asked::ByItem(item), ItemCommand::Answer { item, words }, cx)
    }

    fn send_once(
        &mut self,
        asked: Asked,
        command: impl Into<Command>,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        if self.asking.answered.contains_key(&asked) {
            return Task::ready(false);
        }
        self.asking
            .answered
            .insert(asked.clone(), SentAnswer::InFlight);
        cx.notify();
        let sent = self.order(command, cx);
        cx.spawn(async move |desk, cx| {
            let ok = sent.await;
            desk.update(cx, |desk, _| {
                if ok {
                    if let Some(state) = desk.asking.answered.get_mut(&asked) {
                        *state = SentAnswer::Delivered;
                    }
                } else {
                    desk.asking.answered.remove(&asked);
                }
            })
            .ok();
            ok
        })
    }

    /// Answers questions of an agent, for each in turn. That can only be text, so it names the
    /// files of the pictures.
    fn answer(
        &mut self,
        session: SessionId,
        inquiry: &InquiryId,
        answers: Vec<Vec<Words>>,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        let (host, inquiry) = (self.host().clone(), inquiry.clone());
        let texts = cx.spawn(async move |_, cx| {
            let mut texts = Vec::new();
            for answer in answers {
                let mut told = Vec::new();
                for words in answer {
                    told.push(in_text(words, session, &host, cx).await?);
                }
                texts.push(told);
            }
            Ok(texts)
        });
        cx.spawn(async move |desk, cx| match texts.await {
            Ok(texts) => match desk.update(cx, |desk, cx| {
                desk.respond(session, &inquiry, Response::Answers(texts), cx)
            }) {
                Ok(sent) => sent.await,
                Err(_) => false,
            },
            Err(refused) => {
                desk.update(cx, |desk, cx| desk.refuse(refused, cx)).ok();
                false
            }
        })
    }

    /// Answers an agent, once.
    pub fn respond(
        &mut self,
        session: SessionId,
        inquiry: &InquiryId,
        response: Response,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        let inquiry = inquiry.clone();
        self.send_once(
            Asked::BySession(session, inquiry.clone()),
            SessionCommand::Answer {
                session,
                inquiry,
                response,
            },
            cx,
        )
    }

    /// The question standing above `session`'s field that takes what is written there as its
    /// answer.
    pub fn text_question(&self, session: SessionId, cx: &App) -> Option<Asked> {
        let asked = self.question(session, cx)?;
        match &asked {
            Asked::ByItem(_) => Some(asked),
            Asked::BySession(_, id) => {
                let inquiry = self.close_look(session)?.read(cx).inquiry(id)?;
                matches!(inquiry.subject, Subject::Decisions(_)).then_some(asked)
            }
        }
    }

    /// Whether the question standing above the field offers choices of its own.
    pub fn reply_has_choices(&self, asked: &Asked, cx: &App) -> bool {
        self.asking
            .replies
            .get(asked)
            .is_some_and(|(reply, _)| reply.read(cx).has_choices(cx))
    }

    /// Gives `words` from the conversation's field to the question standing above it.
    pub fn answer_in_words(
        &mut self,
        asked: &Asked,
        words: Words,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        if self.is_answered(asked) {
            return Task::ready(false);
        }
        let Some((reply, _)) = self.asking.replies.get(asked) else {
            return Task::ready(false);
        };
        let reply = reply.clone();
        let Some((nth, answers)) = reply.update(cx, |reply, cx| reply.say(words, window, cx))
        else {
            return Task::ready(false);
        };
        let Some(answers) = answers else {
            return Task::ready(true);
        };
        let sent = match asked {
            Asked::ByItem(item) => self.decide(*item, together(answers.concat()), cx),
            Asked::BySession(session, inquiry) => self.answer(*session, inquiry, answers, cx),
        };
        cx.spawn_in(window, async move |_, cx| {
            let ok = sent.await;
            if !ok {
                cx.update(|window, cx| {
                    reply.update(cx, |reply, cx| reply.clear_written(nth, window, cx));
                })
                .ok();
            }
            ok
        })
    }

    /// What the agent of a session has stopped for. While it works, no question to the user is in
    /// its way.
    pub fn question(&self, session: SessionId, cx: &App) -> Option<Asked> {
        let closeup = self.close_look(session);
        let inquiry = closeup.and_then(|it| it.read(cx).live().inquiries.first());
        if let Some(inquiry) = inquiry {
            return Some(Asked::BySession(session, inquiry.id.clone()));
        }
        if self.workbench().session(session)?.state.is_running() {
            return None;
        }
        Some(Asked::ByItem(self.workbench().asked_by(session)?.id))
    }

    /// Gives the answer with this number to a question that is shown in its place.
    pub fn answer_by_number(&mut self, asked: &Asked, number: usize, cx: &mut Context<Self>) {
        if self.is_answered(asked) {
            return;
        }
        if let Asked::BySession(session, id) = asked {
            let closeup = self.close_look(*session);
            let inquiry = closeup.and_then(|it| it.read(cx).inquiry(id));
            if let Some(Subject::Tool { approvals, .. }) = inquiry.map(|it| &it.subject) {
                let approval = number.checked_sub(1).and_then(|nth| approvals.get(nth));
                if let Some(response) = approval.map(|it| Response::Approval(it.id.clone())) {
                    self.respond(*session, id, response, cx).detach();
                }
                return;
            }
        }
        if let Some((reply, _)) = self.asking.replies.get(asked) {
            let reply = reply.clone();
            reply.update(cx, |reply, cx| reply.pick_by_number(number, cx));
        }
    }

    pub fn is_answered(&self, asked: &Asked) -> bool {
        self.asking.answered.contains_key(asked)
    }

    /// Forgets answers to what is no longer asked.
    pub(crate) fn mind_the_replies(&mut self, cx: &App) {
        let workbench = self.workbench().clone();
        let closeups = &self.closeups;
        self.asking.retain(|asked| match asked {
            Asked::ByItem(item) => workbench
                .item(*item)
                .is_some_and(|item| matches!(item.state(), ItemState::NeedsYou(_))),
            Asked::BySession(session, inquiry) => closeups
                .get(session)
                .is_some_and(|it| it.closeup.read(cx).inquiry(inquiry).is_some()),
        });
    }
}

/// Several answers to one question.
fn together(answers: Vec<Words>) -> Words {
    let texts = answers.iter().map(|it| &*it.text);
    let texts: Vec<_> = texts.filter(|text| !text.is_empty()).collect();
    Words {
        text: texts.join("\n"),
        pictures: answers
            .iter()
            .flat_map(|it| &it.pictures)
            .copied()
            .collect(),
        ..Words::default()
    }
}

/// What somebody wants to know.
pub fn question(inquiry: &Inquiry, who: &str, l: Language) -> SharedString {
    match &inquiry.subject {
        Subject::Tool { call, .. } => l.may(who, call.kind),
        Subject::Decisions(decisions) => {
            let first = decisions.first().map(|it| it.question.clone());
            first.unwrap_or_default().into()
        }
        Subject::Elsewhere { .. } => l.asks_elsewhere(who).into(),
    }
}

/// Whether the title says no more than the changes, which are shown below it.
fn names_only_what_changes(call: &ToolCall) -> bool {
    let changes = |file: &str| call.changes.iter().any(|change| change.path == file);
    call.title.split(", ").all(changes)
}

/// What the tool is about to do, as far as its title does not say it.
fn evidence(call: &ToolCall, shown: Shown, cx: &App) -> Option<AnyElement> {
    let (lines, characters) = match shown {
        Shown::InList => IN_A_LIST,
        Shown::InPlace => IN_PLACE,
    };
    if !call.changes.is_empty() {
        let ground = div()
            .id("diff-well")
            .max_h(pt(180.))
            .overflow_y_scroll()
            .well(cx)
            .py(pt(6.));
        return Some(
            ground
                .child(diff(&call.changes, lines, cx))
                .into_any_element(),
        );
    }
    if !matches!(call.kind, ToolKind::Mia | ToolKind::Other) || call.input.trim().is_empty() {
        return None;
    }
    let cut: String = call.input.chars().take(characters).collect();
    let mut text = cut.lines().take(lines).collect::<Vec<_>>().join("\n");
    if text.len() < call.input.trim_end().len() {
        text.push_str(" …");
    }
    Some(
        div()
            .id("input")
            .role(Role::Label)
            .aria_label(text.clone())
            .test_support()
            .max_h(pt(180.))
            .overflow_y_scroll()
            .px(pt(8.))
            .py(pt(6.))
            .well(cx)
            .code()
            .child(SelectableText::new("text", text).in_paint_order())
            .into_any_element(),
    )
}

impl Language {
    fn may(self, who: &str, kind: ToolKind) -> SharedString {
        match kind {
            ToolKind::Read => self.may_read(who),
            ToolKind::Edit => self.may_change_file(who),
            ToolKind::Search => self.may_search(who),
            ToolKind::Run => self.may_run(who),
            ToolKind::Fetch => self.may_open_address(who),
            ToolKind::Mia | ToolKind::Other => self.may_use_this_tool(who),
        }
        .into()
    }

    fn approval(self, approval: &Approval, call: &ToolCall) -> Answer {
        let text = match approval.effect {
            Effect::AllowOnce => self.allow_once(),
            Effect::AllowForSession => self.allow_in_this_session(),
            Effect::Deny => self.do_not_allow(),
        };
        Answer {
            text: text.into(),
            // The command stands above the answers already.
            detail: approval.scope.clone().filter(|it| *it != call.title),
            recommended: approval.effect == Effect::AllowOnce,
        }
    }
}
