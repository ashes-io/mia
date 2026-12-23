//! One provider: how mia reaches it.

use std::num::NonZeroU32;

use gpui_kit::{
    assets::IconName,
    component::{
        Icon, IndexPath, StyledExt as _,
        button::ButtonVariants as _,
        select::{SelectEvent, SelectItem, SelectState},
    },
    prelude::*,
    *,
};
use mia_domain::ProviderId;
use mia_models::{Field, KEY, KeySource, Model, Prompt, Protocol, Provider, Proxy, presets};

use super::{
    ask_once, head,
    key::Key,
    live_line, models,
    setup::Setup,
    way_back,
    words::{Problem, whole},
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, Language, LiveText, TextSize as _, button,
    choice, form, form_name, icon_button, select, text_field,
    window::desk::{Desk, Spot},
};

pub fn open(
    id: ProviderId,
    desk: &Entity<Desk>,
    setup: &Entity<Setup>,
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let form = ProviderForm::new(id, setup, window, cx);
    cx.new(|cx| {
        cx.observe(&form, |_, _, cx| cx.notify()).detach();
        ProviderPage {
            id,
            desk: desk.clone(),
            setup: setup.clone(),
            form,
        }
    })
    .into()
}

struct ProviderPage {
    id: ProviderId,
    desk: Entity<Desk>,
    setup: Entity<Setup>,
    form: Entity<ProviderForm>,
}

impl ProviderPage {
    fn ask_to_remove(&self, window: &mut Window, cx: &mut App) {
        let l = cx.language();
        let Some(provider) = self.setup.read(cx).provider(self.id).cloned() else {
            return;
        };
        let (desk, setup) = (self.desk.clone(), self.setup.clone());
        ask_once(
            l.remove_question(&provider.name),
            l.what_goes_with(&provider),
            l.remove(&provider.name),
            move |_, cx| {
                setup.update(cx, |setup, cx| setup.remove_provider(provider.id, cx));
                desk.update(cx, |desk, cx| desk.open_settings(Spot::Providers, cx));
            },
            window,
            cx,
        );
    }
}

impl Render for ProviderPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let setup = self.setup.read(cx);
        let Some(provider) = setup.provider(self.id) else {
            return div().into_any_element();
        };
        let name = provider.name.clone();
        let models = models::of_provider(provider, &self.desk, &self.setup, cx);
        let remove = button("remove", l.remove_named(&name))
            .on_click(cx.listener(|page, _, window, cx| page.ask_to_remove(window, cx)));
        div()
            .v_flex()
            .gap(px(14.))
            .child(way_back(
                Spot::Providers,
                l.pick("Providers", "服务商"),
                &self.desk,
                cx,
            ))
            .child(head(
                name,
                l.pick("How mia reaches this provider.", "mia 怎样连接这个服务商。"),
                cx,
            ))
            .child(self.form.clone())
            .child(form_name(l.pick("Models", "模型"), None, cx))
            .child(models)
            .child(div().flex().pt(px(10.)).child(remove))
            .into_any_element()
    }
}

/// Everything about a provider but its models. It works on a provider that has been added just as
/// on a draft.
pub struct ProviderForm {
    id: ProviderId,
    setup: Entity<Setup>,
    name: Entity<LiveText<Problem>>,
    address: Entity<LiveText<Problem>>,
    protocol: Entity<SelectState<Vec<ProtocolItem>>>,
    key: Entity<Key>,
    /// Whether what few people need is on screen.
    more: bool,
    headers: Vec<Header>,
    timeout: Entity<LiveText<Problem>>,
    retries: Entity<LiveText<Problem>>,
    way: Way,
    proxy: Entity<LiveText<Problem>>,
}

/// A line of the headers. The provider has it once it can be sent.
struct Header {
    nth: usize,
    name: String,
    value: String,
    name_field: Entity<LiveText<Problem>>,
    value_field: Entity<LiveText<Problem>>,
}

