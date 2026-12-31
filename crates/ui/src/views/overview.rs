//! Everybody at once: a card for each session in which something goes on.

use std::collections::HashMap;

use gpui_kit::{
    component::{StyledExt as _, text::TextViewState},
    prelude::*,
    *,
};
use jiff::Timestamp;
use mia_domain::{
    Active, Bot, ItemState, Mission, Mode, Need, Presence, Role, SessionId, Workbench,
};

use super::{beside_each_other, head, page};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Banner, Called, Closeup, HEADING, KeyboardRing as _,
    Language, Sign, Stands, Surfaces as _, TextSize as _, Tones, banner_pill, button, choice,
    conversation::{Flow, prose},
    declared::steps_line,
    empty_state, main_button,
    mission::{Everybody, MissionStands, Progress},
    portrait, pt, sign, spoken,
    window::{
        PageHeader,
        desk::{Desk, Page, Shown},
        entries,
        pane::Content,
        words::joined,
    },
};

/// The narrowest card on which a question can be read and answered.
const NARROWEST: Rems = pt(270.);

/// Low enough for three rows of cards at once.
const HEIGHT: Rems = pt(232.);
const BANNER: Rems = pt(50.);

/// So much of what was said last is shown: five lines.
const LAST_WORDS: Rems = pt(110.);

/// So many of a team have room on its card in two lines.
const FACES: usize = 8;

/// So many cards beside each other fill the widest screens.
const BESIDE: usize = 12;

pub fn open(desk: &Entity<Desk>, cx: &mut App) -> AnyView {
    cx.new(|cx| Overview::new(desk, cx)).into()
}

/// How many cards there are.
pub fn count(workbench: &Workbench, now: Timestamp) -> usize {
    Shows::all(workbench.active(now), workbench).len()
}

struct Overview {
    desk: Entity<Desk>,
    /// Whether those are left out who can do without the user.
    only_needs: bool,
    /// Those who have been on screen.
    seen: HashMap<SessionId, Seen>,
}

/// A session of which the last words are shown.
struct Seen {
    closeup: Entity<Closeup>,
    said: Entity<TextViewState>,
    _changes: Subscription,
}

impl Overview {
    fn new(desk: &Entity<Desk>, cx: &mut Context<Self>) -> Self {
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        let view = cx.entity_id();
        cx.on_release(move |overview, cx| {
            let desk = overview.desk.clone();
            desk.update(cx, |desk, cx| desk.oversee(view, Default::default(), cx));
        })
        .detach();
        Self {
            desk: desk.clone(),
            only_needs: false,
            seen: HashMap::new(),
        }
    }

    /// Looks closely at a session from now on.
    fn seen(&mut self, session: SessionId, cx: &mut Context<Self>) -> &Seen {
        self.seen.entry(session).or_insert_with(|| {
            let closeup = self.desk.update(cx, |desk, cx| desk.closeup(session, cx));
            let words = last_words(&closeup, cx);
            let said = cx.new(|cx| TextViewState::markdown(&words, cx));
            let changes = cx.observe(&closeup, move |overview, closeup, cx| {
                let words = last_words(&closeup, cx);
                if let Some(seen) = overview.seen.get(&session) {
                    seen.said.update(cx, |said, cx| said.set_text(&words, cx));
                }
                cx.notify();
            });
            Seen {
                closeup,
                said,
                _changes: changes,
            }
        })
    }

    fn top(&self, shown: &[Shows], at_work: usize, cx: &mut Context<Self>) -> PageHeader {
        let l = cx.language();
        let needs = shown.iter().filter(|it| it.needs_user()).count();
        let overview = cx.entity();
        let choice = choice(
            "shown",
            [l.everybody(shown.len()), l.only_those_who_wait(needs)],
            usize::from(self.only_needs),
            move |nth, _, cx| {
                overview.update(cx, |overview, cx| {
                    overview.only_needs = nth == 1;
                    cx.notify();
                });
            },
            cx,
        );
        head(l.overview(), l.who_is_at_work(at_work, needs), &self.desk).child(choice)
    }

