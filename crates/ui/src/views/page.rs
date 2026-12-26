//! One page of the browser, wherever it stands.

use std::{path::PathBuf, time::Duration};

use gpui_kit::{
    component::{
        Disableable as _, StyledExt as _,
        input::{InputEvent, InputState},
    },
    prelude::*,
    *,
};
use mia_browser::{Control, Dialog, DialogKind, Go, Page, PageId, WantsFiles};
use mia_domain::{Answer, Refused, Session};

use crate::{
    ActiveLanguage as _, ActivePalette as _, DecisionCard, Icon, Language, Surfaces as _,
    TextSize as _,
    browser::{BrowserView, PageCanvas, Web, is_empty},
    button, empty_state, height, icon_button, main_button, pt, service_files, spoken, text_field,
    window::{desk::Desk, entries},
};

actions!(
    page,
    [
        ClosePage,
        /// Puts the keyboard into the address field.
        EditAddress,
        Reload,
        GoBack,
        GoForward,
    ]
);

/// Around the page, and in it.
const CONTEXT: &str = "PageView";

pub fn init(cx: &mut App) {
    let context = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("ctrl-w", ClosePage, context),
        KeyBinding::new("ctrl-l", EditAddress, context),
        KeyBinding::new("ctrl-r", Reload, context),
        KeyBinding::new("f5", Reload, context),
        KeyBinding::new("alt-left", GoBack, context),
        KeyBinding::new("alt-right", GoForward, context),
    ]);
}

/// A page with its address, the ways through it, who has control of it, and what it asks. It fills
/// the room it is given.
pub struct PageView {
    desk: Entity<Desk>,
    web: Entity<Web>,
    page: PageId,
    canvas: Entity<PageCanvas>,
    address: Entity<InputState>,
    /// The address of the page that the field was filled with.
    filled: Option<String>,
    /// The user is typing an address.
    is_edited: bool,
    /// What was entered is plain words rather than an address.
    invalid_address: bool,
    /// In which the field says what belongs into it.
    language: Option<Language>,
    /// What the user answers when the page asks for a text.
    answer: Entity<InputState>,
    /// The dialog that the answer is for.
    asked: Option<Dialog>,
}

