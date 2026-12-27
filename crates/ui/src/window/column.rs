//! The side column: mia's name, the search, the places, the bots with their sessions, the
//! projects with the user's own sessions, what has been used today, and the user.

use gpui_kit::{
    base,
    component::{
        StyledExt as _,
        button::{Button, ButtonVariants as _},
    },
    prelude::*,
    *,
};
use jiff::{Timestamp, tz::TimeZone};
use mia_domain::{
    Bot, BotId, Item, Mission, Need, Presence, Project, Role as SessionRole, Session, Space,
    TileColor, Workbench,
};

use super::{
    desk::{Desk, Page},
    entries,
    frame::{debugged, moves_window, remote_badge, shortcut_icon_button},
    keys::Shortcut,
    news::news,
    palette,
    pane::{Content, Ghost, Held},
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Called, Icon, KeyboardRing as _, Language, STRONG,
    Sign, Surfaces as _, TextSize as _,
    bot::{create_default_team, join, spaces},
    colors::agent_bar,
    count_badge, height, icon_button, mark,
    mission::{Everybody, MissionStands},
    portrait, pt, radius, sign, spoken, user_picture,
    views::{new_session, overview, settings},
};

/// How long a finished worker stays among the sessions of its bot.
const STAYS: jiff::SignedDuration = jiff::SignedDuration::from_hours(24);

pub struct Column {
    desk: Entity<Desk>,
    scroll: ScrollHandle,
}

/// A row that stands for something with a pane.
struct Entry {
    content: Content,
    picture: AnyElement,
    name: SharedString,
    /// What is said of it to those who do not see the row.
    spoken: String,
    time: Option<String>,
    /// At the right, unless it is the picture.
    sign: Option<Sign>,
    is_open: bool,
    /// How far it is set in.
    inset: Rems,
}

impl Column {
    pub fn new(desk: &Entity<Desk>, cx: &mut Context<Self>) -> Self {
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        let agents = desk.read(cx).agents().clone();
        cx.observe(&agents, |_, _, cx| cx.notify()).detach();
        Self {
            desk: desk.clone(),
            scroll: ScrollHandle::new(),
        }
    }

    /// The window is moved by this, as by its title bar elsewhere. The name of mia leads from
    /// any page back to the panes.
    fn head(&self, cx: &App) -> impl IntoElement + use<> {
        let l = cx.language();
        let state = self.desk.read(cx);
        let desk = self.desk.clone();
        let fold = shortcut_icon_button(
            "fold",
            Icon::SideColumn,
            l.fold_side_column(),
            Shortcut::SideColumn,
            state,
            cx,
        )
        .on_click(move |_, _, cx| desk.update(cx, Desk::toggle_column));
        let desk = self.desk.clone();
        let name = base::Button::new("back-to-sessions")
            .accessibility_label(l.back_to_sessions())
            .on_click(move |_, _, cx| desk.update(cx, Desk::show_panes))
            .keyboard_ring(cx)
            .gap(pt(9.))
            .child(mark(pt(20.)))
            .child(spoken("Mia").title());
        let head = div()
            .h_flex()
            .size_full()
            .gap(pt(6.))
            .pl(pt(8.))
            .child(name)
            .children(remote_badge(&self.desk, cx))
            .children(debugged(&**self.desk.read(cx).host(), cx))
            .child(div().flex_1())
            .child(fold);
        moves_window(head, pt(32.))
    }

    /// The head while the parts of the settings stand below it.
    fn back(&self, cx: &App) -> impl IntoElement + use<> {
        let l = cx.language();
        let desk = self.desk.clone();
        let back = icon_button("back", Icon::Back, l.leave_settings()).on_click(move |_, _, cx| {
            desk.update(cx, |desk, cx| desk.go_or_leave(Page::Settings, cx));
        });
        let head = div()
            .h_flex()
            .size_full()
            .gap(pt(9.))
            .pl(pt(4.))
            .child(back)
            .child(spoken(l.page(Page::Settings)).title());
        moves_window(head, pt(32.))
    }

