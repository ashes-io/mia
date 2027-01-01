use gpui_kit::{
    base,
    component::{StyledExt as _, menu::ContextMenuExt as _, menu::PopupMenuItem},
    prelude::*,
    *,
};
use mia_domain::{
    AgentChoice, AgentTile, Duty, Manner, Mission, MissionCommand, Presence, Selection,
    SessionCommand, SessionId, WhyNot,
};

use super::{MissionView, Scene, group_label};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Called, Effort, KeyboardRing as _, Language, STRONG,
    Sign, Surfaces as _, TextSize as _, agent_tile,
    mission::One,
    portrait, pt, radius, sign,
    team::{People, duty_tag},
    window::{
        desk::Desk,
        pane::{Ghost, Held},
        words::joined,
    },
};

impl MissionView {
    /// Everybody who takes part, in groups.
    pub(super) fn members(&self, scene: &Scene, cx: &App) -> Div {
        let l = cx.language();
        let everybody = &scene.everybody;
        let count = |ones: &Vec<One>| ones.len().to_string();
        let lead: Vec<_> = everybody.lead.iter().copied().collect();
        let (at_work, on_standby) = (&everybody.at_work, &everybody.on_standby);
        let replaced = &everybody.replaced;
        let on_standby_is = joined([&*count(on_standby), l.standby_uses_nothing()]);
        let groups = [
            (l.duty(&Duty::Lead, &[]), String::new(), &lead),
            (l.members_at_work().into(), count(at_work), at_work),
            (l.members_on_standby().into(), on_standby_is, on_standby),
            (l.members_replaced().into(), count(replaced), replaced),
        ];
        let is_empty = groups.iter().all(|(_, _, ones)| ones.is_empty());
        let groups = groups.into_iter().filter(|(_, _, ones)| !ones.is_empty());
        let groups = groups.map(|(name, more, ones): (SharedString, String, _)| {
            let more = (!more.is_empty()).then(|| more.into());
            div()
                .v_flex()
                .child(group_label(name, more, cx))
                .children(ones.iter().map(|one| self.member(one, scene, cx)))
        });
        let nobody = is_empty.then(|| group_label(l.nobody_has_joined(), None, cx));
        div()
            .v_flex()
            .gap(pt(10.))
            .children(groups)
            .children(nobody)
    }

    pub(super) fn member_spoken(&self, one: &One, scene: &Scene, cx: &App) -> String {
        let l = cx.language();
        let now = scene.people.now;
        let session = one.session;
        let own = &scene.mission.terms.duties;
        let name = Called::speaker(session, scene.workbench, l)
            .name()
            .to_string();
        let (_, runs) = l.runs_on(&session.agent, &scene.people);
        let (_, at) = self.at(one, scene, cx);
        let since = l.elapsed(now.duration_since(session.stirred()));
        let appointment = self.appointment_note(one, scene, cx);
        let mut spoken = vec![name, l.duty(one.duty, own).into(), runs, at.to_string()];
        if let Some(note) = appointment {
            spoken.push(note);
        }
        spoken.push(since);
        spoken.join(", ")
    }

