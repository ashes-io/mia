//! One model: what it is called, what it can do, and the options it takes.

use gpui_kit::{
    assets::IconName,
    component::{
        Icon, StyledExt as _,
        button::ButtonVariants as _,
        menu::{DropdownMenu as _, PopupMenuItem},
    },
    prelude::*,
    *,
};
use mia_domain::{OptionKind, OptionSpec, OptionValue, ProviderId};
use mia_models::{Capabilities, Field, Model, ModelOption, Prompt, Provider, presets};

use super::{
    ask_once, head, live_line,
    option::OptionForm,
    request::request_view,
    setup::Setup,
    trial::trial,
    way_back,
    words::{Problem, read_tokens},
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, Language, LiveText, TextSize as _, button,
    choice, form, form_name, icon_button, main_button, option_control,
    window::{
        desk::{Desk, Spot},
        words::joined,
    },
};

pub fn open(
    (provider, nth): (ProviderId, usize),
    desk: &Entity<Desk>,
    setup: &Entity<Setup>,
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let known = setup.read(cx).model(provider, nth);
    let (_, model) = known.expect("a page is opened for a model that is there");
    let model = model.clone();
    let page = cx.new(|cx| {
        let this = cx.entity().downgrade();
        let mut field = |text: String, placeholder: &'static str, use_text: UseText| {
            let this = this.clone();
            let use_text = move |text: &str, cx: &mut App| {
                let used = this.update(cx, |page, cx| use_text(page, text, cx));
                used.unwrap_or(Ok(()))
            };
            let field = LiveText::new(text, placeholder, use_text, window, cx);
            cx.observe(&field, |_, _, cx| cx.notify()).detach();
            field
        };
        let tokens = |tokens: Option<u64>| tokens.map(|it| it.to_string()).unwrap_or_default();
        let page = ModelPage {
            provider,
            nth,
            desk: desk.clone(),
            setup: setup.clone(),
            name: field(model.name, "GPT-5.2", ModelPage::use_name),
            id: field(model.id, "gpt-5.2", ModelPage::use_id),
            context: field(
                tokens(model.context_window),
                "200000",
                ModelPage::use_context,
            ),
            output: field(tokens(model.output_limit), "64000", ModelPage::use_output),
            option: None,
        };
        cx.observe(setup, |_, _, cx| cx.notify()).detach();
        page
    });
    page.into()
}

struct ModelPage {
    provider: ProviderId,
    /// Which of the provider's models it is.
    nth: usize,
    desk: Entity<Desk>,
    setup: Entity<Setup>,
    name: Entity<LiveText<Problem>>,
    id: Entity<LiveText<Problem>>,
    context: Entity<LiveText<Problem>>,
    output: Entity<LiveText<Problem>>,
    /// The option that is being worked on. The new one has no number.
    option: Option<(Option<usize>, Entity<OptionForm>)>,
}

type UseText = fn(&mut ModelPage, &str, &mut Context<ModelPage>) -> Result<(), Problem>;

/// What mia can know about a model: how to say it, and where it is kept.
type Ability = (
    &'static str,
    &'static str,
    fn(&mut Capabilities) -> &mut Option<bool>,
);

const ABILITIES: [Ability; 3] = [
    ("Reads images", "看图", |it| &mut it.images),
    ("Calls tools", "调用工具", |it| &mut it.tools),
    ("Reasons before it answers", "先思考再回答", |it| {
        &mut it.reasoning
    }),
];

const KNOWN: [Option<bool>; 3] = [None, Some(true), Some(false)];

impl ModelPage {
    fn change(&self, change: impl FnOnce(&mut Model), cx: &mut App) {
        self.setup.update(cx, |setup, cx| {
            setup.change_model(self.provider, self.nth, change, cx);
        });
    }

    fn use_name(&mut self, name: &str, cx: &mut Context<Self>) -> Result<(), Problem> {
        if name.is_empty() {
            return Err(Problem::Missing);
        }
        self.change(|model| model.name = name.into(), cx);
        Ok(())
    }

    fn use_id(&mut self, id: &str, cx: &mut Context<Self>) -> Result<(), Problem> {
        if id.is_empty() {
            return Err(Problem::Missing);
        }
        let known = self.setup.read(cx).model(self.provider, self.nth);
        let mut models = known
            .iter()
            .flat_map(|(provider, _)| &provider.models)
            .enumerate();
        if models.any(|(nth, model)| nth != self.nth && model.id == id) {
            return Err(Problem::Taken);
        }
        self.change(|model| model.id = id.into(), cx);
        Ok(())
    }

    fn use_context(&mut self, tokens: &str, cx: &mut Context<Self>) -> Result<(), Problem> {
        let tokens = read_tokens(tokens)?;
        self.change(|model| model.context_window = tokens, cx);
        Ok(())
    }