    fn search(&self, cx: &App) -> impl IntoElement + use<> {
        let p = cx.palette();
        let words = cx.language().search_or_tell();
        let keys = self.desk.read(cx).keys(Shortcut::Search);
        let keys = keys.first();
        let keys = keys.map(|keys| div().flex_none().label().child(keys.to_string()));
        let desk = self.desk.clone();
        base::Button::new("search")
            .accessibility_label(words)
            .on_click(move |_, window, cx| palette::open(&desk, window, cx))
            .keyboard_ring(cx)
            .flex_none()
            .w_full()
            .h(pt(32.))
            .px(pt(10.))
            .gap(pt(9.))
            .rounded(radius::CONTROL)
            .bg(p.tile)
            .text_color(p.faint)
            .hover(|field| field.bg(p.ground_hover))
            .child(Icon::Search.regular().flex_none())
            .child(div().flex_1().min_w_0().truncate().text_left().child(words))
            .children(keys)
    }

    fn places(&self, cx: &App) -> impl IntoElement + use<> {
        let l = cx.language();
        let state = self.desk.read(cx);
        let workbench = state.workbench();
        let now = state.now();
        let needs = workbench.overview(None, now).needs_you.len();
        let active = overview::count(workbench, now);
        let automations = workbench.automations.iter().filter(|it| !it.paused).count();
        let number = |count: usize| {
            let number = div().label().tabular().text_color(cx.palette().faint);
            (count > 0).then(|| number.child(count.to_string()).into_any_element())
        };
        let waits = (needs > 0).then(|| count_badge(needs, cx).into_any_element());
        let spoken = match needs {
            0 => l.page(Page::Inbox).into(),
            _ => l
                .place_that_waits(&l.needs_you(needs), l.page(Page::Inbox))
                .into(),
        };
        div()
            .id("places")
            .role(Role::Navigation)
            .test_support()
            .v_flex()
            .flex_none()
            .w_full()
            .gap(pt(1.))
            .child(self.place(Page::Inbox, Icon::Inbox, spoken, waits, cx))
            .children(
                [
                    (Page::Overview, Icon::Overview, active),
                    (Page::Messages, Icon::Messages, 0),
                    (Page::Automations, Icon::Automations, automations),
                ]
                .map(|(page, icon, count)| {
                    self.place(page, icon, l.page(page).into(), number(count), cx)
                }),
            )
    }

    /// 30 high. `spoken` says more than the name that is shown.
    fn place(
        &self,
        page: Page,
        icon: Icon,
        spoken: SharedString,
        number: Option<AnyElement>,
        cx: &App,
    ) -> impl IntoElement + use<> {
        let is_open = self.desk.read(cx).page() == Some(page);
        let name = cx.language().page(page);
        let desk = self.desk.clone();
        let row = base::Button::new(name)
            .accessibility_label(spoken)
            .aria_selected(is_open)
            .on_click(move |_, _, cx| desk.update(cx, |desk, cx| desk.go_or_leave(page, cx)))
            .keyboard_ring(cx)
            .flex_none()
            .w_full()
            .h(pt(30.))
            .px(pt(8.))
            .gap(pt(10.))
            .list()
            .child(icon.when_on(is_open).flex_none())
            .child(div().flex_1().min_w_0().truncate().text_left().child(name))
            .children(number);
        raised(row, is_open, cx)
    }

    fn bots(&self, cx: &App) -> Vec<AnyElement> {
        let state = self.desk.read(cx);
        let workbench = state.workbench();
        let now = state.now();
        let needs = workbench.overview(None, now).needs_you;
        let open = state.bot().map(|bot| bot.id);
        let mut rows = Vec::new();
        for bot in &workbench.bots {
            rows.push(self.bot(bot, &needs, cx));
            if open == Some(bot.id) {
                let spaces = spaces(bot.id, workbench).into_iter().map(|space| {
                    let mission = workbench.mission_in(space).or_else(|| {
                        workbench.missions.iter().rfind(|it| {
                            it.space == space
                                && (state.shown() == Some(it.id.into())
                                    || it
                                        .landing
                                        .and_then(|id| workbench.session(id))
                                        .and_then(|session| session.landing.as_ref())
                                        .is_some_and(|landing| !landing.is_over()))
                        })
                    });
                    let belongs_to_mission = |session| {
                        workbench.mission_of(session).is_some()
                            || workbench.landed_mission(session).is_some()
                    };
                    let workers = workers_of(space, workbench, now);
                    div()
                        .v_flex()
                        .flex_none()
                        .children(
                            workbench
                                .home(space)
                                .map(|it| self.session(it, pt(29.), cx)),
                        )
                        .children(mission.map(|it| self.mission(it, cx)))
                        .children(
                            workers
                                .filter(|it| !belongs_to_mission(it.id))
                                .map(|it| self.session(it, pt(47.), cx)),
                        )
                });
                let spaces = div().v_flex().flex_none().children(spaces);
                let spaces = spaces.children(self.join(bot.id, cx));
                rows.push(spaces.pt(pt(2.)).pb(pt(6.)).into_any_element());
            }
        }
        if workbench.bots.is_empty() {
            rows.push(self.first_bot(cx));
            rows.push(self.default_team_row(cx));
        }
        rows
    }

