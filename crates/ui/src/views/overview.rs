//! Everybody at once: a card for each session in which something goes on.

use std::collections::HashMap;

use gpui_kit::{
    component::{StyledExt as _, text::TextViewState},
    prelude::*,
    *,
};
use jiff::Timestamp;
use mia_domain::{Active, ItemState, Mode, Need, Presence, Role, SessionId, Workbench};

use super::{beside_each_other, head, new_session, page};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Banner, Closeup, HEADING, KeyboardRing as _, Language,
    Stands, Surfaces as _, TextSize as _, Tones, banner_pill, button, choice,
    conversation::{Flow, prose},
    declared::steps_line,
    empty_state, main_button, pt, spoken,
    window::{PageHeader, desk::Desk, entries, words::joined},
};

/// The narrowest card on which a question can be read and answered.
const NARROWEST: Rems = pt(270.);

/// Low enough for three rows of cards at once.
const HEIGHT: Rems = pt(232.);
const BANNER: Rems = pt(50.);

/// So much of what was said last is shown: five lines.
const LAST_WORDS: Rems = pt(110.);

/// So many cards beside each other fill the widest screens.
const BESIDE: usize = 12;

pub fn open(desk: &Entity<Desk>, cx: &mut App) -> AnyView {
    cx.new(|cx| Overview::new(desk, cx)).into()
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

    fn top(&self, active: &[Active], cx: &mut Context<Self>) -> PageHeader {
        let l = cx.language();
        let at_work = active.iter().filter(|it| matches!(it, Active::AtWork(_)));
        let (at_work, needs) = (at_work.count(), needs(active));
        let overview = cx.entity();
        let shown = choice(
            "shown",
            [l.everybody(active.len()), l.only_those_who_wait(needs)],
            usize::from(self.only_needs),
            move |nth, _, cx| {
                overview.update(cx, |overview, cx| {
                    overview.only_needs = nth == 1;
                    cx.notify();
                });
            },
            cx,
        );
        head(l.overview(), l.who_is_at_work(at_work, needs), &self.desk).child(shown)
    }

    fn card(
        &mut self,
        active: &Active,
        workbench: &Workbench,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl Styled + IntoElement + use<> {
        let l = cx.language();
        let p = cx.palette();
        let now = Timestamp::now();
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
        let tones = bot.map(|bot| Tones::of(bot.portrait.tones(), p));
        let steps = matches!(active, Active::AtWork(_))
            .then(|| steps_line(&closeup.read(cx).live().steps, tones, cx))
            .flatten();
        let who = div()
            .second()
            .truncate()
            .text_color(tones.map_or(p.faint, |tones| tones.soft_on_banner()))
            .child(who);
        let names = div()
            .v_flex()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .list()
                    .font_weight(HEADING)
                    .truncate()
                    .child(title.clone()),
            )
            .child(who);
        let stands = banner_pill(presence, stands, cx);
        let head = match bot {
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
                .child(entries::picture(session, workbench, pt(26.), cx))
                .child(names)
                .child(stands)
                .into_any_element(),
        };
        div()
            .id(ElementId::Uuid(id.into()))
            .role(gpui_kit::Role::Article)
            .aria_label(title.clone())
            .test_support()
            .v_flex()
            .min_h(HEIGHT)
            .card(cx)
            .tab_index(0)
            .keyboard_ring(cx)
            .cursor_pointer()
            .on_click(entries::opens(&self.desk, id))
            .child(head)
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .gap(pt(10.))
                    .px(pt(14.))
                    .pt(pt(12.))
                    .pb(pt(14.))
                    .children(body)
                    .children(steps)
                    .children(foot.map(|foot| {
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

fn needs(active: &[Active]) -> usize {
    let needs = |it: &&Active| matches!(it, Active::NeedsYou { .. });
    active.iter().filter(needs).count()
}

impl Render for Overview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let workbench = self.desk.read(cx).workbench().clone();
        let mut active = workbench.active(Timestamp::now());
        let desk = self.desk.clone();
        let begin = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            new_session::open(&desk, window, cx);
        };
        let begins = l.begin_a_session();
        if active.is_empty() {
            return div()
                .v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap(pt(4.))
                .child(empty_state(
                    l.nobody_is_at_work(),
                    l.who_is_shown_here(),
                    cx,
                ))
                .child(main_button("begin", begins).on_click(begin))
                .into_any_element();
        }
        let top = self.top(&active, cx);
        if self.only_needs {
            active.truncate(needs(&active));
        }
        self.seen
            .retain(|id, _| active.iter().any(|it| it.session().id == *id));
        let cards: Vec<_> = (active.iter())
            .map(|it| self.card(it, &workbench, window, cx))
            .collect();
        let sessions = self.seen.keys().copied().collect();
        let view = cx.entity_id();
        self.desk
            .update(cx, |desk, cx| desk.oversee(view, sessions, cx));
        let cards = beside_each_other(cards, NARROWEST, BESIDE);
        let begin = button("begin", begins).self_start().on_click(begin);
        let below = div().gap(pt(16.)).child(cards).child(begin);
        page("overview", top, below).into_any_element()
    }
}

impl Language {
    /// What goes on in a session, and who is at it.
    fn card(self, active: &Active, workbench: &Workbench) -> (String, String) {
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
        let title = match (item, session.role) {
            (Some(item), Role::Home(_)) => item.title.clone(),
            (Some(item), _) if waits => item.title.clone(),
            _ => self.session(session, workbench),
        };
        let who = match session.role {
            Role::Direct => Some(self.your_session().into()),
            Role::Worker { .. } => name.map(|name| self.worker_of(&name)),
            Role::Home(_) | Role::Run { .. } => name.filter(|name| *name != title),
        };
        let job = bot.map(|bot| bot.job.clone());
        let project = session.project.and_then(|it| workbench.project(it));
        let project = project.map(|it| it.name.clone());
        let terminal = (session.mode == Mode::Terminal).then(|| self.mode(Mode::Terminal).into());
        let who = who.or(job);
        (
            title,
            joined([who, project, terminal].into_iter().flatten()),
        )
    }
}
