use std::rc::Rc;

use gpui_kit::{
    component::{
        StyledExt as _,
        button::Button,
        input::Textarea,
        menu::{DropdownMenu as _, PopupMenuItem},
        popover::Popover,
    },
    prelude::*,
    *,
};
use mia_domain::{
    BotId, Formation, Hurdle, KeptWorkflow, MissionId, NeedsApproval, ProjectCommand, Proposal,
    ProposalCommand, Space, Team, TeamRow, TeamSettings, Terms, Who, WishedMission, Words,
};
use uuid::Uuid;

use super::{BriefForm, LineUp, MissionBounds, Wanted, formation_choice};
use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, Icon, Language, LiveLines, LiveText,
    Measures as _, Surfaces as _, TextSize as _,
    bot::Paper,
    button, icon_button, long_choice, main_button, note, problem_note, pt, radius, rows,
    small_button, small_heading, spoken,
    team::{People, change_teams, teams},
    text_field,
    views::{open_keep_workflow_dialog, settings::Problem},
    window::desk::Desk,
};

/// A mission before it begins, for the user to look through, change and begin. What they have
/// changed stays with the desk until then.
pub struct ProposalCard {
    desk: Entity<Desk>,
    id: MissionId,
    space: Space,
    bot: BotId,
    /// As the user wants them. What has fields of its own here is older in this.
    terms: Terms,
    title: Entity<LiveText<Problem>>,
    done_means: Entity<LiveLines<Problem>>,
    brief: Option<Entity<BriefForm>>,
    script: Option<Entity<Paper>>,
    kept_workflows: Vec<KeptWorkflow>,
    bounds: Entity<MissionBounds>,
    rewords_goal: bool,
    /// The user has tried to begin, so they are told what is missing.
    has_tried: bool,
    /// How many points it is wide, once it has been drawn.
    width: f32,
}

impl ProposalCard {
    pub fn new(
        proposal: &Proposal,
        desk: &Entity<Desk>,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        let Wanted {
            title,
            done_means,
            terms,
        } = desk.read(cx).wanted(proposal);
        cx.new(|cx| {
            cx.observe(desk, |_, _, cx| cx.notify()).detach();
            let agents = desk.read(cx).agents().clone();
            cx.observe(&agents, |_, _, cx| cx.notify()).detach();
            let is_there = |text: &str, _: &mut App| match text {
                "" => Err(Problem::Missing),
                _ => Ok(()),
            };
            let title = LiveText::new(title, "", is_there, window, cx);
            cx.observe(&title, |card: &mut Self, _, cx| card.changed(cx))
                .detach();
            let done_means =
                LiveLines::with_lines(done_means, "", 2..=8, |_, _| Ok(()), window, cx);
            cx.observe(&done_means, |card, _, cx| card.changed(cx))
                .detach();
            let brief = (terms.brief.as_ref()).map(|brief| BriefForm::new(brief, window, cx));
            if let Some(brief) = &brief {
                cx.observe(brief, |card, _, cx| card.changed(cx)).detach();
            }
            let name = cx.language().script();
            let script = terms.script.clone();
            let script = script.map(|script| cx.new(|cx| Paper::script(name, script, cx)));
            if let Some(script) = &script {
                cx.observe(script, |card, _, cx| card.changed(cx)).detach();
            }
            let keep = {
                let this = cx.weak_entity();
                move |limits: &_, cx: &mut App| {
                    let set = |card: &mut Self, cx: &mut Context<Self>| {
                        card.terms.limits.clone_from(limits);
                        card.changed(cx);
                    };
                    this.update(cx, set).ok();
                }
            };
            let mut card = Self {
                desk: desk.clone(),
                id: proposal.id,
                space: proposal.space,
                bot: proposal.space.bot,
                bounds: MissionBounds::new(terms.limits.clone(), keep, window, cx),
                terms,
                title,
                done_means,
                brief,
                script,
                kept_workflows: Vec::new(),
                rewords_goal: false,
                has_tried: false,
                width: 640.,
            };
            card.reload_workflows(cx);
            card
        })
    }

