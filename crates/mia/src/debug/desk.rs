//! What somebody who debugs mia sees of its window and does with it.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};
#[cfg(unix)]
use std::{error::Error, thread};

#[cfg(unix)]
use gpui_kit::AppContext as _;
use gpui_kit::{
    AnyWindowHandle, App, AsyncApp, Bounds, MouseButton, Pixels, Point, Role, Window, point, px,
    size, test::TestWindowExt as _,
};
use mia_bridge::{
    Button, DebugCall, DebugQuestion, PageCall, Spot, Surface, ToolResult, Until, WindowCall,
};
use serde_json::{Value, json};

#[cfg(unix)]
use super::picture;
use super::{
    elements::{self, Element, Numbers},
    hands,
};
#[cfg(unix)]
use crate::window::x11_window;

/// How long the window has to come to rest after something was done in it.
const REST: Duration = Duration::from_secs(2);

/// How long there is between two looks at the window.
const MOMENT: Duration = Duration::from_millis(50);

/// Shows a window to somebody who cannot see it, and does there what they want.
pub struct Desk {
    window: AnyWindowHandle,
    numbers: RefCell<Numbers>,
}

/// Why something was not done, in words for an agent.
pub type Refusal = String;

impl Desk {
    pub fn new(window: AnyWindowHandle) -> Self {
        Self {
            window,
            numbers: RefCell::default(),
        }
    }

    pub async fn answer(
        &self,
        question: DebugQuestion,
        cx: &mut AsyncApp,
    ) -> Result<ToolResult, Refusal> {
        match question.read()? {
            DebugCall::Page(call) => self.use_page(call, cx).await,
            DebugCall::Mia(_) => Err("the service of Mia does this, and not its window".into()),
            DebugCall::Window(WindowCall::MiaMouse {
                at,
                to,
                button,
                clicks,
            }) => {
                self.act(cx, |window, cx| {
                    let at = self.place(at, window, cx)?;
                    let to = to.map(|to| self.place(to, window, cx)).transpose()?;
                    match (pressed(button), to) {
                        (Some(button), Some(to)) => hands::drag(window, at, to, button, cx),
                        (Some(button), None) => {
                            hands::click(window, at, button, clicks.unwrap_or(1), cx);
                        }
                        (None, to) => hands::point_at(window, to.unwrap_or(at), None, cx),
                    }
                    Ok(())
                })
                .await
            }
            DebugCall::Window(WindowCall::MiaFrames {}) => {
                let mut times = self.on_window(cx, |window, cx| {
                    [(); 20].map(|()| {
                        let start = Instant::now();
                        window.render_frame(cx);
                        start.elapsed()
                    })
                })?;
                times.sort();
                let milliseconds = |time: Duration| (time.as_secs_f64() * 10_000.).round() / 10.;
                let [median, longest] = [times[10], times[19]].map(milliseconds);
                Ok(told(&json!({"median": median, "longest": longest})))
            }
            DebugCall::Window(WindowCall::MiaResize { width, height }) => {
                self.act(cx, |window, _| {
                    window.resize(size(px(width as f32), px(height as f32)));
                    Ok(())
                })
                .await
            }
        }
    }

    async fn use_page(
        &self,
        call: PageCall<Surface>,
        cx: &mut AsyncApp,
    ) -> Result<ToolResult, Refusal> {
        match call {
            PageCall::BrowserTabs {} => {
                let page = self.on_window(cx, brief)?;
                Ok(told(&json!({ "pages": [page] })))
            }
            PageCall::BrowserSnapshot {
                page,
                within,
                limit,
            } => {
                is_window(page)?;
                self.on_window(cx, |window, cx| {
                    let elements = self.numbers.borrow_mut().elements(window, cx);
                    let outline = elements::outline(&elements, within, limit);
                    let outline = outline.ok_or_else(|| gone(within.unwrap_or_default()))?;
                    let mut answer = json!({
                        "page": brief(window, cx),
                        "untrusted_content": outline.text(),
                    });
                    if outline.is_cut_off() {
                        answer["cut_off"] = true.into();
                    }
                    Ok(told(&answer))
                })?
            }
            PageCall::BrowserClick { page, element } => {
                is_window(page)?;
                self.act(cx, |window, cx| {
                    let element = self.usable(element, window, cx)?;
                    let at = middle(&element, window)?;
                    hands::click(window, at, MouseButton::Left, 1, cx);
                    Ok(())
                })
                .await
            }
            PageCall::BrowserFill {
                page,
                element,
                text,
            } => {
                is_window(page)?;
                self.act(cx, |window, cx| {
                    let field = self.usable(element, window, cx)?;
                    self.fill(&field, &text, window, cx)
                })
                .await
            }
            PageCall::BrowserPress { page, key } => {
                is_window(page)?;
                let read = hands::key(&key).ok_or_else(|| {
                    format!("there is no key {key}; examples are Enter, ArrowDown, a and Control+a")
                })?;
                self.act(cx, |window, cx| {
                    hands::press(window, read, cx);
                    Ok(())
                })
                .await
            }
            PageCall::BrowserScroll {
                page,
                element,
                down,
            } => {
                is_window(page)?;
                self.act(cx, |window, cx| {
                    let at = match element {
                        Some(element) => self.place(Spot::Element(element), window, cx)?,
                        None => whole(window).center(),
                    };
                    hands::scroll(window, at, down as f32, cx);
                    Ok(())
                })
                .await
            }
            PageCall::BrowserWait(wait) => {
                is_window(wait.page)?;
                self.wait(wait.until, wait.limit, cx).await?;
                Ok(self.outcome(cx))
            }
            PageCall::BrowserScreenshot { page, element } => {
                is_window(page)?;
                self.picture(element, cx).await
            }
            PageCall::BrowserSelect { .. } => {
                Err("nothing was selected: in Mia, click the list and then what it shows".into())
            }
            _ => Err("this can only be done with a page of the browser".into()),
        }
    }

