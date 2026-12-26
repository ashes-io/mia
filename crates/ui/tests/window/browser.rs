//! The pages of a session, beside it.

use std::{path::PathBuf, rc::Rc, sync::Arc};

use gpui_kit::{
    AppContext as _, Bounds, ClipboardItem, ElementInputHandler, EntityInputHandler as _,
    ExternalPaths, FileDropEvent, Modifiers, MouseButton, Pixels, Point, Role, ScrollDelta,
    ScrollEvent, TestAppContext, VisualTestContext, point, px, size,
    test::{ElementSnapshot, TestInput, TestWindowExt as _},
};
use mia_browser::{
    Button, Control, Dialog, DialogKind, Event, Fetched, Go, Input, Key, Menu, NoBrowser, Page,
    PageId, Pointer, Program, Rect, Refusal, Screen, Source, WantsFiles,
};
use mia_domain::Wish;
use mia_ui::{PageCanvas, Web, Zoom, choose_zoom};
use serde_json::json;

use crate::{
    conversation::{SESSION, idle, looking_at},
    sample::{Backstage, Did, Scripted, Talk, ago, id, page},
    user::User,
};

const SITE: &str = "https://example.com/docs";

impl User<'_> {
    fn browser(&self) -> Scripted {
        self.backstage.browser.clone()
    }

    /// The agent of the session on the stage opens this page.
    fn gets(&mut self, page: Page) {
        self.browser().opens(id(SESSION), page);
        self.cx.run_until_parked();
    }

    /// Something about a page changes.
    fn turns(&mut self, page: u32, change: impl FnOnce(&mut Page)) {
        self.browser().turn(PageId(page), change);
        self.cx.run_until_parked();
    }

    fn hears(&mut self, event: Event) {
        self.browser().tell(event);
        self.cx.run_until_parked();
    }

    /// Where the page itself is seen.
    fn page(&mut self) -> Bounds<Pixels> {
        self.see(|window| window.within("browser").find("page").bounds())
    }

    /// The pages in the list, with the one that is shown.
    fn listed(&mut self) -> Vec<(String, bool)> {
        self.see(|window| {
            let rows = window.within("pages").find_all_by_role(Role::Button);
            let row = |it: &ElementSnapshot| {
                (it.label().unwrap().to_owned(), it.selected() == Some(true))
            };
            let rows = rows.iter().map(row);
            rows.filter(|(name, _)| {
                !name.starts_with("Close ")
                    && !(name.starts_with("Open ") && name.ends_with(" in a pane"))
            })
            .collect()
        })
    }

    /// Gives a page of the list a pane of its own.
    fn beside(&mut self, page: &str) {
        let row = self.place_in("pages", page);
        self.click_at_holding(Modifiers::control(), row);
    }

    fn address(&mut self) -> String {
        self.find("Address").value().unwrap_or_default().to_owned()
    }

    /// Whether this can be pressed.
    fn can(&mut self, name: &str) -> bool {
        self.find(name).disabled() != Some(true)
    }

    /// Presses the page this far from its corner.
    fn press_page(&mut self, x: f32, y: f32) {
        let pressed = self.press_at(x, y);
        assert!(pressed.is_some(), "the page was pressed");
    }

    /// The same. Returns where the page thinks that it was pressed.
    fn press_at(&mut self, x: f32, y: f32) -> Option<mia_browser::Point> {
        let corner = self.page().origin;
        self.click_at(MouseButton::Left, corner + point(px(x), px(y)));
        let mut did = self.browser().done().into_iter();
        did.find_map(|did| match did {
            Did::Input(Input::Pointer(at, Pointer::Press(_), _)) => Some(at),
            _ => None,
        })
    }
}

fn row(title: &str, is_shown: bool) -> (String, bool) {
    (title.into(), is_shown)
}

fn docs() -> Page {
    page(1, SITE, "The docs")
}

fn at(x: f64, y: f64) -> mia_browser::Point {
    mia_browser::Point { x, y }
}

fn key(keys: &str) -> Key {
    Key::parse(keys).expect("there is such a key")
}

async fn beside(cx: &mut TestAppContext, pages: impl IntoIterator<Item = Page>) -> User<'_> {
    let mut user = looking_at(idle(), Talk::default(), cx).await;
    for page in pages {
        user.gets(page);
    }
    user
}