impl PageView {
    pub fn new(
        page: PageId,
        desk: &Entity<Desk>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let web = desk.read(cx).web().clone();
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        cx.observe(&web, |_, _, cx| cx.notify()).detach();
        let address = cx.new(|cx| InputState::new(window, cx));
        let answer = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe_in(&address, window, |this, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } => this.follow_address(window, cx),
            InputEvent::Change if this.invalid_address => {
                this.invalid_address = false;
                cx.notify();
            }
            _ => {}
        })
        .detach();
        cx.subscribe_in(&answer, window, |this, _, event, _, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.answer(true, cx);
            }
        })
        .detach();
        Self {
            desk: desk.clone(),
            canvas: cx.new(|cx| PageCanvas::new(&web, page, window, cx)),
            web,
            page,
            address,
            filled: None,
            is_edited: false,
            invalid_address: false,
            language: None,
            answer,
            asked: None,
        }
    }

    pub fn page(&self) -> PageId {
        self.page
    }

    /// Does something with the page, if it is there.
    fn at_page(&self, cx: &App, act: impl FnOnce(&dyn BrowserView)) {
        if let Some(view) = self.canvas.read(cx).view() {
            act(view);
        }
    }

    fn go(&self, to: Go, cx: &App) {
        self.at_page(cx, |view| view.go(to));
    }

    fn follow_address(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.address.read(cx).value();
        let trimmed = typed.trim();
        if trimmed.is_empty() {
            return;
        }
        if !looks_like_address(trimmed) {
            self.invalid_address = true;
            cx.notify();
            return;
        }
        self.invalid_address = false;
        window.focus(&self.canvas.focus_handle(cx), cx);
        // It stays until the page has another address.
        self.is_edited = false;
        self.go(Go::To(typed.into()), cx);
    }

    fn edit_address(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.address.update(cx, |address, cx| {
            address.focus(window, cx);
            let end = address.value().len();
            address.set_selected_range(0..end, cx);
        });
    }

    fn answer(&self, accept: bool, cx: &App) {
        let is_prompt = |dialog: &Dialog| dialog.kind == DialogKind::Prompt;
        let text = (accept && self.asked.as_ref().is_some_and(is_prompt))
            .then(|| self.answer.read(cx).value().to_string());
        self.at_page(cx, |view| view.answer(accept, text));
    }

    /// Lets the user pick the files that the page wants.
    fn choose_files(&self, wants: WantsFiles, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: wants == WantsFiles::Many,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(files))) = chosen.await {
                this.update(cx, |this, cx| this.send_files(files, cx)).ok();
            }
        })
        .detach();
    }

    fn send_files(&self, files: Vec<PathBuf>, cx: &mut Context<Self>) {
        let host = self.desk.read(cx).host().clone();
        if host.is_here() || files.is_empty() {
            self.give_files(&files, cx);
            return;
        }
        let session = self.web.read(cx).find(self.page).map(|(id, _)| id);
        let staged = service_files::stage_files(host, session, files, cx);
        cx.spawn(async move |this, cx| {
            let outcome = staged.await;
            this.update(cx, |this, cx| match outcome {
                Ok(remote_paths) => this.give_files(&remote_paths, cx),
                Err(refused) => this.refuse_files(refused, cx),
            })
            .ok();
        })
        .detach();
    }

    fn refuse_files(&self, refused: Refused, cx: &mut Context<Self>) {
        self.give_files(&[], cx);
        self.desk.update(cx, |desk, cx| desk.refuse(refused, cx));
    }

    fn give_files(&self, files: &[PathBuf], cx: &App) {
        self.at_page(cx, |view| view.give_files(files));
    }

    /// Keeps the fields in step with the page.
    fn fill_fields(&mut self, page: &Page, window: &mut Window, cx: &mut Context<Self>) {
        let l = cx.language();
        if self.language.replace(l) != Some(l) {
            self.address.update(cx, |field, cx| {
                field.set_placeholder(l.type_an_address(), window, cx);
            });
        }
        let is_edited = self.address.focus_handle(cx).is_focused(window);
        // What was typed and not followed is given up.
        let is_given_up = std::mem::replace(&mut self.is_edited, is_edited) && !is_edited;
        if is_given_up || !is_edited && self.filled.as_ref() != Some(&page.address) {
            self.invalid_address = false;
            let address = match is_empty(page) {
                true => String::new(),
                false => page.address.clone(),
            };
            self.address
                .update(cx, |field, cx| field.set_value(address, window, cx));
            self.filled = Some(page.address.clone());
        }
        if self.asked != page.dialog {
            if let Some(dialog) = &page.dialog {
                let suggested = dialog.suggested.clone();
                self.answer
                    .update(cx, |field, cx| field.set_value(suggested, window, cx));
            }
            self.asked = page.dialog.clone();
        }
    }

    /// The ways through the page, its address and who has control of it. The last two stand below
    /// each other where there is no room beside each other.
    fn bar(
        &self,
        session: &Session,
        page: &Page,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let l = cx.language();
        let way = |id: &'static str, icon: Icon, name: &'static str, can: bool, to: Go| {
            icon_button(id, icon, name)
                .disabled(!can)
                .on_click(cx.listener(move |this, _, _, cx| this.go(to.clone(), cx)))
        };
        let again = match page.loading {
            true => way("stop", Icon::Close, l.stop_loading(), true, Go::Stop),
            false => way("reload", Icon::Reload, l.page_reload(), true, Go::Reload),
        };
        let back = way(
            "back",
            Icon::Back,
            l.page_back(),
            page.can_go_back,
            Go::Back,
        );
        let forward = (page.can_go_forward).then(|| {
            way(
                "forward",
                Icon::Forward,
                l.page_forward(),
                true,
                Go::Forward,
            )
        });
        let address = text_field(&self.address, l.page_address(), cx);
        let ways = div()
            .h_flex()
            // It gets nearly all the room that is left where both stand in one row.
            .flex_grow(1000.)
            .flex_basis(pt(230.))
            .min_w_0()
            .gap(pt(2.))
            .child(back)
            .children(forward)
            .child(again)
            .child(div().flex_1().min_w_0().pl(pt(4.)).child(address));
        let problem = self.invalid_address.then(|| {
            let message = l.not_an_address();
            div()
                .id("address-problem")
                .role(Role::Alert)
                .aria_label(message)
                .test_support()
                .w_full()
                .px(pt(4.))
                .label()
                .text_color(cx.palette().red.text)
                .child(message)
        });
        div()
            .relative()
            .flex()
            .flex_none()
            .flex_wrap()
            .gap_x(pt(8.))
            .gap_y(pt(4.))
            .px(pt(8.))
            .pb(pt(6.))
            .child(ways)
            .children(self.control(session, page, cx))
            .children(problem)
            .children(page.loading.then(|| loading(cx)))
    }

    /// Who has control of the page, and how the other one gets it. An agent that has asked the user
    /// for something says so on a card.
    fn control(
        &self,
        session: &Session,
        page: &Page,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let l = cx.language();
        let desk = self.desk.read(cx);
        let who = desk.who(session, cx);
        let (picture, words, change) = match &page.control {
            Control::Agent => (
                Some(entries::picture(session, desk.workbench(), pt(18.), cx)),
                l.page_in_use(&who).into(),
                button("take-over", l.let_me()).on_click(cx.listener(|this, _, window, cx| {
                    this.at_page(cx, |view| view.take_control());
                    window.focus(&this.canvas.focus_handle(cx), cx);
                })),
            ),
            Control::User { asked: None } => (
                None,
                SharedString::from(l.page_is_yours()),
                button("hand-back", l.hand_page_back(&who))
                    .on_click(cx.listener(|this, _, _, cx| this.hand_back(cx))),
            ),
            Control::User { asked: Some(_) } => return None,
        };
        let words = spoken(words).detail().truncate();
        Some(
            div()
                .h_flex()
                .flex_grow(1.)
                // Whatever it says: the page must not move away under a press that takes over.
                .flex_basis(pt(250.))
                .min_w_0()
                .h(height::CONTROL)
                .gap(pt(6.))
                .text_color(cx.palette().soft)
                .children(picture)
                .child(div().flex_1().min_w_0().child(words))
                .child(change.flex_none()),
        )
    }

    fn hand_back(&self, cx: &App) {
        self.web.read(cx).hand_back(self.page);
    }

    /// What the agent has asked the user to do on the page.
    fn request(
        &self,
        session: &Session,
        page: &Page,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let Control::User {
            asked: Some(reason),
        } = &page.control
        else {
            return None;
        };
        let answer = Answer {
            text: cx
                .language()
                .hand_page_back(&self.desk.read(cx).who(session, cx)),
            recommended: true,
            ..Answer::default()
        };
        let this = cx.weak_entity();
        let on_answer = move |_, _: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| this.hand_back(cx)).ok();
        };
        let card = DecisionCard::choice("asked", reason.clone(), vec![answer], on_answer);
        Some(div().flex_none().px(pt(8.)).pb(pt(8.)).child(card.wide()))
    }

    /// What the page asks while it stands still.
    fn dialog(&self, page: &Page, dialog: &Dialog, cx: &mut Context<Self>) -> Div {
        let l = cx.language();
        let (yes, no) = match dialog.kind {
            DialogKind::Alert => (l.page_ok(), None),
            DialogKind::Confirm | DialogKind::Prompt => (l.page_ok(), Some(l.cancel())),
            DialogKind::BeforeUnload => (l.leave(), Some(l.stay())),
        };
        let message: SharedString = match dialog.kind {
            // Browsers do not pass on what a page says here.
            DialogKind::BeforeUnload => l.leave_page().into(),
            _ => dialog.message.clone().into(),
        };
        let field = (dialog.kind == DialogKind::Prompt)
            .then(|| text_field(&self.answer, message.clone(), cx));
        let no = no.map(|no| {
            button("no", no).on_click(cx.listener(|this, _, _, cx| this.answer(false, cx)))
        });
        let yes =
            main_button("yes", yes).on_click(cx.listener(|this, _, _, cx| this.answer(true, cx)));
        let words = div()
            .id("message")
            .max_h(pt(200.))
            .overflow_y_scroll()
            .child(spoken(message).list());
        over_page(cx)
            .child(
                spoken(l.page_says(&site(&page.address)))
                    .label()
                    .text_color(cx.palette().faint),
            )
            .child(words)
            .children(field)
            .child(answers(no, yes))
    }

    fn wants_files(&self, wants: WantsFiles, cx: &mut Context<Self>) -> Div {
        let l = cx.language();
        let words = match wants {
            WantsFiles::One => l.page_wants_a_file(),
            WantsFiles::Many => l.page_wants_files(),
        };
        let none = button("none", l.give_no_files())
            .on_click(cx.listener(|this, _, _, cx| this.give_files(&[], cx)));
        let choose = main_button("choose", l.choose_something()).on_click(cx.listener(
            move |this, _, window, cx| {
                this.choose_files(wants, window, cx);
            },
        ));
        over_page(cx)
            .child(spoken(words).list())
            .child(answers(Some(none), choose))
    }

    /// The page itself, with what is to be said about it.
    fn content(&self, page: &Page, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let wants = page.wants_files;
        let above = match (&page.dialog, wants) {
            (Some(dialog), _) => Some(self.dialog(page, dialog, cx)),
            (None, Some(wants)) => Some(self.wants_files(wants, cx)),
            _ => None,
        };
        let above = above.map(|card| {
            div()
                .absolute()
                .top(pt(12.))
                .left(pt(12.))
                .right(pt(12.))
                .flex()
                .justify_center()
                .child(card)
        });
        // The page goes on below it, because it is the way to the browser.
        let instead = self.instead(page, cx).map(|state| {
            let ground = cx.palette().pane;
            state.absolute().inset_0().occlude().bg(ground)
        });
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .child(self.canvas.clone())
            .children(instead)
            .children(above)
            // Files can also be dropped on the page once it has asked for them.
            .on_drop(cx.listener(move |this, files: &ExternalPaths, _, cx| {
                if wants.is_some() {
                    this.send_files(files.paths().to_vec(), cx);
                }
            }))
    }

    /// What is seen in place of a page that has nothing to show.
    fn instead(&self, page: &Page, cx: &mut Context<Self>) -> Option<Div> {
        let l = cx.language();
        if page.crashed {
            let address = page.address.clone();
            let again = main_button("again", l.load_page_again()).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.go(Go::To(address.clone()), cx);
                },
            ));
            let state = empty_state(l.page_crashed(), l.page_crashed_about(), cx);
            return Some(state.child(again.mt(pt(8.))));
        }
        let is_the_users = page.opener.is_none() && page.control != Control::Agent;
        (is_the_users && is_empty(page) && !page.loading)
            .then(|| empty_state(l.empty_page(), l.empty_page_about(), cx))
    }
}

