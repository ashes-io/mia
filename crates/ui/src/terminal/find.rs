//! Finds text in a terminal's output.

use gpui_kit::{
    AppContext as _, Context, Entity, SharedString, Subscription, Window, prelude::*, *,
};
use mia_terminal::Direction;

use super::{FindText, TerminalPane};
use crate::{Find, FindBar};

pub(super) struct Finding {
    bar: Entity<FindBar>,
    _wishes: Subscription,
}

impl TerminalPane {
    pub(crate) fn open_find(&mut self, _: &FindText, window: &mut Window, cx: &mut Context<Self>) {
        let finding = self.finding.get_or_insert_with(|| {
            let bar = cx.new(|cx| FindBar::new(window, cx));
            let wishes = cx.subscribe_in(
                &bar,
                window,
                |pane, _, wish: &Find, window, cx| match wish {
                    Find::Text(text) => {
                        pane.terminal.search(text);
                        pane.find(Direction::Up, cx);
                    }
                    Find::Earlier => pane.find(Direction::Up, cx),
                    Find::Later => pane.find(Direction::Down, cx),
                    Find::Close => pane.close_find(window, cx),
                },
            );
            Finding {
                bar,
                _wishes: wishes,
            }
        });
        let bar = finding.bar.clone();
        bar.update(cx, |bar, cx| bar.focus(window, cx));
        cx.notify();
    }

    fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.finding = None;
        self.terminal.search("");
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn find(&mut self, direction: Direction, cx: &mut Context<Self>) {
        let found = self.terminal.find(direction).then(SharedString::default);
        if let Some(finding) = &self.finding {
            finding.bar.update(cx, |bar, cx| bar.found(found, cx));
        }
        cx.notify();
    }

    pub(super) fn find_bar(&self) -> Option<impl IntoElement + use<>> {
        let bar = self.finding.as_ref()?.bar.clone();
        Some(div().absolute().top(px(8.)).right(px(14.)).child(bar))
    }
}
