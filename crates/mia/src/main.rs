use gpui_kit::{
    AppContext as _, TaskExt as _, WindowBounds, WindowOptions, assets::Assets,
    component::TitleBar, px, size,
};
use mia_ui::Workbench;

fn main() {
    gpui_kit::application().with_assets(Assets).run(|cx| {
        gpui_kit::init(cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(None, size(px(1400.), px(860.)), cx)),
            app_id: Some("mia".into()),
            ..TitleBar::window_options()
        };
        gpui_kit::open_window(options, cx, |window, cx| {
            window.set_window_title("mia");
            cx.new(|_| Workbench)
        })
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
