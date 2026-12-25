//! What an agent asks in the middle of its turn, as a card that takes the answer. The same card
//! stands where the work has stopped and among everything else that needs the user.

use gpui_kit::{base::SelectableText, prelude::*, *};
use mia_domain::{
    Answer, Approval, Effect, Inquiry, Response, SessionId, Subject, ToolCall, ToolKind,
};

use crate::{
    ActiveLanguage as _, DecisionCard, Language, Surfaces as _, TextSize as _,
    controls::diff,
    pt,
    window::desk::{Asked, Desk, Shown},
};

/// What fits on a card in a list, in lines and characters.
const IN_A_LIST: (usize, usize) = (6, 300);
/// What is enough where there is room.
const IN_PLACE: (usize, usize) = (400, 40_000);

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
            let answers = approvals.iter().map(|it| l.approval(it)).collect();
            let ids: Vec<_> = approvals.iter().map(|it| it.id.clone()).collect();
            let (desk, inquiry_id) = (desk.clone(), inquiry.id.clone());
            let on_answer = move |nth: usize, _: &mut Window, cx: &mut App| {
                let response = Response::Approval(ids[nth].clone());
                desk.update(cx, |desk, cx| {
                    desk.respond(session, &inquiry_id, response, cx).detach()
                });
            };
            let card = DecisionCard::choice(id, question(inquiry, &who, l), answers, on_answer);
            let card = card.command(call.title.clone());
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
            let reply = desk.update(cx, |desk, cx| {
                desk.reply(asked, shown, decisions, window, cx)
            });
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

/// What the tool is about to do, as far as its title does not say it.
fn evidence(call: &ToolCall, shown: Shown, cx: &App) -> Option<AnyElement> {
    let (lines, characters) = match shown {
        Shown::InList => IN_A_LIST,
        Shown::InPlace => IN_PLACE,
    };
    if !call.changes.is_empty() {
        let ground = div().well(cx).py(pt(6.)).overflow_hidden();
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

    fn approval(self, approval: &Approval) -> Answer {
        let text = match approval.effect {
            Effect::AllowOnce => self.allow_once(),
            Effect::AllowForSession => self.allow_in_this_session(),
            Effect::Deny => self.do_not_allow(),
        };
        Answer {
            text: text.into(),
            detail: approval.scope.clone(),
            recommended: approval.effect == Effect::AllowOnce,
        }
    }
}