/// Someone who has opened the panel, though there is no page.
async fn without_a_page(cx: &mut TestAppContext) -> User<'_> {
    let mut user = beside(cx, []).await;
    user.click("Side panel");
    user.click("Browser");
    user
}

#[gpui_kit::test]
async fn a_page_that_the_agent_opens_is_shown_beside_its_session(cx: &mut TestAppContext) {
    let mut user = beside(cx, []).await;
    assert!(!user.sees("Close the side panel"));
    user.gets(docs());
    assert_eq!(user.listed(), [row("The docs", true)]);
    assert_eq!(user.address(), SITE);
    assert!(user.sees("Claude Code is using this page"));
    assert_eq!(user.browser().seen().unwrap().0, PageId(1));

    // With its last page the panel goes, as it came by itself.
    user.click("Close The docs");
    assert_eq!(user.browser().done(), [Did::Close(PageId(1))]);
    assert!(!user.sees("Close the side panel"));
}

#[gpui_kit::test]
async fn the_pages_of_a_session_are_listed(cx: &mut TestAppContext) {
    let child = Page {
        opener: Some(PageId(1)),
        ..page(3, "https://example.com/child", "")
    };
    let mut user = beside(cx, [docs(), page(2, "https://b.example/", "Second"), child]).await;
    let child = "https://example.com/child";
    assert_eq!(
        user.listed(),
        [
            row("The docs", false),
            row("Second", false),
            row(child, true)
        ]
    );
    // From a page one gets back to where it was opened.
    user.click(&format!("Close {child}"));
    assert_eq!(user.listed(), [row("The docs", true), row("Second", false)]);
    user.click("Second");
    assert_eq!(user.address(), "https://b.example/");
    assert_eq!(user.browser().seen().unwrap().0, PageId(2));

    user.browser().done();
    user.click("New page");
    let empty = Did::Open(id(SESSION), None);
    assert_eq!(user.browser().done(), [empty]);
    assert!(user.sees("An empty page"));
    // The keyboard is where the address goes.
    user.type_in("news.example");
    user.press("enter");
    let there = Did::Go(Go::To("news.example".into()));
    assert_eq!(user.browser().done(), [there]);
}

#[gpui_kit::test]
async fn a_page_gets_a_pane_of_its_own(cx: &mut TestAppContext) {
    let mut user = beside(cx, [docs(), page(2, "https://b.example/", "Second")]).await;
    let size = |user: &mut User| user.browser().seen().unwrap().1;
    let beside_its_session = size(&mut user);
    user.beside("Second");
    assert_eq!(user.browser().seen().unwrap().0, PageId(2));
    assert!(size(&mut user).width > beside_its_session.width);

    // The panel is still about its session, and shows what has no pane.
    user.press("ctrl-shift-b");
    assert_eq!(user.listed(), [row("The docs", true), row("Second", false)]);
    user.beside("The docs");
    assert!(user.sees("Its pages have panes of their own"));

    // It comes back with its pane closed, and takes its pane with it when it is closed itself.
    user.press("ctrl-shift-w");
    assert_eq!(user.listed(), [row("The docs", true), row("Second", false)]);
    user.click("Close Second");
    assert_eq!(user.listed(), [row("The docs", true)]);
    assert!(!user.sees("Close the pane"));
}

#[gpui_kit::test]
async fn keys_lead_out_of_a_page_that_has_a_pane(cx: &mut TestAppContext) {
    let mut user = beside(cx, [docs()]).await;
    user.beside("The docs");
    user.browser().done();
    user.press("alt-left");
    assert!(user.browser().done().contains(&Did::Go(Go::Back)));
    user.press("ctrl-shift-left");
    user.browser().done();
    user.type_in("Look at the docs");
    assert_eq!(user.browser().done(), []);
    assert_eq!(user.draft(), "Look at the docs");
}

#[gpui_kit::test]
async fn a_page_is_dragged_into_the_content_area(cx: &mut TestAppContext) {
    let mut user = beside(cx, [docs()]).await;
    let row = user.place_in("pages", "The docs");
    let stage = user.see(|window| window.find("stage").bounds());
    let right = stage.origin + point(stage.size.width * 0.9, stage.size.height * 0.5);
    user.hold(row, right);
    assert!(user.sees("Put it here"));
    user.drop_at(right);
    assert!(user.sees("Close the pane"));
    assert_eq!(user.browser().seen().unwrap().0, PageId(1));
}

