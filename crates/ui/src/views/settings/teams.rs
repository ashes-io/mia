//! The teams: who does which duty in a mission.

use std::{iter::successors, rc::Rc};

use gpui_kit::{
    component::{
        Disableable as _, StyledExt as _,
        menu::{DropdownMenu as _, PopupMenuItem},
    },
    prelude::*,
    *,
};
use mia_domain::{Bot, CustomDuty, Duty, Manner, Team, TeamId, TeamRow, TeamSettings, Who};
use uuid::Uuid;

use super::{ask_once, page::page, words::Problem};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Icon, LiveText, Measures as _, STRONG, TextSize as _,
    agent_tile,
    bot::create_default_team,
    button, choice_card, empty_state, form, height, icon_button, main_button,
    mission::missions,
    picture_button, portrait, problem_note, pt, small_button, switch, tag,
    team::{People, change_teams, duty_tag, entries, teams},
    text_field,
    views::beside_each_other,
    window::desk::{Desk, Spot},
};

pub fn open(desk: &Entity<Desk>, cx: &mut App) -> AnyView {
    let agents = desk.read(cx).agents().clone();
    cx.new(|cx| {
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        cx.observe(&agents, |_, _, cx| cx.notify()).detach();
        Teams {
            desk: desk.clone(),
            open: None,
            name: None,
        }
    })
    .into()
}

struct Teams {
    desk: Entity<Desk>,
    /// The one whose table is shown. `None` shows the usual one.
    open: Option<TeamId>,
    /// The field for the name of a team.
    name: Option<(TeamId, Entity<LiveText<Problem>>)>,
}

/// Changes one team, if it is still there.
fn change_one(desk: &Entity<Desk>, id: TeamId, change_it: impl FnOnce(&mut Team), cx: &mut App) {
    let change_it = |teams: &mut TeamSettings| {
        if let Some(team) = teams.teams.iter_mut().find(|team| team.id == id) {
            change_it(team);
        }
    };
    change_teams(desk, change_it, cx);
}

impl Teams {
    /// Adds a team and shows it.
    fn add(&mut self, team: Team, cx: &mut Context<Self>) {
        self.open = Some(team.id);
        change_teams(&self.desk, |teams| teams.add(team), cx);
        cx.notify();
    }

    fn add_new(&mut self, cx: &mut Context<Self>) {
        let l = cx.language();
        let names = (1..).map(|number: usize| l.team_number(number));
        let team = Team {
            id: Uuid::now_v7().into(),
            name: self.first_free(names, cx),
            rows: Vec::new(),
        };
        self.add(team, cx);
    }

    fn first_free(&self, mut names: impl Iterator<Item = String>, cx: &App) -> String {
        let known = teams(&self.desk, cx).teams;
        let is_free = |name: &String| known.iter().all(|team| team.name != *name);
        names.find(is_free).expect("there are always more names")
    }