/// Which way calls take.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    Environment,
    Straight,
    Proxy,
}

impl Way {
    const ALL: [Self; 3] = [Self::Environment, Self::Straight, Self::Proxy];
}

#[derive(Clone)]
struct ProtocolItem(Protocol);

const PROTOCOLS: [Protocol; 4] = [
    Protocol::AnthropicMessages,
    Protocol::OpenAiResponses,
    Protocol::OpenAiChat,
    Protocol::Gemini,
];

/// What the makers of a protocol call it.
pub fn protocol_name(protocol: Protocol) -> &'static str {
    match protocol {
        Protocol::AnthropicMessages => "Anthropic Messages",
        Protocol::OpenAiResponses => "OpenAI Responses",
        Protocol::OpenAiChat => "OpenAI Chat Completions",
        Protocol::Gemini => "Gemini",
    }
}

impl SelectItem for ProtocolItem {
    type Value = Protocol;

    fn title(&self) -> SharedString {
        protocol_name(self.0).into()
    }

    fn value(&self) -> &Protocol {
        &self.0
    }
}

const LONGEST_TIMEOUT: u32 = 3600;
const MOST_RETRIES: u32 = 10;

impl ProviderForm {
    pub fn new(
        id: ProviderId,
        setup: &Entity<Setup>,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        let provider = setup.read(cx).provider(id).cloned();
        let provider = provider.expect("a form is opened for a provider that is there");
        let usual = Provider::new(id, "", provider.protocol, "");
        cx.new(|cx| {
            let this = cx.entity().downgrade();
            // A field that changes one thing about the provider.
            let mut field = |text: String, placeholder: &'static str, use_text: UseText| {
                let this = this.clone();
                let use_text = move |text: &str, cx: &mut App| {
                    let used = this.update(cx, |form, cx| use_text(form, text, cx));
                    used.unwrap_or(Ok(()))
                };
                let field = LiveText::new(text, placeholder, use_text, window, cx);
                cx.observe(&field, |_, _, cx| cx.notify()).detach();
                field
            };
            let name = field(provider.name.clone(), "OpenAI", Self::use_name);
            let address = "https://api.example.com/v1";
            let address = field(provider.base_url.clone(), address, Self::use_address);
            let timeout = field(provider.timeout.to_string(), "60", Self::use_timeout);
            let retries = field(provider.retries.to_string(), "2", Self::use_retries);
            let (way, proxy) = match &provider.proxy {
                Proxy::Environment => (Way::Environment, String::new()),
                Proxy::None => (Way::Straight, String::new()),
                Proxy::Address(address) => (Way::Proxy, address.clone()),
            };
            let proxy = field(proxy, "http://localhost:8080", Self::use_proxy);

            let at = PROTOCOLS.iter().position(|it| *it == provider.protocol);
            let protocol = cx.new(|cx| {
                let items = PROTOCOLS.map(ProtocolItem).to_vec();
                SelectState::new(items, at.map(IndexPath::new), window, cx)
            });
            cx.subscribe(&protocol, |form: &mut Self, _, event, cx| {
                if let SelectEvent::Confirm(Some(protocol)) = event {
                    let protocol = *protocol;
                    form.change(None, |provider| provider.protocol = protocol, cx)
                        .ok();
                }
            })
            .detach();

            let key = Key::new(setup, &provider, &usual_variable(&provider), window, cx);
            cx.observe(&key, |_, _, cx| cx.notify()).detach();
            cx.observe(setup, |_, _, cx| cx.notify()).detach();

            let mut form = Self {
                id,
                setup: setup.clone(),
                name,
                address,
                protocol,
                key,
                more: !provider.headers.is_empty()
                    || (provider.timeout, provider.retries) != (usual.timeout, usual.retries)
                    || matches!(provider.proxy, Proxy::Address(_)),
                headers: Vec::new(),
                timeout,
                retries,
                way,
                proxy,
            };
            for (name, value) in provider.headers {
                form.add_header(name, value, window, cx);
            }
            form
        })
    }

    pub fn key(&self) -> &Entity<Key> {
        &self.key
    }

    /// Says at each field whether it is as it should be, and returns whether all are.
    pub fn insist(this: &Entity<Self>, cx: &mut App) -> bool {
        let form = this.read(cx);
        let few = [&form.name, &form.address].map(Clone::clone);
        let mut many = vec![form.timeout.clone(), form.retries.clone()];
        if form.way == Way::Proxy {
            many.push(form.proxy.clone());
        }
        for header in &form.headers {
            many.extend([header.name_field.clone(), header.value_field.clone()]);
        }
        let mut all_right = |fields: &[Entity<LiveText<Problem>>]| {
            let wrong = |field: &&Entity<LiveText<Problem>>| {
                !field.update(cx, |field, cx| field.insist(cx))
            };
            fields.iter().filter(wrong).count() == 0
        };
        let (few, many) = (all_right(&few), all_right(&many));
        if !many {
            this.update(cx, |form, _| form.more = true);
        }
        few && many
    }

    fn change(
        &self,
        field: Option<Field>,
        change: impl FnOnce(&mut Provider),
        cx: &mut App,
    ) -> Result<(), Problem> {
        self.setup.update(cx, |setup, cx| {
            setup.change_provider(self.id, field, change, cx)
        })
    }

    fn use_name(&mut self, name: &str, cx: &mut Context<Self>) -> Result<(), Problem> {
        if name.is_empty() {
            return Err(Problem::Missing);
        }
        if self.setup.read(cx).is_taken(name, self.id) {
            return Err(Problem::Taken);
        }
        self.change(None, |provider| provider.name = name.into(), cx)
    }

    fn use_address(&mut self, address: &str, cx: &mut Context<Self>) -> Result<(), Problem> {
        let change = |provider: &mut Provider| provider.base_url = address.into();
        self.change(Some(Field::Address), change, cx)
    }

    fn use_timeout(&mut self, seconds: &str, cx: &mut Context<Self>) -> Result<(), Problem> {
        let seconds = whole(seconds, 1, LONGEST_TIMEOUT)?;
        let seconds = NonZeroU32::new(seconds).expect("it is at least 1");
        self.change(None, |provider| provider.timeout = seconds, cx)
    }

    fn use_retries(&mut self, retries: &str, cx: &mut Context<Self>) -> Result<(), Problem> {
        let retries = whole(retries, 0, MOST_RETRIES)? as u8;
        self.change(None, |provider| provider.retries = retries, cx)
    }

    fn use_proxy(&mut self, address: &str, cx: &mut Context<Self>) -> Result<(), Problem> {
        if self.way != Way::Proxy {
            return Ok(());
        }
        let change = |provider: &mut Provider| provider.proxy = Proxy::Address(address.into());
        self.change(Some(Field::Proxy), change, cx)
    }

    fn choose_way(&mut self, way: Way, cx: &mut Context<Self>) {
        self.way = way;
        let proxy = match way {
            Way::Environment => Proxy::Environment,
            Way::Straight => Proxy::None,
            // The field for its address goes on from here.
            Way::Proxy => return cx.notify(),
        };
        self.change(None, |provider| provider.proxy = proxy, cx)
            .ok();
        cx.notify();
    }

    fn add_header(
        &mut self,
        name: String,
        value: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let nth = self.headers.last().map_or(0, |last| last.nth + 1);
        let this = cx.entity().downgrade();
        let value_field = {
            let this = this.clone();
            let use_value = move |value: &str, cx: &mut App| {
                let value = value.to_owned();
                let change = |header: &mut Header| header.value = value;
                let used = this.update(cx, |form, cx| {
                    form.change_header(nth, change, cx);
                    form.check_header(nth).1
                });
                used.unwrap_or(Ok(()))
            };
            LiveText::new(value.clone(), KEY, use_value, window, cx)
        };
        let name_field = {
            let value_field = value_field.clone();
            let use_name = move |name: &str, cx: &mut App| {
                let name = name.to_owned();
                let change = |header: &mut Header| header.name = name;
                let used = this.update(cx, |form, cx| {
                    form.change_header(nth, change, cx);
                    form.check_header(nth).0
                });
                // The name decides whether the value may be stored as it is.
                value_field.update(cx, LiveText::recheck);
                used.unwrap_or(Ok(()))
            };
            LiveText::new(name.clone(), "X-Team", use_name, window, cx)
        };
        for field in [&name_field, &value_field] {
            cx.observe(field, |_, _, cx| cx.notify()).detach();
        }
        self.headers.push(Header {
            nth,
            name,
            value,
            name_field,
            value_field,
        });
    }

    /// Changes a header, and gives the provider all that can be sent.
    fn change_header(
        &mut self,
        nth: usize,
        change: impl FnOnce(&mut Header),
        cx: &mut Context<Self>,
    ) {
        if let Some(header) = self.headers.iter_mut().find(|header| header.nth == nth) {
            change(header);
        }
        self.use_headers(cx);
    }

    fn remove_header(&mut self, nth: usize, cx: &mut Context<Self>) {
        self.headers.retain(|header| header.nth != nth);
        self.use_headers(cx);
        cx.notify();
    }

    fn use_headers(&mut self, cx: &mut Context<Self>) {
        let sound = self.headers.iter().filter(|header| {
            !header.name.is_empty() && matches!(self.check_header(header.nth), (Ok(()), Ok(())))
        });
        let headers = sound
            .map(|header| (header.name.clone(), header.value.clone()))
            .collect();
        self.change(None, |provider| provider.headers = headers, cx)
            .ok();
    }

    /// What is wrong with the name and the value of a header.
    fn check_header(&self, nth: usize) -> (Result<(), Problem>, Result<(), Problem>) {
        let Some(header) = self.headers.iter().find(|header| header.nth == nth) else {
            return (Ok(()), Ok(()));
        };
        let check = |value: &str| {
            let mut probe = Provider::new(self.id, "", Protocol::OpenAiChat, "http://localhost");
            probe.headers = [(header.name.clone(), value.into())].into();
            let problem = probe.problems().into_iter().next();
            problem.map_or(Ok(()), |problem| Err(Problem::Call(problem)))
        };
        let same = |other: &&Header| other.name.eq_ignore_ascii_case(&header.name);
        let name = match header.name.as_str() {
            "" if header.value.is_empty() => Ok(()),
            "" => Err(Problem::Missing),
            _ if self.headers.iter().filter(same).count() > 1 => Err(Problem::Taken),
            _ => check(KEY),
        };
        let value = match header.name.is_empty() || name.is_err() {
            true => Ok(()),
            false => check(&header.value),
        };
        (name, value)
    }

    /// What the last call to the provider has shown to be wrong at `field`.
    fn trouble(&self, field: Field, l: Language, cx: &App) -> Option<SharedString> {
        let error = self.setup.read(cx).trouble_at(self.id, &field);
        error.map(|error| l.call_error(error))
    }

    fn connection(&self, l: Language, cx: &App) -> Div {
        let p = cx.palette();
        let name = l.pick("Name", "名称");
        let address = l.pick("Address", "地址");
        let protocol = l.pick("Protocol", "协议");
        let is_wrong = self.address.read(cx).problem().is_some();
        let provider = self.setup.read(cx).provider(self.id).filter(|_| !is_wrong);
        // The id is in the address of some protocols, so any will do to show it.
        let model = Model::new("model");
        let prompt = Prompt {
            instructions: "",
            input: "",
        };
        let calls = provider.and_then(|provider| {
            let request = provider.request(&model, &Default::default(), &prompt);
            request.ok().map(|request| l.calls_go_to(&request.url))
        });
        let calls = calls.map(|calls| div().label().text_color(p.faint).child(calls));
        form(
            [
                live_line(name, &self.name, l, cx),
                FormLine::new(
                    protocol,
                    div()
                        .w_full()
                        .child(select(&self.protocol, protocol, cx).id("protocol")),
                )
                .hint(l.pick(
                    "The language its API speaks. Most others speak OpenAI Chat Completions.",
                    "它的 API 使用的语言。其他服务大多使用 OpenAI Chat Completions。",
                ))
                .problem(self.trouble(Field::Protocol, l, cx)),
                live_line(address, &self.address, l, cx)
                    .hint(l.pick(
                        "As the provider gives it, without the last part.",
                        "按服务商给出的写，不带最后一段。",
                    ))
                    .or_problem(self.trouble(Field::Address, l, cx))
                    .note(calls),
            ],
            cx,
        )
    }

    fn details(&self, l: Language, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette();
        let this = cx.entity();
        let headers = self.headers.iter().map(|header| {
            let nth = header.nth;
            let remove = icon_button(
                ("remove-header", nth),
                IconName::X,
                l.pick("Remove the header", "删除这个请求头"),
            )
            .on_click(cx.listener(move |form, _, _, cx| form.remove_header(nth, cx)));
            let half = |field: &Entity<LiveText<Problem>>, name: &'static str| {
                let text = field.read(cx);
                let problem = text.problem().map(|problem| l.complaint(problem));
                div()
                    .v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(6.))
                    .child(text_field(text.input(), name, cx).code())
                    .children(problem.map(|problem| crate::problem_note(problem, cx)))
            };
            div()
                .id(("header", nth))
                .flex()
                .w_full()
                .gap(px(8.))
                .child(half(&header.name_field, l.pick("Header", "请求头")))
                .child(half(&header.value_field, l.pick("Value", "内容")))
                .child(remove)
        });
        let add = button("add-header", l.pick("Add a header", "添加请求头")).on_click(cx.listener(
            |form, _, window, cx| {
                form.add_header(String::new(), String::new(), window, cx);
                cx.notify();
            },
        ));
        let headers = div()
            .v_flex()
            .items_start()
            .w_full()
            .gap(px(8.))
            .children(headers)
            .child(add);
        let way = choice(
            "way",
            Way::ALL.map(|way| l.way(way)),
            self.way as usize,
            move |nth, window, cx| {
                this.update(cx, |form, cx| form.choose_way(Way::ALL[nth], cx));
                let proxy = this.read(cx).proxy.clone();
                proxy.update(cx, LiveText::recheck);
                if Way::ALL[nth] == Way::Proxy {
                    proxy.update(cx, |proxy, cx| proxy.focus(window, cx));
                }
            },
            cx,
        );
        let seconds = |unit: &'static str| div().list().text_color(p.soft).child(unit);
        let number = |name, field: &Entity<LiveText<Problem>>, unit| {
            let text = field.read(cx);
            let problem = text.problem().map(|problem| l.complaint(problem));
            let field = div()
                .h_flex()
                .gap(px(8.))
                .child(div().w(px(80.)).child(text_field(text.input(), name, cx)))
                .child(seconds(unit));
            FormLine::new(name, field).problem(problem)
        };
        let mut lines = vec![
            FormLine::new(l.pick("Extra headers", "额外的请求头"), headers).hint(l.pick(
                "Sent with every call and stored as plain text. {key} stands for the key.",
                "随每次请求发送，以明文保存。{key} 代表密钥。",
            )),
            number(
                l.pick("Time limit", "时间上限"),
                &self.timeout,
                l.pick("seconds", "秒"),
            )
            .or_problem(self.trouble(Field::Timeout, l, cx)),
            number(
                l.pick("Retries", "重试"),
                &self.retries,
                l.pick(
                    "times after a failure that may pass",
                    "次，用于可能自行恢复的失败",
                ),
            ),
            FormLine::new(l.pick("Proxy", "代理"), way).problem(
                self.trouble(Field::Proxy, l, cx)
                    .filter(|_| self.way != Way::Proxy),
            ),
        ];
        if self.way == Way::Proxy {
            let name = l.pick("Address of the proxy", "代理的地址");
            let trouble = self.trouble(Field::Proxy, l, cx);
            lines.push(live_line(name, &self.proxy, l, cx).or_problem(trouble));
        }
        form(lines, cx)
    }
}

