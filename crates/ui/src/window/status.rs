//! The line below the open sessions: where the current one works, with which agent and how
//! freely, and what waits for it.

use gpui_kit::{
    component::{
        StyledExt as _,
        button::Button,
        menu::{DropdownMenu as _, PopupMenuItem},
        popover::Popover,
        tooltip::Tooltip,
    },
    prelude::*,
    *,
};
use mia_domain::{
    Context as Fill, Mode, ModelSpec, OptionKind, OptionValue, PermissionMode, Refused, Selection,
    Session, SessionCommand, SessionId, SessionState,
};

use super::{desk::Desk, words::joined};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Filled, Icon, Language, TextSize as _, button, chip,
    closeup::Change, filled_button, height, model_control, pt, spoken,
};

/// From here on it matters how full the agent's context is, because soon it has to sum up what
/// was said.
const FULL: f32 = 0.8;

pub struct Status {
    desk: Entity<Desk>,
    /// The current session, with what is known of its agent's context.
    session: Option<(SessionId, Subscription)>,
    fill: Option<Fill>,
    /// What the user is choosing for the current session. It is sent once they are done.
    choosing: Option<Selection>,
}

impl Status {
    pub fn new(desk: &Entity<Desk>, cx: &mut Context<Self>) -> Self {
        let agents = desk.read(cx).agents().clone();
        cx.observe(&agents, |_, _, cx| cx.notify()).detach();
        cx.observe(desk, |status, _, cx| {
            status.follow(cx);
            cx.notify();
        })
        .detach();
        let mut status = Self {
            desk: desk.clone(),
            session: None,
            fill: None,
            choosing: None,
        };
        status.follow(cx);
        status
    }

