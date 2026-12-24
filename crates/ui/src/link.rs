use gpui_kit::App;

/// Opens an address in the user's browser, if [it may be](can_open).
pub fn open_link(url: &str, cx: &App) {
    if can_open(url) {
        cx.open_url(url);
    }
}

/// Whether an address leads to a page or a mail. An agent or a page may write any link, so nothing
/// else is started by one.
pub fn can_open(url: &str) -> bool {
    let known = ["https://", "http://", "mailto:"];
    known.iter().any(|scheme| url.starts_with(scheme))
}