/// Whose words a dialog holds. Any page can claim anything in it.
fn site(address: &str) -> String {
    let host = address.split_once("://").map_or(address, |(_, rest)| rest);
    let host = host.split(['/', '?', '#']).next().unwrap_or_default();
    // What stands before it is a name for the server, which could look like another one.
    host.rsplit('@').next().unwrap_or_default().to_owned()
}

/// A card that lies over the page.
fn over_page(cx: &App) -> Div {
    div()
        .v_flex()
        .occlude()
        .w_full()
        .max_w(pt(380.))
        .gap(pt(8.))
        .p(pt(12.))
        .floating(cx)
}

fn answers(no: Option<impl IntoElement>, yes: impl IntoElement) -> Div {
    div()
        .flex()
        .justify_end()
        .gap(pt(6.))
        .children(no)
        .child(yes)
}

/// A thin line above a page that loads.
fn loading(cx: &App) -> impl IntoElement + use<> {
    let line = div()
        .absolute()
        .bottom_0()
        .h(pt(2.))
        .bg(cx.palette().blue.sign);
    match cx.reduce_motion() {
        true => line.left_0().w_full().into_any_element(),
        false => line
            .with_animation(
                "loading",
                Animation::new(Duration::from_millis(1200)).repeat(),
                |line, passed| line.left(relative(passed * 1.3 - 0.3)).w(relative(0.3)),
            )
            .into_any_element(),
    }
}