    fn use_output(&mut self, tokens: &str, cx: &mut Context<Self>) -> Result<(), Problem> {
        let tokens = read_tokens(tokens)?;
        self.change(|model| model.output_limit = tokens, cx);
        Ok(())
    }

    fn edit(&mut self, nth: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let is_open = |(open, _): &(Option<usize>, _)| *open == nth;
        if self.option.take_if(|option| is_open(option)).is_none() {
            let form = OptionForm::new(&self.setup, (self.provider, self.nth), nth, window, cx);
            cx.observe(&form, |_, _, cx| cx.notify()).detach();
            self.option = Some((nth, form));
        }
        cx.notify();
    }

    fn remove_option(&mut self, nth: usize, cx: &mut Context<Self>) {
        // The forms go by the number of their option.
        self.option = None;
        self.change(
            |model| {
                if nth < model.options.len() {
                    model.options.remove(nth);
                }
            },
            cx,
        );
    }

    fn about(&self, model: &Model, l: Language, cx: &mut Context<Self>) -> impl IntoElement {
        let abilities = ABILITIES.map(|(english, chinese, ability)| {
            let known = *ability(&mut model.capabilities.clone());
            let this = cx.entity();
            let options = [
                l.pick("Unknown", "未知"),
                l.pick("Yes", "能"),
                l.pick("No", "不能"),
            ];
            let name = l.pick(english, chinese);
            let choice = choice(
                "ability",
                options,
                KNOWN.iter().position(|it| *it == known).unwrap_or_default(),
                move |nth, _, cx| {
                    let change = |model: &mut Model| *ability(&mut model.capabilities) = KNOWN[nth];
                    this.update(cx, |page, cx| page.change(change, cx));
                },
                cx,
            );
            FormLine::new(name, choice)
        });
        let id = l.pick("Id", "ID");
        let tokens = l.pick(
            "In tokens, such as 200000 or 200K.",
            "以 token 计，比如 200000 或 200K。",
        );
        let trouble = |field: Field| {
            let error = self
                .setup
                .read(cx)
                .trouble_of_model(self.provider, self.nth, &field);
            error.map(|error| l.call_error(error))
        };
        let lines = [
            live_line(l.pick("Name", "名称"), &self.name, l, cx),
            live_line(id, &self.id, l, cx)
                .hint(l.pick("The provider's own name for it.", "服务商用的名字。"))
                .or_problem(trouble(Field::Model)),
            live_line(l.pick("Context window", "上下文窗口"), &self.context, l, cx).hint(tokens),
            live_line(l.pick("Output limit", "输出上限"), &self.output, l, cx)
                .hint(tokens)
                .or_problem(trouble(Field::OutputLimit)),
        ];
        form(lines.into_iter().chain(abilities), cx)
    }

    fn option_line(
        &self,
        nth: usize,
        option: &ModelOption,
        l: Language,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let spec = &option.spec;
        let is_open = matches!(&self.option, Some((Some(open), _)) if *open == nth);
        let edit = icon_button("edit", IconName::Pencil, l.edit(&spec.label))
            .aria_expanded(is_open)
            .on_click(cx.listener(move |page, _, window, cx| page.edit(Some(nth), window, cx)));
        let remove = {
            let (this, label) = (cx.entity(), spec.label.clone());
            icon_button("remove", IconName::X, l.remove_named(&spec.label)).on_click(
                move |_, window, cx| {
                    let this = this.clone();
                    ask_once(
                        l.remove_option_question(&label),
                        l.pick(
                            "Its values and its piece of JSON are lost.",
                            "它的取值和那段 JSON 会丢失。",
                        ),
                        l.remove(&label),
                        move |_, cx| this.update(cx, |page, cx| page.remove_option(nth, cx)),
                        window,
                        cx,
                    );
                },
            )
        };
        let this = cx.entity().downgrade();
        let set = move |value: Option<OptionValue>, _: &mut Window, cx: &mut App| {
            this.update(cx, |page, cx| {
                let set = |model: &mut Model| {
                    if let Some(option) = model.options.get_mut(nth) {
                        option.spec.default = value;
                    }
                };
                page.change(set, cx);
            })
            .ok();
        };
        // Its own default would be shown as what applies without one.
        let shown = OptionSpec {
            default: None,
            ..spec.clone()
        };
        let default = option_control(
            ElementId::named_usize("default", nth),
            &shown,
            spec.default.as_ref(),
            set,
            window,
            cx,
        );
        let control = div()
            .flex()
            .w_full()
            .gap(px(4.))
            .child(div().flex_1().min_w_0().child(default))
            .child(edit)
            .child(remove);
        let field = Field::Option(spec.id.clone());
        let trouble = self
            .setup
            .read(cx)
            .trouble_of_model(self.provider, self.nth, &field);
        FormLine::new(spec.label.clone(), control)
            .hint(l.values(&spec.kind))
            .problem(trouble.map(|error| l.call_error(error)))
    }

