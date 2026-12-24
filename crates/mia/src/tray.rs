//! mia's icon in the tray, where the desktop has one. It stands for the window while that is
//! closed.

use std::sync::Arc;

use gpui_kit::{App, AppContext as _, Task};
use jiff::Timestamp;
use ksni::{
    Handle, Icon, MenuItem, Status, ToolTip, TrayMethods as _, current_xdg_activation_token,
    menu::StandardItem,
};
use mia_domain::Workbench;
use mia_ui::{ActiveLanguage as _, Language};

use crate::instance::Wish;

const MARK: &[u8] = include_bytes!("../assets/mia.svg");

/// Dropping it takes the icon away.
pub struct Tray(Handle<Item>);

/// What the icon says and does.
struct Item {
    language: Language,
    state: State,
    icon: Vec<Icon>,
    hear: Arc<dyn Fn(Wish, Option<String>) + Send + Sync>,
}

#[derive(Clone, Copy, PartialEq)]
struct State {
    at_work: usize,
    needs_you: usize,
}

impl State {
    fn of(workbench: &Workbench) -> Self {
        let overview = workbench.overview(None, Timestamp::now());
        Self {
            at_work: overview.in_progress.len(),
            needs_you: overview.needs_you.len(),
        }
    }
}

impl Tray {
    /// `None` if the desktop has no tray. `hear` is told what the user wants, with the token that
    /// lets a window come to the front.
    pub fn open(
        workbench: &Workbench,
        hear: impl Fn(Wish, Option<String>) + Send + Sync + 'static,
        cx: &App,
    ) -> Task<Option<Self>> {
        let item = Item {
            language: cx.language(),
            state: State::of(workbench),
            icon: icon(cx).into_iter().collect(),
            hear: Arc::new(hear),
        };
        cx.background_spawn(async move { Some(Self(item.spawn().await.ok()?)) })
    }

    pub fn show(&self, workbench: &Workbench, cx: &App) {
        let (handle, state) = (self.0.clone(), State::of(workbench));
        let update = async move {
            handle.update(|item| item.state = state).await;
        };
        cx.background_spawn(update).detach();
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        // It goes without anyone waiting for that.
        drop(self.0.shutdown());
    }
}

/// The mark in pixels, for desktops that do not know mia's icon by its name.
fn icon(cx: &App) -> Option<Icon> {
    let image = cx.svg_renderer().render_single_frame(MARK, 0.5).ok()?;
    let size = image.size(0);
    let mut data = image.as_bytes(0)?.to_vec();
    // From blue, green, red and alpha to the opposite order.
    let (pixels, _) = data.as_chunks_mut::<4>();
    pixels.iter_mut().for_each(|pixel| pixel.reverse());
    Some(Icon {
        width: size.width.into(),
        height: size.height.into(),
        data,
    })
}

impl Item {
    fn wants(&self, wish: Wish) {
        (self.hear)(wish, current_xdg_activation_token());
    }
}

impl ksni::Tray for Item {
    fn id(&self) -> String {
        "mia".into()
    }

    fn title(&self) -> String {
        "mia".into()
    }

    fn status(&self) -> Status {
        match self.state.needs_you {
            0 => Status::Active,
            _ => Status::NeedsAttention,
        }
    }

    fn icon_name(&self) -> String {
        "mia".into()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        self.icon.clone()
    }

    fn attention_icon_name(&self) -> String {
        "mia".into()
    }

    fn attention_icon_pixmap(&self) -> Vec<Icon> {
        self.icon.clone()
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: "mia".into(),
            description: self.language.state(self.state),
            ..ToolTip::default()
        }
    }

    fn activate(&mut self, _: i32, _: i32) {
        self.wants(Wish::Show { folder: None });
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let l = self.language;
        let state = StandardItem {
            label: l.state(self.state),
            enabled: false,
            ..StandardItem::default()
        };
        let choice = |label: &str, wish: Wish| StandardItem {
            label: label.into(),
            activate: Box::new(move |item: &mut Self| item.wants(wish.clone())),
            ..StandardItem::default()
        };
        vec![
            state.into(),
            MenuItem::Separator,
            choice(l.pick("Open mia", "打开 mia"), Wish::Show { folder: None }).into(),
            choice(l.pick("Quit mia", "退出 mia"), Wish::Quit).into(),
        ]
    }
}

trait Words {
    fn state(self, state: State) -> String;
}

impl Words for Language {
    fn state(self, State { at_work, needs_you }: State) -> String {
        match (self, needs_you, at_work) {
            (_, 1.., _) => self.needs_you(needs_you),
            (_, 0, 0) => self.pick("Nothing goes on", "现在没有事在进行").into(),
            (Self::English, 0, 1) => "One thing in progress".into(),
            (Self::English, 0, _) => format!("{at_work} things in progress"),
            (Self::Chinese, 0, _) => format!("{at_work} 件事进行中"),
        }
    }
}
