use gpui_kit::App;

/// Opens an address in the user's browser. An agent may write any link, so nothing else is
/// started by one.
pub fn open_link(url: &str, cx: &App) {
    let known = ["https://", "http://", "mailto:"];
    if known.iter().any(|scheme| url.starts_with(scheme)) {
        cx.open_url(url);
    }
}