    /// Does something in the window and waits until all has come of it that comes at once.
    async fn act(
        &self,
        cx: &mut AsyncApp,
        act: impl FnOnce(&mut Window, &mut App) -> Result<(), Refusal>,
    ) -> Result<ToolResult, Refusal> {
        self.on_window(cx, act)??;
        // The window may close from it.
        let _ = self.comes_to_rest(REST, cx).await;
        Ok(self.outcome(cx))
    }

    fn outcome(&self, cx: &mut AsyncApp) -> ToolResult {
        let page = self.on_window(cx, brief);
        told(&json!({ "page": page.unwrap_or_else(|_| "closed".into()) }))
    }

    fn on_window<T>(
        &self,
        cx: &mut AsyncApp,
        look: impl FnOnce(&mut Window, &mut App) -> T,
    ) -> Result<T, Refusal> {
        let looked = self.window.update(cx, |_, window, cx| look(window, cx));
        looked.map_err(|_| "the window has closed".into())
    }

    /// Finds an element that was seen before.
    fn element(&self, number: u32, window: &mut Window, cx: &mut App) -> Result<Element, Refusal> {
        let elements = self.numbers.borrow_mut().elements(window, cx);
        let mut elements = elements.into_iter();
        elements
            .find(|it| it.number == Some(number))
            .ok_or_else(|| gone(number))
    }

    fn usable(&self, number: u32, window: &mut Window, cx: &mut App) -> Result<Element, Refusal> {
        let element = self.element(number, window, cx)?;
        match element.seen.disabled() {
            Some(true) => Err(not_usable(number, "it is disabled")),
            _ => Ok(element),
        }
    }

