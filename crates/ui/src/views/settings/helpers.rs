//! Who does the small writing jobs.

use std::rc::Rc;

use gpui_kit::{component::StyledExt as _, prelude::*, *};
use mia_domain::{AgentChoice, ModelSpec, PermissionMode, ProviderId, Selection};
use mia_models::{Helper, Model, Provider, Runner, Settings};

use super::{
    page::{group, page},
    setup::Setup,
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, Language, TextSize as _,
    bot::{self, below_agent},
    button, choice, form, long_choice, model_choice, pt, spoken,
    window::{
        desk::{Desk, Spot},
        words::joined,
    },
};

pub fn open(desk: &Entity<Desk>, setup: &Entity<Setup>, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        cx.observe(setup, |_, _, cx| cx.notify()).detach();
        let agents = desk.read(cx).agents().clone();
        cx.observe(&agents, |_, _, cx| cx.notify()).detach();
        Helpers {
            desk: desk.clone(),
            setup: setup.clone(),
            undecided: Vec::new(),
        }
    })
    .into()
}

struct Helpers {
    desk: Entity<Desk>,
    setup: Entity<Setup>,
    /// Those that a model is to do, though the user has yet to say which one.
    undecided: Vec<Helper>,
}

/// Who can do a job.
#[derive(Clone, Copy, PartialEq)]
enum Who {
    Nobody,
    Agent,
    Model,
}

impl Who {
    const ALL: [Self; 3] = [Self::Nobody, Self::Agent, Self::Model];
}

impl Helpers {
    fn set(&mut self, helper: Helper, runner: Runner, cx: &mut Context<Self>) {
        self.undecided.retain(|it| *it != helper);
        (self.setup).update(cx, |setup, cx| setup.set_runner(helper, runner, cx));
        cx.notify();
    }

    fn choose(&mut self, helper: Helper, who: Who, cx: &mut Context<Self>) {
        match who {
            Who::Nobody => self.set(helper, Runner::Rule, cx),
            Who::Agent => self.set(helper, Runner::Agent(None), cx),
            Who::Model => {
                self.undecided.push(helper);
                cx.notify();
            }
        }
    }