#[gpui_kit::test]
async fn an_agent_does_not_take_away_a_page_that_the_user_works_on(cx: &mut TestAppContext) {
    let mut user = beside(cx, [docs()]).await;
    user.press_page(10., 10.);
    user.gets(page(2, "https://b.example/", "Second"));
    assert_eq!(user.listed(), [row("The docs", true), row("Second", false)]);
}

#[gpui_kit::test]
async fn the_address_field_leads_away_and_shows_where_one_is(cx: &mut TestAppContext) {
    let mut user = beside(cx, [docs()]).await;
    user.fill("Address", "example.org");
    // The page goes on meanwhile, and what is being typed stays.
    user.turns(1, |page| page.address = "https://example.com/other".into());
    assert_eq!(user.address(), "example.org");
    user.press("enter");
    let there = Did::Go(Go::To("example.org".into()));
    assert_eq!(user.browser().done(), [there]);
    user.turns(1, |page| page.address = "https://example.org/".into());
    assert_eq!(user.address(), "https://example.org/");

    // What was typed and not followed is given up.
    user.fill("Address", "nowhere");
    user.press_page(10., 10.);
    user.pause();
    assert_eq!(user.address(), "https://example.org/");
}

#[gpui_kit::test]
async fn one_goes_back_and_forward_and_loads_a_page_again(cx: &mut TestAppContext) {
    let mut user = beside(cx, [docs()]).await;
    assert!(!user.can("Back"));
    assert!(!user.sees("Forward"));
    user.turns(1, |page| {
        page.can_go_back = true;
        page.can_go_forward = true;
    });
    for name in ["Back", "Forward", "Reload"] {
        user.click(name);
    }
    let ways = [Go::Back, Go::Forward, Go::Reload].map(Did::Go);
    assert_eq!(user.browser().done(), ways);
    user.turns(1, |page| page.loading = true);
    user.click("Stop loading");
    assert_eq!(user.browser().done(), [Did::Go(Go::Stop)]);
    assert!(!user.sees("Reload"));
}

#[gpui_kit::test]
async fn mia_keeps_only_a_few_keys_for_itself(cx: &mut TestAppContext) {
    let mut user = beside(cx, [docs()]).await;
    user.press_page(10., 10.);
    user.press("ctrl-r f5 alt-left alt-right");
    let ways = [Go::Reload, Go::Reload, Go::Back, Go::Forward].map(Did::Go);
    let did = user.browser().done();
    let downs = |did: &[Did]| -> Vec<Did> {
        let is_up = |did: &&Did| !matches!(did, Did::Input(Input::KeyUp(_)));
        did.iter().filter(is_up).cloned().collect()
    };
    assert_eq!(downs(&did), ways);

    user.press("ctrl-k ctrl-f ctrl-1 tab shift-tab ctrl-c escape");
    let keys = [
        "Control+k",
        "Control+f",
        "Control+1",
        "Tab",
        "Shift+Tab",
        "Control+c",
        "Escape",
    ];
    let keys = keys.map(|it| Did::Input(Input::KeyDown(key(it))));
    assert_eq!(downs(&user.browser().done()), keys);

    user.press("ctrl-l");
    user.type_in("a.example");
    assert_eq!(user.address(), "a.example");
    user.press("ctrl-w");
    let closed = Some(Did::Close(PageId(1)));
    assert_eq!(user.browser().done().last(), closed.as_ref());
}

#[gpui_kit::test]
async fn pressing_the_page_takes_over_and_it_can_be_handed_back(cx: &mut TestAppContext) {
    let mut user = beside(cx, [docs()]).await;
    let corner = user.page().origin;
    user.point_at(corner + point(px(30.), px(40.)));
    user.turn_wheel(corner + point(px(30.), px(40.)), -120.);
    assert!(user.sees("Claude Code is using this page"));

    user.browser().done();
    user.click_at(MouseButton::Left, corner + point(px(30.), px(40.)));
    let held = mia_browser::Modifiers::default();
    let does = |pointer| Did::Input(Input::Pointer(at(30., 40.), pointer, held));
    let left = Button::Left;
    let expected = [
        does(Pointer::Move),
        does(Pointer::Press(left)),
        does(Pointer::Release(left)),
    ];
    assert_eq!(user.browser().done(), expected);
    assert!(user.sees("You have control"));

    user.click("Hand back to Claude Code");
    assert_eq!(
        user.browser().done().last(),
        Some(&Did::HandBack(PageId(1)))
    );
    assert!(user.sees("Claude Code is using this page"));
}

