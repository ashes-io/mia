//! One session in the mode that it has: as a conversation, or in the agent's own interface.

use std::{ops::Range, sync::Arc};

use gpui_kit::{
    component::{ActiveTheme as _, StyledExt as _, WindowExt as _},
    prelude::*,
    *,
};
use mia_domain::{Mode, SessionId};
use mia_language::completion::in_words;
use mia_terminal::Terminal;

use crate::{
    ActiveLanguage as _, ActivePalette as _, ActiveZoom as _, Closeup, TerminalPane,
    TerminalPaneEvent, TerminalTheme, TextSize as _,
    album::{Album, Thing},
    composer::queue,
    conversation::Conversation,
    link::open_link,
    pt, radius, service_files,
    setup::Setup,
    small_button, spoken,
    standing::standing,
    terminal::{CONTEXT as TERMINAL_CONTEXT, FindText, PasteClipboard, PendingInput},
    window::desk::{Desk, Finds, confirm_delete_session},
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shown {
    Waiting,
    Conversation(EntityId),
    Terminal(EntityId),
}

pub struct SessionView {
    desk: Entity<Desk>,
    session: SessionId,
    closeup: Entity<Closeup>,
    album: Entity<Album>,
    /// Kept while the agent shows its own interface, so that it is found as it was left.
    conversation: Option<Entity<Conversation>>,
    /// Below the agent's own interface.
    setup: Entity<Setup>,
    /// For as long as the program runs whose interface it shows.
    pane: Option<Entity<TerminalPane>>,
    /// Which part is on screen, and has got the keyboard if that was wanted.
    shown: Option<Shown>,
    /// The keyboard is wanted here as soon as there is something that can take it.
    wants_focus: bool,
    focus: FocusHandle,
    /// Holds the keyboard and what is typed while a running program's terminal is on its way.
    waiting_focus: FocusHandle,
    pending: Vec<PendingInput>,
    preedit: String,
    _waiting_subscriptions: [Subscription; 2],
}

impl SessionView {
    pub fn new(
        session: SessionId,
        desk: &Entity<Desk>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let closeup = desk.update(cx, |desk, cx| desk.closeup(session, cx));
        let host = desk.read(cx).host().clone();
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        cx.observe(&closeup, |view, closeup, cx| {
            // A conversation follows the closeup by itself.
            let terminal = closeup.read(cx).terminal();
            let shown = view.pane.as_ref().map(|pane| pane.read(cx).terminal());
            let is_shown = match (terminal, shown) {
                (Some(terminal), Some(shown)) => Arc::ptr_eq(terminal, shown),
                (None, None) => true,
                _ => false,
            };
            if !is_shown {
                view.pane = None;
                cx.notify();
            }
        })
        .detach();
        cx.subscribe_in(desk, window, |view, _, Finds(session), window, cx| {
            if let Some(pane) = &view.pane
                && *session == view.session
            {
                pane.update(cx, |pane, cx| pane.open_find(&FindText, window, cx));
            }
        })
        .detach();
        let waiting_focus = cx.focus_handle();
        let waiting_subscriptions = [
            cx.on_focus(&waiting_focus, window, |_, _, cx| cx.notify()),
            cx.on_blur(&waiting_focus, window, |view, _, _| {
                view.pending.clear();
                view.preedit.clear();
            }),
        ];
        Self {
            desk: desk.clone(),
            session,
            setup: cx.new(|cx| Setup::new(session, desk, &closeup, cx)),
            closeup,
            album: cx.new(|_| Album::new(Some(session), host)),
            conversation: None,
            pane: None,
            shown: None,
            wants_focus: false,
            focus: cx.focus_handle(),
            waiting_focus,
            pending: Vec::new(),
            preedit: String::new(),
            _waiting_subscriptions: waiting_subscriptions,
        }
    }

    /// Gives the keyboard to whatever the user talks to the agent with. If that is on screen it
    /// happens at once, so that the next key goes there.
    pub fn take_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.desk.read(cx).workbench().session(self.session);
        let speaks = match session.map(|session| (session.mode, session.state.has_program())) {
            Some((Mode::Chat, _)) => Some(self.conversation(window, cx).focus_handle(cx)),
            Some((Mode::Terminal, _)) if self.pane.is_some() => {
                self.pane.as_ref().map(|it| it.focus_handle(cx))
            }
            Some((Mode::Terminal, true)) => Some(self.waiting_focus.clone()),
            _ => None,
        };
        if let Some(focus) = speaks {
            return window.focus(&focus, cx);
        }
        window.focus(&self.focus, cx);
        self.wants_focus = true;
        cx.notify();
    }

    fn conversation(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Conversation> {
        let (session, desk, album) = (self.session, &self.desk, &self.album);
        let new = || cx.new(|cx| Conversation::new(session, desk, album, window, cx));
        self.conversation.get_or_insert_with(new).clone()
    }

    fn pane(
        &mut self,
        terminal: Arc<Terminal>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TerminalPane> {
        let theme = TerminalTheme::of(cx.theme().mode, cx.language())
            .sized(self.desk.read(cx).terminal_font() as f32 * cx.zoom().factor());
        let new = || {
            let pane = cx.new(|cx| TerminalPane::new(terminal, theme.clone(), window, cx));
            cx.subscribe(&pane, |view, _, event, cx| match event {
                TerminalPaneEvent::OpenLink(url) => open_link(url, cx),
                TerminalPaneEvent::Paste(item) => view.name(Thing::pasted(item), cx),
            })
            .detach();
            pane
        };
        let pane = self.pane.get_or_insert_with(new).clone();
        pane.update(cx, |pane, cx| pane.set_theme(theme, cx));
        pane
    }

    /// Writes into the agent's own interface where these things are. For that, mia first makes
    /// files of the pictures.
    fn name(&self, things: Vec<Thing>, cx: &mut Context<Self>) {
        let Some(terminal) = self.closeup.read(cx).terminal().cloned() else {
            return;
        };
        let (host, session) = (self.desk.read(cx).host().clone(), self.session);
        let places: Vec<_> = things
            .into_iter()
            .map(|thing| service_files::stage_for_session(host.clone(), session, thing, cx))
            .collect();
        let desk = self.desk.clone();
        cx.spawn(async move |_, cx| {
            for place in places {
                match place.await {
                    Ok(file) => terminal.paste(&in_words(&file)),
                    Err(refused) => desk.update(cx, |desk, cx| desk.refuse(refused, cx)),
                }
            }
        })
        .detach();
    }
}

impl Render for SessionView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let session = self.desk.read(cx).workbench().session(self.session);
        let Some(session) = session.cloned() else {
            return div().into_any_element();
        };
        let terminal = self.closeup.read(cx).terminal().cloned();
        let has_focus =
            self.focus.contains_focused(window, cx) || self.waiting_focus.is_focused(window);
        let mut arrived_pane = None;
        let (content, speaks) = match (session.mode, terminal) {
            (Mode::Chat, _) => {
                self.pending.clear();
                self.preedit.clear();
                let conversation = self.conversation(window, cx);
                let speaks = (
                    Shown::Conversation(conversation.entity_id()),
                    conversation.focus_handle(cx),
                );
                (conversation.into_any_element(), Some(speaks))
            }
            (Mode::Terminal, Some(terminal)) => {
                let pane = self.pane(terminal, window, cx);
                arrived_pane = Some(pane.clone());
                let speaks = (Shown::Terminal(pane.entity_id()), pane.focus_handle(cx));
                let pane = div()
                    .size_full()
                    .drag_over::<ExternalPaths>(|over, _, _, cx| over.bg(cx.palette().quiet))
                    .on_drop(cx.listener(|view, files: &ExternalPaths, _, cx| {
                        view.name(Thing::files(files), cx);
                    }))
                    .child(pane);
                (pane.into_any_element(), Some(speaks))
            }
            (Mode::Terminal, None) => {
                let standing = standing(&self.desk, &session, &self.closeup, cx);
                let standing = div()
                    .v_flex()
                    .size_full()
                    .items_center()
                    .justify_center()
                    .p(pt(20.))
                    .child(div().max_w(pt(460.)).children(standing));
                if session.state.has_program() {
                    let view = cx.entity();
                    let waiting_focus = self.waiting_focus.clone();
                    let input_catcher = canvas(
                        |_, _, _| (),
                        move |bounds, (), window, cx| {
                            window.handle_input(
                                &waiting_focus,
                                ElementInputHandler::new(bounds, view.clone()),
                                cx,
                            );
                        },
                    )
                    .absolute()
                    .inset_0();
                    let waiting = div()
                        .id("waiting-terminal")
                        .relative()
                        .size_full()
                        .key_context(TERMINAL_CONTEXT)
                        .track_focus(&self.waiting_focus)
                        .on_action(cx.listener(|view, _: &PasteClipboard, _, cx| {
                            view.pending
                                .push(PendingInput::Paste(cx.read_from_clipboard()));
                        }))
                        .on_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
                            view.pending.push(PendingInput::KeyDown(event.clone()));
                            cx.stop_propagation();
                        }))
                        .on_key_up(cx.listener(|view, event: &KeyUpEvent, _, _| {
                            view.pending.push(PendingInput::KeyUp(event.clone()));
                        }))
                        .child(standing)
                        .child(input_catcher);
                    let speaks = (Shown::Waiting, self.waiting_focus.clone());
                    (waiting.into_any_element(), Some(speaks))
                } else {
                    self.pending.clear();
                    self.preedit.clear();
                    (standing.into_any_element(), None)
                }
            }
        };
        match speaks {
            // What the user types belongs to the dialog. This waits until it is closed.
            Some(_) if !has_focus && window.has_active_dialog(cx) => {}
            Some((content, focus)) => {
                let is_new = self.shown.replace(content) != Some(content);
                // Whatever the user has pressed here keeps the keyboard for as long as it is there.
                let wants_focus = std::mem::take(&mut self.wants_focus);
                if wants_focus || (is_new && has_focus) {
                    let replay = arrived_pane.map(|pane| {
                        let pending = std::mem::take(&mut self.pending);
                        let preedit = std::mem::take(&mut self.preedit);
                        (pane, pending, preedit)
                    });
                    window.defer(cx, move |window, cx| {
                        window.focus(&focus, cx);
                        if let Some((pane, pending, preedit)) = replay
                            && (!pending.is_empty() || !preedit.is_empty())
                        {
                            pane.update(cx, |pane, cx| {
                                pane.replay(pending, preedit, window, cx);
                            });
                        }
                    });
                } else if arrived_pane.is_some() {
                    self.pending.clear();
                    self.preedit.clear();
                }
            }
            None => self.shown = None,
        }
        // What was said in Chat mode may still wait. There the composer shows it.
        let line = cx.palette().line;
        let queue = match session.mode {
            Mode::Chat => None,
            Mode::Terminal => queue(&self.desk, &session, None, cx),
        };
        let queue = queue.map(|it| div().border_t_1().border_color(line).child(it));
        let setup = (session.mode == Mode::Terminal).then(|| self.setup.clone());
        let archived_banner = session.archived.then(|| {
            let l = cx.language();
            let p = cx.palette();
            let id = session.id;
            let desk_unarchive = self.desk.clone();
            let desk_delete = self.desk.clone();
            div()
                .id("archived-session-banner")
                .h_flex()
                .flex_none()
                .flex_wrap()
                .justify_between()
                .gap(pt(8.))
                .mx(pt(12.))
                .mt(pt(4.))
                .px(pt(12.))
                .py(pt(6.))
                .rounded(radius::CARD)
                .bg(p.quiet)
                .child(spoken(l.session_is_archived()).second().text_color(p.soft))
                .child(
                    div()
                        .h_flex()
                        .flex_none()
                        .gap(pt(6.))
                        .child(
                            small_button("unarchive-session", l.unarchive_session()).on_click(
                                move |_, _, cx| {
                                    desk_unarchive.update(cx, |desk, cx| {
                                        desk.archive_session(id, false, cx);
                                    });
                                },
                            ),
                        )
                        .child(small_button("delete-session", l.delete_session()).on_click(
                            move |_, window, cx| {
                                confirm_delete_session(&desk_delete, id, window, cx);
                            },
                        )),
                )
        });
        div()
            .v_flex()
            .size_full()
            .track_focus(&self.focus)
            .children(archived_banner)
            .child(div().flex_1().min_h_0().child(content))
            .children(queue)
            .children(setup)
            .into_any_element()
    }
}

impl EntityInputHandler for SessionView {
    fn text_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        None
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: 0..0,
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        (!self.preedit.is_empty()).then(|| 0..self.preedit.encode_utf16().count())
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.preedit.clear();
    }

    fn paste(&mut self, item: ClipboardItem, _: &mut Window, _: &mut Context<Self>) {
        self.pending.push(PendingInput::Paste(Some(item)));
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        self.preedit.clear();
        self.pending.push(PendingInput::Text(text.to_owned()));
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        self.preedit = text.to_owned();
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(Bounds::new(bounds.origin, Size::default()))
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}
