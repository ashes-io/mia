//! How a session stands at this moment, in one line: what its agent is doing and for how long, or
//! why it does nothing, with the way on if there has to be one.

use gpui_kit::{
    component::{
        StyledExt as _,
        menu::{DropdownMenu as _, PopupMenuItem},
    },
    prelude::*,
    *,
};
use jiff::tz::TimeZone;
use mia_domain::{
    AgentChoice, MissionCommand, Obstacle, Selection, Session, SessionCommand, SessionState,
};
use mia_language::Standing;

use crate::{
    ActiveLanguage as _, ActivePalette as _, Closeup, Sign, TextSize as _, height, pt,
    setup::successors,
    sign, small_button, spoken,
    views::settings::unblock,
    window::{desk::Desk, words::joined},
};

/// Nothing, if there is nothing to say beyond what was said.
pub fn standing(
    desk: &Entity<Desk>,
    session: &Session,
    closeup: &Entity<Closeup>,
    cx: &mut App,
) -> Option<impl IntoElement + use<>> {
    let now = desk.read(cx).now();
    let closeup = closeup.read(cx);
    let retries_in = closeup.retries_in(cx.background_executor().now());
    let zone = TimeZone::system();
    let standing = Standing::of(
        session,
        closeup.live(),
        retries_in,
        now,
        &zone,
        *cx.language(),
    )?;
    let Standing {
        sign: state,
        words,
        reason,
        time,
        ways,
    } = standing;
    // What one agent fails at again and again, another one may be able to do.
    let others = match state {
        Sign::Failed => successors(desk, session, cx),
        _ => Vec::new(),
    };
    let p = cx.palette();
    // Nobody wants to hear another name every second, so it does without the time.
    let name = joined([Some(&words), reason.as_ref()].into_iter().flatten());
    let blocked = SessionState::CannotStart(Obstacle::Blocked);
    let unblock = (session.state == blocked).then(|| {
        let (desk, agent, id) = (desk.clone(), session.agent.agent.clone(), session.id);
        small_button("unblock", cx.language().unblock()).on_click(move |_, _, cx| {
            unblock(&desk, &agent, cx);
            desk.update(cx, |desk, cx| desk.send(SessionCommand::Resume(id), cx));
        })
    });
    let has_ways = !ways.is_empty() || unblock.is_some();
    let hand_over = (!others.is_empty()).then(|| {
        let (desk, member) = (desk.clone(), session.id);
        let label = cx.language().hand_over_work();
        small_button("hand-over", label).dropdown_menu(move |menu, _, _| {
            others.iter().fold(menu, |menu, profile| {
                let (desk, agent) = (desk.clone(), profile.id.clone());
                let item = PopupMenuItem::new(profile.name.clone());
                menu.item(item.on_click(move |_, _, cx| {
                    let runs = AgentChoice {
                        agent: agent.clone(),
                        selection: Selection::default(),
                    };
                    let reassign = MissionCommand::Reassign { member, runs };
                    desk.update(cx, |desk, cx| desk.send(reassign, cx));
                }))
            })
        })
    });
    let ways = ways.into_iter().map(|(label, command)| {
        let desk = desk.clone();
        small_button(label, label)
            .flex_none()
            .on_click(move |_, _, cx| {
                desk.update(cx, |desk, cx| desk.send(command.clone(), cx));
            })
    });
    let words = div()
        .id("standing")
        .role(Role::Status)
        .aria_label(name)
        .test_support()
        .h_flex()
        .min_w_0()
        .gap(pt(8.))
        .child(sign(state, pt(14.), cx))
        .child(div().min_w_0().truncate().child(words))
        .children(time.map(|time| spoken(time).flex_none().text_color(p.faint)));
    // Where there is no room for the buttons beside the words, they stand below them.
    let line = div()
        .h_flex()
        .flex_wrap()
        .min_h(height::SMALL)
        .gap_x(pt(10.))
        .gap_y(pt(4.))
        .child(words)
        .when(has_ways, |line| {
            let ways = div().h_flex().gap(pt(10.)).children(unblock).children(ways);
            line.child(ways.children(hand_over))
        });
    let reason = reason.map(|reason| div().pl(pt(22.)).text_color(p.faint).child(reason));
    Some(
        div()
            .v_flex()
            .detail()
            .text_color(p.soft)
            .child(line)
            .children(reason),
    )
}