#[gpui_kit::test]
async fn a_page_stays_in_its_place_when_the_user_takes_over(cx: &mut TestAppContext) {
    let mut workbench = beside(cx, []).await.workbench();
    // In one of 572, only the words of who acts decide whether what comes after them fits.
    for width in (280..700).step_by(20).chain([572]) {
        let memory = workbench.settings.get_mut("window").unwrap();
        memory["side_width"] = json!(width);
        let known = Ok(Arc::new(workbench.clone()));
        let mut user = User::with(known, Backstage::default(), cx).await;
        user.gets(docs());
        let before = user.page();
        user.press_page(10., 10.);
        assert!(user.sees("You have control"));
        assert_eq!(user.page(), before, "in a panel of {width}");
    }
}

#[gpui_kit::test]
async fn one_can_take_over_without_touching_the_page(cx: &mut TestAppContext) {
    let mut user = beside(cx, [docs()]).await;
    user.click("Let me");
    assert_eq!(user.browser().done(), [Did::TakeControl]);
    assert!(user.sees("You have control"));
    user.press("a");
    let typed = Did::Input(Input::KeyDown(key("a")));
    assert_eq!(user.browser().done()[0], typed);
}

#[gpui_kit::test]
async fn an_agent_can_ask_the_user_to_take_over(cx: &mut TestAppContext) {
    let mut user = beside(cx, [docs(), page(2, "https://b.example/", "Second")]).await;
    let reason = String::from("Please log in. I wait here.");
    user.browser().turn(PageId(1), |page| {
        page.control = Control::User {
            asked: Some(reason.clone()),
        };
    });
    user.hears(Event::HandedOver(id(SESSION), PageId(1), reason));
    assert_eq!(user.listed()[0], row("The docs", true));
    assert!(user.sees("Please log in. I wait here."));
    user.click("Hand back to Claude Code");
    assert_eq!(user.browser().done(), [Did::HandBack(PageId(1))]);
}

#[gpui_kit::test]
async fn a_card_leads_to_the_page_that_the_agent_asks_about(cx: &mut TestAppContext) {
    let mut user = beside(cx, [docs(), page(2, "https://b.example/", "Second")]).await;
    let mut workbench = user.workbench();
    let wish = Wish::Page {
        page: PageId(2),
        reason: Some("Please log in.".into()),
    };
    workbench.sessions[0].page_requests.ask(wish, ago(1));
    user.show(Ok(workbench));
    user.click("Side panel");
    user.open("Waits for you");
    user.click_in("inbox", "Try out the new parser");
    assert_eq!(user.listed()[1], row("Second", true));
}

#[gpui_kit::test]
async fn a_ring_shows_where_the_agent_presses(cx: &mut TestAppContext) {
    let mut user = beside(cx, [docs()]).await;
    let ring = |user: &mut User| {
        user.act(|window, cx| window.render_frame(cx));
        let handle = user.handle;
        let found = user.cx.update_window(handle, |_, window, _| {
            window.try_find("ring").map(|ring| ring.bounds().center())
        });
        found.unwrap().map(|at| at.map(|it| it.round()))
    };
    assert_eq!(ring(&mut user), None);
    user.hears(Event::Pressed(PageId(1), at(100., 60.)));
    let corner = user.page().origin;
    let place: Point<Pixels> = corner + point(px(100.), px(60.));
    assert_eq!(ring(&mut user), Some(place.map(|it| it.round())));
    user.pause();
    assert_eq!(ring(&mut user), None);
}

#[gpui_kit::test]
async fn a_drag_goes_on_beyond_the_page(cx: &mut TestAppContext) {
    let mut user = beside(cx, [docs()]).await;
    let corner = user.page().origin;
    let mut window = VisualTestContext::from_window(user.handle, user.cx);
    let none = Modifiers::none();
    let left = MouseButton::Left;
    window.simulate_mouse_down(corner + point(px(5.), px(5.)), left, none);
    user.browser().done();
    let outside = corner - point(px(50.), px(0.));
    window.simulate_mouse_move(outside, left, none);
    window.simulate_mouse_up(outside, left, none);
    window.simulate_mouse_move(outside, None, none);
    let held = mia_browser::Modifiers::default();
    let does = |pointer| Did::Input(Input::Pointer(at(-50., 0.), pointer, held));
    let expected = [does(Pointer::Move), does(Pointer::Release(Button::Left))];
    assert_eq!(user.browser().done(), expected);
}