    fn member(&self, one: &One, scene: &Scene, cx: &App) -> impl IntoElement + use<> {
        let (l, p) = (cx.language(), cx.palette());
        let now = scene.people.now;
        let session = one.session;
        let own = &scene.mission.terms.duties;
        let name = Called::speaker(session, scene.workbench, l)
            .name()
            .to_string();
        let (tile, runs) = l.runs_on(&session.agent, &scene.people);
        let (stands, at) = self.at(one, scene, cx);
        let since = l.elapsed(now.duration_since(session.stirred()));
        let appointment = self.appointment_note(one, scene, cx);
        let mut spoken = vec![
            name.clone(),
            l.duty(one.duty, own).into(),
            runs.clone(),
            at.to_string(),
        ];
        if let Some(note) = &appointment {
            spoken.push(note.clone());
        }
        spoken.push(since.clone());
        let small = || div().label().text_color(p.faint);
        let first = div()
            .h_flex()
            .h(pt(18.))
            .gap(pt(6.))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .list()
                    .font_weight(STRONG)
                    .child(name),
            )
            .child(duty_tag(one.duty, own, cx).flex_none())
            .child(small().flex_none().ml_auto().child(since));
        let second = div()
            .h_flex()
            .h(pt(16.))
            .gap(pt(6.))
            .children(tile.map(|tile| agent_tile(tile, pt(13.))))
            .child(small().min_w_0().truncate().child(runs))
            .child(
                small()
                    .flex_1()
                    .min_w(pt(60.))
                    .truncate()
                    .text_right()
                    .child(at),
            );
        let third = appointment.map(|note| small().h(pt(15.)).truncate().child(note));
        let id = session.id;
        let is_current = self.desk.read(cx).is_current(id);
        let row = base::Button::new(ElementId::Uuid(id.into()))
            .accessibility_label(spoken.join(", "))
            .aria_selected(is_current)
            .on_click(opens(&self.desk, id, scene.mission))
            .on_drag(Held::Content(id.into()), {
                let desk = self.desk.clone();
                move |_: &Held, grip, _, cx| Ghost::new(&desk, Some(id.into()), None, grip.x, cx)
            })
            .keyboard_ring(cx)
            .w_full()
            .flex_none()
            .justify_start()
            .min_h(pt(46.))
            .py(pt(6.))
            .px(pt(8.))
            .gap(pt(10.))
            .rounded(radius::CARD)
            .text_color(p.ink)
            .map(|row| match is_current {
                true => row.card(cx),
                false => row.hover(|row| row.bg(p.hover)),
            })
            .child(portrait(one.portrait, pt(26.)))
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(first)
                    .child(second)
                    .children(third),
            )
            // Those without a sign keep its place, so that the times stand below each other.
            .child(
                div()
                    .flex_none()
                    .size(pt(14.))
                    .children(stands.map(|it| sign(it, pt(14.), cx))),
            );
        self.with_member_menu(row, one, scene, cx)
    }

    pub(super) fn with_member_menu(
        &self,
        row: base::Button,
        one: &One,
        scene: &Scene,
        cx: &App,
    ) -> AnyElement {
        let l = cx.language();
        let session = one.session;
        let id = session.id;
        let is_replaced = scene
            .mission
            .members
            .iter()
            .any(|other| other.takes_over == Some(id));
        let is_member = scene.mission.member(id).is_some();
        if !is_member {
            return row.into_any_element();
        }
        let can_stop = !scene.mission.is_over() && !is_replaced && session.state.has_program();
        let can_hand_over = !scene.mission.is_over() && !is_replaced && session.has_open_job();
        let mut handover_options: Vec<(AgentChoice, String)> = Vec::new();
        if can_hand_over {
            if let Some(bot) = scene.workbench.bot(scene.mission.space.bot) {
                let judges = one.duty.manner(&scene.mission.terms.duties) == Manner::Judges;
                let duty_row = scene.people.staff().duty_row(
                    bot,
                    one.duty.clone(),
                    judges,
                    scene.mission.terms.team.as_ref(),
                );
                for entry in &duty_row.entries {
                    if let mia_domain::Who::Agent(choice) = &entry.who
                        && choice != &session.agent
                        && scene.people.offered().any(|it| it.id == choice.agent)
                        && !handover_options.iter().any(|(known, _)| known == choice)
                    {
                        let label = l.runs_on(choice, &scene.people).1;
                        handover_options.push((choice.clone(), label));
                    }
                }
            }
            for profile in scene.people.offered() {
                if profile.id == session.agent.agent {
                    continue;
                }
                let default_choice = AgentChoice {
                    agent: profile.id.clone(),
                    selection: Selection::default(),
                };
                if !handover_options
                    .iter()
                    .any(|(known, _)| known == &default_choice)
                {
                    handover_options.push((default_choice, profile.name.clone()));
                }
            }
        }
        let desk = self.desk.clone();
        row.context_menu(crate::live_menu(move |mut menu, l, _, _| {
            {
                let desk = desk.clone();
                menu = menu.item(PopupMenuItem::new(l.view_member_instructions()).on_click(
                    move |_, window, cx| {
                        crate::bot::show_instructions(&desk, id, window, cx);
                    },
                ));
            }
            if can_stop {
                let desk = desk.clone();
                menu = menu.item(PopupMenuItem::new(l.stop_the_member()).on_click(
                    move |_, _, cx| {
                        desk.update(cx, |desk, cx| desk.send(SessionCommand::Stop(id), cx));
                    },
                ));
            }
            if can_hand_over {
                for (choice, choice_label) in &handover_options {
                    let (desk, runs) = (desk.clone(), choice.clone());
                    let label = l.hand_over_to(choice_label);
                    menu = menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                        desk.update(cx, |desk, cx| {
                            desk.send(
                                MissionCommand::Reassign {
                                    member: id,
                                    runs: runs.clone(),
                                },
                                cx,
                            );
                        });
                    }));
                }
            }
            menu
        }))
        .into_any_element()
    }

    fn appointment_note(&self, one: &One, scene: &Scene, cx: &App) -> Option<String> {
        let l = cx.language();
        let member = scene.mission.member(one.session.id)?;
        let cannot = |(_, why): &&(_, WhyNot)| !matches!(why, WhyNot::Shares(_));
        if let Some((who, why)) = member.appointment.instead_of.iter().find(cannot) {
            return Some(l.instead_of(who, why, &scene.people));
        }
        let own = &scene.mission.terms.duties;
        if member.appointment.shares.is_some() && one.duty.manner(own) == Manner::Judges {
            return Some(l.shares_with_the_builder().into());
        }
        None
    }

    /// How somebody stands and what they are at, as far as that is known.
    fn at(&self, one: &One, scene: &Scene, cx: &App) -> (Option<Sign>, SharedString) {
        let l = cx.language();
        let now = scene.people.now;
        let session = one.session;
        let stands = Sign::of(Presence::of(&session.state, now));
        let doing = self
            .seen
            .get(&session.id)
            .and_then(|seen| seen.doing.clone());
        if let Some(doing) = doing.filter(|_| stands == Some(Sign::AtWork)) {
            return (stands, doing);
        }
        let item = session.item().and_then(|item| scene.workbench.item(item));
        let before = item.and_then(|item| scene.numbers_before(item, l));
        if let Some(before) = before.filter(|_| stands.is_none()) {
            return (Some(Sign::Waiting), l.waits_for_items(&before).into());
        }
        let at = match stands {
            None if session.verdict.is_none() => l.stands_by().into(),
            _ => l.progress(session, now),
        };
        (stands, at.into())
    }
}

