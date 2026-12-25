//! The environment variables of an agent. The values of some are secrets.

use gpui_kit::{
    component::{
        Disableable as _, StyledExt as _,
        input::{InputContentType, InputEvent, InputState},
    },
    prelude::*,
    *,
};
use mia_domain::{AgentId, Refused, Secret, Variable};

use super::{agents, well, words::Problem};
use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, Icon, Language, TextSize as _, button, form,
    icon_button, pt, spoken, switch, text_field, window::desk::Desk,
};

pub struct Environment {
    desk: Entity<Desk>,
    agent: AgentId,
    /// The variable that the user is about to add.
    name: Entity<InputState>,
    value: Entity<InputState>,
    is_secret: bool,
    trouble: Option<Trouble>,
    storing: Option<Task<()>>,
}

/// Why a variable was not added or removed.
enum Trouble {
    Value(Problem),
    Keyring(Refused),
    /// It is gone from the settings, but this was in the way of deleting its value.
    LeftBehind(Refused),
}

impl Environment {
    pub fn new(
        agent: AgentId,
        desk: &Entity<Desk>,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx| {
            let value_name = cx.language().value();
            let name = cx.new(|cx| InputState::new(window, cx).placeholder("API_KEY"));
            let value = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(value_name)
                    .masked(true)
            });
            for field in [&name, &value] {
                cx.subscribe_in(field, window, |this: &mut Self, _, event, window, cx| {
                    match event {
                        InputEvent::PressEnter { .. } => this.add(window, cx),
                        InputEvent::Change => this.trouble = None,
                        _ => return,
                    }
                    cx.notify();
                })
                .detach();
            }
            cx.observe(desk, |_, _, cx| cx.notify()).detach();
            Self {
                desk: desk.clone(),
                agent,
                name,
                value,
                is_secret: true,
                trouble: None,
                storing: None,
            }
        })
    }

    /// Adds the variable that the user has typed, in the place of any other of its name.
    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().trim().to_owned();
        let value = self.value.read(cx).value().to_string();
        let problem = match () {
            () if !is_name(&name) => Some(Problem::NoVariable),
            () if value.is_empty() => Some(Problem::Missing),
            () => None,
        };
        self.trouble = problem.map(Trouble::Value);
        if self.trouble.is_some() || self.storing.is_some() {
            return cx.notify();
        }
        if !self.is_secret {
            self.remove(&name, cx);
            self.added(name, Variable::Text(value), window, cx);
            return;
        }
        let host = self.desk.read(cx).host().clone();
        let agent = self.agent.clone();
        let secret = Secret::new(value);
        let stored = host.store_variable(&agent, &name, secret, cx);
        self.storing = Some(cx.spawn_in(window, async move |this, cx| {
            let stored = stored.await;
            this.update_in(cx, |this, window, cx| {
                this.storing = None;
                match stored {
                    Ok(()) => this.added(name, Variable::Secret, window, cx),
                    Err(error) => this.trouble = Some(Trouble::Keyring(error)),
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn added(
        &mut self,
        name: String,
        variable: Variable,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        agents::change_one(
            &self.desk,
            &self.agent,
            |preferences| {
                preferences.environment.insert(name, variable);
            },
            cx,
        );
        self.refresh_agent(cx);
        for field in [&self.name, &self.value] {
            field.update(cx, |field, cx| field.set_value("", window, cx));
        }
        cx.notify();
    }

    fn refresh_agent(&self, cx: &mut App) {
        let agents = self.desk.read(cx).agents().clone();
        let agent = self.agent.clone();
        agents.update(cx, |agents, cx| agents.refresh(&agent, cx));
    }

    fn remove(&mut self, name: &str, cx: &mut Context<Self>) {
        self.trouble = None;
        let mut known = None;
        agents::change_one(
            &self.desk,
            &self.agent,
            |preferences| known = preferences.environment.remove(name),
            cx,
        );
        if known != Some(Variable::Secret) {
            self.refresh_agent(cx);
            return;
        }
        let host = self.desk.read(cx).host().clone();
        let delete = host.delete_variable(&self.agent, name, cx);
        cx.spawn(async move |this, cx| {
            let deleted = delete.await;
            this.update(cx, |this, cx| {
                this.refresh_agent(cx);
                if let Err(error) = deleted {
                    this.trouble = Some(Trouble::LeftBehind(error));
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// A variable that there is, and the button that removes it.
    fn known(&self, name: String, variable: Variable, cx: &mut Context<Self>) -> FormLine {
        let l = cx.language();
        let value = match variable {
            Variable::Text(text) => div().min_w_0().truncate().child(spoken(text).code()),
            Variable::Secret => well(l.in_the_system_keyring(), cx),
        };
        let remove = {
            let name = name.clone();
            icon_button("remove", Icon::Close.regular(), l.remove_this(&name))
                .on_click(cx.listener(move |this, _, _, cx| this.remove(&name, cx)))
        };
        let control = div()
            .h_flex()
            .w_full()
            .gap(pt(6.))
            .child(value.flex_1())
            .child(remove);
        FormLine::new(name, control)
    }

    /// Where the user adds another one.
    fn another(&self, cx: &mut Context<Self>) -> FormLine {
        let l = cx.language();
        let value = text_field(&self.value, l.value(), cx).code();
        let value = match self.is_secret {
            true => value.content_type(InputContentType::Password),
            false => value,
        };
        let name = text_field(&self.name, l.variable(), cx).code();
        let fields = div()
            .flex()
            .flex_wrap()
            .w_full()
            .gap(pt(6.))
            .child(div().flex_basis(pt(116.)).flex_grow(1.).child(name))
            .child(div().flex_basis(pt(148.)).flex_grow(2.).child(value));

        let secret = l.keep_the_value_secret();
        let toggle = switch("secret", secret, self.is_secret).on_click(cx.listener(
            |this, on: &bool, window, cx| {
                this.is_secret = *on;
                this.value
                    .update(cx, |value, cx| value.set_masked(*on, window, cx));
                cx.notify();
            },
        ));
        let add = button("add", l.add())
            .accessibility_label(l.add_the_variable())
            .disabled(self.storing.is_some())
            .on_click(cx.listener(|this, _, window, cx| this.add(window, cx)));
        let how = div()
            .h_flex()
            .gap(pt(6.))
            .child(toggle)
            .child(div().list().child(secret))
            .child(div().flex_1())
            .child(add);
        let about = match self.is_secret {
            true => l.value_is_never_shown_again(),
            false => l.value_can_be_read_by_others(),
        };
        let control = div()
            .v_flex()
            .w_full()
            .gap(pt(6.))
            .child(fields)
            .child(how)
            .child(spoken(about).label().text_color(cx.palette().faint));
        let trouble = self.trouble.as_ref();
        FormLine::new(l.another_variable(), control)
            .problem(trouble.map(|trouble| l.trouble_with_variable(trouble)))
    }
}

/// Whether a variable can have this name.
fn is_name(name: &str) -> bool {
    let is_letter = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    !name.is_empty()
        && name.bytes().all(is_letter)
        && !name.starts_with(|first: char| first.is_ascii_digit())
}

impl Render for Environment {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let known = agents::preferences(&self.desk, &self.agent, cx).environment;
        let mut lines: Vec<_> = known
            .into_iter()
            .map(|(name, variable)| self.known(name, variable, cx))
            .collect();
        lines.push(self.another(cx));
        form(lines, cx)
    }
}

impl Language {
    fn trouble_with_variable(self, trouble: &Trouble) -> SharedString {
        let reason = |refused: &Refused| match refused {
            Refused::Keyring(error) => error.0.clone(),
            other => self.refused(other),
        };
        match trouble {
            Trouble::Value(problem) => self.complaint(problem),
            Trouble::Keyring(error) => self.keyring_did_not_take_it(&reason(error)).into(),
            Trouble::LeftBehind(error) => self.value_still_in_the_keyring(&reason(error)).into(),
        }
    }
}