    fn card<'a>(
        &mut self,
        active: &Active,
        workbench: &'a Workbench,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Card<'a> {
        let l = cx.language();
        let now = self.desk.read(cx).now();
        let session = active.session();
        let id = session.id;
        let (title, who) = l.card(active, workbench);
        let seen = self.seen(id, cx);
        let (closeup, said) = (seen.closeup.clone(), seen.said.clone());
        let (since, presence, foot) = match active {
            Active::NeedsYou { need, .. } => (need.since(), Presence::NeedsYou, None),
            Active::AtWork(_) => {
                let doing = closeup.read(cx).live().activity();
                let doing = doing.map(|it| l.activity(&it).to_string());
                let doing = doing.unwrap_or_else(|| l.progress(session, now));
                (
                    session.since,
                    Presence::of(&session.state, now),
                    Some(doing),
                )
            }
            Active::Waits { on, .. } => {
                let on = match on {
                    Some(on) => l.waiting_for(on),
                    None => l.progress(session, now),
                };
                (session.since, Presence::Waiting, Some(on))
            }
        };
        let since = l.elapsed(now.duration_since(since));
        let (who, stands) = match presence {
            Presence::NeedsYou => (joined([since, who]), l.needs_you_now().into()),
            _ => (who, since),
        };
        let words = last_words(&closeup, cx);
        let body = match active {
            Active::NeedsYou { need, .. } => {
                entries::need(&self.desk, need, window, cx).map(|card| {
                    // Whoever answers here does not want to go anywhere.
                    let asks = div().id("asks").on_click(|_, _, cx| cx.stop_propagation());
                    let asks = asks.v_flex().flex_grow(1.);
                    asks.child(card.bare()).into_any_element()
                })
            }
            _ => (!words.is_empty()).then(|| {
                div()
                    .id("said")
                    .role(gpui_kit::Role::Label)
                    .aria_label(words)
                    .test_support()
                    .max_h(LAST_WORDS)
                    .overflow_hidden()
                    .reading()
                    .child(prose(&said, Flow::Still, cx))
                    .into_any_element()
            }),
        };
        let bot = session.bot().and_then(|bot| workbench.bot(bot));
        let tones = bot.map(|bot| Tones::of(bot.portrait.tones(), cx.palette()));
        let steps = matches!(active, Active::AtWork(_))
            .then(|| steps_line(&closeup.read(cx).live().steps, tones, cx))
            .flatten()
            .map(IntoElement::into_any_element);
        let picture = entries::picture(session, workbench, pt(26.), cx);
        Card {
            content: id.into(),
            title,
            who,
            bot,
            picture,
            sign: Sign::of(presence),
            stands,
            body: body.into_iter().chain(steps).collect(),
            foot,
        }
    }

    /// A team at work on one goal has one card for all of them.
    fn mission<'a>(&self, mission: &Mission, workbench: &'a Workbench, cx: &App) -> Card<'a> {
        let (l, p) = (cx.language(), cx.palette());
        let id = mission.id;
        let stands = MissionStands::of(mission, workbench, l);
        let progress = Progress::of(mission, workbench);
        let everybody = Everybody::of(mission, workbench);
        let halt = entries::mission(&self.desk, id, Shown::InPlace, cx).map(|card| {
            let asks = div().id("asks").on_click(|_, _, cx| cx.stop_propagation());
            asks.child(card.bare()).into_any_element()
        });
        let done = (progress.all > 0).then(|| {
            div()
                .h_flex()
                .gap(pt(8.))
                .second()
                .text_color(p.soft)
                .child(spoken(l.parts_done(progress.all, progress.done)).flex_none())
                .child(progress.bar(cx))
                .into_any_element()
        });
        let now = self.desk.read(cx).now();
        let faces = everybody.present().take(FACES).map(|one| {
            let stands = Sign::of(Presence::of(&one.session.state, now));
            div()
                .h_flex()
                .gap(pt(6.))
                .child(portrait(one.portrait, pt(22.)))
                .children(stands.map(|it| sign(it, pt(12.), cx)))
        });
        let faces = div().flex().flex_wrap().gap(pt(10.)).children(faces);
        Card {
            content: id.into(),
            title: l.mission(mission, workbench).into(),
            who: l.about_mission(mission, workbench),
            bot: workbench.bot(mission.space.bot),
            picture: div().into_any_element(),
            sign: Some(stands.sign),
            stands: stands.words,
            body: (halt.into_iter().chain(done))
                .chain([faces.into_any_element()])
                .collect(),
            foot: Some(l.tokens(mission.used().tokens())),
        }
    }
}

