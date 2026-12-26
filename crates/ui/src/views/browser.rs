//! The part of the side panel with the pages of the current session.

use gpui_kit::{component::StyledExt as _, prelude::*, *};
use mia_browser::{Page, Refusal};
use mia_domain::{PageId, SessionId};

use super::PageView;
use crate::{
    ActiveLanguage as _, ActivePalette as _, Icon, Row, TextSize as _,
    browser::{BrowserProgram, Note, Web, no_browser},
    button, empty_state, icon_button,
    link::{can_open, open_link},
    main_button, pt, section_label, spoken,
    window::{
        desk::Desk,
        pane::{Content, Ghost, Held},
    },
};

pub fn open(desk: &Entity<Desk>, _: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| Pages::new(desk, cx)).into()
}

struct Pages {
    desk: Entity<Desk>,
    web: Entity<Web>,
    /// The page in front of those that have no pane of their own.
    shown: Option<Entity<PageView>>,
    /// The user has asked for a new page, and gets the keyboard there once it is open.
    is_awaited: bool,
}

impl Pages {
    fn new(desk: &Entity<Desk>, cx: &mut Context<Self>) -> Self {
        let web = desk.read(cx).web().clone();
        let program = desk.read(cx).browser_program().clone();
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        cx.observe(&web, |_, _, cx| cx.notify()).detach();
        cx.observe(&program, |_, _, cx| cx.notify()).detach();
        Self {
            desk: desk.clone(),
            web,
            shown: None,
            is_awaited: false,
        }
    }

    /// Opens a page for the user, an empty one if there is no address.
    fn open_page(&mut self, session: SessionId, address: Option<&str>, cx: &mut Context<Self>) {
        // A browser may have been installed or removed since.
        let program = self.desk.read(cx).browser_program().clone();
        program.update(cx, BrowserProgram::look_again);
        self.is_awaited = true;
        self.web
            .update(cx, |web, cx| web.open(session, address, cx));
    }

    /// The page to show here. No page is seen in two places, because it has one size.
    fn front(&self, session: SessionId, cx: &App) -> Option<PageId> {
        let panes = self.desk.read(cx).panes();
        let web = self.web.read(cx);
        let pages = web.front(session).into_iter().chain(web.pages(session));
        let has_pane = |page| panes.pane_of(&Content::Page(session, page)).is_some();
        pages.map(|page| page.id).find(|page| !has_pane(*page))
    }

    /// Shows the page in front.
    fn follow(&mut self, session: SessionId, window: &mut Window, cx: &mut Context<Self>) {
        let front = self.front(session, cx);
        let shown = self.shown.as_ref().map(|view| view.read(cx).page());
        if shown != front {
            let view = |page| cx.new(|cx| PageView::new(page, &self.desk, window, cx));
            self.shown = front.map(view);
        }
        if let Some(view) = &self.shown
            && !self.web.read(cx).is_opening(session)
            && std::mem::take(&mut self.is_awaited)
        {
            window.focus(&view.focus_handle(cx), cx);
        }
    }

    fn list(&self, session: SessionId, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = cx.language();
        let web = self.web.read(cx);
        let pages = web.pages(session);
        let front = self.front(session, cx);
        let rows: Vec<_> = (pages.iter())
            .map(|page| self.row(session, page, Some(page.id) == front, cx))
            .collect();
        let open = icon_button("new-page", Icon::Add, l.new_page())
            .on_click(cx.listener(move |this, _, _, cx| this.open_page(session, None, cx)));
        div()
            .v_flex()
            .flex_none()
            .px(pt(8.))
            .pb(pt(8.))
            .child(
                div()
                    .h_flex()
                    .child(section_label(l.pages(), pages.len(), cx).flex_1())
                    .child(open),
            )
            .child(
                div()
                    .id("pages")
                    .role(Role::List)
                    .aria_label(l.pages())
                    .test_support()
                    // More of them leave too little room for the page.
                    .max_h(pt(4.5 * 27.))
                    .overflow_y_scroll()
                    .children(rows),
            )
    }

    fn row(
        &self,
        session: SessionId,
        page: &Page,
        is_shown: bool,
        cx: &App,
    ) -> impl IntoElement + use<> {
        let l = cx.language();
        let p = cx.palette();
        let id = page.id;
        let name = l.page_name(page);
        let content = Content::Page(session, id);
        let (web, desk, dragged) = (self.web.clone(), self.desk.clone(), self.desk.clone());
        let has_pane = desk.read(cx).panes().pane_of(&content).is_some();
        let front = web.clone();
        let color = if page.loading { p.blue.sign } else { p.faint };
        let row = Row::new(("page", id.0), name.clone(), move |event, _, cx| {
            if has_pane || event.modifiers().secondary(cx) {
                desk.update(cx, |desk, cx| desk.open_beside(content, cx));
            } else {
                front.update(cx, |web, cx| web.show(session, id, cx));
            }
        })
        .icon(Icon::Browser.regular().text_color(color))
        .selected(is_shown)
        .on_drag(Held::Content(content), move |grip, _, cx| {
            Ghost::new(&dragged, Some(content), None, grip.x, cx)
        });
        let beside = (!has_pane).then(|| {
            let desk_beside = self.desk.clone();
            icon_button(
                ("beside", id.0),
                Icon::SplitRight,
                l.open_page_in_pane(&name),
            )
            .on_click(move |_, _, cx| {
                desk_beside.update(cx, |desk, cx| desk.open_beside(content, cx));
            })
        });
        div()
            .h_flex()
            .gap(pt(2.))
            .child(div().flex_1().min_w_0().child(row))
            .children(beside)
            .child(
                icon_button(("close", id.0), Icon::Close, l.close_page(&name))
                    .on_click(move |_, _, cx| web.read(cx).close(id)),
            )
    }

