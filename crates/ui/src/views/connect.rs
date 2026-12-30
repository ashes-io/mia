//! Pairing with another computer's Mia service, and renaming saved remote environments.

use gpui_kit::{
    component::{
        Disableable as _, StyledExt as _, WindowExt as _,
        input::{InputEvent, InputState},
    },
    prelude::*,
    *,
};
use mia_domain::{ConnectError, DeviceId};

use crate::{
    ActiveLanguage as _, ActivePalette as _, Measures as _, STRONG, TextSize as _, button, height,
    main_button, pt, spoken, text_field, window::desk::Desk,
};

/// Opens the dialog that pairs this computer with another computer's service from anywhere.
pub fn open(desk: &Entity<Desk>, window: &mut Window, cx: &mut App) {
    let dialog_form = cx.new(|cx| ConnectForm::new(desk, window, cx));
    window.open_dialog(cx, move |dialog, _, cx| {
        let l = cx.language();
        dialog
            .w(cx.pixels(pt(420.)))
            .title(l.connect_to_another_computer())
            .on_ok(|_, _, _| false)
            .child(dialog_form.clone())
    });
}

/// Opens the dialog that renames a saved remote environment locally on this client.
pub fn open_rename(
    desk: &Entity<Desk>,
    device: DeviceId,
    current_name: String,
    window: &mut Window,
    cx: &mut App,
) {
    let dialog_form = cx.new(|cx| RenameForm::new(desk, device, current_name, window, cx));
    window.open_dialog(cx, move |dialog, _, cx| {
        let l = cx.language();
        dialog
            .w(cx.pixels(pt(360.)))
            .title(l.rename_environment())
            .on_ok(|_, _, _| false)
            .child(dialog_form.clone())
    });
}

struct ConnectForm {
    desk: Entity<Desk>,
    device_name: Entity<InputState>,
    pairing_code: Entity<InputState>,
    connecting: bool,
    problem: Option<ConnectError>,
    _task: Option<Task<()>>,
}

impl ConnectForm {
    fn new(desk: &Entity<Desk>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let default_name = desk.read(cx).host().default_device_name();
        let device_name = cx.new(|cx| InputState::new(window, cx).default_value(default_name));
        let pairing_code = cx.new(|cx| InputState::new(window, cx).placeholder("mia1-…"));
        cx.subscribe_in(
            &pairing_code,
            window,
            |this, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } => this.submit(window, cx),
                InputEvent::Change => {
                    this.problem = None;
                    cx.notify();
                }
                _ => {}
            },
        )
        .detach();
        let focus_code = pairing_code.clone();
        window.defer(cx, move |window, cx| {
            focus_code.update(cx, |input, cx| input.focus(window, cx));
        });
        Self {
            desk: desk.clone(),
            device_name,
            pairing_code,
            connecting: false,
            problem: None,
            _task: None,
        }
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.connecting {
            return;
        }
        let code = self.pairing_code.read(cx).value().trim().to_owned();
        if code.is_empty() {
            return;
        }
        let host = self.desk.read(cx).host().clone();
        let name = self.device_name.read(cx).value().trim().to_owned();
        let name = if name.is_empty() {
            host.default_device_name()
        } else {
            name
        };
        self.connecting = true;
        self.problem = None;
        cx.notify();
        let task = host.connect_device(&name, &code, cx);
        self._task = Some(cx.spawn_in(window, async move |this, cx| {
            let outcome = task.await;
            this.update_in(cx, |this, window, cx| {
                this.connecting = false;
                match outcome {
                    Ok(_) => window.close_dialog(cx),
                    Err(problem) => {
                        this.problem = Some(problem);
                        cx.notify();
                    }
                }
            })
            .ok();
        }));
    }
}

impl Render for ConnectForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let p = cx.palette();
        let has_code = !self.pairing_code.read(cx).value().trim().is_empty();
        let label = match self.connecting {
            true => l.connecting_device(),
            false => l.connect_device(),
        };
        let field = |name: &'static str, input: &Entity<InputState>| {
            div()
                .v_flex()
                .gap(pt(4.))
                .child(div().label().text_color(p.soft).child(name))
                .child(text_field(input, name, cx).h(height::ROW))
        };
        div()
            .id("connect-dialog")
            .test_support()
            .v_flex()
            .gap(pt(10.))
            .child(
                spoken(l.enter_pairing_code_about())
                    .list()
                    .text_color(p.soft),
            )
            .child(field(l.name_of_this_device(), &self.device_name))
            .child(field(l.pairing_code(), &self.pairing_code))
            .children(self.problem.as_ref().map(|problem| {
                let text = l.connect_error(problem);
                div()
                    .id("connect-problem")
                    .role(Role::Alert)
                    .aria_label(text.clone())
                    .test_support()
                    .list()
                    .font_weight(STRONG)
                    .text_color(p.red.text)
                    .child(spoken(text))
            }))
            .child(
                div()
                    .h_flex()
                    .justify_end()
                    .gap(pt(6.))
                    .mt(pt(4.))
                    .child(
                        button("cancel-connect", l.cancel())
                            .disabled(self.connecting)
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        main_button("connect-device", label)
                            .disabled(self.connecting || !has_code)
                            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
                    ),
            )
    }
}

struct RenameForm {
    desk: Entity<Desk>,
    device: DeviceId,
    name: Entity<InputState>,
    saving: bool,
    _task: Option<Task<()>>,
}

impl RenameForm {
    fn new(
        desk: &Entity<Desk>,
        device: DeviceId,
        current_name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).default_value(current_name));
        cx.subscribe_in(&name, window, |this, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } => this.save(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        })
        .detach();
        let focus_name = name.clone();
        window.defer(cx, move |window, cx| {
            focus_name.update(cx, |input, cx| input.focus(window, cx));
        });
        Self {
            desk: desk.clone(),
            device,
            name,
            saving: false,
            _task: None,
        }
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        let next = self.name.read(cx).value().trim().to_owned();
        if next.is_empty() {
            return;
        }
        self.saving = true;
        cx.notify();
        let host = self.desk.read(cx).host().clone();
        let task = host.rename_environment(self.device, next, cx);
        self._task = Some(cx.spawn_in(window, async move |this, cx| {
            let outcome = task.await;
            this.update_in(cx, |this, window, cx| {
                this.saving = false;
                match outcome {
                    Ok(()) => window.close_dialog(cx),
                    Err(refused) => {
                        this.desk.update(cx, |desk, cx| desk.refuse(refused, cx));
                        cx.notify();
                    }
                }
            })
            .ok();
        }));
    }
}

impl Render for RenameForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let p = cx.palette();
        let has_name = !self.name.read(cx).value().trim().is_empty();
        div()
            .id("rename-environment-dialog")
            .test_support()
            .v_flex()
            .gap(pt(10.))
            .child(
                div()
                    .v_flex()
                    .gap(pt(4.))
                    .child(div().label().text_color(p.soft).child(l.environment_name()))
                    .child(text_field(&self.name, l.environment_name(), cx).h(height::ROW)),
            )
            .child(
                div()
                    .h_flex()
                    .justify_end()
                    .gap(pt(6.))
                    .mt(pt(4.))
                    .child(
                        button("cancel-rename", l.cancel())
                            .disabled(self.saving)
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        main_button("save-environment-name", l.save())
                            .disabled(self.saving || !has_name)
                            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                    ),
            )
    }
}
