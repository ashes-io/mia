use gpui_kit::{component::StyledExt as _, prelude::*, *};
use mia_domain::{
    CustomDuty, Ending, InCommon, JudgedBy, Mission, MissionState, PartOutcome, PartStanding,
    Party, RequirementOutcome, Workbench,
};

use crate::{
    ActiveLanguage as _, ActivePalette as _, Icon, Language, STRONG, Sign, Surfaces as _,
    TextSize as _, pt, sign, spoken, window::words::joined,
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

impl Language {
    /// What mia asks once a mission has left changes on its branch.
    pub fn what_becomes_of_mission(self, mission: &Mission, workbench: &Workbench) -> &'static str {
        let report = workbench.mission_report(mission);
        let all_done = mission.state() == MissionState::Over(Ending::Reached)
            && report
                .parts
                .iter()
                .all(|part| part.standing != PartStanding::StayedOpen);
        match all_done {
            true => self.mission_is_done(),
            false => self.mission_ended_early(),
        }
    }

    /// Title and body drafted from a mission's goal, brief findings, items, and judgements.
    pub fn mission_draft(self, mission: &Mission, workbench: &Workbench) -> (String, String) {
        let report = workbench.mission_report(mission);
        let own = &mission.terms.duties;
        let title = report
            .goal
            .map(|goal| goal.title.trim().to_owned())
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| self.a_mission().into());
        let mut lines = Vec::new();
        for entry in &report.requirements {
            let how = match entry.finding {
                Some(finding) => finding.how.trim(),
                None => self.not_audited_yet(),
            };
            lines.push(format!("- {}: {how}", entry.requirement.text.trim()));
        }
        for part in &report.parts {
            let mut details = Vec::new();
            match part.standing {
                PartStanding::Joined => {}
                PartStanding::PutOff => details.push(self.part_put_off().to_owned()),
                PartStanding::StayedOpen => details.push(self.part_stayed_open().to_owned()),
            }
            if let Some(builder) = part
                .built_by
                .filter(|_| part.standing == PartStanding::Joined && !part.item.is_whole())
            {
                details.push(self.built_by(&self.party(Party::Worker(builder), workbench)));
            }
            for judge in &part.judged_by {
                let duty = self.duty(judge.duty, own);
                let who = self.party(Party::Worker(judge.session), workbench);
                let mut line = self.judged_by(judge.checked.trim(), &duty, &who);
                if let Some(shares) = judge.shares {
                    let note = match shares {
                        InCommon::Agent => self.same_agent(),
                        InCommon::AgentAndModel => self.same_agent_and_model(),
                    };
                    line = joined([line, note.into()]);
                }
                details.push(line);
            }
            let head = format!("#{} {}", part.item.number, part.item.title.trim());
            let line = match details.is_empty() {
                true => format!("- {head}"),
                false => format!("- {}", joined([head, details.join("; ")])),
            };
            lines.push(line);
        }
        (title, lines.join("\n"))
    }

    /// Commit message drafted from a mission's goal, brief findings, items, and judgements.
    pub fn mission_commit_message(self, mission: &Mission, workbench: &Workbench) -> String {
        let (title, body) = self.mission_draft(mission, workbench);
        match body.is_empty() {
            true => title,
            false => format!("{title}\n\n{body}"),
        }
    }
}
