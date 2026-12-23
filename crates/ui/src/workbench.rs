use gpui_kit::{component::TitleBar, *};

/// The main window's content.
pub struct Workbench;

impl Render for Workbench {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(
            TitleBar::new().child(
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