#[gpui_kit::test]
async fn the_wheel_scrolls_in_notches(cx: &mut TestAppContext) {
    let mut user = beside(cx, [docs()]).await;
    let place = user.page().center();
    let mut window = VisualTestContext::from_window(user.handle, user.cx);
    for delta in [
        ScrollDelta::Lines(point(0., -3.)),
        ScrollDelta::Pixels(point(px(-60.), px(0.))),
    ] {
        window.simulate_event(ScrollEvent {
            position: place,
            delta,
            ..Default::default()
        });
    }
    let wheels: Vec<_> = (user.browser().done().into_iter())
        .filter_map(|did| match did {
            Did::Input(Input::Pointer(_, Pointer::Wheel { right, down }, _)) => Some((right, down)),
            _ => None,
        })
        .collect();
    assert_eq!(wheels, [(0., 1.), (0.5, 0.)]);
}

#[gpui_kit::test]
fn composed_text_reaches_the_page_and_the_candidates_its_caret(cx: &mut TestAppContext) {
    cx.update(mia_ui::init);
    let browser = Scripted::default();
    browser.opens(id(SESSION), docs());
    browser.shows(Screen {
        caret: Some(Rect {
            at: at(70., 50.),
            width: 1.,
            height: 16.,
        }),
        ..Screen::default()
    });
    let web = cx.new(|cx| Web::new(Rc::new(browser.clone()), true, cx));
    cx.run_until_parked();
    let (pane, cx) = cx.add_window_view(|window, cx| {
        let pane = cx.new(|cx| PageCanvas::new(&web, PageId(1), window, cx));
        gpui_kit::component::Root::new(pane, window, cx)
    });
    let pane = pane.read_with(cx, |root, _| root.view().clone());
    let pane = pane.downcast::<PageCanvas>().unwrap();
    let caret = cx.update(|window, cx| {
        window.render_frame(cx);
        let handler = ElementInputHandler::new(Bounds::default(), pane.clone());
        let mut user = TestInput::new(handler, window);
        user.compose_text(None, "你 hao", Some(4..4), cx);
        assert_eq!(user.marked_text_range(cx), Some(0..5));
        user.commit_text("你好", cx);
        assert_eq!(user.marked_text_range(cx), None);
        pane.update(cx, |pane, cx| {
            pane.bounds_for_range(0..0, Bounds::default(), window, cx)
        })
    });
    let expected = Bounds::new(point(px(70.), px(50.)), size(px(1.), px(16.)));
    assert_eq!(caret, Some(expected));
    let composing = Input::Compose {
        text: "你 hao".into(),
        cursor: 4,
    };
    let expected = [composing, Input::Text("你好".into())].map(Did::Input);
    assert_eq!(browser.done(), expected);
}

#[gpui_kit::test]
async fn text_goes_between_the_page_and_the_desktop(cx: &mut TestAppContext) {
    let mut user = beside(cx, [docs()]).await;
    user.press_page(10., 10.);
    let theirs = ClipboardItem::new_string("from the desktop".into());
    user.cx.write_to_clipboard(theirs);
    user.press("ctrl-v");
    let expected = [
        Did::Offer("from the desktop".into()),
        Did::Input(Input::KeyDown(key("Control+v"))),
    ];
    assert_eq!(user.browser().done()[..2], expected);

    user.hears(Event::Copied("from the page".into()));
    let ours = user.cx.read_from_clipboard().and_then(|it| it.text());
    assert_eq!(ours.as_deref(), Some("from the page"));
}

#[gpui_kit::test]
async fn the_right_button_offers_what_can_be_done_there(cx: &mut TestAppContext) {
    let mut user = beside(cx, [docs()]).await;
    let place = user.page().origin + point(px(20.), px(20.));
    user.click_at(MouseButton::Right, place);
    user.browser().done();
    let link = "https://example.com/linked";
    let menu = Menu {
        link: Some(link.into()),
        can_copy: true,
        can_paste: false,
    };
    user.hears(Event::Menu(PageId(1), menu.clone()));
    user.click("Copy");
    let copy = Did::Input(Input::KeyDown(key("Control+c")));
    assert_eq!(user.browser().done()[0], copy);
    assert!(!user.sees("Copy the link"));

    user.hears(Event::Menu(PageId(1), menu.clone()));
    user.click("Copy the link");
    let copied = user.cx.read_from_clipboard().and_then(|it| it.text());
    assert_eq!(copied.as_deref(), Some(link));

    user.hears(Event::Menu(PageId(1), menu));
    user.click("Open the link in a new page");
    let open = Did::Open(id(SESSION), Some(link.into()));
    assert_eq!(user.browser().done().last(), Some(&open));
}