    /// What there is to see while no page is open.
    fn no_page(&self, session: SessionId, cx: &mut Context<Self>) -> AnyElement {
        let l = cx.language();
        let web = self.web.read(cx);
        if web.is_opening(session) {
            let state = empty_state(l.page_opening(), l.page_opening_about(), cx);
            return state.size_full().into_any_element();
        }
        if !web.pages(session).is_empty() {
            let state = empty_state(l.pages_have_panes(), l.pages_have_panes_about(), cx);
            return state.size_full().into_any_element();
        }
        let found = self.desk.read(cx).browser_program().read(cx).found();
        let refusal = web.refusal(session);
        // Whether it starts can only be told by starting it.
        let missing = match refusal {
            Some(Refusal::NoBrowser(reason)) => Some(reason),
            _ => found.and_then(|found| found.as_ref().err()),
        };
        if let Some(reason) = missing {
            return div()
                .id("no-browser")
                .size_full()
                .overflow_y_scroll()
                .p(pt(16.))
                .child(no_browser(reason, &self.desk, cx))
                .into_any_element();
        }
        let lost = web.lost(session).map(str::to_owned);
        let (state, label) = match (refusal, &lost) {
            (Some(refusal), _) => (
                empty_state(l.page_not_opened(), refusal.to_string(), cx),
                l.open_a_page(),
            ),
            (None, Some(_)) => (
                empty_state(l.browser_ended(), l.browser_ended_about(), cx),
                l.open_page_again(),
            ),
            (None, None) => (
                empty_state(l.no_page(), l.no_page_about(), cx),
                l.open_a_page(),
            ),
        };
        let open = main_button("open-page", label).on_click(cx.listener(move |this, _, _, cx| {
            this.open_page(session, lost.as_deref(), cx);
        }));
        state.size_full().child(open.mt(pt(8.))).into_any_element()
    }
}

/// What has happened beside the pages of a session, until the user puts it away.
pub fn notes(session: SessionId, web: &Entity<Web>, cx: &App) -> Vec<Stateful<Div>> {
    let notes = web.read(cx).notes(session).take(3).enumerate();
    let note = |(nth, note): (usize, &Note)| {
        let l = cx.language();
        let (icon, words, act) = match note {
            Note::Downloaded(file) => {
                let name = file
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                let words = l.file_downloaded(&name);
                let file = file.clone();
                let show = if web.read(cx).is_here() {
                    button("show", l.show_in_folder())
                        .on_click(move |_, _, cx| cx.reveal_path(&file))
                } else {
                    let web_for_save = web.clone();
                    let suggested = name.clone();
                    button("save", l.save_download()).on_click(move |_, window, cx| {
                        let start_dir = std::env::home_dir()
                            .map(|h| h.join("Downloads"))
                            .filter(|d| d.is_dir())
                            .or_else(std::env::home_dir)
                            .unwrap_or_else(std::env::temp_dir);
                        let chosen = cx.prompt_for_new_path(&start_dir, Some(&suggested));
                        let fetched = Web::read_download(&web_for_save, session, &file, cx);
                        window
                            .spawn(cx, async move |_| {
                                let (Ok(Ok(Some(dest))), Ok(bytes)) = (chosen.await, fetched.await)
                                else {
                                    return;
                                };
                                let _ = std::fs::write(dest, bytes);
                            })
                            .detach();
                    })
                };
                (Icon::Read, words, Some(show))
            }
            Note::LedOut(address) => {
                let to = address.clone();
                let open = can_open(address).then(|| {
                    button("open", l.open_outside()).on_click(move |_, _, cx| open_link(&to, cx))
                });
                (Icon::Open, l.address_leads_out(address), open)
            }
        };
        let (web, note) = (web.clone(), note.clone());
        let dismiss =
            icon_button("dismiss", Icon::Close, l.dismiss_note()).on_click(move |_, _, cx| {
                web.update(cx, |web, cx| web.dismiss(session, &note, cx));
            });
        div()
            .id(("note", nth))
            .h_flex()
            .flex_none()
            .min_h(pt(36.))
            .pl(pt(12.))
            .pr(pt(8.))
            .gap(pt(6.))
            .child(icon.regular().flex_none().text_color(cx.palette().faint))
            .child(spoken(words).detail().flex_1().min_w_0().truncate())
            .children(act)
            .child(dismiss)
    };
    notes.map(note).collect()
}

impl Render for Pages {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let panel = div().id("browser").test_support().v_flex().size_full();
        let Some(session) = self.desk.read(cx).current().map(|session| session.id) else {
            return panel;
        };
        self.follow(session, window, cx);
        let has_pages = !self.web.read(cx).pages(session).is_empty();
        let list = has_pages.then(|| self.list(session, cx));
        let content = match &self.shown {
            Some(view) => view.clone().into_any_element(),
            None => self.no_page(session, cx),
        };
        panel
            .children(list)
            .child(div().flex_1().min_h_0().child(content))
            .children(notes(session, &self.web, cx))
    }
}