    /// The teams as cards, one of which is open.
    fn cards(
        &self,
        teams: &TeamSettings,
        open: TeamId,
        people: &People,
        cx: &mut Context<Self>,
    ) -> Div {
        let (l, p) = (cx.language(), cx.palette());
        let cards = teams.teams.iter().map(|team| {
            let id = team.id;
            let is_usual = teams.usual == Some(id);
            let users = users(teams, id, &people.bots).count();
            let words = is_usual.then(|| l.the_usual_team());
            let words: Vec<&str> = [&*team.name].into_iter().chain(words).collect();
            let title = div()
                .h_flex()
                .w_full()
                .gap(pt(6.))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .list()
                        .font_weight(STRONG)
                        .child(team.name.clone()),
                )
                .children(is_usual.then(|| tag(l.the_usual_team(), cx)))
                .child(div().flex_1())
                .child(who_is_in(team, people));
            choice_card(ElementId::Uuid(id.into()), l.row(&words), id == open, cx)
                .on_click(cx.listener(move |page, _, _, cx| {
                    page.open = Some(id);
                    cx.notify();
                }))
                .child(title)
                .child(
                    div()
                        .label()
                        .text_color(p.faint)
                        .child(l.used_by_bots(users)),
                )
        });
        beside_each_other(cards, pt(220.), 4)
    }

    /// The name of the open team, who uses it, and what can be done with it.
    fn head(
        &mut self,
        team: &Team,
        teams: &TeamSettings,
        people: &People,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let l = cx.language();
        let id = team.id;
        let name = self.name(team, window, cx).clone();
        let name = name.read(cx);
        let problem = name.problem().map(|problem| l.complaint(problem));
        let field = text_field(name.input(), l.name_of_the_team(), cx);
        let usual = (teams.usual != Some(id)).then(|| {
            let desk = self.desk.clone();
            small_button("make-usual", l.make_it_the_usual_team()).on_click(move |_, _, cx| {
                change_teams(&desk, |teams| teams.make_usual(id), cx);
            })
        });
        let copy = {
            let team = team.clone();
            small_button("copy", l.copy_the_team()).on_click(cx.listener(move |page, _, _, cx| {
                let l = cx.language();
                let further = |name: &String| Some(l.copy_of(name));
                let names = successors(further(&team.name), further);
                let copy = Team {
                    id: Uuid::now_v7().into(),
                    name: page.first_free(names, cx),
                    rows: team.rows.clone(),
                };
                page.add(copy, cx);
            }))
        };
        let remove = {
            let (desk, name) = (self.desk.clone(), team.name.clone());
            small_button("remove", l.remove_named(&name)).on_click(move |_, window, cx| {
                let (desk, name) = (desk.clone(), name.clone());
                let remove = move |_: &mut Window, cx: &mut App| {
                    change_teams(&desk, |teams| teams.remove(id), cx);
                };
                ask_once(
                    move |l| {
                        (
                            l.remove_from_mia(&name),
                            l.what_removing_a_team_does(),
                            l.remove_this(&name),
                        )
                    },
                    remove,
                    window,
                    cx,
                );
            })
        };
        div()
            .v_flex()
            .gap(pt(4.))
            .child(
                div()
                    .h_flex()
                    .flex_wrap()
                    .gap(pt(6.))
                    .child(div().w(pt(220.)).child(field))
                    .child(div().flex_1())
                    .children(self.used_by(id, teams, people, cx))
                    .children(usual)
                    .child(copy)
                    .child(remove),
            )
            .children(problem.map(|problem| problem_note(problem, cx)))
    }

    /// The field for the name of a team, which is another one for every team.
    fn name(
        &mut self,
        team: &Team,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> &Entity<LiveText<Problem>> {
        let id = team.id;
        let of_another = |(field, _): &mut (TeamId, _)| *field != id;
        self.name.take_if(of_another);
        let (_, name) = self.name.get_or_insert_with(|| {
            let desk = self.desk.clone();
            let use_name = move |name: &str, cx: &mut App| {
                if name.is_empty() {
                    return Err(Problem::Missing);
                }
                let known = teams(&desk, cx).teams;
                if known.iter().any(|team| team.name == name && team.id != id) {
                    return Err(Problem::Taken);
                }
                change_one(&desk, id, |team| team.name = name.into(), cx);
                Ok(())
            };
            let name = LiveText::new(team.name.clone(), "", use_name, window, cx);
            cx.observe(&name, |_, _, cx| cx.notify()).detach();
            (id, name)
        });
        name
    }

    /// The bots whose missions use a team, with a way to change that. `None` if there are no bots.
    fn used_by(
        &self,
        id: TeamId,
        teams: &TeamSettings,
        people: &People,
        cx: &App,
    ) -> Option<impl IntoElement + use<>> {
        let (l, p) = (cx.language(), cx.palette());
        if people.bots.is_empty() {
            return None;
        }
        let using: Vec<&Bot> = users(teams, id, &people.bots).collect();
        let names: Vec<_> = using.iter().map(|bot| l.bot(bot)).collect();
        let shown = using
            .iter()
            .take(MOST_PICTURES)
            .map(|bot| portrait(bot.portrait, pt(17.)));
        let words = [l.used_by().to_owned()].into_iter().chain(names);
        let trigger = picture_button("used-by", l.row(&words.collect::<Vec<_>>()))
            .child(div().second().text_color(p.soft).child(l.used_by()))
            .children(shown)
            .child(Icon::Down.regular().size(pt(11.)).text_color(p.faint));
        let (desk, bots) = (self.desk.clone(), people.bots.clone());
        let is_usual = teams.usual == Some(id);
        let using: Vec<_> = using.iter().map(|bot| bot.id).collect();
        Some(
            trigger.dropdown_menu(crate::live_menu(move |menu, l, _, cx| {
                bots.iter()
                    .fold(menu.min_w(cx.pixels(pt(170.))), |menu, bot| {
                        let name = SharedString::from(l.bot(bot));
                        let uses = using.contains(&bot.id);
                        let item = {
                            let (name, picture) = (name.clone(), bot.portrait);
                            PopupMenuItem::element(move |_, _| {
                                let row = div().h_flex().gap(pt(8.));
                                row.child(portrait(picture, pt(17.))).child(name.clone())
                            })
                        };
                        let (desk, bot) = (desk.clone(), bot.id);
                        menu.item(
                            item.accessibility_label(name)
                                .checked(uses)
                                // It can only change over to another team.
                                .disabled(uses && is_usual)
                                .on_click(move |_, _, cx| {
                                    let team = (!uses).then_some(id);
                                    change_teams(&desk, |teams| teams.choose(bot, team), cx);
                                }),
                        )
                    })
            })),
        )
    }

    fn leads_to(&self, spot: Spot) -> impl Fn(&ClickEvent, &mut Window, &mut App) + use<> {
        let desk = self.desk.clone();
        move |_, _, cx| desk.update(cx, |desk, cx| desk.open_settings(spot.clone(), cx))
    }

    /// Who does each duty.
    fn table(&self, team: &Team, own: &[CustomDuty], people: &Rc<People>, cx: &App) -> Div {
        let duties = Duty::OWN.into_iter();
        let duties = duties.chain(own.iter().map(|duty| Duty::Custom(duty.id)));
        form(duties.map(|duty| self.row(team, duty, own, people, cx)), cx)
    }

    fn row(
        &self,
        team: &Team,
        duty: Duty,
        own: &[CustomDuty],
        people: &Rc<People>,
        cx: &App,
    ) -> impl IntoElement + use<> {
        let (l, p) = (cx.language(), cx.palette());
        let row = team.row(&duty).cloned();
        let row = row.unwrap_or_else(|| TeamRow::as_the_bot(duty.clone()));
        let set = {
            let (desk, id) = (self.desk.clone(), team.id);
            Rc::new(move |row: TeamRow, cx: &mut App| {
                change_one(&desk, id, |team| team.set_row(row), cx);
            })
        };
        let what = div()
            .h_flex()
            .flex_none()
            .w(pt(236.))
            .gap(pt(10.))
            .child(div().w(pt(80.)).flex().child(duty_tag(&duty, own, cx)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .second()
                    .text_color(p.faint)
                    .child(l.about_duty(&duty, own)),
            );
        let who = {
            let (set, row) = (set.clone(), row.clone());
            entries(
                &self.desk,
                people,
                &row.entries.clone(),
                move |entries, _, cx| {
                    let row = TeamRow {
                        entries,
                        ..row.clone()
                    };
                    set(row, cx);
                },
                cx,
            )
        };
        let elsewhere = (duty.manner(own) == Manner::Judges).then(|| {
            let name = l.rather_on_another_agent();
            let is_on = row.elsewhere;
            let switch = switch("elsewhere", name, is_on).on_click(move |on, _, cx| {
                let row = TeamRow {
                    elsewhere: *on,
                    ..row.clone()
                };
                set(row, cx);
            });
            div()
                .h_flex()
                .flex_none()
                .gap(pt(8.))
                .child(div().second().text_color(p.soft).child(name))
                .child(switch)
        });
        let name = l.duty(&duty, own);
        let edit = match duty {
            Duty::Custom(id) => {
                let edit = icon_button("edit", Icon::Edit.regular(), l.edit_the_duty(&name));
                Some(edit.on_click(self.leads_to(Spot::Duty(id))))
            }
            _ => None,
        };
        div()
            .id(ElementId::Name(name.clone()))
            .role(Role::Group)
            .aria_label(name)
            .test_support()
            .flex()
            .flex_wrap()
            .items_center()
            .min_h(height::SETTING)
            .gap_x(pt(14.))
            .gap_y(pt(6.))
            .px(pt(12.))
            .py(pt(8.))
            .child(what)
            .child(who.flex_1().min_w(pt(240.)))
            .children(elsewhere)
            .children(edit)
    }
}

/// So many pictures fit on a card. More of them say no more.
const MOST_PICTURES: usize = 6;

/// The bots whose missions use a team.
fn users<'a>(
    teams: &'a TeamSettings,
    id: TeamId,
    bots: &'a [Bot],
) -> impl Iterator<Item = &'a Bot> {
    let uses = move |bot: &&Bot| teams.team(bot.id).is_some_and(|team| team.id == id);
    bots.iter().filter(uses)
}