#[gpui_kit::test]
async fn what_a_page_asks_is_answered_over_it(cx: &mut TestAppContext) {
    let mut user = beside(cx, [docs()]).await;
    let asks = |kind, message: &str| {
        Some(Dialog {
            kind,
            message: message.into(),
            suggested: "blue".into(),
        })
    };
    user.turns(1, |page| {
        page.dialog = asks(DialogKind::Confirm, "Delete all?")
    });
    assert!(user.sees("example.com says"));
    assert!(user.sees("Delete all?"));
    user.click("Cancel");
    assert_eq!(user.browser().done(), [Did::Answer(false, None)]);
    assert!(!user.sees("Delete all?"));

    user.turns(1, |page| {
        page.dialog = asks(DialogKind::Prompt, "Which colour?")
    });
    user.fill("Which colour?", "green");
    user.click("OK");
    let green = Did::Answer(true, Some("green".into()));
    assert_eq!(user.browser().done(), [green]);

    user.turns(1, |page| page.dialog = asks(DialogKind::BeforeUnload, ""));
    user.click("Leave");
    assert_eq!(user.browser().done(), [Did::Answer(true, None)]);
}

#[gpui_kit::test]
async fn a_page_gets_the_files_it_wants(cx: &mut TestAppContext) {
    let mut user = beside(cx, [docs()]).await;
    user.turns(1, |page| page.wants_files = Some(WantsFiles::Many));
    user.click("Choose…");
    let files = vec![PathBuf::from("/a.png"), PathBuf::from("/b.png")];
    let chosen = files.clone();
    (user.cx).simulate_path_prompt_response(|_| Some(chosen));
    user.cx.run_until_parked();
    assert_eq!(user.browser().done(), [Did::Give(files)]);
    assert!(!user.sees("The page wants files"));

    user.turns(1, |page| page.wants_files = Some(WantsFiles::One));
    user.click("Give it none");
    assert_eq!(user.browser().done(), [Did::Give(Vec::new())]);

    user.turns(1, |page| page.wants_files = Some(WantsFiles::One));
    let position = user.page().center();
    let paths = ExternalPaths([PathBuf::from("/c.png")].into_iter().collect());
    let mut window = VisualTestContext::from_window(user.handle, user.cx);
    window.simulate_event(FileDropEvent::Entered { position, paths });
    window.simulate_event(FileDropEvent::Submit { position });
    let dropped = Did::Give(vec!["/c.png".into()]);
    assert_eq!(user.browser().done().last(), Some(&dropped));
}

#[gpui_kit::test]
async fn a_page_on_another_computer_uploads_the_files_it_wants(cx: &mut TestAppContext) {
    let local = tempfile::tempdir().unwrap();
    let report = local.path().join("report.csv");
    let note = local.path().join("note.txt");
    std::fs::write(&report, "id,total\n1,42\n").unwrap();
    std::fs::write(&note, "ship it").unwrap();

    let mut user = beside(cx, [docs()]).await;
    user.backstage
        .remote_line
        .replace(Some(mia_domain::RemoteLine {
            device_id: id(77),
            service_name: "studio.example".into(),
            address: "198.51.100.12:7443".into(),
        }));

    user.turns(1, |page| page.wants_files = Some(WantsFiles::One));
    user.click("Choose…");
    let chosen = vec![report];
    (user.cx).simulate_path_prompt_response(|_| Some(chosen));
    user.cx.run_until_parked();
    assert_eq!(
        user.browser().done(),
        [Did::Give(vec!["/srv/uploads/report.csv".into()])]
    );
    assert_eq!(
        &*user.backstage.uploaded_files.borrow(),
        &[(
            Some(id(SESSION)),
            "report.csv".into(),
            b"id,total\n1,42\n".to_vec(),
        )]
    );

    user.turns(1, |page| page.wants_files = Some(WantsFiles::One));
    let position = user.page().center();
    let paths = ExternalPaths([note].into_iter().collect());
    let mut window = VisualTestContext::from_window(user.handle, user.cx);
    window.simulate_event(FileDropEvent::Entered { position, paths });
    window.simulate_event(FileDropEvent::Submit { position });
    user.cx.run_until_parked();
    let dropped = Did::Give(vec!["/srv/uploads/note.txt".into()]);
    assert_eq!(user.browser().done().last(), Some(&dropped));
}

