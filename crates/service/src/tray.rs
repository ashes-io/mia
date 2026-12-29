//! mia's icon in the tray, where the desktop has one. It stands for the windows while there is
//! none.

#[cfg(unix)]
mod unix {
    use std::{
        io,
        sync::{
            Arc,
            mpsc::{self, Sender},
        },
        thread,
    };

    use jiff::Timestamp;
    use ksni::{
        Icon, MenuItem, Status, ToolTip,
        blocking::{Handle, TrayMethods as _},
        current_xdg_activation_token,
        menu::StandardItem,
    };
    use mia_domain::Workbench;
    use mia_language::Language;
    use resvg::{
        tiny_skia::{Pixmap, Transform},
        usvg::Tree,
    };

    use crate::Wish;

    const MARK: &[u8] = include_bytes!("../assets/mia.svg");

    /// mia's icon in the tray, as long as it is to be shown and the desktop has a tray.
    pub struct Tray {
        /// What was asked for last.
        shown: Option<Look>,
        to_icon: Sender<Option<Look>>,
    }

    type Look = (State, Language);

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
        /// `hear` is told what the user wants, with the token that lets a window come to the front.
        pub fn new(
            hear: impl Fn(Wish, Option<String>) + Send + Sync + 'static,
        ) -> io::Result<Self> {
            let (to_icon, looks) = mpsc::channel::<Option<Look>>();
            let hear = Arc::new(hear);
            let keep = move || {
                let mut icon: Option<Handle<Item>> = None;
                for look in looks {
                    match (look, &icon) {
                        (Some((state, language)), Some(icon)) => {
                            icon.update(|item| (item.state, item.language) = (state, language));
                        }
                        // Without a tray nothing comes of it, but one may come up later.
                        (Some((state, language)), None) => {
                            let item = Item {
                                language,
                                state,
                                icon: mark().into_iter().collect(),
                                hear: hear.clone(),
                            };
                            icon = item.spawn().ok();
                        }
                        (None, _) => {
                            if let Some(icon) = icon.take() {
                                icon.shutdown().wait();
                            }
                        }
                    }
                }
            };
            // The desktop may take its time, and the service does not wait for it.
            thread::Builder::new().name("tray".into()).spawn(keep)?;
            Ok(Self {
                shown: None,
                to_icon,
            })
        }

        /// Has the icon say how things stand, or takes it away.
        pub fn show(&mut self, what: Option<(&Workbench, Language)>) {
            let look = what.map(|(workbench, language)| (State::of(workbench), language));
            if look != self.shown {
                self.shown = look;
                let _ = self.to_icon.send(look);
            }
        }
    }

    /// The mark in pixels, for desktops that do not know mia's icon by its name.
    fn mark() -> Option<Icon> {
        const SIZE: u16 = 64;
        let mark = Tree::from_data(MARK, &Default::default()).ok()?;
        let mut pixels = Pixmap::new(SIZE.into(), SIZE.into())?;
        let scale = f32::from(SIZE) / mark.size().width();
        resvg::render(
            &mark,
            Transform::from_scale(scale, scale),
            &mut pixels.as_mut(),
        );
        let mut data = pixels.take_demultiplied();
        // The tray wants alpha before the colours.
        let (pixels, _) = data.as_chunks_mut::<4>();
        pixels.iter_mut().for_each(|pixel| pixel.rotate_right(1));
        Some(Icon {
            width: SIZE.into(),
            height: SIZE.into(),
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
            "Mia".into()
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
                title: "Mia".into(),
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
                choice(l.open_mia(), Wish::Show { folder: None }).into(),
                choice(l.quit_mia(), Wish::Quit).into(),
            ]
        }
    }

    trait Words {
        fn state(self, state: State) -> String;
    }

    impl Words for Language {
        fn state(self, State { at_work, needs_you }: State) -> String {
            match needs_you {
                0 => self.things_in_progress(at_work),
                _ => self.needs_you(needs_you),
            }
        }
    }
}

#[cfg(windows)]
mod windows {
    use std::io;

    use mia_domain::Workbench;
    use mia_language::Language;

    use crate::Wish;

    pub struct Tray;

    impl Tray {
        pub fn new(
            _hear: impl Fn(Wish, Option<String>) + Send + Sync + 'static,
        ) -> io::Result<Self> {
            Ok(Self)
        }

        pub fn show(&mut self, _what: Option<(&Workbench, Language)>) {}
    }
}

#[cfg(unix)]
pub use unix::Tray;
#[cfg(windows)]
pub use windows::Tray;
