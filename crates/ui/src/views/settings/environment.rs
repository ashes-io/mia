//! The environment variables of an agent. The values of some are secrets.

use gpui_kit::{
    assets::IconName,
    component::{
        Disableable as _, StyledExt as _,
        input::{InputContentType, InputEvent, InputState},
    },
    prelude::*,
    *,
};
use mia_domain::{AgentId, Variable};
use mia_keyring::{KeyringError, Secret};

use super::{agents, well, words::Problem};
use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, Language, TextSize as _, button, form,
    icon_button, spoken, switch, text_field, thread::on_a_thread, window::desk::Desk,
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
    Keyring(KeyringError),
    /// It is gone from the settings, but this was in the way of deleting its value.
    LeftBehind(KeyringError),
}

impl Environment {
    pub fn new(
        agent: AgentId,
        desk: &Entity<Desk>,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx| {
            let value_name = cx.language().pick("Value", "值");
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
        let secret = Secret::variable(&self.agent, &name);
        self.storing = Some(cx.spawn_in(window, async move |this, cx| {
            let stored = on_a_thread(move || secret.store(&value)).await;
            this.update_in(cx, |this, window, cx| {
                this.storing = None;
                match stored {
                    Some(Ok(())) => this.added(name, Variable::Secret, window, cx),
                    Some(Err(error)) => this.trouble = Some(Trouble::Keyring(error)),
                    None => {}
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
        for field in [&self.name, &self.value] {
            field.update(cx, |field, cx| field.set_value("", window, cx));
        }
        cx.notify();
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
            return;
        }
        let secret = Secret::variable(&self.agent, name);
        cx.spawn(async move |this, cx| {
            if let Some(Err(error)) = on_a_thread(move || secret.delete()).await {
                this.update(cx, |this, cx| {
                    this.trouble = Some(Trouble::LeftBehind(error));
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    /// A variable that there is, and the button that removes it.
    fn known(&self, name: String, variable: Variable, cx: &mut Context<Self>) -> FormLine {
        let l = cx.language();
        let value = match variable {
            Variable::Text(text) => div().min_w_0().truncate().child(spoken(text).code()),
            Variable::Secret => well(l.pick("In the system keyring", "在系统密钥环里"), cx),
        };
        let remove = {
            let name = name.clone();
            icon_button("remove", IconName::X, l.remove(&name))
                .on_click(cx.listener(move |this, _, _, cx| this.remove(&name, cx)))
        };
        let control = div()
            .h_flex()
            .w_full()
            .gap(px(8.))
            .child(value.flex_1())
            .child(remove);
        FormLine::new(name, control)
    }

    /// Where the user adds another one.
    fn another(&self, cx: &mut Context<Self>) -> FormLine {
        let l = cx.language();
        let value = text_field(&self.value, l.pick("Value", "值"), cx).code();
        let value = match self.is_secret {
            true => value.content_type(InputContentType::Password),
            false => value,
        };
        let name = text_field(&self.name, l.pick("Variable", "变量名"), cx).code();
        let fields = div()
            .flex()
            .flex_wrap()
            .w_full()
            .gap(px(8.))
            .child(div().flex_basis(px(140.)).flex_grow(1.).child(name))
            .child(div().flex_basis(px(180.)).flex_grow(2.).child(value));

        let secret = l.pick("Keep the value secret", "值要保密");
        let toggle = switch("secret", secret, self.is_secret).on_click(cx.listener(
            |this, on: &bool, window, cx| {
                this.is_secret = *on;
                this.value
                    .update(cx, |value, cx| value.set_masked(*on, window, cx));
                cx.notify();
            },
        ));
        let add = button("add", l.pick("Add", "添加"))
            .accessibility_label(l.pick("Add the variable", "添加变量"))
            .disabled(self.storing.is_some())
            .on_click(cx.listener(|this, _, window, cx| this.add(window, cx)));
        let how = div()
            .h_flex()
            .gap(px(8.))
            .child(toggle)
            .child(div().list().child(secret))
            .child(div().flex_1())
            .child(add);
        let about = match self.is_secret {
            true => l.pick(
                "The value goes to the system keyring and is never shown again.",
                "值会存进系统密钥环，之后不再显示。",
            ),
            false => l.pick(
                "mia keeps the value in its own files, where others may read it.",
                "值会存在 mia 自己的文件里，别人可能读到。",
            ),
        };
        let control = div()
            .v_flex()
            .w_full()
            .gap(px(8.))
            .child(fields)
            .child(how)
            .child(spoken(about).label().text_color(cx.palette().faint));
        let trouble = self.trouble.as_ref();
        FormLine::new(l.pick("Another variable", "再加一个变量"), control)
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
        match (self, trouble) {
            (_, Trouble::Value(problem)) => return self.complaint(problem),
            (Self::English, Trouble::Keyring(error)) => {
                format!("The keyring did not take it: {error}")
            }
            (Self::Chinese, Trouble::Keyring(error)) => format!("没能存进密钥环：{error}"),
            (Self::English, Trouble::LeftBehind(error)) => {
                format!("Its value is still in the keyring: {error}")
            }
            (Self::Chinese, Trouble::LeftBehind(error)) => {
                format!("它的值还留在密钥环里：{error}")
            }
        }
        .into()
    }
}