    fn reload_workflows(&mut self, cx: &mut Context<Self>) {
        let host = self.desk.read(cx).host().clone();
        let fetched = host.workflows(self.space, cx);
        cx.spawn(async move |this, cx| {
            if let Ok(list) = fetched.await {
                this.update(cx, |card, cx| {
                    card.kept_workflows = list;
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    fn wanted(&self, cx: &App) -> Wanted {
        let brief = self.brief.as_ref().map(|brief| brief.read(cx).brief(cx));
        let script = self.script.as_ref().map(|script| script.read(cx).text(cx));
        Wanted {
            title: self.title.read(cx).input().read(cx).value().trim().into(),
            done_means: self.done_means.read(cx).input().read(cx).value().into(),
            terms: Terms {
                brief,
                script: script.map(Into::into),
                ..self.terms.clone()
            },
        }
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        let wanted = self.wanted(cx);
        self.desk
            .update(cx, |desk, cx| desk.set_wanted(self.id, wanted, cx));
        cx.notify();
    }

    /// What the user has to agree to before the mission begins.
    fn needs(&self) -> Option<NeedsApproval> {
        self.terms.formation.arrangement().needs_approval
    }

    /// The same, if nobody has written it yet.
    fn lacks(&self) -> Option<NeedsApproval> {
        self.needs().filter(|needed| match needed {
            NeedsApproval::Brief => self.brief.is_none(),
            NeedsApproval::Script => self.script.is_none(),
        })
    }

    fn begin(&mut self, cx: &mut Context<Self>) {
        self.has_tried = true;
        let is_named = self.title.update(cx, LiveText::insist);
        self.rewords_goal |= !is_named;
        let brief = self.brief.as_ref();
        let brief = brief.filter(|_| self.needs() == Some(NeedsApproval::Brief));
        let is_complete = brief.is_none_or(|brief| brief.update(cx, BriefForm::insist));
        if is_named && is_complete && !self.script_is_empty(cx) {
            let command = self.wanted(cx).begin(self.id);
            self.desk.update(cx, |desk, cx| desk.send(command, cx));
        }
        cx.notify();
    }

    fn script_is_empty(&self, cx: &App) -> bool {
        let script = self.script.as_ref();
        let script = script.filter(|_| self.needs() == Some(NeedsApproval::Script));
        script.is_some_and(|script| script.read(cx).text(cx).trim().is_empty())
    }

    /// Gives it up. If the bot makes another one, that is as arranged here and waits as well.
    fn dismiss(&self, cx: &mut Context<Self>) {
        let words = Words {
            wish: Some(WishedMission {
                formation: self.terms.formation,
                team: self.terms.team.as_ref().map(|team| team.id),
            }),
            ..Words::default()
        };
        let command = ProposalCommand::Dismiss {
            proposal: self.id,
            words,
        };
        self.desk.update(cx, |desk, cx| desk.send(command, cx));
    }

    fn set_formation(&mut self, formation: Formation, cx: &mut Context<Self>) {
        self.terms.formation = formation;
        self.changed(cx);
    }

    fn set_row(&mut self, row: TeamRow, cx: &mut Context<Self>) {
        let nothing_set_up = || Team {
            id: Uuid::now_v7().into(),
            name: String::new(),
            rows: Vec::new(),
        };
        let team = self.terms.team.get_or_insert_with(nothing_set_up);
        team.set_row(row);
        self.changed(cx);
    }

    /// The goal, and how one can tell that it is reached.
    fn goal(&self, l: Language, cx: &mut Context<Self>) -> Div {
        let title = self.title.read(cx);
        let done_means = self.done_means.read(cx).input();
        if self.rewords_goal {
            let problem = title.problem().map(|problem| l.complaint(problem));
            let title = text_field(title.input(), l.goal(), cx);
            let done_means = Textarea::new(done_means).aria_label(l.reached_when());
            let lines = [
                FormLine::new(l.goal(), title).problem(problem),
                FormLine::new(l.reached_when(), done_means),
            ];
            return rows(lines, cx);
        }
        let done_means = done_means.read(cx).value();
        let words = div()
            .v_flex()
            .flex_1()
            .min_w_0()
            .gap(pt(2.))
            .child(spoken(title.input().read(cx).value()))
            .children((!done_means.is_empty()).then(|| {
                let done_means = spoken(done_means).second();
                done_means.text_color(cx.palette().soft)
            }));
        let reword = icon_button("reword", Icon::Edit.regular(), l.change_the_goal());
        let reword = reword.on_click(cx.listener(|card, _, _, cx| {
            card.rewords_goal = true;
            cx.notify();
        }));
        div().flex().gap(pt(8.)).child(words).child(reword)
    }

    /// What the user agrees to when they begin the mission, to read or to write in.
    fn to_approve(&self, l: Language, cx: &mut Context<Self>) -> Option<AnyElement> {
        match self.needs()? {
            NeedsApproval::Brief => Some(self.brief.clone()?.into_any_element()),
            NeedsApproval::Script => Some(self.script(l, cx)?.into_any_element()),
        }
    }

    fn script(&self, l: Language, cx: &mut Context<Self>) -> Option<Div> {
        let script = self.script.as_ref()?;
        let load = (!self.kept_workflows.is_empty()).then(|| {
            let workflows = self.kept_workflows.clone();
            let this = cx.weak_entity();
            let paper = script.clone();
            small_button("load-workflow", l.load_kept_workflow()).dropdown_menu(
                move |menu, _, _| {
                    workflows.iter().fold(menu, |menu, entry| {
                        let (this, paper, next_script) =
                            (this.clone(), paper.clone(), entry.script.clone());
                        menu.item(PopupMenuItem::new(entry.name.clone()).on_click(
                            move |_, _, cx| {
                                paper
                                    .update(cx, |paper, cx| paper.replace(next_script.clone(), cx));
                                this.update(cx, |card, cx| card.changed(cx)).ok();
                            },
                        ))
                    })
                },
            )
        });
        let keep = {
            let desk = self.desk.clone();
            let space = self.space;
            let paper = script.clone();
            let this = cx.weak_entity();
            small_button("keep-workflow", l.keep_as_workflow()).on_click(move |_, window, cx| {
                let current_script = paper.read(cx).text(cx).to_string();
                let this = this.clone();
                let on_saved: Rc<dyn Fn(&mut App)> = Rc::new(move |cx| {
                    this.update(cx, |card, cx| card.reload_workflows(cx)).ok();
                });
                open_keep_workflow_dialog(
                    desk.clone(),
                    space,
                    current_script,
                    on_saved,
                    window,
                    cx,
                );
            })
        };
        let write = write_button(script.read(cx).is_edited(), l).on_click(cx.listener(
            |card, _, window, cx| {
                let Some(script) = &card.script else { return };
                script.update(cx, |script, cx| match script.is_edited() {
                    true => script.read(cx),
                    false => script.edit(window, cx),
                });
            },
        ));
        let actions = div()
            .h_flex()
            .flex_wrap()
            .gap(pt(6.))
            .children(load)
            .child(keep)
            .child(write);
        let is_missing = self.has_tried && self.script_is_empty(cx);
        let content = div()
            .v_flex()
            .gap(pt(6.))
            .child(
                div()
                    .id("script")
                    .max_h(pt(320.))
                    .overflow_y_scroll()
                    .rounded(radius::CONTROL)
                    .child(script.clone()),
            )
            .children(is_missing.then(|| problem_note(l.complaint(&Problem::Missing), cx)));
        Some(section(
            l.script(),
            Some(actions.into_any_element()),
            content,
        ))
    }

    fn team(&self, l: Language, cx: &mut Context<Self>) -> Option<Div> {
        let desk = self.desk.clone();
        let bot = desk.read(cx).workbench().bot(self.bot)?.clone();
        let team = self.terms.team.as_ref();
        let named = team.into_iter().flat_map(|team| &team.rows);
        let named = named.flat_map(|row| &row.entries).map(|it| it.who.clone());
        let named: Vec<_> = named.chain([Who::Bot(bot.id)]).collect();
        let people = Rc::new(People::of(&desk, &named, cx));
        let line_up = LineUp {
            bot: &bot,
            formation: self.terms.formation,
            team,
            own: &self.terms.duties,
        };
        let this = cx.weak_entity();
        let set = move |row, _: &mut Window, cx: &mut App| {
            this.update(cx, |card, cx| card.set_row(row, cx)).ok();
        };
        let table = line_up.table(&desk, &people, set, cx);
        Some(section(l.team(), self.which_team(l, cx), table))
    }

    /// Another team can be taken, and what was changed in this one can be kept.
    fn which_team(&self, l: Language, cx: &mut Context<Self>) -> Option<AnyElement> {
        let all = teams(&self.desk, cx).teams;
        if all.is_empty() {
            self.terms.team.as_ref()?;
            let default_name = l.first_team_name();
            let save = small_button("save-team", l.save_as_a_team()).on_click(cx.listener(
                move |card, _, _, cx| {
                    let Some(mut team) = card.terms.team.clone() else {
                        return;
                    };
                    if team.name.trim().is_empty() {
                        team.name = default_name.to_owned();
                    }
                    card.terms.team = Some(team.clone());
                    change_teams(&card.desk, move |settings| settings.add(team), cx);
                    card.changed(cx);
                },
            ));
            return Some(save.into_any_element());
        }
        let nth = |team: &Team| all.iter().position(|it| it.id == team.id);
        let chosen = self.terms.team.as_ref().and_then(nth);
        let is_changed = chosen.is_some_and(|nth| Some(&all[nth]) != self.terms.team.as_ref());
        let keep = is_changed.then(|| {
            small_button("keep", l.keep_in_the_team()).on_click(cx.listener(|card, _, _, cx| {
                let Some(team) = card.terms.team.clone() else {
                    return;
                };
                let keep = |teams: &mut TeamSettings| {
                    if let Some(it) = teams.teams.iter_mut().find(|it| it.id == team.id) {
                        *it = team;
                    }
                };
                change_teams(&card.desk, keep, cx);
            }))
        });
        let names: Vec<SharedString> = all.iter().map(|it| it.name.clone().into()).collect();
        let shown = chosen.map_or_else(|| l.no_team().into(), |nth| names[nth].clone());
        let this = cx.weak_entity();
        let take = move |nth: usize, _: &mut Window, cx: &mut App| {
            let team = all[nth].clone();
            let take = |card: &mut Self, cx: &mut Context<Self>| {
                card.terms.team = Some(team);
                card.changed(cx);
            };
            this.update(cx, take).ok();
        };
        let choice = long_choice("team", shown, names, chosen, take, cx);
        let row = div().h_flex().gap(pt(6.)).children(keep).child(choice);
        Some(row.into_any_element())
    }

    /// What only the user can mend before it can begin.
    fn hurdle(&self, l: Language, cx: &mut Context<Self>) -> Option<Div> {
        let workbench = self.desk.read(cx).workbench();
        let proposal = workbench.proposal(self.id)?;
        let hurdle = workbench.hurdle_of(proposal)?;
        let project = proposal.space.project;
        let trust = project.filter(|_| hurdle == Hurdle::NotTrusted);
        let trust = trust.map(|project| {
            small_button("trust", l.trust_project()).on_click(cx.listener(move |card, _, _, cx| {
                let trusted = true;
                let trust = ProjectCommand::Trust { project, trusted };
                card.desk.update(cx, |desk, cx| desk.send(trust, cx));
            }))
        });
        let words = l.before_it_can_begin(&l.hurdle(&hurdle));
        let words = div().min_w_0().child(note(Icon::Warning, words, cx));
        Some(
            div()
                .h_flex()
                .flex_wrap()
                .gap(pt(8.))
                .child(words)
                .children(trust),
        )
    }

    /// How far it may go, and the buttons that begin it or give it up.
    fn foot(&self, l: Language, cx: &mut Context<Self>) -> Div {
        let limits = l.row(&l.mission_limits(&self.terms.limits));
        let bounds = self.bounds.clone();
        let trigger = button("limits", limits.clone())
            .icon(Icon::Limits.regular())
            .accessibility_label(l.limits_are(&limits));
        let limits = Popover::new("limits")
            .trigger(trigger)
            .content(move |_, _, cx| {
                let width = cx.pixels(pt(360.));
                div().w(width).child(bounds.clone())
            });
        let dismiss = button("dismiss", l.dismiss_the_proposal())
            .on_click(cx.listener(|card, _, _, cx| card.dismiss(cx)));
        let begin = match self.lacks() {
            None => main_button("begin", l.begin_the_mission())
                .icon(Icon::Play.filled())
                .on_click(cx.listener(|card, _, _, cx| card.begin(cx))),
            Some(missing) => main_button("ask", l.have_it_written(missing))
                .on_click(cx.listener(|card, _, _, cx| card.dismiss(cx))),
        };
        div()
            .h_flex()
            .flex_wrap()
            .gap(pt(6.))
            .child(limits)
            .child(div().flex_1())
            .child(dismiss)
            .child(begin)
    }

    /// Finds out how wide it is, which is known only once it has been drawn.
    fn mind_the_width(
        &self,
        cx: &Context<Self>,
    ) -> impl Fn(Vec<Bounds<Pixels>>, &mut Window, &mut App) + 'static + use<> {
        let (card, known) = (cx.weak_entity(), self.width);
        move |parts, window, cx| {
            let Some(width) = parts.first().map(|part| cx.points(part.size.width)) else {
                return;
            };
            if columns(width) == columns(known) {
                return;
            }
            let card = card.clone();
            window.defer(cx, move |_, cx| {
                let learn = |card: &mut Self, cx: &mut Context<Self>| {
                    card.width = width;
                    cx.notify();
                };
                card.update(cx, learn).ok();
            });
        }
    }
}

/// So many formations fit side by side.
fn columns(width: f32) -> u16 {
    match width {
        ..360. => 1,
        360. ..600. => 2,
        _ => 4,
    }
}

/// A part of the card under its name, with what can be done about it at the right.
pub(super) fn section(
    name: &'static str,
    action: Option<AnyElement>,
    content: impl IntoElement,
) -> Div {
    let head = div()
        .h_flex()
        .min_h(pt(26.))
        .px(pt(2.))
        .child(div().flex_1().child(small_heading(name)))
        .children(action);
    div().v_flex().gap(pt(6.)).child(head).child(content)
}

/// Goes from reading something to writing in it, and back.
pub(super) fn write_button(is_open: bool, l: Language) -> Button {
    let name = match is_open {
        true => l.done_writing(),
        false => l.change_the_text(),
    };
    small_button("write", name)
}

impl Render for ProposalCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let workbench = self.desk.read(cx).workbench();
        let bot = workbench.bot(self.bot).map(|bot| l.bot(bot));
        let this = cx.weak_entity();
        let choose = move |formation, _: &mut Window, cx: &mut App| {
            this.update(cx, |card, cx| card.set_formation(formation, cx))
                .ok();
        };
        let formations = formation_choice(
            &bot.unwrap_or_default(),
            self.terms.formation,
            columns(self.width),
            choose,
            cx,
        );
        div()
            .on_children_prepainted(self.mind_the_width(cx))
            .id("proposal")
            .role(Role::Group)
            .aria_label(l.new_mission())
            .test_support()
            .v_flex()
            .w_full()
            .gap(pt(14.))
            .px(pt(16.))
            .py(pt(14.))
            .card(cx)
            .child(
                div()
                    .v_flex()
                    .gap(pt(4.))
                    .child(small_heading(l.new_mission()))
                    .child(self.goal(l, cx)),
            )
            .child(formations)
            .children(self.to_approve(l, cx))
            .children(self.team(l, cx))
            .children(self.hurdle(l, cx))
            .child(self.foot(l, cx))
    }
}

impl Language {
    fn have_it_written(self, what: NeedsApproval) -> &'static str {
        match what {
            NeedsApproval::Brief => self.have_the_brief_written(),
            NeedsApproval::Script => self.have_the_script_written(),
        }
    }
}