type UseText = fn(&mut ProviderForm, &str, &mut Context<ProviderForm>) -> Result<(), Problem>;

/// What the variable with the key of a provider is probably called: as in the preset for the
/// same address.
fn usual_variable(provider: &Provider) -> String {
    let same = |preset: &mia_models::Preset| preset.base_url == provider.base_url;
    match presets().into_iter().find(same).map(|preset| preset.key) {
        Some(KeySource::Environment(name)) => name,
        _ => String::new(),
    }
}

impl Render for ProviderForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let trouble = self.trouble(Field::Key, l, cx);
        let mut key = self.key.update(cx, |key, cx| key.lines(cx));
        // The key itself, or where it comes from if there is none.
        let last = key.pop().map(|line| line.or_problem(trouble));
        key.extend(last);
        // What is wrong must not be out of sight.
        let more_is_wrong = [Field::Timeout, Field::Proxy]
            .into_iter()
            .any(|field| self.trouble(field, l, cx).is_some());
        let is_open = self.more || more_is_wrong;
        let more = button(
            "more",
            l.pick("Headers, limits, proxy", "请求头、上限、代理"),
        )
        .icon(Icon::new(match is_open {
            true => IconName::ChevronDown,
            false => IconName::ChevronRight,
        }))
        .ghost()
        .aria_expanded(is_open)
        .on_click(cx.listener(move |form, _, _, cx| {
            form.more = !is_open;
            cx.notify();
        }));
        div()
            .v_flex()
            .gap(px(10.))
            .child(self.connection(l, cx))
            .child(form_name(l.pick("Key", "密钥"), None, cx))
            .child(form(key, cx))
            .child(div().flex().ml(px(-8.)).pt(px(6.)).child(more))
            .children(is_open.then(|| self.details(l, cx)))
    }
}