    fn line(
        &self,
        helper: Helper,
        l: Language,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> FormLine {
        let (name, about) = l.helper(helper);
        let runner = self.setup.read(cx).runner(helper);
        let who = match &runner {
            Runner::Model { .. } => Who::Model,
            _ if self.undecided.contains(&helper) => Who::Model,
            Runner::Agent(_) => Who::Agent,
            Runner::Rule => Who::Nobody,
        };
        let this = cx.entity();
        let whom = choice(
            "who",
            Who::ALL.map(|who| l.who(who)),
            who as usize,
            move |nth, _, cx| this.update(cx, |page, cx| page.choose(helper, Who::ALL[nth], cx)),
            cx,
        );
        let control = div().v_flex().items_end().w_full().gap(pt(6.)).child(whom);
        let line = |control: Div| FormLine::new(name, control).hint(about);
        match (who, &runner) {
            (Who::Agent, Runner::Agent(chosen)) => {
                let (agent, gone) = self.agent(helper, chosen.as_ref(), l, window, cx);
                let line = line(control.child(agent)).problem(gone);
                // The choice of a model needs more room.
                return match chosen {
                    None => line.small(),
                    Some(_) => line,
                };
            }
            (Who::Model, _) => {}
            _ => return line(control).small(),
        }

        let offers = offers(self.setup.read(cx).settings());
        let chosen = offers.iter().find_map(|offer| offer.selection_of(&runner));
        let is_gone = chosen.is_none() && matches!(runner, Runner::Model { .. });
        let gone = is_gone.then(|| l.chosen_model_was_removed());
        if offers.is_empty() {
            let desk = self.desk.clone();
            let add = button("add", l.add_a_model_first()).on_click(move |_, _, cx| {
                desk.update(cx, |desk, cx| desk.open_settings(Spot::Models, cx));
            });
            return line(control.child(add)).problem(gone);
        }
        let specs: Vec<_> = offers.iter().map(|offer| offer.spec.clone()).collect();
        let this = cx.entity().downgrade();
        let set = move |chosen: Selection, _: &mut Window, cx: &mut App| {
            let mut offers = offers.iter();
            if let Some(offer) = offers.find(|it| Some(&it.spec.id) == chosen.model.as_ref()) {
                let runner = Runner::Model {
                    provider: offer.provider,
                    model: offer.model.clone(),
                    options: chosen.options,
                };
                this.update(cx, |page, cx| page.set(helper, runner, cx))
                    .ok();
            }
        };
        let chosen = chosen.unwrap_or_default();
        let id = ("model", helper as usize);
        let model = model_choice(id, &specs, &chosen, set, window, cx);
        line(control.child(model)).problem(gone)
    }

    /// Which agent does a job, and with which model. Only one that has Chat can.
    fn agent(
        &self,
        helper: Helper,
        chosen: Option<&AgentChoice>,
        l: Language,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Div, Option<&'static str>) {
        let profiles = self.desk.read(cx).agents().read(cx).profiles().iter();
        let profiles: Vec<_> = profiles.filter(|it| it.chat.is_some()).cloned().collect();
        let profile = chosen.and_then(|it| profiles.iter().find(|known| known.id == it.agent));
        let known: Vec<_> = std::iter::once(None)
            .chain(profiles.iter().map(|it| Some(it.id.clone())))
            .collect();
        let names = profiles.iter().map(|it| it.name.clone().into());
        let names: Vec<SharedString> = std::iter::once(l.default_agent().into())
            .chain(names)
            .collect();
        let nth = known
            .iter()
            .position(|it| it.as_ref() == chosen.map(|it| &it.agent));
        let shown = nth.map_or(l.choose_an_agent().into(), |nth| names[nth].clone());
        let page = cx.entity();
        let agent = long_choice(
            "agent",
            shown,
            names,
            nth,
            move |nth, _, cx| {
                let chosen = known[nth].clone().map(|agent| AgentChoice {
                    agent,
                    selection: Selection::default(),
                });
                page.update(cx, |page, cx| page.set(helper, Runner::Agent(chosen), cx));
            },
            cx,
        );
        let model = chosen.zip(profile).map(|(chosen, profile)| {
            let setup = bot::Setup {
                agent: chosen.clone(),
                mode: None,
                permission: PermissionMode::default(),
            };
            let page = cx.entity();
            let set = move |setup: bot::Setup, _: &mut Window, cx: &mut App| {
                let runner = Runner::Agent(Some(setup.agent));
                page.update(cx, |page, cx| page.set(helper, runner, cx));
            };
            let id = ("agent-model", helper as usize);
            below_agent(id, &self.desk, &setup, profile, Rc::new(set), window, cx)
        });
        let gone = nth.is_none().then(|| l.chosen_agent_was_removed());
        let control = div()
            .v_flex()
            .items_end()
            .w_full()
            .gap(pt(6.))
            .child(agent)
            .children(model);
        (control, gone)
    }
}

/// A model that can do a job. In its description, the names tell it from those of other
/// providers.
struct Offer {
    provider: ProviderId,
    model: String,
    spec: ModelSpec,
}

fn offers(settings: &Settings) -> Vec<Offer> {
    let of_provider = |provider: &'_ Provider| {
        let offer = |model: &Model| Offer {
            provider: provider.id,
            model: model.id.clone(),
            spec: ModelSpec {
                id: format!("{}/{}", provider.name, model.id),
                name: joined([&model.name, &provider.name]),
                ..model.spec()
            },
        };
        provider.models.iter().map(offer).collect::<Vec<_>>()
    };
    settings.providers.iter().flat_map(of_provider).collect()
}

impl Offer {
    /// What was chosen, if it is this model.
    fn selection_of(&self, runner: &Runner) -> Option<Selection> {
        match runner {
            Runner::Model {
                provider,
                model,
                options,
            } if (*provider, model) == (self.provider, &self.model) => Some(Selection {
                model: Some(self.spec.id.clone()),
                options: options.clone(),
            }),
            _ => None,
        }
    }
}

impl Render for Helpers {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let mut lines = |helpers: [Helper; 2]| {
            let lines = helpers.map(|helper| self.line(helper, l, window, cx));
            form(lines, cx)
        };
        let of_work = lines([Helper::Title, Helper::RunSummary]);
        let of_changes = lines([Helper::CommitMessage, Helper::PullRequest]);
        let failing = spoken(l.when_a_helper_fails()).list();
        page(l.helpers(), l.about_helpers())
            .above([failing.text_color(cx.palette().faint)])
            .left([group(l.texts_about_work(), of_work)])
            .right([group(l.texts_about_changes(), of_changes)])
    }
}

impl Language {
    fn who(self, who: Who) -> &'static str {
        match who {
            Who::Nobody => self.off(),
            Who::Agent => self.an_agent(),
            Who::Model => self.a_model(),
        }
    }

    /// What a helper is called, and what it does.
    pub(super) fn helper(self, helper: Helper) -> (&'static str, &'static str) {
        match helper {
            Helper::Title => (self.titles(), self.about_session_titles()),
            Helper::CommitMessage => (self.commit_messages(), self.about_commit_messages()),
            Helper::PullRequest => (self.pull_requests(), self.about_pull_request_texts()),
            Helper::RunSummary => (self.run_summaries(), self.about_run_summaries()),
        }
    }
}