    fn options(
        &self,
        model: &Model,
        l: Language,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut lines = Vec::new();
        for (nth, option) in model.options.iter().enumerate() {
            match &self.option {
                Some((Some(open), form)) if *open == nth => {
                    lines.push(self.opened(form, option.spec.label.clone().into(), l, cx));
                }
                _ => lines.push(
                    div()
                        .id(("option", nth))
                        .child(self.option_line(nth, option, l, window, cx))
                        .into_any_element(),
                ),
            }
        }
        if let Some((None, form)) = &self.option {
            lines.push(self.opened(form, l.pick("New option", "新选项").into(), l, cx));
        }
        div()
            .v_flex()
            .gap(px(10.))
            .when(!lines.is_empty(), |options| options.child(form(lines, cx)))
            .child(div().flex().child(self.add_menu(model, l, cx)))
    }

    /// The form for an option, in the place of its line.
    fn opened(
        &self,
        form: &Entity<OptionForm>,
        title: SharedString,
        l: Language,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_new = matches!(self.option, Some((None, _)));
        let close = |name| {
            button("close", name).on_click(cx.listener(|page, _, _, cx| {
                page.option = None;
                cx.notify();
            }))
        };
        let buttons = match is_new {
            false => vec![close(l.pick("Done", "完成"))],
            true => {
                let (this, form) = (cx.entity(), form.clone());
                let add = main_button("add", l.pick("Add the option", "添加这个选项")).on_click(
                    move |_, _, cx| {
                        if OptionForm::add(&form, cx) {
                            this.update(cx, |page, _| page.option = None);
                        }
                    },
                );
                vec![add, close(l.pick("Cancel", "取消"))]
            }
        };
        div()
            .id("open-option")
            .v_flex()
            .gap(px(10.))
            .p(px(14.))
            .bg(cx.palette().canvas.alpha(0.6))
            .child(div().name().font_weight(FontWeight::MEDIUM).child(title))
            .child(form.clone())
            .child(div().flex().gap(px(8.)).children(buttons))
            .into_any_element()
    }

    /// Offers the options mia knows for such a model, and one it does not know.
    fn add_menu(&self, model: &Model, l: Language, cx: &mut Context<Self>) -> impl IntoElement {
        let known = self.setup.read(cx).model(self.provider, self.nth);
        let known = known.map(|(provider, _)| suggestions(provider, model));
        let known = known.unwrap_or_default();
        let this = cx.entity();
        button("add-option", l.pick("Add an option", "添加选项"))
            .child(
                Icon::new(IconName::ChevronDown)
                    .size(px(14.))
                    .text_color(cx.palette().faint),
            )
            .dropdown_menu(move |menu, _, _| {
                let menu = known.iter().fold(menu, |menu, (name, option)| {
                    let (this, option) = (this.clone(), option.clone());
                    let item = PopupMenuItem::new(name.clone());
                    menu.item(item.on_click(move |_, _, cx| {
                        let option = option.clone();
                        this.update(cx, |page, cx| {
                            page.change(|model| model.options.push(option), cx);
                        });
                    }))
                });
                let menu = if known.is_empty() {
                    menu
                } else {
                    menu.separator()
                };
                let this = this.clone();
                let other = l.pick("One that mia does not know…", "mia 不认识的选项…");
                menu.item(PopupMenuItem::new(other).on_click(move |_, window, cx| {
                    this.update(cx, |page, cx| page.edit(None, window, cx));
                }))
            })
    }
}

/// The options mia knows for models of this provider that `model` does not have yet, by name.
fn suggestions(provider: &Provider, model: &Model) -> Vec<(SharedString, ModelOption)> {
    let mut presets = presets();
    presets.retain(|preset| preset.protocol == provider.protocol);
    if let Some(same) = presets
        .iter()
        .position(|it| it.base_url == provider.base_url)
    {
        presets = vec![presets.swap_remove(same)];
    }
    let several = presets.len() > 1;
    let mut found = Vec::new();
    for preset in presets {
        for option in preset.options {
            if model
                .options
                .iter()
                .any(|known| known.spec.id == option.spec.id)
            {
                continue;
            }
            // Servers that speak the same protocol may still want the same thing elsewhere.
            let name = match several {
                true => joined([option.spec.label.as_str(), preset.name]),
                false => option.spec.label.clone().into(),
            };
            found.push((name, option));
        }
    }
    found
}