#[gpui_kit::test]
async fn a_page_that_has_crashed_can_be_loaded_again(cx: &mut TestAppContext) {
    let mut user = beside(cx, [docs()]).await;
    user.turns(1, |page| page.crashed = true);
    assert!(user.sees("This page has crashed"));
    user.click("Load it again");
    let again = Did::Go(Go::To(SITE.into()));
    assert_eq!(user.browser().done(), [again]);
}

#[gpui_kit::test]
async fn a_browser_that_has_ended_starts_again_with_the_page(cx: &mut TestAppContext) {
    let mut user = beside(cx, [docs(), page(2, "https://b.example/", "Second")]).await;
    user.click("The docs");
    user.browser().dies();
    user.cx.run_until_parked();
    user.click("Side panel");
    assert!(user.sees("The browser has ended"));
    user.click("Open the page again");
    let again = Did::Open(id(SESSION), Some(SITE.into()));
    assert_eq!(user.browser().done(), [again]);
    assert_eq!(user.listed(), [row(SITE, true)]);
}

#[gpui_kit::test]
async fn the_user_opens_a_page_of_their_own(cx: &mut TestAppContext) {
    let mut user = without_a_page(cx).await;
    assert!(user.sees("No page is open"));
    user.click("Open a page");
    assert_eq!(user.browser().done(), [Did::Open(id(SESSION), None)]);
    assert_eq!(user.listed(), [row("New page", true)]);
    assert!(user.sees("You have control"));
    user.type_in("example.org");
    user.press("enter");
    let there = Did::Go(Go::To("example.org".into()));
    assert_eq!(user.browser().done(), [there]);
}

#[gpui_kit::test]
async fn a_browser_is_downloaded_when_there_is_none(cx: &mut TestAppContext) {
    let mut user = without_a_page(cx).await;
    // It was there when mia started.
    let missing = NoBrowser::NotFound {
        looked_for: vec!["google-chrome".into(), "chromium".into()],
    };
    user.browser().finds(Err(missing.clone()));
    user.browser().refuses(Some(Refusal::NoBrowser(missing)));
    user.click("Open a page");
    assert!(user.sees("No browser found"));
    assert!(user.sees("google-chrome") && user.sees("chromium"));

    user.click("Download Chrome for Testing");
    let part = Fetched::Part {
        bytes: 52_000_000,
        total: 208_000_000,
    };
    assert!(user.browser().fetches(part.clone()));
    user.cx.run_until_parked();
    assert!(user.sees("52 of 208 MB"));
    user.click("Cancel");
    assert!(!user.browser().fetches(part));

    user.click("Download Chrome for Testing");
    let program = Program {
        path: "/data/chrome".into(),
        source: Source::Downloaded {
            version: "150.0".into(),
        },
    };
    user.browser().finds(Ok(program.clone()));
    user.browser().refuses(None);
    user.browser().fetches(Fetched::Done(Ok(program)));
    user.cx.run_until_parked();
    assert!(!user.sees("No browser found"));
    assert!(user.sees("No page is open"));
}

#[gpui_kit::test]
async fn the_user_can_choose_a_browser(cx: &mut TestAppContext) {
    let mut user = without_a_page(cx).await;
    let gone = || NoBrowser::ChosenMissing("/opt/old/chrome".into());
    user.browser().finds(Err(gone()));
    user.browser().refuses(Some(Refusal::NoBrowser(gone())));
    user.click("Open a page");
    assert!(user.sees("The browser you have chosen is gone"));
    user.click("Choose a browser…");
    (user.cx).simulate_path_prompt_response(|_| Some(vec!["/opt/chrome".into()]));
    user.cx.run_until_parked();
    let chosen = json!({ "program": "/opt/chrome", "mirror": null });
    assert_eq!(user.kept("browser"), Some(chosen.clone()));

    // Once it is kept, mia looks again.
    user.browser().finds(Ok(Program {
        path: "/opt/chrome".into(),
        source: Source::Chosen,
    }));
    let mut workbench = user.workbench();
    workbench.settings.insert("browser".into(), chosen);
    user.show(Ok(workbench));
    assert!(!user.sees("The browser you have chosen is gone"));
}