/// The agents and bots of a team, each once.
fn who_is_in(team: &Team, people: &People) -> Div {
    let mut agents = Vec::new();
    let mut bots = Vec::new();
    for entry in team.rows.iter().flat_map(|row| &row.entries) {
        match &entry.who {
            Who::AsTheBot => {}
            Who::Agent(choice) if !agents.contains(&&choice.agent) => agents.push(&choice.agent),
            Who::Bot(id) if !bots.contains(id) => bots.push(*id),
            Who::Agent(_) | Who::Bot(_) => {}
        }
    }
    let agents = agents.into_iter().filter_map(|id| people.profile(id));
    let agents = agents.map(|profile| agent_tile(profile.tile, pt(14.)).into_any_element());
    let bots = bots.into_iter().filter_map(|id| people.bot(id));
    let bots = bots.map(|bot| portrait(bot.portrait, pt(14.)).into_any_element());
    let pictures = agents.chain(bots).take(MOST_PICTURES);
    div().h_flex().flex_none().gap(pt(3.)).children(pictures)
}

impl Render for Teams {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let teams = teams(&self.desk, cx);
        let create_default = button("create-default-team", l.create_default_team())
            .icon(Icon::Team.regular())
            .disabled(self.desk.read(cx).is_creating_default_team())
            .on_click(cx.listener(|page, _, _, cx| {
                let this = cx.weak_entity();
                create_default_team(
                    &page.desk,
                    Some(Box::new(move |team_id, _, cx| {
                        this.update(cx, |page, cx| {
                            page.open = Some(team_id);
                            cx.notify();
                        })
                        .ok();
                    })),
                    cx,
                );
            }));
        let new = main_button("new-team", l.new_team())
            .on_click(cx.listener(|page, _, _, cx| page.add_new(cx)));
        let page = page(l.teams(), l.about_teams());
        let find = |id: Option<TeamId>| teams.teams.iter().find(|team| Some(team.id) == id);
        let Some(team) = find(self.open).or_else(|| find(teams.usual)) else {
            let none = empty_state(l.no_team_yet(), l.no_team_is_needed(), cx);
            let actions = div()
                .h_flex()
                .flex_wrap()
                .justify_center()
                .gap(pt(8.))
                .pt(pt(12.))
                .child(create_default)
                .child(new);
            return page.above([none.child(actions)]);
        };
        let named = team.rows.iter().flat_map(|row| &row.entries);
        let people = Rc::new(People::of(&self.desk, named.map(|entry| &entry.who), cx));
        let cards = self.cards(&teams, team.id, &people, cx);
        let head = self.head(team, &teams, &people, window, cx);
        let own = missions(&self.desk, cx).duties;
        let table = self.table(team, &own, &people, cx);
        let add = button("add-duty", l.add_a_duty())
            .icon(Icon::Add.regular())
            .on_click(self.leads_to(Spot::NewDuty));
        page.actions([create_default, new.icon(Icon::Add.regular())])
            .above([
                cards,
                div()
                    .v_flex()
                    .items_start()
                    .gap(pt(8.))
                    .child(head.w_full())
                    .child(table)
                    .child(add),
            ])
    }
}