    /// 44 high: the portrait, the name, and the one line of what the bot is at or asks.
    fn bot(&self, bot: &Bot, needs: &[Need], cx: &App) -> AnyElement {
        let l = cx.language();
        let p = cx.palette();
        let state = self.desk.read(cx);
        let workbench = state.workbench();
        let now = state.now();
        let presence = workbench.presence(bot, now);
        let need = needs.iter().find(|need| need.concerns(bot.id, workbench));
        let (line, since) = l.what_it_is_at(bot, need, workbench, now);
        let time = since.map(|since| l.elapsed(now.duration_since(since)));
        let called = Called::bot(bot, l);
        let spoken = format!("{}, {}", called.spoken(), l.presence(presence));
        let is_asked = presence == Presence::NeedsYou;
        let home = state.home_of(bot.id);
        let row = base::Button::new(ElementId::Uuid(bot.id.into()))
            .accessibility_label(spoken)
            .on_click({
                let (desk, bot) = (self.desk.clone(), bot.id);
                move |event, _, cx| {
                    let beside = event.modifiers().secondary(cx);
                    desk.update(cx, |desk, cx| desk.pick(bot, beside, cx));
                }
            })
            .keyboard_ring(cx)
            .flex_none()
            .w_full()
            .h(height::DOUBLE)
            .pl(pt(7.))
            .pr(pt(9.))
            .gap(pt(10.))
            .hover(|row| row.bg(p.ground_hover))
            .child(portrait(bot.portrait, pt(30.)))
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .min_w_0()
                    .items_start()
                    .child(called.drawn(p.soft).w_full().list().font_weight(STRONG))
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_left()
                            .second()
                            .text_color(if is_asked { p.soft } else { p.faint })
                            .child(line),
                    ),
            )
            .children(time.map(|time| {
                div()
                    .flex_none()
                    .label()
                    .tabular()
                    .text_color(p.faint)
                    .child(time)
            }))
            .children(Sign::of(presence).map(|it| sign(it, pt(14.), cx)));
        let row = Styled::rounded(row, radius::CARD);
        match home {
            Some(home) => row
                .on_drag(Held::Content(home.into()), self.ghost(home.into()))
                .into_any_element(),
            None => row.into_any_element(),
        }
    }

    /// What floats under the pointer while something is dragged out of the column.
    fn ghost(
        &self,
        content: Content,
    ) -> impl Fn(&Held, Point<Pixels>, &mut Window, &mut App) -> Entity<Ghost> + use<> {
        let desk = self.desk.clone();
        move |_, grip, _, cx| Ghost::new(&desk, Some(content), None, grip.x, cx)
    }

    /// What takes a bot into another project, as faint as what is not there yet.
    fn join(&self, bot: BotId, cx: &App) -> Option<impl IntoElement + use<>> {
        let p = cx.palette();
        let name = div().list().child(cx.language().add_to_a_project());
        let row = Button::new("join")
            .ghost()
            .accessibility_label(cx.language().add_to_a_project())
            .w_full()
            .h(height::ROW)
            .px(pt(9.))
            .child(
                div()
                    .h_flex()
                    .w_full()
                    .gap(pt(9.))
                    .text_color(p.faint)
                    .child(Icon::Add.regular())
                    .child(name),
            );
        let row = join(bot, Styled::rounded(row, radius::CONTROL), &self.desk, cx)?;
        Some(div().flex_none().w_full().pl(pt(29.)).child(row))
    }

    /// A mission, and while the user is at it everybody who takes part.
    fn mission(&self, mission: &Mission, cx: &App) -> Div {
        let l = cx.language();
        let state = self.desk.read(cx);
        let now = state.now();
        let workbench = state.workbench();
        let shown = state.shown().filter(|_| state.page().is_none());
        let is_open = shown == Some(mission.id.into());
        let current = shown.and_then(Content::session);
        let is_at_it = is_open || current.is_some_and(|it| mission.member(it).is_some());
        let stands = MissionStands::of(mission, workbench, l);
        let name = l.mission(mission, workbench);
        let time = l.time_of_mission(mission, now);
        let row = Entry {
            content: mission.id.into(),
            picture: Icon::Team.when_on(is_open).into_any_element(),
            spoken: format!("{name}, {}, {time}", stands.words),
            name,
            time: Some(time),
            sign: Some(stands.sign),
            is_open,
            inset: pt(47.),
        };
        let everybody = Everybody::of(mission, workbench);
        // The bot that leads stands above them already.
        let members = everybody.present();
        let members = members.filter(|one| is_at_it && mission.member(one.session.id).is_some());
        let members = members.map(|one| {
            let name = l.session(one.session, workbench);
            let mut presence = Presence::of(&one.session.state, now);
            let waits_for_others = one
                .session
                .item()
                .and_then(|item| workbench.item(item))
                .is_some_and(|item| workbench.still_before(item).next().is_some());
            if Sign::of(presence).is_none() && waits_for_others {
                presence = Presence::Waiting;
            }
            Entry {
                content: one.session.id.into(),
                picture: portrait(one.portrait, pt(18.)).into_any_element(),
                spoken: format!("{name}, {}", l.presence(presence)),
                name: name.into(),
                time: None,
                sign: Sign::of(presence),
                is_open: current == Some(one.session.id),
                inset: pt(65.),
            }
        });
        let rows = std::iter::once(row).chain(members);
        div()
            .v_flex()
            .flex_none()
            .children(rows.map(|row| self.entry(row, cx)))
    }

    fn session(&self, session: &Session, inset: Rems, cx: &App) -> AnyElement {
        let l = cx.language();
        let state = self.desk.read(cx);
        let now = state.now();
        let workbench = state.workbench();
        let is_open = state.page().is_none() && state.is_current(session.id);
        let (picture, name, stands) = match session.role {
            SessionRole::Home(space) => {
                let (icon, name) = match workbench.project_name(space.project) {
                    Some(project) => (Icon::Projects, project),
                    None => (Icon::Home, l.no_project().into()),
                };
                let icon = icon.when_on(is_open).into_any_element();
                (icon, name, Sign::of(workbench.presence_in(space, now)))
            }
            _ => {
                let picture = match Sign::of(Presence::of(&session.state, now)) {
                    Some(it) => sign(it, pt(14.), cx),
                    None if session.verdict.is_some() => sign(Sign::Done, pt(14.), cx),
                    None => Icon::Chat.regular().into_any_element(),
                };
                (picture, l.session(session, workbench), None)
            }
        };
        let time = l.elapsed(now.duration_since(session.since));
        let how = match session.role {
            SessionRole::Home(space) if workbench.is_paused(space) => l.paused().into(),
            _ => l.progress(session, now),
        };
        let row = Entry {
            content: session.id.into(),
            picture,
            spoken: format!("{name}, {how}, {time}"),
            name: name.into(),
            time: Some(time),
            sign: stands,
            is_open,
            inset,
        };
        self.entry(row, cx)
    }

    /// 27 high, set in below what it belongs to.
    fn entry(&self, entry: Entry, cx: &App) -> AnyElement {
        let content = entry.content;
        let p = cx.palette();
        let time = |time| {
            div()
                .flex_none()
                .label()
                .tabular()
                .text_color(p.faint)
                .child(time)
        };
        let row = base::Button::new(content.id())
            .accessibility_label(entry.spoken)
            .aria_selected(entry.is_open)
            .on_click(entries::opens(&self.desk, content))
            .on_drag(Held::Content(content), self.ghost(content))
            .keyboard_ring(cx)
            .w_full()
            .h(height::ROW)
            .px(pt(9.))
            .gap(pt(9.))
            .list()
            .child(
                div()
                    .flex_none()
                    .w(pt(16.))
                    .flex()
                    .justify_center()
                    .child(entry.picture),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_left()
                    .child(entry.name),
            )
            .children(entry.time.map(time))
            .children(entry.sign.map(|it| sign(it, pt(14.), cx)));
        div()
            .flex_none()
            .w_full()
            .pl(entry.inset)
            .child(raised(row, entry.is_open, cx))
            .into_any_element()
    }

    /// Where the bots will be.
    fn first_bot(&self, cx: &App) -> AnyElement {
        let l = cx.language();
        let p = cx.palette();
        let desk = self.desk.clone();
        let row = base::Button::new("first-bot")
            .accessibility_label(l.create_bot())
            .on_click(move |_, _, cx| desk.update(cx, |desk, cx| desk.go(Page::NewBot, cx)))
            .keyboard_ring(cx)
            .flex_none()
            .w_full()
            .h(height::DOUBLE)
            .px(pt(9.))
            .gap(pt(12.))
            .hover(|row| row.bg(p.ground_hover))
            .child(Icon::Add.regular().text_color(p.faint))
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .min_w_0()
                    .items_start()
                    .child(div().list().font_weight(STRONG).child(l.create_bot()))
                    .child(div().second().text_color(p.faint).child(l.name_is_enough())),
            );
        Styled::rounded(row, radius::CARD).into_any_element()
    }

    fn default_team_row(&self, cx: &App) -> AnyElement {
        let l = cx.language();
        let p = cx.palette();
        let desk = self.desk.clone();
        let row = base::Button::new("create-default-team")
            .accessibility_label(l.create_default_team())
            .on_click(move |_, _, cx| create_default_team(&desk, None, cx))
            .keyboard_ring(cx)
            .flex_none()
            .w_full()
            .h(height::DOUBLE)
            .px(pt(9.))
            .gap(pt(12.))
            .hover(|row| row.bg(p.ground_hover))
            .child(Icon::Team.regular().flex_none().text_color(p.faint))
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .min_w_0()
                    .items_start()
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_left()
                            .list()
                            .font_weight(STRONG)
                            .child(l.create_default_team()),
                    )
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_left()
                            .second()
                            .text_color(p.faint)
                            .child(l.six_bots_for_every_duty()),
                    ),
            );
        Styled::rounded(row, radius::CARD).into_any_element()
    }

    fn projects(&self, cx: &App) -> Vec<AnyElement> {
        let state = self.desk.read(cx);
        let workbench = state.workbench();
        let own = |project: Option<&Project>| {
            let project = project.map(|project| project.id);
            let sessions = workbench.sessions.iter();
            let own = sessions
                .filter(move |it| matches!(it.role, SessionRole::Direct) && it.project == project);
            own.map(|session| self.session(session, pt(21.), cx))
        };
        let mut rows = Vec::new();
        for project in &workbench.projects {
            rows.push(self.project(project, cx));
            rows.extend(own(Some(project)));
        }
        rows.extend(own(None));
        rows
    }

    fn project(&self, project: &Project, cx: &App) -> AnyElement {
        let p = cx.palette();
        let name: SharedString = project.name.clone().into();
        let desk = self.desk.clone();
        let row = base::Button::new(ElementId::Uuid(project.id.into()))
            .accessibility_label(name.clone())
            .on_click(move |_, _, cx| {
                desk.update(cx, |desk, cx| desk.go_or_leave(Page::Projects, cx))
            })
            .keyboard_ring(cx)
            .flex_none()
            .w_full()
            .h(pt(29.))
            .px(pt(8.))
            .gap(pt(10.))
            .list()
            .text_color(p.soft)
            .hover(|row| row.bg(p.ground_hover))
            .child(Icon::Projects.regular().flex_none())
            .child(div().flex_1().min_w_0().truncate().text_left().child(name));
        Styled::rounded(row, radius::CONTROL).into_any_element()
    }

    /// The bots and the projects, which alone in the column can be scrolled.
    fn lists(&self, cx: &App) -> impl IntoElement + use<> {
        let l = cx.language();
        let new_bot = {
            let desk = self.desk.clone();
            icon_button("add-bot", Icon::Add, l.page(Page::NewBot))
                .on_click(move |_, _, cx| desk.update(cx, |desk, cx| desk.go(Page::NewBot, cx)))
        };
        let new_session = {
            let desk = self.desk.clone();
            icon_button("new-session", Icon::Add, l.new_session())
                .on_click(move |_, window, cx| new_session::open(&desk, window, cx))
        };
        let rows = |id: &'static str| div().id(id).v_flex().flex_none().w_full();
        div()
            .id("lists")
            .v_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(heading_of(l.bots(), new_bot, cx))
            .child(rows("of-bots").children(self.bots(cx)))
            .child(heading_of(l.projects(), new_session, cx))
            .child(rows("of-projects").children(self.projects(cx)))
    }

    /// What all agents together have used today, each with its share of the bar, and the button
    /// that lets every bot pause.
    fn today(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let l = cx.language();
        let p = cx.palette();
        let state = self.desk.read(cx);
        let workbench = state.workbench();
        let today = state.now().to_zoned_datetime(TimeZone::system()).date();
        let used = workbench.used(today);
        let all: u64 = used.iter().map(|(_, tokens)| tokens).sum();
        if workbench.bots.is_empty() && all == 0 {
            return None;
        }
        let agents = state.agents().read(cx);
        let shares = used.into_iter().map(|(agent, tokens)| {
            let color = agents
                .profile(&agent)
                .map_or(TileColor::Graphite, |it| it.tile.color);
            let mut share = div()
                .h_full()
                .rounded_full()
                .bg(agent_bar(color, p.is_dark));
            share.style().flex_grow = Some(tokens as f32);
            share
        });
        let are_paused = workbench.bots.iter().all(|bot| bot.paused);
        let (icon, name) = match are_paused {
            true => (Icon::Play, l.all_go_on()),
            false => (Icon::Pause, l.all_pause()),
        };
        let desk = self.desk.clone();
        let pause = (!workbench.bots.is_empty()).then(|| {
            icon_button("pause", icon, name).on_click(move |_, _, cx| {
                desk.update(cx, |desk, cx| desk.pause_all(!are_paused, cx));
            })
        });
        Some(
            div()
                .v_flex()
                .flex_none()
                .px(pt(6.))
                .pt(pt(6.))
                .pb(pt(10.))
                .gap(pt(2.))
                .child(
                    div()
                        .h_flex()
                        .h(height::SMALL)
                        .justify_between()
                        .second()
                        .text_color(p.faint)
                        .child(spoken(l.used_today(&l.tokens(all))).tabular())
                        .children(pause),
                )
                .child(
                    div()
                        .flex()
                        .w_full()
                        .h(pt(3.))
                        .gap(pt(2.))
                        .when(all == 0, |bar| bar.rounded_full().bg(p.track))
                        .children(shares),
                ),
        )
    }

    fn user(&self, cx: &App) -> impl IntoElement + use<> {
        let l = cx.language();
        let state = self.desk.read(cx);
        let in_settings = state.page() == Some(Page::Settings);
        let user = state.user();
        let you = SharedString::from(user.name.unwrap_or_else(|| l.you().into()));
        let desk = self.desk.clone();
        let settings = shortcut_icon_button(
            "settings",
            Icon::Settings.when_on(in_settings),
            l.page(Page::Settings),
            Shortcut::Settings,
            state,
            cx,
        )
        .on_click(move |_, _, cx| {
            desk.update(cx, |desk, cx| desk.go_or_leave(Page::Settings, cx));
        });
        div()
            .h_flex()
            .flex_none()
            .h(pt(32.))
            .pl(pt(6.))
            .gap(pt(9.))
            .child(user_picture(&you, user.picture, pt(22.), cx))
            .child(div().flex_1().min_w_0().truncate().child(you))
            .child(news(&self.desk, cx))
            .child(settings)
    }
}

