use gpui_kit::{component::StyledExt as _, prelude::*, *};
use mia_domain::{MissionId, MissionLimits};

use super::formation_mark;
use crate::{
    ActiveLanguage as _, ActivePalette as _, Language, Surfaces as _, TextSize as _, pt,
    small_heading, spoken, window::desk::Desk,
};

/// What a mission began with. `None` if it is no longer there.
pub fn begun(id: MissionId, desk: &Entity<Desk>, cx: &App) -> Option<impl IntoElement + use<>> {
    let (l, p) = (cx.language(), cx.palette());
    let workbench = desk.read(cx).workbench();
    let terms = &workbench.mission(id)?.terms;
    let goal = workbench.item(terms.goal)?;
    let team = terms.team.as_ref().map(|team| team.name.clone());
    let team = team.filter(|name| !name.is_empty());
    let about = [l.formation(terms.formation).to_owned()].into_iter();
    let about: Vec<_> = (about.chain(team))
        .chain(l.mission_limits(&terms.limits))
        .collect();
    Some(
        div()
            .id(ElementId::Uuid(id.into()))
            .role(Role::Group)
            .aria_label(goal.title.clone())
            .test_support()
            .h_flex()
            .gap(pt(12.))
            .px(pt(14.))
            .py(pt(10.))
            .card(cx)
            .child(formation_mark(terms.formation, 34., p.soft))
            .child(
                div()
                    .v_flex()
                    .min_w_0()
                    .gap(pt(2.))
                    .child(small_heading(goal.title.clone()).truncate())
                    .child(spoken(l.row(&about)).second().text_color(p.soft)),
            ),
    )
}

impl Language {
    /// How far a mission may go, in a few words for each limit.
    pub(crate) fn mission_limits(self, limits: &MissionLimits) -> Vec<String> {
        let members = limits.members.map(|m| self.so_many_at_once(m));
        let tokens = limits.tokens.map(|tokens| self.tokens(tokens));
        let time = limits.time.map(|t| self.hours(t.as_hours()));
        let shown: Vec<_> = [members, tokens, time].into_iter().flatten().collect();
        if shown.is_empty() {
            vec![self.unlimited().into()]
        } else {
            shown
        }
    }
}