impl Language {
    fn way(self, way: Way) -> &'static str {
        match way {
            Way::Environment => self.pick("Like the system", "跟随系统"),
            Way::Straight => self.pick("None", "不用"),
            Way::Proxy => self.pick("Another", "另外指定"),
        }
    }

    fn calls_go_to(self, url: &str) -> SharedString {
        match self {
            Self::English => format!("Calls go to {url}"),
            Self::Chinese => format!("请求会发到 {url}"),
        }
        .into()
    }

    pub(super) fn remove_named(self, name: &str) -> SharedString {
        match self {
            Self::English => format!("Remove {name}…"),
            Self::Chinese => format!("移除 {name}…"),
        }
        .into()
    }

    fn what_goes_with(self, provider: &Provider) -> SharedString {
        let models = match (self, provider.models.len()) {
            (_, 0) => None,
            (Self::English, 1) => Some("Its model goes with it.".into()),
            (Self::English, models) => Some(format!("Its {models} models go with it.")),
            (Self::Chinese, models) => Some(format!("它的 {models} 个模型会一起移除。")),
        };
        let key = match provider.key {
            KeySource::Keyring => self.pick(
                "Its key is deleted from the system keyring.",
                "它的密钥会从系统密钥环里删掉。",
            ),
            _ => self.pick(
                "Nothing changes at the provider itself.",
                "服务商那边不会有任何变化。",
            ),
        };
        let space = self.pick(" ", "");
        match models {
            Some(models) => format!("{models}{space}{key}").into(),
            None => key.into(),
        }
    }
}
