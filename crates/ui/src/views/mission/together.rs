use gpui_kit::{component::StyledExt as _, prelude::*, *};
use mia_domain::{Duty, Leads, TalksWith};

use super::{Scene, group_label};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Icon, Surfaces as _, TextSize as _, portrait, pt,
    radius, spoken, team::duty_tag,
};

/// How large somebody is in the picture.
const PORTRAIT: Rems = pt(24.);
const LINE: Rems = pt(1.);
/// How long the lines are between those who talk with each other.
const APART: Rems = pt(9.);

/// More than these do not fit beside each other.
const BESIDE: usize = 8;

/// How they work together, as a picture of the rules: who leads, who talks with whom, and who
/// judges the work. Nothing as long as nobody has joined.
pub(super) fn picture(scene: &Scene, cx: &App) -> Option<impl IntoElement + use<>> {
    let (l, p) = (cx.language(), cx.palette());
    let everybody = &scene.everybody;
    let formation = scene.mission.terms.formation;
    let rules = formation.arrangement();
    let members: Vec<_> = everybody
        .at_work
        .iter()
        .chain(&everybody.on_standby)
        .collect();
    if members.is_empty() {
        return None;
    }

    let color = p.strong_line;
    let down = move || div().flex_none().w(LINE).h(APART).bg(color);
    let bot = scene.workbench.bot(scene.mission.space.bot);
    let bot_beside = bot.filter(|_| rules.lead == Leads::Member);
    let bot_beside = bot_beside.map(|bot| portrait(bot.portrait, PORTRAIT));
    let lead = match rules.lead {
        Leads::Bot | Leads::Member => {
            (everybody.lead.as_ref()).map(|one| portrait(one.portrait, PORTRAIT).into_any_element())
        }
        Leads::Script => Some(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(PORTRAIT)
                .rounded(radius::CONTROL)
                .bg(p.main.ground)
                .text_color(p.main.on)
                .child(Icon::Plan.regular().size(pt(14.)))
                .into_any_element(),
        ),
    };
    let above = [bot_beside.map(|it| it.into_any_element()), lead];
    let above = above.into_iter().flatten();
    let above = above.flat_map(move |who| [who, down().into_any_element()]);

    let board = (rules.talks_with == TalksWith::Everybody).then(|| {
        div()
            .h_flex()
            .w_full()
            .h(pt(24.))
            .justify_center()
            .gap(pt(6.))
            .well(cx)
            .label()
            .text_color(p.soft)
            .child(Icon::Messages.regular().size(pt(13.)))
            .child(l.the_board())
    });
    let has_board = board.is_some();
    let more = members.len().saturating_sub(BESIDE);
    let more = (more > 0).then(|| {
        let words = div().h(PORTRAIT).flex().items_center().label();
        let words = words.text_color(p.faint);
        words.child(l.and_more_members(more + 1)).into_any_element()
    });
    let shown = BESIDE - usize::from(more.is_some());
    let below = members.iter().take(shown);
    let below = below.map(|one| portrait(one.portrait, PORTRAIT).into_any_element());
    let below: Vec<_> = below.chain(more).collect();
    let last = below.len() - 1;
    let below = below.into_iter().enumerate().map(|(nth, who)| {
        // Without a board one line leads to all of them.
        let across = (!has_board && last > 0).then(|| {
            let line = div().absolute().top_0().h(LINE).bg(color);
            let half = relative(0.5);
            line.left(if nth == 0 { half } else { relative(0.) })
                .right(if nth == last { half } else { relative(0.) })
        });
        div()
            .relative()
            .v_flex()
            .flex_1()
            .items_center()
            .children(across)
            .child(down())
            .child(who)
    });

    let bot = bot.map(|bot| l.bot(bot)).unwrap_or_default();
    let how = spoken(l.how_they_work(formation, &bot))
        .label()
        .text_color(p.faint);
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
    let drawing = div()
        .v_flex()
        .items_center()
        .py(pt(6.))
        .children(above)
        .children(board)
        .child(div().flex().w_full().children(below));
    let content = div()
        .v_flex()
        .gap(pt(8.))
        .px(pt(8.))
        .child(how)
        .child(drawing)
        .children(judges);
    let name = l.formation(formation);
    Some(
        div()
            .v_flex()
            .child(group_label(l.how_it_is_arranged(), Some(name.into()), cx))
            .child(content),
    )
}
