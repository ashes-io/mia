use gpui_kit::{component::StyledExt as _, prelude::*, *};
use mia_domain::{
    CustomDuty, InCommon, JudgedBy, Mission, PartOutcome, PartStanding, Party, RequirementOutcome,
    Workbench,
};

use crate::{
    ActiveLanguage as _, ActivePalette as _, Icon, Language, STRONG, Sign, Surfaces as _,
    TextSize as _, pt, sign, spoken,
};

/// Summarizes on a landing card and in the changes panel what a mission has done: each requirement
/// of its brief with what the last auditor found, and each item with who built it, who judged it
/// and how (noting when a judge ran on the same agent), and what stayed open or was put off.
pub fn report(mission: &Mission, workbench: &Workbench, cx: &App) -> Option<Div> {
    let report = workbench.mission_report(mission);
    if report.requirements.is_empty() && report.parts.is_empty() {
        return None;
    }
    let own = &mission.terms.duties;
    let brief = (!report.requirements.is_empty())
        .then(|| brief_well(&report.requirements, own, workbench, cx));
    let parts = (!report.parts.is_empty()).then(|| parts_well(&report.parts, own, workbench, cx));
    Some(div().v_flex().gap(pt(8.)).children(brief).children(parts))
}

fn brief_well(
    requirements: &[RequirementOutcome<'_>],
    own: &[CustomDuty],
    workbench: &Workbench,
    cx: &App,
) -> Div {
    let (l, p) = (cx.language(), cx.palette());
    let auditor = requirements
        .first()
        .and_then(|entry| entry.auditor.as_ref());
    let head = div()
        .h_flex()
        .flex_wrap()
        .justify_between()
        .gap(pt(6.))
        .child(
            spoken(l.brief())
                .label()
                .font_weight(STRONG)
                .text_color(p.faint),
        )
        .children(auditor.map(|auditor| judgement_line(auditor, own, workbench, cx)));
    let rows = requirements.iter().map(|entry| {
        let mark = match entry.finding {
            Some(finding) if finding.is_met => Sign::Done,
            Some(_) => Sign::Failed,
            None => Sign::Stopped,
        };
        let how = match entry.finding {
            Some(finding) => finding.how.trim().to_owned(),
            None => l.not_audited_yet().into(),
        };
        div()
            .flex()
            .gap(pt(7.))
            .child(div().flex_none().pt(pt(2.)).child(sign(mark, pt(13.), cx)))
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(pt(1.))
                    .child(
                        spoken(entry.requirement.text.trim().to_owned())
                            .detail()
                            .text_color(p.ink),
                    )
                    .child(spoken(how).label().text_color(p.soft)),
            )
    });
    div()
        .v_flex()
        .gap(pt(5.))
        .px(pt(10.))
        .py(pt(7.))
        .well(cx)
        .child(head)
        .children(rows)
}

fn parts_well(
    parts: &[PartOutcome<'_>],
    own: &[CustomDuty],
    workbench: &Workbench,
    cx: &App,
) -> Div {
    let (l, p) = (cx.language(), cx.palette());
    let rows = parts.iter().map(|part| {
        let (mark, title_color) = match part.standing {
            PartStanding::Joined => (Sign::Done, p.ink),
            PartStanding::PutOff | PartStanding::StayedOpen => (Sign::Stopped, p.soft),
        };
        let title = format!("#{} {}", part.item.number, part.item.title.trim());
        let state = match part.standing {
            PartStanding::Joined => None,
            PartStanding::PutOff => Some(spoken(l.part_put_off()).label().text_color(p.soft)),
            PartStanding::StayedOpen => {
                Some(spoken(l.part_stayed_open()).label().text_color(p.soft))
            }
        };
        let builder = part
            .built_by
            .filter(|_| part.standing == PartStanding::Joined && !part.item.is_whole())
            .map(|id| l.built_by(&l.party(Party::Worker(id), workbench)));
        let judgements = part
            .judged_by
            .iter()
            .map(|judge| judgement_line(judge, own, workbench, cx));
        div()
            .flex()
            .gap(pt(7.))
            .child(div().flex_none().pt(pt(2.)).child(sign(mark, pt(13.), cx)))
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(pt(1.))
                    .child(
                        div()
                            .h_flex()
                            .flex_wrap()
                            .gap_x(pt(8.))
                            .gap_y(pt(2.))
                            .child(
                                spoken(title)
                                    .detail()
                                    .font_weight(STRONG)
                                    .text_color(title_color),
                            )
                            .children(state)
                            .children(
                                builder.map(|words| spoken(words).label().text_color(p.soft)),
                            ),
                    )
                    .children(judgements),
            )
    });
    div()
        .v_flex()
        .gap(pt(5.))
        .px(pt(10.))
        .py(pt(7.))
        .well(cx)
        .child(
            spoken(l.parts_of_the_mission())
                .label()
                .font_weight(STRONG)
                .text_color(p.faint),
        )
        .children(rows)
}

fn judgement_line(
    judge: &JudgedBy<'_>,
    own: &[CustomDuty],
    workbench: &Workbench,
    cx: &App,
) -> Div {
    let (l, p) = (cx.language(), cx.palette());
    let duty = l.duty(judge.duty, own);
    let who = l.party(Party::Worker(judge.session), workbench);
    let words = l.judged_by(judge.checked.trim(), &duty, &who);
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .min_w_0()
        .gap_x(pt(6.))
        .gap_y(pt(2.))
        .child(spoken(words).min_w_0().label().text_color(p.soft))
        .children(judge.shares.map(|shares| same_agent_badge(shares, l, cx)))
}

fn same_agent_badge(shares: InCommon, l: Language, cx: &App) -> Div {
    let p = cx.palette();
    let words = match shares {
        InCommon::Agent => l.same_agent(),
        InCommon::AgentAndModel => l.same_agent_and_model(),
    };
    div()
        .h_flex()
        .flex_none()
        .h(pt(17.))
        .gap(pt(4.))
        .px(pt(6.))
        .rounded(pt(4.))
        .bg(p.quiet)
        .text_color(p.ink)
        .child(
            Icon::Warning
                .regular()
                .size(pt(11.))
                .text_color(p.amber.sign),
        )
        .child(spoken(words).label().font_weight(STRONG))
}