/// Somebody or a team in whom something goes on.
struct Card<'a> {
    content: Content,
    title: Called,
    /// Whose it is, and what else tells it apart.
    who: String,
    bot: Option<&'a Bot>,
    /// Stands at the top where no bot has its banner there.
    picture: AnyElement,
    sign: Option<Sign>,
    /// What the pill says beside the sign.
    stands: String,
    /// One below the other.
    body: Vec<AnyElement>,
    foot: Option<String>,
}

impl Card<'_> {
    fn drawn(self, desk: &Entity<Desk>, cx: &App) -> impl Styled + IntoElement + use<> {
        let p = cx.palette();
        let tones = (self.bot).map(|bot| Tones::of(bot.portrait.tones(), p));
        let soft = tones.map_or(p.faint, |tones| tones.soft_on_banner());
        let who = div().second().truncate().text_color(soft).child(self.who);
        let spoken_title = self.title.spoken();
        let names = div()
            .v_flex()
            .flex_1()
            .min_w_0()
            .child(self.title.drawn(soft).list().font_weight(HEADING))
            .child(who);
        let stands = banner_pill(self.sign, self.stands, cx);
        let head = match self.bot {
            Some(bot) => Banner::new(bot.portrait, BANNER, Stands::Left)
                .tops_card()
                .child(names)
                .child(stands)
                .into_any_element(),
            None => div()
                .h_flex()
                .flex_none()
                .h(BANNER)
                .gap(pt(8.))
                .px(pt(12.))
                .child(self.picture)
                .child(names)
                .child(stands)
                .into_any_element(),
        };
        div()
            .id(self.content.id())
            .role(gpui_kit::Role::Article)
            .aria_label(spoken_title)
            .test_support()
            .v_flex()
            .min_h(HEIGHT)
            .card(cx)
            .tab_index(0)
            .keyboard_ring(cx)
            .cursor_pointer()
            .on_click(entries::opens(desk, self.content))
            .child(head)
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .gap(pt(10.))
                    .px(pt(14.))
                    .pt(pt(12.))
                    .pb(pt(14.))
                    .child(
                        div()
                            .id("card-body")
                            .v_flex()
                            .gap(pt(10.))
                            .max_h(pt(280.))
                            .overflow_y_scroll()
                            .children(self.body),
                    )
                    .children(self.foot.map(|foot| {
                        let foot = spoken(foot).detail().text_color(p.faint);
                        div().truncate().mt_auto().child(foot)
                    })),
            )
    }
}

/// What the agent said last, or nothing.
fn last_words(closeup: &Entity<Closeup>, cx: &App) -> String {
    let said = closeup.read(cx).said_last();
    said.unwrap_or_default().to_owned()
}