/// The workers and runs of a bot in one of its spaces. Whoever has finished goes after a day, or
/// when its item ends.
fn workers_of(
    space: Space,
    workbench: &Workbench,
    now: Timestamp,
) -> impl Iterator<Item = &Session> {
    let is_there = move |session: &&Session| {
        if session.state.is_running() || session.state.needs_user(now) {
            return true;
        }
        let item = session.item().and_then(|item| workbench.item(item));
        let is_over = item.is_some_and(Item::is_closed);
        !is_over && now.duration_since(session.since) < STAYS
    };
    let sessions = workbench.sessions.iter();
    let workers = sessions
        .filter(move |it| it.space() == Some(space) && !matches!(it.role, SessionRole::Home(_)));
    workers.filter(is_there)
}

/// Of all rows in the column only the one that is open lies on a raised card.
fn raised(row: base::Button, is_open: bool, cx: &App) -> base::Button {
    let p = cx.palette();
    match is_open {
        true => row.card(cx).text_color(p.ink).font_weight(STRONG),
        false => Styled::rounded(row, radius::CONTROL)
            .text_color(p.soft)
            .hover(|row| row.bg(p.ground_hover)),
    }
}

/// The name of a group of rows, with a button that adds to it.
fn heading_of(name: &'static str, add: impl IntoElement, cx: &App) -> Div {
    div()
        .h_flex()
        .flex_none()
        .h(pt(24.))
        .mt(pt(14.))
        .mb(pt(2.))
        .pl(pt(8.))
        .pr(pt(1.))
        .justify_between()
        .second()
        .font_weight(STRONG)
        .text_color(cx.palette().faint)
        .child(spoken(name))
        .child(add)
}

