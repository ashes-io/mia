use gpui_kit::{component::StyledExt as _, prelude::*, *};
use mia_domain::{CustomDuty, Duty, Manner};

use crate::{ActiveLanguage as _, ActivePalette as _, Icon, Language, STRONG, TextSize as _, pt};

/// What somebody is there to do. `own` are the duties that the user has added.
pub fn duty_tag(duty: &Duty, own: &[CustomDuty], cx: &App) -> Div {
    let p = cx.palette();
    div()
        .h_flex()
        .min_w_0()
        .h(pt(18.))
        .gap(pt(4.))
        .pl(pt(4.))
        .pr(pt(6.))
        .rounded(pt(5.))
        .bg(p.quiet)
        .text_color(p.soft)
        .child(icon(duty).filled().size(pt(12.)).flex_none())
        .child(
            div()
                .min_w_0()
                .truncate()
                .label()
                .font_weight(STRONG)
                .child(cx.language().duty(duty, own)),
        )
}

fn icon(duty: &Duty) -> Icon {
    match duty {
        Duty::Lead => Icon::Lead,
        Duty::Explore => Icon::Explore,
        Duty::Build => Icon::Build,
        Duty::Review => Icon::Review,
        Duty::Challenge => Icon::Challenge,
        Duty::Audit => Icon::Audit,
        Duty::Custom(_) => Icon::People,
    }
}

impl Language {
    pub fn duty(self, duty: &Duty, own: &[CustomDuty]) -> SharedString {
        let name = match duty {
            Duty::Lead => self.duty_lead(),
            Duty::Explore => self.duty_explore(),
            Duty::Build => self.duty_build(),
            Duty::Review => self.duty_review(),
            Duty::Challenge => self.duty_challenge(),
            Duty::Audit => self.duty_audit(),
            Duty::Custom(id) => match own.iter().find(|duty| duty.id == *id) {
                Some(duty) => return duty.name.clone().into(),
                None => self.duty_gone(),
            },
        };
        name.into()
    }

    /// In a few words what somebody with this duty does.
    pub fn about_duty(self, duty: &Duty, own: &[CustomDuty]) -> SharedString {
        let about = match duty {
            Duty::Lead => self.lead_does(),
            Duty::Explore => self.explore_does(),
            Duty::Build => self.build_does(),
            Duty::Review => self.review_does(),
            Duty::Challenge => self.challenge_does(),
            Duty::Audit => self.audit_does(),
            Duty::Custom(id) => {
                let duty = own.iter().find(|duty| duty.id == *id);
                let first = duty.and_then(|duty| duty.text.lines().next());
                return first.unwrap_or_default().to_owned().into();
            }
        };
        about.into()
    }

    /// Short title and explanation of how a duty affects the project.
    pub fn manner(self, manner: Manner) -> (&'static str, &'static str) {
        match manner {
            Manner::Changes => (self.it_changes_it(), self.what_changing_means()),
            Manner::Judges => (self.it_judges(), self.what_judging_means()),
            Manner::Looks => (self.it_only_looks(), self.what_looking_means()),
        }
    }
}