impl Focusable for PageView {
    /// The keyboard goes to the page, or to the address as long as there is none.
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        let page = self.web.read(cx).find(self.page);
        match page.is_some_and(|(_, page)| is_empty(page)) {
            true => self.address.focus_handle(cx),
            false => self.canvas.focus_handle(cx),
        }
    }
}

impl Render for PageView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = div()
            .id("page-view")
            .key_context(CONTEXT)
            .v_flex()
            .size_full();
        let web = self.web.read(cx);
        let known = web.find(self.page).map(|(id, page)| (id, page.clone()));
        let Some((session, page)) = known else {
            return view;
        };
        let session = self.desk.read(cx).workbench().session(session).cloned();
        let Some(session) = session else { return view };
        self.fill_fields(&page, window, cx);
        view.on_action(cx.listener(|this, _: &ClosePage, _, cx| {
            this.web.read(cx).close(this.page);
        }))
        .on_action(cx.listener(|this, _: &EditAddress, window, cx| this.edit_address(window, cx)))
        .on_action(cx.listener(|this, _: &Reload, _, cx| this.go(Go::Reload, cx)))
        .on_action(cx.listener(|this, _: &GoBack, _, cx| this.go(Go::Back, cx)))
        .on_action(cx.listener(|this, _: &GoForward, _, cx| this.go(Go::Forward, cx)))
        .child(self.bar(&session, &page, cx))
        .children(self.request(&session, &page, cx))
        .child(self.content(&page, cx))
    }
}

