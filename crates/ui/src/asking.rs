//! What an agent asks in the middle of its turn, as a card that takes the answer. The same card
//! stands where the work has stopped and among everything else that needs the user.

use gpui_kit::{base::SelectableText, prelude::*, *};
use mia_domain::{
    Answer, Approval, Effect, Inquiry, Response, SessionId, Subject, ToolCall, ToolKind,
};

use crate::{
    ActiveLanguage as _, ActivePalette as _, DecisionCard, Language, TextSize as _,
    controls::diff,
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
    let id = ElementId::Name(inquiry.id.0.clone().into());
    let asked = Asked::BySession(session, inquiry.id.clone());
    let is_answered = desk.read(cx).is_answered(&asked);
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
                    desk.respond(session, &inquiry_id, response, cx)
                });
            };
            let card = DecisionCard::choice(id, question(inquiry, l), answers, on_answer);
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
                text: l.pick("Go there", "去看看").into(),
                recommended: true,
                ..Answer::default()
            };
            let desk = desk.clone();
            let question = question(inquiry, l);
            let card = DecisionCard::choice(id, question, vec![answer], move |_, _, cx| {
                desk.update(cx, |desk, cx| desk.open(session, cx));
            });
            match words {
                Some(words) => card.detail(words.clone()),
                None => card,
            }
        }
    };
    card.disabled(is_answered)
}

/// What the agent wants to know.
pub fn question(inquiry: &Inquiry, l: Language) -> SharedString {
    match &inquiry.subject {
        Subject::Tool { call, .. } => l.may_it(call.kind).into(),
        Subject::Decisions(decisions) => {
            let first = decisions.first().map(|it| it.question.clone());
            first.unwrap_or_default().into()
        }
        Subject::Elsewhere { .. } => l
            .pick(
                "The agent asks something in its own interface",
                "agent 在它自己的界面里问了问题",
            )
            .into(),
    }
}

/// What the tool is about to do, as far as its title does not say it.
fn evidence(call: &ToolCall, shown: Shown, cx: &App) -> Option<AnyElement> {
    let (lines, characters) = match shown {
        Shown::InList => IN_A_LIST,
        Shown::InPlace => IN_PLACE,
    };
    if !call.changes.is_empty() {
        return Some(diff(&call.changes, lines, cx).into_any_element());
    }
    if call.kind != ToolKind::Other || call.input.trim().is_empty() {
        return None;
    }
    let cut: String = call.input.chars().take(characters).collect();
    let mut text = cut.lines().take(lines).collect::<Vec<_>>().join("\n");
    if text.len() < call.input.trim_end().len() {
        text.push_str(" …");
    }
    let p = cx.palette();
    Some(
        div()
            .id("input")
            .role(Role::Label)
            .aria_label(text.clone())
            .test_support()
            .px(px(10.))
            .py(px(6.))
            .rounded(px(6.))
            .bg(p.raised)
            .code()
            .child(SelectableText::new("text", text).in_paint_order())
            .into_any_element(),
    )
}

impl Language {
    fn may_it(self, kind: ToolKind) -> &'static str {
        match kind {
            ToolKind::Read => self.pick("May the agent read this?", "可以让 agent 读这个吗？"),
            ToolKind::Edit => self.pick(
                "May the agent change this file?",
                "可以让 agent 改这个文件吗？",
            ),
            ToolKind::Search => self.pick(
                "May the agent search for this?",
                "可以让 agent 搜索这个吗？",
            ),
            ToolKind::Run => self.pick(
                "May the agent run this command?",
                "可以让 agent 运行这条命令吗？",
            ),
            ToolKind::Fetch => self.pick(
                "May the agent open this address?",
                "可以让 agent 打开这个地址吗？",
            ),
            ToolKind::Other => self.pick(
                "May the agent use this tool?",
                "可以让 agent 用这个工具吗？",
            ),
        }
    }

    fn approval(self, approval: &Approval) -> Answer {
        let text = match approval.effect {
            Effect::AllowOnce => self.pick("Allow this once", "这次允许"),
            Effect::AllowForSession => {
                self.pick("Allow from now on, in this session", "这个会话里以后都允许")
            }
            Effect::Deny => self.pick("Do not allow", "不允许"),
        };
        Answer {
            text: text.into(),
            detail: approval.scope.clone(),
            recommended: approval.effect == Effect::AllowOnce,
        }
    }
}