    /// Looks at the session that is the current one now.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let current = self.desk.read(cx).current().map(|session| session.id);
        if self.session.as_ref().map(|(session, _)| *session) == current {
            return;
        }
        self.choosing = None;
        self.session = current.map(|session| {
            let closeup = (self.desk).update(cx, |desk, cx| desk.closeup(session, cx));
            self.fill = closeup.read(cx).live().context.clone();
            // An agent at work has news a hundred times a second, and hardly ever about this.
            let news = cx.subscribe(&closeup, |status, closeup, _: &Change, cx| {
                let fill = &closeup.read(cx).live().context;
                if status.fill != *fill {
                    status.fill.clone_from(fill);
                    cx.notify();
                }
            });
            (session, news)
        });
    }

    /// The models of the session's agent, as soon as they are known.
    fn models(
        &self,
        session: &Session,
        cx: &mut Context<Self>,
    ) -> Option<Result<Vec<ModelSpec>, Refused>> {
        let agents = self.desk.read(cx).agents().clone();
        agents.update(cx, |agents, cx| {
            agents.models(&session.agent.agent, cx).cloned()
        })
    }

    /// The agent and what the user has chosen for it, in the agent's own words.
    fn agent(&self, session: &Session, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = cx.language();
        let choice = &session.agent;
        let agents = self.desk.read(cx).agents().read(cx);
        let name = match agents.profile(&choice.agent) {
            Some(profile) => profile.name.clone(),
            None => choice.agent.0.clone(),
        };
        let models = self.models(session, cx).and_then(Result::ok);
        let in_use = self.fill.as_ref().map(|fill| &fill.model);
        let chosen = words_of(&choice.selection, in_use, &models.unwrap_or_default());
        let shown = joined(std::iter::once(name).chain(chosen));
        let trigger = chip("agent", shown.clone(), cx)
            .icon(Icon::Agent.regular())
            .accessibility_label(format!("{}: {shown}", l.pick("Model", "模型")))
            .max_w_full();
        let status = cx.entity();
        let session = session.clone();
        let content = {
            let (status, session) = (status.clone(), session.clone());
            move |_: &mut _, window: &mut Window, cx: &mut Context<_>| {
                status.update(cx, |status, cx| status.choice(&session, window, cx))
            }
        };
        Popover::new(ElementId::Uuid(session.id.into()))
            .anchor(Anchor::BottomLeft)
            .trigger(trigger)
            .on_open_change(move |open, _, cx| {
                status.update(cx, |status, cx| match open {
                    true => status.begin_choosing(&session, cx),
                    false => status.end_choosing(&session, cx),
                });
            })
            .content(content)
    }

    fn begin_choosing(&mut self, session: &Session, cx: &mut Context<Self>) {
        self.choosing = Some(session.agent.selection.clone());
        cx.notify();
    }

    fn end_choosing(&mut self, session: &Session, cx: &mut Context<Self>) {
        let chosen = self.choosing.take();
        if let Some(selection) = chosen.filter(|it| *it != session.agent.selection) {
            self.change(session, selection, session.permission, cx);
        }
        cx.notify();
    }

    fn change(
        &self,
        session: &Session,
        selection: Selection,
        permission: PermissionMode,
        cx: &mut Context<Self>,
    ) {
        let change = SessionCommand::Change {
            session: session.id,
            selection,
            permission,
        };
        self.desk.update(cx, |desk, cx| desk.send(change, cx));
    }

    /// What there is to choose from, as soon as the agent has said that.
    fn choice(
        &mut self,
        session: &Session,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let l = cx.language();
        let p = cx.palette();
        let quiet = |words: SharedString| spoken(words).list().text_color(p.soft);
        let content = match (self.models(session, cx), &self.choosing) {
            (Some(Ok(models)), Some(chosen)) => {
                let on_change = cx.listener(|status, chosen: &Selection, _, cx| {
                    status.choosing = Some(chosen.clone());
                    cx.notify();
                });
                let on_change = move |chosen, window: &mut Window, cx: &mut App| {
                    on_change(&chosen, window, cx);
                };
                model_control("model", &models, chosen, on_change, window, cx).into_any_element()
            }
            (Some(Err(refused)), _) => {
                let agents = self.desk.read(cx).agents().clone();
                let again =
                    button("again", l.pick("Try again", "再试一次")).on_click(move |_, _, cx| {
                        agents.update(cx, |agents, cx| agents.look_again(cx))
                    });
                div()
                    .v_flex()
                    .items_start()
                    .gap(pt(6.))
                    .child(quiet(l.no_models(&refused).into()))
                    .child(again)
                    .into_any_element()
            }
            _ => quiet(
                l.pick(
                    "Asking the agent for its models…",
                    "正在问 agent 有哪些模型…",
                )
                .into(),
            )
            .into_any_element(),
        };
        let restarts = (session.mode == Mode::Terminal && session.state.has_program()).then(|| {
            let words = l.pick(
                "The agent starts again with this as soon as it is idle. The conversation stays.",
                "agent 空闲后会带着新的选择重新启动，对话会保留。",
            );
            quiet(words.into()).label()
        });
        div()
            .v_flex()
            .w(pt(264.))
            .gap(pt(8.))
            .child(content)
            .children(restarts)
    }

    /// What the agent may do without asking. Full access stands out, because nothing holds the
    /// agent back then.
    fn permission(&self, session: &Session, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = cx.language();
        let chosen = session.permission;
        let agents = self.desk.read(cx).agents().read(cx);
        let known = agents.profile(&session.agent.agent);
        let offered = known.and_then(|agent| agent.capabilities(session.mode));
        let offered = offered.map_or(vec![chosen], |it| it.permissions.clone());
        let trigger = chip("permission", l.permission(chosen), cx)
            .icon(Icon::Permission.regular())
            .accessibility_label(format!(
                "{}: {}",
                l.pick("Permission", "权限"),
                l.permission(chosen)
            ));
        let trigger: Button = match chosen {
            PermissionMode::FullAccess => {
                let p = cx.palette();
                let inverted = Filled {
                    ground: p.ink,
                    hover: p.soft,
                    pressed: p.soft,
                    on: p.pane,
                };
                filled_button(trigger, inverted, cx)
            }
            _ => trigger,
        };
        let status = cx.entity();
        let session = session.clone();
        trigger.dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, _| {
            offered.iter().fold(menu, |menu, &permission| {
                let (status, session) = (status.clone(), session.clone());
                let item = PopupMenuItem::element(move |_, cx| {
                    div()
                        .v_flex()
                        .py(pt(4.))
                        .child(l.permission(permission))
                        .child(
                            div()
                                .label()
                                .text_color(cx.palette().faint)
                                .child(l.what_it_allows(permission)),
                        )
                });
                menu.item(
                    item.accessibility_label(l.permission(permission))
                        .checked(permission == chosen)
                        .on_click(move |_, _, cx| {
                            if permission != chosen {
                                status.update(cx, |status, cx| {
                                    let selection = session.agent.selection.clone();
                                    status.change(&session, selection, permission, cx);
                                });
                            }
                        }),
                )
            })
        })
    }

    /// How much room is left in the agent's context: a thin bar, and words once it gets tight.
    fn fill(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let l = cx.language();
        let p = cx.palette();
        let Fill {
            model,
            used,
            window,
        } = self.fill.clone()?;
        let window = window.filter(|window| *window > 0)?;
        let share = (used as f32 / window as f32).min(1.);
        let is_tight = share >= FULL;
        let words = l.full(share);
        let details = joined([
            words.clone(),
            format!("{} / {}", l.tokens(used), l.tokens(window)),
            model,
        ]);
        Some(
            div()
                .id("fill")
                .role(Role::Meter)
                .aria_label(details.clone())
                .test_support()
                .h_flex()
                .flex_none()
                .gap(pt(6.))
                .tooltip(move |window, cx| Tooltip::new(details.clone()).build(window, cx))
                .children(is_tight.then(|| div().text_color(p.ink).child(words)))
                .child(
                    div().w(pt(28.)).h(pt(4.)).rounded_full().bg(p.track).child(
                        div()
                            .h_full()
                            .rounded_full()
                            .w(relative(share))
                            .bg(if is_tight { p.ink } else { p.faint }),
                    ),
                ),
        )
    }
}