#[gpui_kit::test]
async fn a_browser_that_does_not_start_says_why(cx: &mut TestAppContext) {
    let mut user = without_a_page(cx).await;
    let said = "No usable sandbox!".to_owned();
    let reason = Refusal::NoBrowser(NoBrowser::NoSandbox { said });
    user.browser().refuses(Some(reason));
    user.click("Open a page");
    assert!(user.sees("The browser cannot isolate its pages"));
    assert!(user.sees("No usable sandbox!"));
}

#[gpui_kit::test]
async fn what_happens_beside_a_page_is_told_until_it_is_put_away(cx: &mut TestAppContext) {
    let mut user = beside(cx, [docs()]).await;
    let file = PathBuf::from("/downloads/report.pdf");
    user.hears(Event::Downloaded(id(SESSION), file));
    assert!(user.sees("report.pdf has been downloaded"));
    user.click("Dismiss");
    assert!(!user.sees("report.pdf has been downloaded"));

    user.hears(Event::LedOut(
        PageId(1),
        "mailto:someone@example.com".into(),
    ));
    assert!(user.sees("mailto:someone@example.com needs another program"));
}

#[gpui_kit::test]
async fn a_page_draws_only_while_it_is_seen(cx: &mut TestAppContext) {
    let mut user = beside(cx, [docs()]).await;
    assert!(user.browser().seen().is_some());
    user.click("Changes");
    assert_eq!(user.browser().seen(), None);
    user.click("Browser");
    let (_, there) = user.browser().seen().unwrap();
    let page = user.page().size;
    let (width, height) = (f32::from(page.width) as u32, f32::from(page.height) as u32);
    assert_eq!((there.width, there.height), (width, height));
    user.click("Side panel");
    assert_eq!(user.browser().seen(), None);
}

#[gpui_kit::test]
async fn a_page_is_laid_out_as_usual_when_mia_is_larger(cx: &mut TestAppContext) {
    let mut user = beside(cx, [docs()]).await;
    user.act(|_, cx| choose_zoom(Zoom::from(125), cx));
    let page = user.page();
    let (_, seen) = user.browser().seen().unwrap();
    assert_eq!(seen.width, (f32::from(page.size.width) / 1.25) as u32);
    let mut window = VisualTestContext::from_window(user.handle, user.cx);
    assert_eq!(
        seen.scale,
        1.25 * f64::from(window.update(|window, _| window.scale_factor()))
    );

    assert_eq!(user.press_at(50., 25.), Some(at(40., 20.)));
}

#[gpui_kit::test]
async fn a_page_is_seen_as_soon_as_it_can_be(cx: &mut TestAppContext) {
    let mut user = beside(cx, []).await;
    user.browser().is_ready(false);
    user.gets(docs());
    user.see(|_| ());
    assert_eq!(user.browser().seen(), None);
    user.browser().is_ready(true);
    user.turns(1, |page| page.loading = true);
    user.see(|_| ());
    assert!(user.browser().seen().is_some());
}

#[gpui_kit::test]
async fn plain_words_are_not_sent_as_an_address_and_a_row_opens_in_a_pane(cx: &mut TestAppContext) {
    let mut user = beside(cx, [docs(), page(2, "https://b.example/", "Second")]).await;
    user.browser().done();

    user.fill("Address", "check build status");
    user.press("enter");
    assert_eq!(
        user.browser().done(),
        [],
        "plain words with spaces must not be navigated as an address"
    );
    let alert = "Enter a full address or domain, such as example.com or localhost:3000.";
    assert_eq!(user.find(alert).role(), Some(Role::Alert));

    user.fill("Address", "测试搜索");
    user.press("enter");
    assert_eq!(
        user.browser().done(),
        [],
        "bare non-domain words must not be auto-punycoded"
    );
    assert!(user.sees(alert));

    user.fill("Address", "news.example");
    user.press("enter");
    assert!(!user.sees(alert));
    assert_eq!(
        user.browser().done(),
        [Did::Go(Go::To("news.example".into()))]
    );

    user.click("Open Second in a pane");
    assert!(
        user.sees("Close the pane"),
        "visible 'Open in a pane' button opens the page beside the session"
    );
}
