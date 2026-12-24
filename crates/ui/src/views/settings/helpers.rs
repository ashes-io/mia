//! Who does the small writing jobs.

use std::rc::Rc;

use gpui_kit::{component::StyledExt as _, prelude::*, *};
use mia_domain::{AgentChoice, ModelSpec, PermissionMode, ProviderId, Selection};
use mia_models::{Helper, Model, Provider, Runner, Settings};

use super::{head, setup::Setup};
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
        let control = div()
            .v_flex()
            .items_start()
            .w_full()
            .gap(pt(6.))
            .child(whom);
        let line = |control: Div| FormLine::new(name, control).hint(about);
        match (who, &runner) {
            (Who::Agent, Runner::Agent(chosen)) => {
                let (agent, gone) = self.agent(helper, chosen.as_ref(), l, window, cx);
                return line(control.child(agent)).problem(gone);
            }
            (Who::Model, _) => {}
            _ => return line(control),
        }

        let offers = offers(self.setup.read(cx).settings());
        let chosen = offers.iter().find_map(|offer| offer.selection_of(&runner));
        let is_gone = chosen.is_none() && matches!(runner, Runner::Model { .. });
        let gone = is_gone.then(|| {
            l.pick(
                "The model chosen here has been removed. Choose another one.",
                "这里选的模型已经移除，请另选一个。",
            )
        });
        if offers.is_empty() {
            let desk = self.desk.clone();
            let add = button("add", l.pick("Add a model first", "先添加一个模型")).on_click(
                move |_, _, cx| {
                    desk.update(cx, |desk, cx| desk.open_settings(Spot::Models, cx));
                },
            );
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
        let names: Vec<SharedString> =
            std::iter::once(l.pick("Default agent", "默认 agent").into())
                .chain(names)
                .collect();
        let nth = known
            .iter()
            .position(|it| it.as_ref() == chosen.map(|it| &it.agent));
        let shown = nth.map_or(l.pick("Choose an agent", "选择 agent").into(), |nth| {
            names[nth].clone()
        });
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
        let gone = nth.is_none().then(|| {
            l.pick(
                "The agent chosen here has been removed. Choose another one.",
                "这里选的 agent 已经移除，请另选一个。",
            )
        });
        let control = div()
            .v_flex()
            .items_start()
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
                name: joined([&model.name, &provider.name]).into(),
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
        let lines = Helper::ALL.map(|helper| self.line(helper, l, window, cx));
        div()
            .v_flex()
            .gap(pt(12.))
            .child(head(
                l.pick("Helpers", "代写"),
                l.pick(
                    "Who writes the small texts around your work. An agent uses its own sign-in, \
                     a model one of your providers.",
                    "谁来写工作中的那些小段文字。agent 用它自己的登录，模型用你的服务商。",
                ),
                cx,
            ))
            .child(form(lines, cx))
            .child(
                spoken(l.pick(
                    "If the agent or the model fails, mia goes on without it and tries again \
                     later.",
                    "如果 agent 或模型失败，mia 会先跳过，稍后再试。",
                ))
                .list()
                .text_color(cx.palette().faint),
            )
    }
}

impl Language {
    fn who(self, who: Who) -> &'static str {
        match who {
            Who::Nobody => self.pick("Off", "关"),
            Who::Agent => self.pick("An agent", "agent"),
            Who::Model => self.pick("A model", "模型"),
        }
    }

    /// What a helper is called, and what it does.
    pub(super) fn helper(self, helper: Helper) -> (&'static str, &'static str) {
        match helper {
            Helper::Title => (
                self.pick("Titles", "标题"),
                self.pick(
                    "Names a session. When off, the first line of your message is its title.",
                    "给会话起名。关闭时用你第一条消息的首行。",
                ),
            ),
            Helper::CommitMessage => (
                self.pick("Commit messages", "提交说明"),
                self.pick(
                    "Written from the changes when you ask for one. When off, you write them.",
                    "在你需要时根据改动来写。关闭时由你自己写。",
                ),
            ),
            Helper::PullRequest => (
                self.pick("Pull requests", "拉取请求"),
                self.pick(
                    "Title and text, written when you ask for them. When off, you write them.",
                    "标题和正文，在你需要时写。关闭时由你自己写。",
                ),
            ),
            Helper::RunSummary => (
                self.pick("Run summaries", "运行摘要"),
                self.pick(
                    "What came of an automation's run. When off, the first line of the reply.",
                    "自动化一次运行的结果。关闭时用回复的首行。",
                ),
            ),
        }
    }
}