    fn place(
        &self,
        spot: Spot,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Point<Pixels>, Refusal> {
        match spot {
            Spot::Element(number) => middle(&self.element(number, window, cx)?, window),
            Spot::Place { x, y } => {
                let place = point(px(x), px(y));
                match whole(window).contains(&place) {
                    true => Ok(place),
                    false => Err(format!("{x},{y} is outside of the window")),
                }
            }
        }
    }

    fn fill(
        &self,
        field: &Element,
        text: &str,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<(), Refusal> {
        let role = field.seen.role();
        let takes_text = matches!(
            role,
            Some(
                Role::TextInput
                    | Role::MultilineTextInput
                    | Role::PasswordInput
                    | Role::SearchInput
                    | Role::NumberInput
                    | Role::ComboBox
                    | Role::EditableComboBox
                    | Role::Terminal
            )
        );
        if !takes_text {
            let number = field.number.unwrap_or_default();
            return Err(not_usable(number, "nothing can be written into it"));
        }
        let at = middle(field, window)?;
        hands::click(window, at, MouseButton::Left, 1, cx);
        // What a program in a terminal holds is its own affair.
        if role != Some(Role::Terminal) {
            hands::press(window, hands::key("Control+a").expect("a key"), cx);
        }
        match text {
            "" => hands::press(window, hands::key("Backspace").expect("a key"), cx),
            text => hands::write(window, text, cx),
        }
        Ok(())
    }

    /// Waits until the window has shown the same for a while. False if it does not within the
    /// limit.
    async fn comes_to_rest(&self, limit: Duration, cx: &mut AsyncApp) -> Result<bool, Refusal> {
        let start = Instant::now();
        let mut last = Vec::new();
        let mut same = 0;
        while same < 3 {
            if start.elapsed() > limit {
                return Ok(false);
            }
            cx.background_executor().timer(MOMENT).await;
            let now = self.on_window(cx, |window, cx| self.lines(window, cx))?;
            same = if now == last { same + 1 } else { 0 };
            last = now;
        }
        Ok(true)
    }

    async fn wait(&self, until: Until, limit: Duration, cx: &mut AsyncApp) -> Result<(), Refusal> {
        let (words, wanted) = match until {
            Until::Loaded => {
                return match self.comes_to_rest(limit, cx).await? {
                    true => Ok(()),
                    false => Err("the window went on changing all the time".into()),
                };
            }
            Until::Present(words) => (words, true),
            Until::Absent(words) => (words, false),
            Until::Address(_) | Until::Script(_) => {
                return Err(
                    "Mia's window has neither an address nor scripts; wait with `present`, \
                     `absent` or `loaded`"
                        .into(),
                );
            }
        };
        let start = Instant::now();
        loop {
            let lines = self.on_window(cx, |window, cx| self.lines(window, cx))?;
            if lines.iter().any(|line| line.contains(&words)) == wanted {
                return Ok(());
            }
            if start.elapsed() > limit {
                return Err("this did not come true in time".into());
            }
            cx.background_executor().timer(MOMENT).await;
        }
    }

    /// The lines of an outline of the whole window.
    fn lines(&self, window: &mut Window, cx: &mut App) -> Vec<String> {
        let elements = self.numbers.borrow_mut().elements(window, cx);
        elements.iter().map(Element::line).collect()
    }

    #[cfg(unix)]
    async fn picture(
        &self,
        element: Option<u32>,
        cx: &mut AsyncApp,
    ) -> Result<ToolResult, Refusal> {
        self.comes_to_rest(REST, cx).await?;
        self.is_drawn(cx).await?;
        let (part, id, display, density) = self.on_window(cx, |window, cx| {
            let part = element.map(|element| self.element(element, window, cx));
            let part = part.transpose()?.map(|part| part.seen.bounds());
            let display = cx.graphical_environment().and_then(|it| it.x11_display);
            let display = display.and_then(|display| display.into_string().ok());
            let (Some(id), Some(display)) = (x11_window(window), display) else {
                return Err(
                    "pictures can only be taken on X11. Start Mia with an empty WAYLAND_DISPLAY"
                        .to_owned(),
                );
            };
            Ok((part, id, display, window.scale_factor()))
        })??;
        let picture = cx.background_spawn(async move {
            // Something is always moving while agents work, so it does not wait for that forever.
            let mut picture = picture::take(&display, id)?;
            for _ in 0..5 {
                thread::sleep(MOMENT);
                let next = picture::take(&display, id)?;
                if next == picture {
                    break;
                }
                picture = next;
            }
            Ok::<_, Box<dyn Error + Send + Sync>>(picture::cut(&picture, part, density))
        });
        match picture.await {
            Ok(Some(png)) => Ok(ToolResult::picture(&png)),
            Ok(None) => Err("nothing of it is visible".into()),
            Err(error) => Err(format!("no picture could be taken: {error}")),
        }
    }

    #[cfg(windows)]
    async fn picture(
        &self,
        element: Option<u32>,
        cx: &mut AsyncApp,
    ) -> Result<ToolResult, Refusal> {
        self.comes_to_rest(REST, cx).await?;
        self.is_drawn(cx).await?;
        let _ = element;
        Err("pictures can only be taken on X11".into())
    }

    /// Waits until the screen has what the window shows now. A window that is not seen draws
    /// nothing, so this gives up after a while.
    async fn is_drawn(&self, cx: &mut AsyncApp) -> Result<(), Refusal> {
        let drawn = Rc::new(Cell::new(false));
        let tell = drawn.clone();
        self.on_window(cx, |window, _| {
            window.refresh();
            window.on_next_frame(|window, _| {
                window.refresh();
                window.on_next_frame(move |_, _| tell.set(true));
            });
        })?;
        let start = Instant::now();
        while !drawn.get() && start.elapsed() < REST {
            cx.background_executor().timer(MOMENT).await;
        }
        Ok(())
    }
}

fn told(answer: &Value) -> ToolResult {
    ToolResult::ok(answer.to_string())
}

/// What tells the window apart from the pages of the browser.
fn brief(window: &mut Window, _: &mut App) -> Value {
    let size = window.viewport_size();
    json!({
        "id": "mia",
        "width": f32::from(size.width).round() as u32,
        "height": f32::from(size.height).round() as u32,
    })
}

fn is_window(page: Surface) -> Result<(), Refusal> {
    match page {
        Surface::Window(_) => Ok(()),
        Surface::Page(page) => Err(format!(
            "there is no page {}; Mia's own window is the page `mia`",
            page.0
        )),
    }
}

fn gone(number: u32) -> Refusal {
    format!(
        "element {number} is gone, because it was removed, has changed or is out of sight; take \
         a new snapshot"
    )
}

fn not_usable(number: u32, reason: &str) -> Refusal {
    format!("element {number} cannot be used like this: {reason}")
}

fn whole(window: &Window) -> Bounds<Pixels> {
    Bounds::new(Point::default(), window.viewport_size())
}

/// Where to press an element of which a part may lie outside of the window.
fn middle(element: &Element, window: &Window) -> Result<Point<Pixels>, Refusal> {
    let seen = element.seen.bounds().intersect(&whole(window));
    match seen.is_empty() {
        true => Err("nothing of this element is visible".into()),
        false => Ok(seen.center()),
    }
}

fn pressed(button: Button) -> Option<MouseButton> {
    match button {
        Button::Left => Some(MouseButton::Left),
        Button::Right => Some(MouseButton::Right),
        Button::Middle => Some(MouseButton::Middle),
        Button::None => None,
    }
}