impl Render for Column {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let in_settings = self.desk.read(cx).page() == Some(Page::Settings);
        let column = div()
            .id("column")
            .role(Role::Region)
            .aria_label(match in_settings {
                true => l.page(Page::Settings),
                false => l.places_bots_projects(),
            })
            .test_support()
            .v_flex()
            .size_full();
        if in_settings {
            let parts = div()
                .id("parts")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(settings::parts(&self.desk, cx));
            return column.child(self.back(cx)).child(parts);
        }
        column
            .child(self.head(cx))
            .child(div().flex_none().h(pt(6.)))
            .child(self.search(cx))
            .child(div().flex_none().h(pt(6.)))
            .child(self.places(cx))
            .child(self.lists(cx))
            .children(self.today(cx))
            .child(self.user(cx))
    }
}

impl Language {
    /// The one line below the name of a bot, and since when that is so.
    fn what_it_is_at(
        self,
        bot: &Bot,
        need: Option<&Need>,
        workbench: &Workbench,
        now: Timestamp,
    ) -> (SharedString, Option<Timestamp>) {
        if let Some(need) = need {
            return (
                self.what_is_needed(need, workbench, now),
                Some(need.since()),
            );
        }
        if bot.paused {
            return (self.takes_a_break().into(), None);
        }
        let own = || {
            workbench
                .sessions
                .iter()
                .filter(|it| it.bot() == Some(bot.id))
        };
        let working = own()
            .filter(|it| it.state.is_running())
            .max_by_key(|it| it.since);
        if let Some(session) = working {
            let mission = workbench.mission_of(session.id);
            let line = match (&session.role, mission) {
                (SessionRole::Home(_), _) => self.doing(&session.state, now).into(),
                (_, Some(mission)) => self.mission(mission, workbench),
                (_, None) => self.session(session, workbench).into(),
            };
            return (line, Some(session.since));
        }
        let last = own().max_by_key(|it| it.since);
        let line = last.map_or(self.bot_ready().into(), |it| self.progress(it, now));
        (line.into(), last.map(|it| it.since))
    }

    fn what_is_needed(self, need: &Need, workbench: &Workbench, now: Timestamp) -> SharedString {
        match need {
            Need::Decision { decision, .. } => decision.question.clone().into(),
            Need::Changes { worker, .. } => self.changes_wait(&worker.title).into(),
            Need::Session(session) => self.doing(&session.state, now).into(),
            Need::Page { request, .. } => self.wish(&request.wish).into(),
            Need::Automation { automation, .. } => {
                self.automation_keeps_failing(&automation.plan.name).into()
            }
            Need::Chain { .. } => self.at_limit().into(),
            Need::Mission { mission, .. } => self.mission_needs_you(mission, workbench).into(),
            Need::Proposal(proposal) => self.proposal(proposal, workbench).into(),
            Need::Unconfirmed { .. } => self.message_may_be_lost().into(),
            Need::CutOff(workers) => self.cut_off(workers.len(), &workers[0].title).into(),
        }
    }
}