impl Render for ModelPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let Some((provider, model)) = self.setup.read(cx).model(self.provider, self.nth) else {
            return div().into_any_element();
        };
        let (provider, model) = (provider.clone(), model.clone());
        let to_provider = {
            let desk = self.desk.clone();
            let id = provider.id;
            button("provider", l.look_at(&provider.name))
                .ghost()
                .on_click(move |_, _, cx| {
                    desk.update(cx, |desk, cx| desk.open_settings(Spot::Provider(id), cx));
                })
        };
        // What is wrong with the provider has to be put right on its page.
        let trouble = self
            .setup
            .read(cx)
            .trouble_of_provider(provider.id)
            .map(|_| to_provider);
        let request = provider.request(&model, &Default::default(), &l.example_prompt());
        let request = request
            .ok()
            .filter(|_| self.option.is_none())
            .map(|request| {
                div()
                    .v_flex()
                    .gap(px(10.))
                    .child(form_name(
                        l.pick("What mia sends", "mia 发送的内容"),
                        Some(l.pick(
                            "With the defaults of its options, and without the headers.",
                            "按各选项的默认值，不含请求头。",
                        )),
                        cx,
                    ))
                    .child(request_view(&request, None, cx))
            });
        let remove = {
            let (desk, setup, at) = (
                self.desk.clone(),
                self.setup.clone(),
                (provider.id, self.nth),
            );
            let name = model.name.clone();
            button("remove", l.remove_named(&name)).on_click(move |_, window, cx| {
                let (desk, setup) = (desk.clone(), setup.clone());
                ask_once(
                    l.remove_question(&name),
                    l.pick(
                        "Its limits and options are lost. Nothing changes at the provider itself.",
                        "它的上限和选项会丢失。服务商那边不会有任何变化。",
                    ),
                    l.remove(&name),
                    move |_, cx| {
                        setup.update(cx, |setup, cx| setup.remove_model(at.0, at.1, cx));
                        desk.update(cx, |desk, cx| desk.open_settings(Spot::Provider(at.0), cx));
                    },
                    window,
                    cx,
                );
            })
        };
        let options = l.pick("Options", "选项");
        let about_options = l.pick(
            "What can be chosen each time this model is asked, with the value that applies \
             otherwise.",
            "每次使用这个模型时可以选择的内容，以及不选时采用的值。",
        );
        div()
            .v_flex()
            .gap(px(14.))
            .child(way_back(
                Spot::Provider(provider.id),
                provider.name.clone(),
                &self.desk,
                cx,
            ))
            .child(head(
                model.name.clone(),
                l.pick(
                    "What mia knows about this model. Models differ, so all of it can be changed.",
                    "mia 对这个模型的了解。各个模型不一样，所以都可以改。",
                ),
                cx,
            ))
            .child(
                trial(
                    provider.id,
                    self.nth,
                    l.pick("Test", "测试"),
                    &self.setup,
                    |test| test.primary(),
                    cx,
                )
                .children(trouble),
            )
            .child(self.about(&model, l, cx))
            .child(form_name(options, Some(about_options), cx))
            .child(self.options(&model, l, window, cx))
            .children(request)
            .child(div().flex().pt(px(10.)).child(remove))
            .into_any_element()
    }
}

impl Language {
    /// Stands for whatever a model is asked.
    pub(super) fn example_prompt(self) -> Prompt<'static> {
        Prompt {
            instructions: "",
            input: self.pick("The question", "要问的内容"),
        }
    }

    pub(super) fn look_at(self, provider: &str) -> SharedString {
        match self {
            Self::English => format!("Look at {provider}"),
            Self::Chinese => format!("去看 {provider}"),
        }
        .into()
    }

    fn edit(self, option: &str) -> SharedString {
        match self {
            Self::English => format!("Edit {option}"),
            Self::Chinese => format!("编辑 {option}"),
        }
        .into()
    }

    fn remove_option_question(self, option: &str) -> SharedString {
        match self {
            Self::English => format!("Remove the option {option}?"),
            Self::Chinese => format!("移除选项 {option}？"),
        }
        .into()
    }

    /// Which values an option takes, in short.
    fn values(self, kind: &OptionKind) -> SharedString {
        match kind {
            OptionKind::Choice(choices) => {
                let names: Vec<_> = choices.iter().map(|choice| &*choice.label).collect();
                names.join(self.pick(", ", "、")).into()
            }
            OptionKind::Switch => self.pick("On or off", "开关").into(),
            OptionKind::Number { min, max, step } => match self {
                Self::English => format!("{min} to {max} in steps of {step}"),
                Self::Chinese => format!("{min} 到 {max}，步长 {step}"),
            }
            .into(),
            OptionKind::Text => self.pick("Any text", "任意文字").into(),
        }
    }
}
