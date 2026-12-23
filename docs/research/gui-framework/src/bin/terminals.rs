//! Throwaway spike: several embedded terminals beside a sidebar.
//! Usage: terminals <shell command>...

extern crate gpui_kit as gpui;

use gpui_kit::{
    assets::Assets,
    component::{
        ActiveTheme as _, IconName, Theme, ThemeMode, TitleBar, h_flex,
        resizable::{h_resizable, resizable_panel, v_resizable},
        sidebar::{Sidebar, SidebarGroup, SidebarHeader, SidebarMenu, SidebarMenuItem},
        v_flex,
    },
    *,
};
use gui_spike::{frames, terminal::{self, Terminal}};

struct Sessions {
    panes: Vec<Entity<Terminal>>,
    active: usize,
    _titles: Vec<Subscription>,
}

impl Sessions {
    fn new(commands: &[String], window: &mut Window, cx: &mut Context<Self>) -> Self {
        let panes: Vec<_> = commands
            .iter()
            .map(|command| cx.new(|cx| Terminal::new("bash", &["-c", command], window, cx)))
            .collect();
        window.focus(&panes[0].focus_handle(cx), cx);
        let mut titles = Vec::new();
        for (ix, pane) in panes.iter().enumerate() {
            let focus = pane.focus_handle(cx);
            titles.push(cx.on_focus(&focus, window, move |this, _, cx| {
                this.active = ix;
                cx.notify();
            }));
        }
        Self { panes, active: 0, _titles: titles }
    }

    fn pane(&self, ix: usize, cx: &App) -> Div {
        let pane = &self.panes[ix];
        let border = if ix == self.active { cx.theme().ring } else { cx.theme().border };
        v_flex()
            .size_full()
            .border_1()
            .border_color(border)
            .child(
                h_flex()
                    .px_3()
                    .py_1()
                    .text_sm()
                    .bg(cx.theme().title_bar)
                    .child(pane.read(cx).title()),
            )
            .child(div().flex_1().min_h_0().child(pane.clone()))
    }
}

impl Render for Sessions {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let items = self.panes.iter().enumerate().map(|(ix, pane)| {
            let focus = pane.focus_handle(cx);
            SidebarMenuItem::new(pane.read(cx).title())
                .icon(IconName::SquareTerminal)
                .active(ix == self.active)
                .on_click(move |_, window, cx| window.focus(&focus, cx))
        });
        let sidebar = Sidebar::new("sessions")
            .w(px(200.))
            .header(SidebarHeader::new().child("mia 工作台"))
            .child(SidebarGroup::new("会话 Sessions").child(SidebarMenu::new().children(items)));
        let rest = (1..self.panes.len()).map(|ix| resizable_panel().child(self.pane(ix, cx)));
        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(TitleBar::new().child("终端 Terminals"))
            .child(
                h_flex().flex_1().min_h_0().items_start().child(sidebar).child(
                    div().flex_1().min_w_0().h_full().child(
                        h_resizable("columns")
                            .child(resizable_panel().child(self.pane(0, cx)))
                            .child(resizable_panel().child(v_resizable("rows").children(rest))),
                    ),
                ),
            )
    }
}

fn main() {
    env_logger::init();
    let commands: Vec<String> = std::env::args().skip(1).collect();
    assert!(commands.len() >= 2, "pass at least two shell commands");
    gpui_kit::application().with_assets(Assets).run(move |cx| {
        gpui_kit::init(cx);
        terminal::init(cx);
        Theme::change(ThemeMode::Dark, None, cx);
        frames::report(cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(None, size(px(1400.), px(860.)), cx)),
            app_id: Some("gui-spike".into()),
            ..TitleBar::window_options()
        };
        gpui_kit::open_window(options, cx, move |window, cx| {
            cx.new(|cx| Sessions::new(&commands, window, cx))
        })
        .detach_and_log_err(cx);
    });
}