/// What has a card.
enum Shows<'a> {
    Session(Active<'a>),
    Mission(&'a Mission),
}

impl<'a> Shows<'a> {
    /// Those that need the user come first. Whoever takes part in a mission has a place on its card,
    /// and a card of their own only while they need the user themselves.
    fn all(active: Vec<Active<'a>>, workbench: &'a Workbench) -> Vec<Self> {
        let is_seen = |active: &Active| match active {
            Active::NeedsYou {
                need: Need::Mission { .. },
                ..
            } => true,
            Active::NeedsYou { .. } => false,
            _ => workbench.mission_of(active.session().id).is_some(),
        };
        let sessions = active
            .into_iter()
            .filter(|it| !is_seen(it))
            .map(Self::Session);
        let missions = workbench.missions.iter().filter(|it| !it.is_over());
        let (needs, others) = sessions
            .chain(missions.map(Self::Mission))
            .partition::<Vec<_>, _>(Self::needs_user);
        needs.into_iter().chain(others).collect()
    }

    fn needs_user(&self) -> bool {
        match self {
            Self::Session(active) => matches!(active, Active::NeedsYou { .. }),
            Self::Mission(mission) => mission.standstill().is_some(),
        }
    }
}

impl Render for Overview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let (workbench, now) = {
            let state = self.desk.read(cx);
            (state.workbench().clone(), state.now())
        };
        let active = workbench.active(now);
        let at_work = active.iter().filter(|it| matches!(it, Active::AtWork(_)));
        let at_work = at_work.count();
        let mut shown = Shows::all(active, &workbench);
        let desk = self.desk.clone();
        let begin = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            desk.update(cx, |desk, cx| desk.go(Page::Start, cx));
        };
        let begins = l.begin_a_session();
        if shown.is_empty() {
            return div()
                .v_flex()
                .size_full()
                .child(PageHeader::new(&self.desk, l.overview()))
                .child(
                    div()
                        .v_flex()
                        .flex_1()
                        .min_h_0()
                        .items_center()
                        .justify_center()
                        .gap(pt(4.))
                        .child(empty_state(
                            l.nobody_is_at_work(),
                            l.who_is_shown_here(),
                            cx,
                        ))
                        .child(main_button("begin", begins).on_click(begin)),
                )
                .into_any_element();
        }
        let top = self.top(&shown, at_work, cx);
        if self.only_needs {
            shown.retain(Shows::needs_user);
        }
        self.seen.retain(|id, _| {
            let mut shown = shown.iter();
            shown.any(|it| matches!(it, Shows::Session(active) if active.session().id == *id))
        });
        let cards: Vec<_> = (shown.iter())
            .map(|it| {
                let card = match it {
                    Shows::Session(active) => self.card(active, &workbench, window, cx),
                    Shows::Mission(mission) => self.mission(mission, &workbench, cx),
                };
                card.drawn(&self.desk, cx)
            })
            .collect();
        let sessions = self.seen.keys().copied().collect();
        let view = cx.entity_id();
        self.desk
            .update(cx, |desk, cx| desk.oversee(view, sessions, cx));
        let cards = beside_each_other(cards, NARROWEST, BESIDE).items_start();
        let begin = button("begin", begins).self_start().on_click(begin);
        let begin = (!self.only_needs).then_some(begin);
        let below = div().gap(pt(16.)).child(cards).children(begin);
        page("overview", top, below).into_any_element()
    }
}

impl Language {
    /// What goes on in a session, and who is at it.
    fn card(self, active: &Active, workbench: &Workbench) -> (Called, String) {
        let session = active.session();
        let bot = session.bot().and_then(|bot| workbench.bot(bot));
        let name = bot.map(|bot| self.bot(bot));
        let item = match active {
            Active::NeedsYou {
                need: Need::Decision { item, .. },
                ..
            } => Some(*item),
            _ => session.item().and_then(|item| workbench.item(item)),
        };
        let waits = matches!(item.map(|it| it.state()), Some(ItemState::Waiting { .. }));
        let of_item = item.filter(|_| waits || matches!(session.role, Role::Home(_)));
        let title = match of_item {
            Some(item) => item.title.clone().into(),
            None => Called::session(session, workbench, self),
        };
        let has_task_title = bot.is_some_and(|bot| self.home_task_title(session, bot).is_some());
        let who = match session.role {
            Role::Direct => Some(self.your_session().into()),
            Role::Worker { .. } => match workbench.mission_of(session.id) {
                Some(mission) => Some(self.mission(mission, workbench).into()),
                None => name.map(|name| self.worker_of(&name)),
            },
            Role::Home(_) if of_item.is_none() && !has_task_title => None,
            Role::Home(_) | Role::Run { .. } => bot.map(|bot| {
                Called::home_bot(bot, session.template.as_deref(), self)
                    .spoken()
                    .into()
            }),
        };
        let job = bot.map(|bot| self.job_of(bot).to_owned());
        let project = workbench.project_name(session.project);
        let terminal = (session.mode == Mode::Terminal).then(|| self.mode(Mode::Terminal).into());
        let who = who.or(job);
        (
            title,
            joined([who, project, terminal].into_iter().flatten()),
        )
    }
}