/// What a click on somebody who takes part does: their session goes beside the mission, in the
/// place of another one of the mission that is there. With `Ctrl` it gets a pane of its own.
pub(super) fn opens(
    desk: &Entity<Desk>,
    session: SessionId,
    mission: &Mission,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + use<> {
    let desk = desk.clone();
    let others: Vec<_> = mission
        .members
        .iter()
        .map(|member| member.session)
        .collect();
    move |event, _, cx| {
        desk.update(cx, |desk, cx| match event.modifiers().secondary(cx) {
            true => desk.open_beside(session, cx),
            false => desk.open_in_turn(session, &others, cx),
        });
    }
}

impl Language {
    /// The tile of an agent, and what it runs with in its own words: its model and how hard that
    /// thinks.
    pub(super) fn runs_on(
        self,
        choice: &AgentChoice,
        people: &People,
    ) -> (Option<AgentTile>, String) {
        let profile = people.profile(&choice.agent);
        let (model, selection) = people.runs(choice);
        let name = match (&selection.model, model) {
            (Some(_), Some(model)) => &model.name,
            (Some(id), None) => id,
            (None, _) => profile.map_or(&choice.agent.0, |profile| &profile.name),
        };
        let effort = model.and_then(|model| Effort::of(model, &selection));
        let effort = effort.map(|effort| effort.word.to_string());
        let words = joined([name.clone()].into_iter().chain(effort));
        (profile.map(|profile| profile.tile), words)
    }
}
