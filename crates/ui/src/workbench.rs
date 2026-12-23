use gpui_kit::{component::TitleBar, *};

use crate::ActivePalette as _;

/// The main window's content.
pub struct Workbench;

impl Render for Workbench {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette();
        div().size_full().bg(p.canvas).child(
            TitleBar::new().bg(p.canvas).child(
                div()
                    .id("product-name")
                    .role(Role::Label)
                    .aria_label("mia")
                    .child("mia")
                    .test_support(),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{
        AppContext as _, TestAppContext,
        test::{TestQueryExt as _, TestWindowExt as _},
    };

    use super::Workbench;

    #[gpui_kit::test]
    async fn the_window_shows_the_product_name(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let opening = cx.update(|cx| {
            gpui_kit::open_window(Default::default(), cx, |_, cx| cx.new(|_| Workbench))
        });
        let (window, _) = opening.await.expect("window opens");
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.find_by_label("mia").visible());
        })
        .expect("window is open");
    }
}