impl Render for Status {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let p = cx.palette();
        let Some(session) = self.desk.read(cx).current().cloned() else {
            return div().into_any_element();
        };
        let workbench = self.desk.read(cx).workbench().clone();
        let part = || div().h_flex().h(pt(28.)).px(pt(6.)).gap(pt(6.));
        let place = |icon: Icon, text: SharedString| {
            let icon = icon.regular().flex_none();
            part()
                .max_w(pt(216.))
                .child(icon.text_color(p.faint))
                .child(spoken(text).truncate())
        };
        let project = session.project.and_then(|id| workbench.project(id));
        let project = project.map(|it| place(Icon::Projects, it.name.clone().into()));
        let branch = session.worktree.as_ref();
        let branch = branch.map(|it| place(Icon::Branch, it.branch.clone().into()));
        let mail = workbench.waiting_mail(&session);
        let mail = (mail > 0).then(|| place(Icon::Mail, l.waiting_mail(mail, &session.state)));
        div()
            .id("status")
            .h_flex()
            .flex_none()
            .h(height::ROW)
            .pl(pt(6.))
            .pr(pt(6.))
            .gap(pt(4.))
            .border_t_1()
            .border_color(p.line)
            .label()
            .text_color(p.soft)
            .child(div().min_w_0().child(self.agent(&session, cx)))
            .child(div().flex_none().child(self.permission(&session, cx)))
            .child(
                // What has no room wraps out of sight, whole. The first one can do that only if it
                // is not really the first.
                div()
                    .flex()
                    .flex_wrap()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_hidden()
                    .child(div().h(pt(28.)))
                    .children(project.map(|it| it.flex_none()))
                    .children(branch.map(|it| it.flex_none())),
            )
            .children(mail.map(|mail| mail.min_w_0()))
            .children(self.fill(cx).map(|fill| part().flex_none().child(fill)))
            .into_any_element()
    }
}

/// What is chosen, by the names that the agent gives it where they are known. Where the choice is
/// left to the agent, the model `in_use` is what it has chosen.
fn words_of(selection: &Selection, in_use: Option<&String>, models: &[ModelSpec]) -> Vec<String> {
    let id = selection.model.as_ref().or(in_use);
    let model = models.iter().find(|model| Some(&model.id) == id);
    let name = model.map_or(id, |model| Some(&model.name));
    let specs = model.and_then(|model| model.options.as_deref());
    let specs = specs.unwrap_or_default();
    let options = selection.options.iter().filter_map(|(id, value)| {
        let spec = specs.iter().find(|spec| spec.id == *id);
        match (value, spec.map(|spec| (&spec.label, &spec.kind))) {
            (OptionValue::Text(value), Some((_, OptionKind::Choice(choices)))) => {
                let choice = choices.iter().find(|choice| choice.value == *value);
                Some(choice.map_or(value, |choice| &choice.label))
            }
            (OptionValue::Text(value), _) => Some(value),
            (OptionValue::Switch(true), Some((label, _))) => Some(label),
            // The rest says nothing without its name, and is seldom changed.
            _ => None,
        }
    });
    name.into_iter().chain(options).cloned().collect()
}

impl Language {
    fn full(self, share: f32) -> String {
        let percent = (share * 100.).round();
        match self {
            Self::English => format!("Context {percent}% full"),
            Self::Chinese => format!("上下文用了 {percent}%"),
        }
    }

    fn waiting_mail(self, count: usize, state: &SessionState) -> SharedString {
        let turn = *state == SessionState::Working;
        match self {
            Self::Chinese if turn => format!("{count} 条消息等这一回合结束"),
            Self::Chinese => format!("{count} 条消息在等"),
            Self::English => {
                let messages = match count {
                    1 => "1 message waits".into(),
                    _ => format!("{count} messages wait"),
                };
                match turn {
                    true => format!("{messages} for this turn to end"),
                    false => messages,
                }
            }
        }
        .into()
    }
}
