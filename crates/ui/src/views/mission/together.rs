use gpui_kit::{component::StyledExt as _, prelude::*, *};
use mia_domain::{Duty, Leads};

use super::{Scene, group_label};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Surfaces as _, TextSize as _, pt, spoken,
    team::duty_tag,
};

/// How they work together: the rule of the formation and who judges the work. Nothing as long as
/// nobody has joined.
pub(super) fn picture(scene: &Scene, cx: &App) -> Option<impl IntoElement + use<>> {
    let (l, p) = (cx.language(), cx.palette());
    let everybody = &scene.everybody;
    if everybody.at_work.is_empty() && everybody.on_standby.is_empty() {
        return None;
    }

    let formation = scene.mission.terms.formation;
    let rules = formation.arrangement();
    let bot = scene
        .workbench
        .bot(scene.mission.space.bot)
        .map(|bot| l.bot(bot))
        .unwrap_or_default();
    let how = spoken(l.how_they_work(formation, &bot))
        .label()
        .text_color(p.soft);
    let required = rules.judges();
    let judges = match (&required[..], rules.lead) {
        ([], Leads::Script) => &[][..],
        ([], _) => &[Duty::Lead][..],
        (duties, _) => duties,
    };
    let own = &scene.mission.terms.duties;
    let judges = (!judges.is_empty()).then(|| {
        div()
            .h_flex()
            .flex_wrap()
            .gap(pt(6.))
            .label()
            .text_color(p.faint)
            .child(l.who_judges())
            .children(judges.iter().map(|duty| duty_tag(duty, own, cx)))
    });
    let card = div()
        .v_flex()
        .gap(pt(6.))
        .mx(pt(8.))
        .px(pt(10.))
        .py(pt(8.))
        .well(cx)
        .child(how)
        .children(judges);
    let name = l.formation(formation);
    Some(
        div()
            .v_flex()
            .child(group_label(l.how_it_is_arranged(), Some(name.into()), cx))
            .child(card),
    )
}
