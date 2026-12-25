//! Letting paired computers open windows of this service, and turning them away.

use std::time::Duration;

use gpui_kit::{
    ClipboardItem,
    component::{
        Disableable as _, StyledExt as _,
        input::{InputEvent, InputState},
    },
    prelude::*,
    *,
};
use mia_domain::{DeviceId, PairedDevice, RemoteChange, RemoteStatus, RemoteTls};

use super::page::{Group, group, page};
use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, Icon, Language, STRONG, Sign, Surfaces as _,
    TextSize as _, button, choice, form, main_button, pt, sign, spoken, switch, text_field,
    window::desk::Desk,
};

pub fn open(desk: &Entity<Desk>, window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| Devices::new(desk, window, cx)).into()
}

struct Devices {
    desk: Entity<Desk>,
    status: RemoteStatus,
    name_input: Entity<InputState>,
    port_input: Entity<InputState>,
    public_input: Entity<InputState>,
    busy: bool,
    loaded: bool,
    _task: Option<Task<()>>,
    _ticker: Task<()>,
}

const TLS_CHOICES: [RemoteTls; 2] = [RemoteTls::Own, RemoteTls::Proxy];

impl Devices {
    fn new(desk: &Entity<Desk>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        let name_input = cx.new(|cx| InputState::new(window, cx).placeholder("Mia"));
        let port_input = cx.new(|cx| InputState::new(window, cx).placeholder("7443"));
        let public_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("studio.example:7443"));