fn looks_like_address(typed: &str) -> bool {
    let typed = typed.trim();
    if typed.is_empty() || typed.chars().any(char::is_whitespace) {
        return false;
    }
    if ["about:", "blob:", "data:", "javascript:"]
        .iter()
        .any(|prefix| typed.starts_with(prefix))
    {
        return true;
    }
    let rest = match typed.split_once("://") {
        Some((scheme, rest)) => {
            let ok_scheme = !scheme.is_empty()
                && scheme
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c));
            if !ok_scheme || rest.is_empty() {
                return false;
            }
            rest
        }
        None => {
            if let Some((scheme, target)) = typed.split_once(':')
                && !scheme.is_empty()
                && scheme.chars().all(|c| c.is_ascii_alphabetic())
                && !target.starts_with(|c: char| c.is_ascii_digit())
            {
                return !target.is_empty();
            }
            typed
        }
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, hp)| hp);
    if host_port.starts_with('[') && host_port.contains(']') {
        return true;
    }
    let (host, port) = match host_port.rsplit_once(':') {
        Some((h, p)) if !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => (h, Some(p)),
        _ => (host_port, None),
    };
    if host.is_empty() {
        return false;
    }
    host.eq_ignore_ascii_case("localhost") || host.contains('.') || port.is_some()
}