        cx.subscribe_in(&name_input, window, |this, _, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                let text = this.name_input.read(cx).value().trim().to_owned();
                if !text.is_empty() && text != this.status.service_name {
                    this.apply(RemoteChange::SetServiceName(text), window, cx);
                }
            }
        })
        .detach();
        cx.subscribe_in(&port_input, window, |this, _, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur)
                && let Ok(port) = this.port_input.read(cx).value().trim().parse::<u16>()
                && port != this.status.port
            {
                this.apply(RemoteChange::SetPort(port), window, cx);
            }
        })
        .detach();
        cx.subscribe_in(&public_input, window, |this, _, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                let text = this.public_input.read(cx).value().trim().to_owned();
                let next = (!text.is_empty()).then_some(text);
                if next != this.status.public_address {
                    this.apply(RemoteChange::SetPublicAddress(next), window, cx);
                }
            }
        })
        .detach();

        let ticker = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let alive = this
                    .update(cx, |this, cx| {
                        if this.status.pairing.is_some() {
                            cx.notify();
                        }
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        });

        let mut view = Self {
            desk: desk.clone(),
            status: RemoteStatus::default(),
            name_input,
            port_input,
            public_input,
            busy: false,
            loaded: false,
            _task: None,
            _ticker: ticker,
        };
        view.refresh(window, cx);
        view
    }

    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let host = self.desk.read(cx).host().clone();
        let asked = host.remote_status(cx);
        self._task = Some(cx.spawn_in(window, async move |this, cx| {
            let outcome = asked.await;
            this.update_in(cx, |this, window, cx| {
                if let Ok(status) = outcome {
                    this.sync_fields(&status, window, cx);
                    this.status = status;
                    this.loaded = true;
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn apply(&mut self, change: RemoteChange, window: &mut Window, cx: &mut Context<Self>) {
        self.busy = true;
        cx.notify();
        let host = self.desk.read(cx).host().clone();
        let changed = host.change_remote(change, cx);
        self._task = Some(cx.spawn_in(window, async move |this, cx| {
            let outcome = changed.await;
            this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match outcome {
                    Ok(status) => {
                        this.sync_fields(&status, window, cx);
                        this.status = status;
                    }
                    Err(refused) => {
                        this.desk.update(cx, |desk, cx| desk.refuse(refused, cx));
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn sync_fields(&self, status: &RemoteStatus, window: &mut Window, cx: &mut App) {
        self.name_input.update(cx, |input, cx| {
            input.set_value(status.service_name.clone(), window, cx)
        });
        self.port_input.update(cx, |input, cx| {
            input.set_value(status.port.to_string(), window, cx)
        });
        let public = status.public_address.clone().unwrap_or_default();
        self.public_input
            .update(cx, |input, cx| input.set_value(public, window, cx));
    }

    fn this_device(&self, l: Language, cx: &mut Context<Self>) -> Option<Group> {
        let host = self.desk.read(cx).host().clone();
        let line = host.remote_line()?;
        let disconnect =
            button("work-here", l.work_on_this_computer()).on_click(move |_, _, cx| {
                host.disconnect_device(cx).detach();
            });
        let row = FormLine::new(
            l.connected_to_computer(&line.address, &line.service_name),
            disconnect,
        )
        .small();
        Some(group(l.this_device(), form([row], cx)))
    }

    fn access_group(&self, l: Language, cx: &mut Context<Self>) -> Group {
        let p = cx.palette();
        let enabled = self.status.enabled;
        let this = cx.weak_entity();
        let toggle = switch("allow-devices", l.allow_paired_devices(), enabled)
            .disabled(self.busy)
            .on_change(move |on, window, cx| {
                this.update(cx, |this, cx| {
                    this.apply(RemoteChange::SetEnabled(*on), window, cx)
                })
                .ok();
            });
        let allow_line = FormLine::new(l.allow_paired_devices(), toggle).small();

        let name_line = FormLine::new(
            l.name_of_this_computer(),
            text_field(&self.name_input, l.name_of_this_computer(), cx),
        );

        let tls_index = TLS_CHOICES
            .iter()
            .position(|it| *it == self.status.tls)
            .unwrap_or(0);
        let this = cx.weak_entity();
        let tls_control = choice(
            "remote-tls",
            [l.mias_own_certificate(), l.your_own_proxy()],
            tls_index,
            move |nth, window, cx| {
                this.update(cx, |this, cx| {
                    this.apply(RemoteChange::SetTls(TLS_CHOICES[nth]), window, cx)
                })
                .ok();
            },
            cx,
        );
        let tls_hint = match self.status.tls {
            RemoteTls::Own => l.mias_own_certificate_about(),
            RemoteTls::Proxy => l.your_own_proxy_about(),
        };
        let tls_line = FormLine::new(l.encryption_on_the_line(), tls_control).hint(tls_hint);

        let port_line = FormLine::new(
            l.listening_port(),
            div()
                .w(pt(110.))
                .child(text_field(&self.port_input, l.listening_port(), cx)),
        )
        .small();

        let public_line = FormLine::new(
            l.public_or_proxy_address(),
            text_field(&self.public_input, l.public_or_proxy_address(), cx),
        )
        .hint(l.public_address_hint());

        let mut lines = vec![allow_line, name_line, tls_line, port_line, public_line];
        if enabled && !self.status.addresses.is_empty() {
            let shown = div().v_flex().items_end().gap(pt(2.)).children(
                self.status
                    .addresses
                    .iter()
                    .map(|addr| spoken(addr.clone()).code().text_color(p.soft)),
            );
            lines.push(FormLine::new(l.listening_on(), shown));
        }
        if self.status.tls == RemoteTls::Own && !self.status.fingerprint.is_empty() {
            let short_fp = shorten_fingerprint(&self.status.fingerprint);
            lines.push(
                FormLine::new(
                    l.certificate_fingerprint(),
                    spoken(short_fp).code().label().text_color(p.faint),
                )
                .small(),
            );
        }
        group(l.access_from_other_computers(), form(lines, cx)).about(l.paired_device_warning())
    }

    fn pairing_group(&self, l: Language, cx: &mut Context<Self>) -> Group {
        let p = cx.palette();
        let now = self.desk.read(cx).now();
        if !self.status.enabled {
            let disabled = div()
                .p(pt(14.))
                .v_flex()
                .gap(pt(10.))
                .card(cx)
                .child(spoken(l.turn_on_to_pair()).list().text_color(p.soft))
                .child(
                    div()
                        .h_flex()
                        .child(main_button("pair-device", l.pair_a_device()).disabled(true)),
                );
            return group(l.pair_a_device(), disabled);
        }

        let active_offer = self
            .status
            .pairing
            .as_ref()
            .filter(|offer| offer.expires_at > now);

        let content = match active_offer {
            Some(offer) => {
                let left = l.left(offer.expires_at.duration_since(now));
                let code_to_copy = offer.code.clone();
                let copy =
                    main_button("copy-code", l.copy_pairing_code()).on_click(move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(code_to_copy.clone()));
                    });
                let cancel = button("cancel-code", l.cancel()).on_click(cx.listener(
                    |this, _, window, cx| this.apply(RemoteChange::CancelPairing, window, cx),
                ));
                div()
                    .p(pt(14.))
                    .v_flex()
                    .gap(pt(10.))
                    .card(cx)
                    .child(
                        div()
                            .id("pairing-code-well")
                            .test_support()
                            .p(pt(10.))
                            .well(cx)
                            .child(spoken(offer.code.clone()).code().label()),
                    )
                    .child(
                        div()
                            .h_flex()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap(pt(8.))
                            .child(
                                spoken(l.one_time_code_left(&left))
                                    .label()
                                    .text_color(p.soft),
                            )
                            .child(div().h_flex().gap(pt(6.)).child(cancel).child(copy)),
                    )
            }
            None => div().p(pt(14.)).h_flex().card(cx).child(
                main_button("pair-device", l.pair_a_device())
                    .disabled(self.busy)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.apply(RemoteChange::PairDevice { address: None }, window, cx)
                    })),
            ),
        };
        group(l.pair_a_device(), content)
    }

    fn devices_group(&self, l: Language, cx: &mut Context<Self>) -> Group {
        let p = cx.palette();
        let now = self.desk.read(cx).now();
        if self.status.devices.is_empty() {
            let empty = div()
                .p(pt(14.))
                .card(cx)
                .child(spoken(l.no_paired_devices()).list().text_color(p.faint));
            return group(l.paired_devices(), empty);
        }
        let rows: Vec<_> = self
            .status
            .devices
            .iter()
            .map(|device| self.device_row(device, now, l, cx))
            .collect();
        let mut card = div().v_flex();
        for (nth, row) in rows.into_iter().enumerate() {
            if nth > 0 {
                card = card.child(div().h(pt(1.)).bg(p.line));
            }
            card = card.child(row);
        }
        group(l.paired_devices(), card.card(cx))
    }

    fn device_row(
        &self,
        device: &PairedDevice,
        now: jiff::Timestamp,
        l: Language,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let p = cx.palette();
        let id: DeviceId = device.id;
        let standing: AnyElement = if device.connected {
            div()
                .h_flex()
                .gap(pt(6.))
                .label()
                .text_color(p.soft)
                .child(sign(Sign::Done, pt(13.), cx))
                .child(spoken(l.connected_now()))
                .into_any_element()
        } else {
            let when = device.last_seen.unwrap_or(device.paired_at);
            let elapsed = l.elapsed(now.duration_since(when));
            spoken(l.last_there(&elapsed))
                .label()
                .text_color(p.faint)
                .into_any_element()
        };
        let turn_away = button(
            ("turn-away", Uuid::from(id).as_u128() as usize),
            l.turn_away(),
        )
        .on_click(cx.listener(move |this, _, window, cx| {
            this.apply(RemoteChange::TurnAway(id), window, cx)
        }));
        div()
            .id(ElementId::Uuid(id.into()))
            .role(Role::Group)
            .aria_label(device.name.clone())
            .test_support()
            .h_flex()
            .items_center()
            .gap(pt(10.))
            .px(pt(14.))
            .py(pt(10.))
            .child(Icon::Provider.regular().flex_none().text_color(p.soft))
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(pt(2.))
                    .child(
                        div()
                            .list()
                            .font_weight(STRONG)
                            .truncate()
                            .child(device.name.clone()),
                    )
                    .child(standing),
            )
            .child(turn_away)
    }
}

fn shorten_fingerprint(hex: &str) -> String {
    if hex.len() <= 24 {
        return hex.to_owned();
    }
    format!("{}…{}", &hex[..12], &hex[hex.len() - 12..])
}

use uuid::Uuid;

impl Render for Devices {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let left: Vec<Group> = self
            .this_device(l, cx)
            .into_iter()
            .chain([self.access_group(l, cx)])
            .collect();
        let right = [self.pairing_group(l, cx), self.devices_group(l, cx)];
        page(l.other_computers(), l.other_computers_about())
            .left(left)
            .right(right)
    }
}
