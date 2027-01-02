use std::collections::HashMap;

use gpui_kit::{
    base::{self, ScrollBounce, SelectableText},
    component::{
        Disableable as _, StyledExt as _, Theme, WindowExt as _, dialog::DialogButtonProps,
        scroll::Scrollbar,
    },
    prelude::*,
    *,
};
use jiff::{Timestamp, tz::TimeZone};
use mia_domain::{
    BotId, ChainCommand, ChainId, Conversation, Delivery, Message, MessageCommand, MessageId,
    Party, Said, SessionId, Word, Workbench,
};

use super::{has_room_for_both, head, side_by_side};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Called, Drawn as _, Icon, KeyboardRing as _, Language,
    Row, STRONG, Sign, Surfaces as _, TextSize as _, Tones,
    album::{Album, Thing, shown_pictures},
    button, choice, circle,
    conversation::{
        Bar, Prose, ProseBook, SPEAKS, bubble, general_mention_candidates, general_mentions,
        pictured, speaker, with_links_and_mentions,
    },
    empty_state, height, icon_button, main_icon_button, portrait, pt, radius, small_button, spoken,
    tag,
    window::{
        desk::{Desk, Page, Shown},
        entries::{self, PICTURE},
        tell::Tell,
        words::joined,
    },
};

/// What bots and workers say to each other. All that follows from one word of the user, or from
/// one run of an automation, is one conversation.
pub fn open(desk: &Entity<Desk>, _: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        Messages {
            desk: desk.clone(),
            list: UniformListScrollHandle::new(),
            talks: HashMap::new(),
        }
    })
    .into()
}

/// What a conversation is about: the first line of what began it.
fn subject(conversation: &Conversation, l: Language) -> SharedString {
    let text = match conversation.said.first() {
        Some(Said::Word(word)) => l.words(&word.words),
        Some(Said::Message(message)) => message.text.clone(),
        None => return SharedString::default(),
    };
    let mut lines = text
        .lines()
        .map(|line| line.trim_start_matches(['#', '>', ' ']));
    let line = lines.find(|line| !line.is_empty()).unwrap_or_default();
    line.trim_end().to_owned().into()
}

struct Messages {
    desk: Entity<Desk>,
    list: UniformListScrollHandle,
    /// The one on screen, and those in which the user has written something but not sent it yet.
    talks: HashMap<ChainId, Entity<Talk>>,
}

impl Messages {
    fn talk(
        &mut self,
        chain: ChainId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Talk> {
        self.talks
            .retain(|other, talk| *other == chain || talk.read(cx).holds_words(cx));
        let talk = self.talks.entry(chain);
        talk.or_insert_with(|| cx.new(|cx| Talk::new(chain, &self.desk, window, cx)))
            .clone()
    }

    fn rows(&self, shown: Option<ChainId>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = cx.language();
        let workbench = self.desk.read(cx).workbench().clone();
        let count = workbench.conversations().len();
        let desk = self.desk.clone();
        let rows = uniform_list("rows", count, move |range, _, cx| {
            let conversations = workbench.conversations();
            let conversations = conversations.get(range).unwrap_or_default().iter();
            let rows = conversations.map(|it| row(it, &workbench, &desk, cx));
            let rows = rows.map(|(id, row)| row.selected(shown == Some(id)));
            rows.collect()
        });
        div().v_flex().size_full().child(
            div()
                .id("conversations")
                .walked_by_arrows()
                .role(Role::List)
                .aria_label(l.conversations())
                .test_support()
                .relative()
                .flex_1()
                .min_h_0()
                .child(rows.track_scroll(&self.list).size_full().px(pt(6.)))
                .child(Scrollbar::vertical(&self.list)),
        )
    }

    fn page(&self, below: impl IntoElement, cx: &App) -> Div {
        let l = cx.language();
        let head = head(l.page(Page::Messages), l.what_bots_say(), &self.desk);
        let below = div().flex_1().min_h_0().child(below);
        div().v_flex().size_full().child(head).child(below)
    }
}

impl Render for Messages {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let state = self.desk.read(cx);
        let workbench = state.workbench().clone();
        let conversations = workbench.conversations();
        if conversations.is_empty() {
            let title = l.nobody_has_written_yet();
            let hint = l.what_messages_are();
            let nobody = empty_state(title, hint, cx).size_full();
            return self.page(nobody, cx).into_any_element();
        }
        let has_room = has_room_for_both(window, cx);
        let chosen = state.chain();
        let chosen = chosen.filter(|id| conversations.iter().any(|it| it.chain.id == *id));
        let first = conversations.first().filter(|_| has_room);
        let shown = chosen.or(first.map(|it| it.chain.id));
        let talk = shown.map(|chain| self.talk(chain, window, cx));
        let list = (has_room || talk.is_none()).then(|| self.rows(shown, cx));
        self.page(side_by_side(list, talk, cx), cx)
            .into_any_element()
    }
}

/// A conversation in the list: who takes part, what began it, and whether it moves.
fn row(
    conversation: &Conversation,
    workbench: &Workbench,
    desk: &Entity<Desk>,
    cx: &App,
) -> (ChainId, Row) {
    let l = cx.language();
    let id = conversation.chain.id;
    let standing = Standing::of(conversation, workbench);
    let waits = matches!(standing, Standing::Unconfirmed | Standing::AtLimit);
    let details = [
        Some(l.bots_in(id, workbench)),
        project_of(conversation, workbench),
        l.how_it_stands(standing),
    ];
    let last = conversation.said.last().map(Said::at).unwrap_or_default();
    let now = desk.read(cx).now();
    let desk = desk.clone();
    let row = Row::new(
        ElementId::Uuid(id.into()),
        subject(conversation, l),
        move |_, _, cx| desk.update(cx, |desk, cx| desk.open_chain(id, cx)),
    )
    .icon(portraits(&workbench.bots_in(id), workbench))
    .sign(waits.then_some(Sign::NeedsYou))
    .detail(joined(details.into_iter().flatten()))
    .time(l.ago(last, now));
    (id, row)
}

/// Where they talk. What is said stays in one project.
fn project_of(conversation: &Conversation, workbench: &Workbench) -> Option<String> {
    let mut parties = conversation.said.iter().map(|said| match said {
        Said::Word(word) => word.to,
        Said::Message(message) => message.from,
    });
    let space = parties.find_map(|party| workbench.space_of(party))?;
    workbench.project_name(space.project)
}

/// The portraits of those who talk. Two of them share the room of one.
fn portraits(bots: &[BotId], workbench: &Workbench) -> impl IntoElement + use<> {
    let known = bots.iter().filter_map(|bot| workbench.bot(*bot));
    let portraits: Vec<_> = known.map(|bot| bot.portrait).take(2).collect();
    let size = if portraits.len() > 1 {
        pt(17.)
    } else {
        PICTURE
    };
    let portraits = portraits.into_iter().enumerate().map(move |(nth, it)| {
        let place = div().absolute();
        let place = match nth {
            0 => place.top_0().left_0(),
            _ => place.bottom_0().right_0(),
        };
        place.child(portrait(it, size))
    });
    div()
        .relative()
        .flex_none()
        .size(PICTURE)
        .children(portraits)
}

/// Whether a conversation moves, and if not, why.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Standing {
    /// Nobody knows whether a message has arrived.
    Unconfirmed,
    /// It has gone on for long, and the user decides whether it goes on.
    AtLimit,
    Stopped,
    /// So many messages have not been read yet.
    Unread(usize),
    AwaitsAnswer,
    Over,
}

impl Standing {
    fn of(conversation: &Conversation, workbench: &Workbench) -> Self {
        let chain = conversation.chain;
        let count = |delivery| {
            let said = conversation.said.iter();
            said.filter(|said| matches!(said, Said::Message(it) if it.delivery == delivery))
                .count()
        };
        let unread = count(Delivery::Waiting);
        if count(Delivery::Unconfirmed) > 0 {
            Self::Unconfirmed
        } else if chain.paused().is_some() && unread > 0 {
            Self::AtLimit
        } else if chain.is_stopped() {
            Self::Stopped
        } else if unread > 0 {
            Self::Unread(unread)
        } else if (workbench.open_questions().iter()).any(|it| it.chain == chain.id) {
            Self::AwaitsAnswer
        } else {
            Self::Over
        }
    }
}

/// One conversation, with a field to say something in it.
struct Talk {
    desk: Entity<Desk>,
    chain: ChainId,
    lines: Vec<Line>,
    list: ListState,
    texts: ProseBook<MessageId>,
    /// Whom the user speaks to, once they have chosen.
    to: Option<Party>,
    tell: Option<Entity<Tell>>,
    /// The pictures that the user has shown, by the session that has heard of them.
    albums: HashMap<SessionId, Entity<Album>>,
}

/// What takes a line of a conversation. A line that is no longer equal is measured again.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Line {
    Word(usize),
    Message(MessageId, Way),
    AtLimit,
    Stopped,
}

/// How far a message has come.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    Going(Delivery),
    /// It has been read, but the answer that it asks for is not there yet.
    AwaitsAnswer,
}

impl Talk {
    fn new(
        chain: ChainId,
        desk: &Entity<Desk>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe_in(desk, window, |talk, _, window, cx| talk.follow(window, cx))
            .detach();
        // Everything may have another height now.
        cx.observe_global::<Theme>(|talk, cx| {
            talk.list.remeasure();
            cx.notify();
        })
        .detach();
        cx.observe_global::<Language>(|talk, cx| {
            talk.list.remeasure();
            cx.notify();
        })
        .detach();
        let mut talk = Self {
            desk: desk.clone(),
            chain,
            lines: Vec::new(),
            // The newest stays in sight.
            list: ListState::new(0, ListAlignment::Bottom, px(400.)),
            texts: ProseBook::default(),
            to: None,
            tell: None,
            albums: HashMap::new(),
        };
        talk.follow(window, cx);
        talk
    }

    fn holds_words(&self, cx: &App) -> bool {
        let tell = self.tell.as_ref();
        tell.is_some_and(|tell| tell.read(cx).holds_words(cx))
    }

    /// Brings the conversation up to date. Lines that stay keep their place on the screen.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let workbench = self.desk.read(cx).workbench().clone();
        let lines = self.lines(&workbench);
        let same = |(old, new): &(&Line, &Line)| old == new;
        let kept = self.lines.iter().zip(&lines).take_while(same).count();
        self.list.splice(kept..self.lines.len(), lines.len() - kept);
        self.lines = lines;
        match self.receiver(&workbench) {
            Some(to) => self.address(to, window, cx),
            None => self.tell = None,
        }
        cx.notify();
    }

    fn lines(&self, workbench: &Workbench) -> Vec<Line> {
        let conversations = workbench.conversations();
        let Some(conversation) = conversations.iter().find(|it| it.chain.id == self.chain) else {
            return Vec::new();
        };
        let open = workbench.open_questions();
        let mut words = 0..;
        let mut lines: Vec<_> = (conversation.said.iter())
            .filter_map(|said| match said {
                Said::Word(_) => words.next().map(Line::Word),
                Said::Message(it) => {
                    let is_open = open.iter().any(|question| question.id == it.id);
                    let way = match it.delivery {
                        Delivery::Delivered if is_open => Way::AwaitsAnswer,
                        delivery => Way::Going(delivery),
                    };
                    Some(Line::Message(it.id, way))
                }
            })
            .collect();
        match Standing::of(conversation, workbench) {
            Standing::AtLimit => lines.push(Line::AtLimit),
            Standing::Stopped => lines.push(Line::Stopped),
            _ => {}
        }
        lines
    }

    /// Those who take part and still listen, in the order in which they came.
    fn parties(&self, workbench: &Workbench) -> Vec<Party> {
        let mut parties = Vec::new();
        let messages = workbench.messages.iter();
        for message in messages.filter(|it| it.chain == self.chain) {
            for party in [message.from, message.to] {
                if !parties.contains(&party) && workbench.listens(party) {
                    parties.push(party);
                }
            }
        }
        parties
    }

    /// Whom the user speaks to: whoever they have chosen, or have spoken to last, or whoever
    /// came first.
    fn receiver(&self, workbench: &Workbench) -> Option<Party> {
        let parties = self.parties(workbench);
        let chain = workbench.chains.iter().find(|it| it.id == self.chain)?;
        let last = chain.words.last().map(|word| word.to);
        let wanted = [self.to, last].into_iter().flatten();
        let mut wanted = wanted.filter(|party| parties.contains(party));
        wanted.next().or(parties.first().copied())
    }

    fn address(&mut self, to: Party, window: &mut Window, cx: &mut Context<Self>) {
        match &self.tell {
            Some(tell) => tell.update(cx, |tell, cx| tell.address(to, window, cx)),
            None => {
                let tell = cx.new(|cx| Tell::new(self.chain, to, &self.desk, window, cx));
                let words = tell.read(cx).words().clone();
                // Whether there is something to send is seen at the button.
                cx.observe(&words, |_, _, cx| cx.notify()).detach();
                let (desk, chain) = (self.desk.clone(), self.chain);
                words.update(cx, |words, _| {
                    words.set_mentions(move |cx| {
                        let workbench = desk.read(cx).workbench();
                        let mut parties = Vec::new();
                        let mut project = None;
                        for message in workbench.messages.iter().filter(|it| it.chain == chain) {
                            if project.is_none() {
                                project = workbench
                                    .space_of(message.from)
                                    .and_then(|space| space.project);
                            }
                            for party in [message.from, message.to] {
                                if !parties.contains(&party) && workbench.listens(party) {
                                    parties.push(party);
                                }
                            }
                        }
                        general_mention_candidates(
                            project,
                            None,
                            &parties,
                            workbench,
                            *cx.language(),
                        )
                    });
                });
                self.tell = Some(tell);
            }
        }
    }

    /// Stops everyone in the conversation, once the user knows what that means.
    fn stop(&self, window: &mut Window, cx: &mut App) {
        let (desk, chain) = (self.desk.clone(), self.chain);
        window.open_alert_dialog(cx, move |dialog, _, cx| {
            let l = cx.language();
            let desk = desk.clone();
            dialog
                .confirm()
                .title(l.stop_all_of_this())
                .description(l.what_stopping_does())
                .button_props(
                    DialogButtonProps::default()
                        .ok_text(l.stop_it())
                        .cancel_text(l.let_it_go_on()),
                )
                .on_ok(move |_, _, cx| {
                    desk.update(cx, |desk, cx| desk.send(ChainCommand::Stop(chain), cx));
                    true
                })
        });
    }

    fn head(&self, has_list: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = cx.language();
        let p = cx.palette();
        let workbench = self.desk.read(cx).workbench().clone();
        let conversations = workbench.conversations();
        let shown = conversations.iter().find(|it| it.chain.id == self.chain);
        let desk = self.desk.clone();
        let back = (!has_list).then(|| {
            let name = l.all_conversations();
            icon_button("back", Icon::Back.regular(), name)
                .on_click(move |_, _, cx| desk.update(cx, |desk, cx| desk.leave_chain(cx)))
        });
        let stop = workbench.goes_on(self.chain).then(|| {
            button("stop", l.stop_all_of_it())
                .icon(Icon::Stop.regular())
                .on_click(cx.listener(|talk, _, window, cx| talk.stop(window, cx)))
        });
        let project = shown.and_then(|it| project_of(it, &workbench));
        let project = project.map(|name| {
            let project = div().flex_none().max_w(relative(0.4)).truncate();
            project.detail().text_color(p.faint).child(name)
        });
        div()
            .h_flex()
            .flex_none()
            .h(height::HEADER)
            .gap(pt(6.))
            .px(pt(12.))
            .border_b_1()
            .border_color(p.line)
            .children(back)
            .child(
                div()
                    .h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(pt(8.))
                    .list()
                    .children(shown.map(|it| {
                        let subject = div().min_w_0().truncate().child(subject(it, l));
                        subject.font_weight(STRONG)
                    }))
                    .children(project),
            )
            .children(stop)
    }

    fn line(&mut self, line: Line, cx: &mut Context<Self>) -> Option<AnyElement> {
        let workbench = self.desk.read(cx).workbench().clone();
        Some(match line {
            Line::Word(nth) => {
                let chain = workbench.chains.iter().find(|it| it.id == self.chain)?;
                let word = chain.words.get(nth)?;
                self.word(nth, word, &workbench, cx).into_any_element()
            }
            Line::Message(id, way) => {
                let message = workbench.message(id)?;
                self.message(message, way, &workbench, cx)
                    .into_any_element()
            }
            Line::AtLimit => div()
                .pt(pt(12.))
                .child(entries::chain(&self.desk, self.chain, Shown::InPlace, cx)?)
                .into_any_element(),
            Line::Stopped => {
                let words = cx.language().you_have_stopped_this();
                spoken(words)
                    .list()
                    .pt(pt(12.))
                    .text_center()
                    .text_color(cx.palette().faint)
                    .into_any_element()
            }
        })
    }

    fn message(
        &mut self,
        message: &Message,
        way: Way,
        workbench: &Workbench,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let l = cx.language();
        let p = cx.palette();
        let project = workbench
            .space_of(message.from)
            .and_then(|space| space.project);
        let mentions = general_mentions(&message.text, project, workbench, *l);
        let desk = self.desk.clone();
        let prose = self.texts.draw(
            message.id,
            Prose::still(&message.text, mentions),
            |this, _, cx| {
                this.list.remeasure();
                cx.notify();
            },
            move |session, event, window, cx| {
                (entries::opens(&desk, session.into()))(event, window, cx);
            },
            cx,
        );
        let is_canceled = way == Way::Going(Delivery::Canceled);
        let from = l.party(message.from, workbench);
        let to = l.party(message.to, workbench);
        let how = l.message(message);
        let session_of = |party| match party {
            Party::Bot(space) => workbench.home(space).map(|home| home.id),
            Party::Session(session) | Party::Worker(session) => {
                workbench.session(session).map(|it| it.id)
            }
        };
        let picture = match workbench.portrait_of(message.from) {
            Some(whose) => portrait(whose, SPEAKS).into_any_element(),
            None => pictured(Icon::Agent, cx),
        };
        let picture = match session_of(message.from) {
            Some(session) => base::Button::new(("message-portrait", message.id.0 as usize))
                .accessibility_label(Called::party(message.from, workbench, *l).spoken())
                .on_click(entries::opens(&self.desk, session.into()))
                .keyboard_ring(cx)
                .rounded(SPEAKS * 0.24)
                .child(picture)
                .into_any_element(),
            None => picture,
        };
        let party_header = |slot: &'static str, party: Party, strong: bool| {
            let called = Called::party(party, workbench, *l);
            let label = called.spoken();
            let drawn = called
                .drawn(p.soft)
                .when(strong, |it| it.font_weight(STRONG))
                .when(!strong, |it| it.text_color(p.soft));
            match session_of(party) {
                Some(session) => base::Button::new((slot, message.id.0 as usize))
                    .accessibility_label(label)
                    .on_click(entries::opens(&self.desk, session.into()))
                    .keyboard_ring(cx)
                    .min_w_0()
                    .rounded(radius::CONTROL)
                    .px(pt(2.))
                    .hover(|it| it.bg(p.hover).text_color(p.ink))
                    .child(drawn)
                    .into_any_element(),
                None => drawn.into_any_element(),
            }
        };
        let arrow = Icon::Arrow.regular().size(pt(12.)).flex_none();
        let clock = cx.language().said_at(
            message.sent_at,
            self.desk.read(cx).now(),
            &TimeZone::system(),
        );
        let head = div()
            .child(party_header("party-from", message.from, true))
            .child(arrow.text_color(p.faint))
            .child(party_header("party-to", message.to, false))
            .child(tag(how, cx))
            .child(div().flex_none().second().text_color(p.faint).child(clock));
        let words = div()
            .max_w_full()
            .px(pt(12.))
            .py(pt(8.))
            .card(cx)
            .reading()
            .when(is_canceled, |it| it.text_color(p.faint))
            .child(prose);
        let id = ("message", message.id.0);
        let bar = Bar::new(message.text.clone()).key(("bar", message.id.0));
        let bar = match self.tell.clone() {
            Some(tell) => {
                let quoted = message.text.clone();
                bar.on_quote(move |window, cx| {
                    let words = tell.read(cx).words().clone();
                    words.update(cx, |field, cx| field.quote(&quoted, window, cx));
                })
            }
            None => bar,
        };
        speaker(id, l.said_to(&from, how, &to), picture, head)
            // Only as wide as what is said.
            .child(div().flex().child(words))
            .child(div().absolute().top_0().right_0().child(bar))
            .children(self.way(message.id, way, &to, cx))
    }

    /// How far a message has come, unless it has arrived, and what the user can do about that.
    fn way(&self, id: MessageId, way: Way, to: &str, cx: &App) -> Option<impl IntoElement + use<>> {
        let l = cx.language();
        let p = cx.palette();
        let act = |name: &'static str, words, command: fn(Vec<MessageId>) -> MessageCommand| {
            let desk = self.desk.clone();
            small_button(name, words).on_click(move |_, _, cx| {
                desk.update(cx, |desk, cx| desk.send(command(vec![id]), cx));
            })
        };
        let take_back = l.take_it_back();
        let take_back = || act("take-back", take_back, MessageCommand::TakeBack);
        let (color, risk, buttons) = match way {
            Way::Going(Delivery::Delivered) => return None,
            Way::Going(Delivery::Waiting) => (p.faint, None, vec![take_back()]),
            Way::Going(Delivery::Unconfirmed) => {
                let again = l.send_it_again();
                let again = act("again", again, MessageCommand::SendAgain);
                (
                    p.coral.text,
                    Some(l.risk_of_twice()),
                    vec![again, take_back()],
                )
            }
            _ => (p.faint, None, Vec::new()),
        };
        let risk = risk.map(|risk| spoken(risk).w_full().second().text_color(p.soft));
        Some(
            div()
                .h_flex()
                .flex_wrap()
                .gap(pt(6.))
                .child(spoken(l.delivery(way, to)).second().text_color(color))
                .children(risk)
                .children(buttons),
        )
    }

    /// What the user has said: at the right in the colour of whoever heard it, like everywhere.
    fn word(
        &mut self,
        nth: usize,
        word: &Word,
        workbench: &Workbench,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let l = cx.language();
        let p = cx.palette();
        let Word { to, words, at } = word;
        let to = *to;
        let session = match to {
            Party::Bot(space) => workbench.home(space).map(|home| home.id),
            Party::Session(session) | Party::Worker(session) => Some(session),
        };
        let pictures = session.and_then(|session| {
            let host = self.desk.read(cx).host().clone();
            let album = self.albums.entry(session).or_insert_with(|| {
                let album = cx.new(|_| Album::new(Some(session), host));
                cx.observe(&album, |_, _, cx| cx.notify()).detach();
                album
            });
            shown_pictures(album, words, cx)
        });
        let project = workbench.space_of(to).and_then(|space| space.project);
        let hearer = workbench
            .portrait_of(to)
            .map(|whose| Tones::of(whose.tones(), p));
        let to = l.you_to(&l.party(to, workbench));
        let clock = l.said_at(*at, self.desk.read(cx).now(), &TimeZone::system());
        let text = (!words.text.is_empty()).then(|| {
            let mentions = general_mentions(&words.text, project, workbench, *l);
            let desk = self.desk.clone();
            let selectable = SelectableText::new("words", words.text.clone()).in_paint_order();
            with_links_and_mentions(
                &words.text,
                selectable,
                false,
                mentions,
                move |session, event, window, cx| {
                    (entries::opens(&desk, session.into()))(event, window, cx);
                },
            )
        });
        div()
            .id(("word", nth))
            .role(Role::Group)
            .aria_label(l.words_of(&to, &l.words(words)))
            .test_support()
            .v_flex()
            .items_end()
            .gap(pt(3.))
            .py(pt(6.))
            .child(bubble(hearer, cx).children(pictures).children(text))
            .child(div().label().text_color(p.faint).child(joined([to, clock])))
    }

    /// Where the user says something to one of those who take part.
    fn composer(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let l = cx.language();
        let tell = self.tell.clone()?;
        let workbench = self.desk.read(cx).workbench().clone();
        let parties = self.parties(&workbench);
        let receiver = self.receiver(&workbench)?;
        let at = parties.iter().position(|it| *it == receiver)?;
        let names: Vec<_> = parties.iter().map(|it| l.party(*it, &workbench)).collect();
        let choice = (parties.len() > 1).then(|| {
            let talk = cx.weak_entity();
            let on_choose = move |nth: usize, window: &mut Window, cx: &mut App| {
                let to = parties[nth];
                talk.update(cx, |talk, cx| {
                    talk.to = Some(to);
                    talk.address(to, window, cx);
                    cx.notify();
                })
                .ok();
            };
            let choice = choice("to", names, at, on_choose, cx);
            div()
                .id("receivers")
                .flex()
                .overflow_x_scroll()
                .child(choice.aria_label(l.speak_to()))
        });
        let words = tell.read(cx).words().clone();
        let add = {
            let words = words.clone();
            icon_button("add", Icon::Add.regular(), l.add_files()).on_click(move |_, window, cx| {
                words.update(cx, |words, cx| words.add_files(window, cx));
            })
        };
        let on_drop = {
            let words = words.clone();
            move |files: &ExternalPaths, window: &mut Window, cx: &mut App| {
                words.update(cx, |words, cx| words.add(Thing::files(files), window, cx));
            }
        };
        let is_empty = words.read(cx).is_empty(cx);
        let send = main_icon_button("send", Icon::Send.filled(), l.send()).disabled(is_empty);
        let send = circle(send).on_click(move |_, _, cx| {
            words.update(cx, |words, cx| words.go(false, cx));
        });
        let foot = div()
            .h_flex()
            .gap(pt(8.))
            .px(pt(7.))
            .pb(pt(7.))
            .child(add)
            .child(div().flex_1().min_w_0().children(choice))
            .child(send);
        let card = div().v_flex().overflow_hidden().field_card(cx);
        let card = card
            .drag_over::<ExternalPaths>(|over, _, _, cx| over.bg(cx.palette().quiet))
            .on_drop(on_drop);
        let field = div().px(pt(5.)).pt(pt(5.)).child(tell);
        Some(
            div()
                .flex_none()
                .px(pt(10.))
                .pb(pt(12.))
                .child(card.child(field).child(foot)),
        )
    }
}

impl Render for Talk {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.texts.begin_frame();
        let has_list = has_room_for_both(window, cx);
        let talk = cx.weak_entity();
        let lines = list(self.list.clone(), move |nth, _, cx| {
            let line = talk.update(cx, |talk, cx| {
                let line = *talk.lines.get(nth)?;
                talk.line(line, cx)
            });
            div()
                .w_full()
                .px(pt(16.))
                .children(line.ok().flatten())
                .into_any_element()
        });
        div()
            .id("talk")
            .role(Role::Region)
            .aria_label(cx.language().conversation())
            .test_support()
            .v_flex()
            .size_full()
            .child(self.head(has_list, cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        ScrollBounce::new("bounce", &self.list, lines.size_full().py(pt(8.)))
                            .enabled(false),
                    )
                    .child(Scrollbar::vertical(&self.list)),
            )
            .children(self.composer(cx))
    }
}

impl Language {
    fn how_it_stands(self, standing: Standing) -> Option<String> {
        Some(match standing {
            Standing::Unconfirmed => self.perhaps_not_received().into(),
            Standing::AtLimit => self.waits_for_you().into(),
            Standing::Stopped => self.stopped().into(),
            Standing::Unread(count) => self.not_read_yet(count),
            Standing::AwaitsAnswer => self.waits_for_an_answer().into(),
            Standing::Over => return None,
        })
    }

    fn ago(self, at: Timestamp, now: Timestamp) -> String {
        self.elapsed(now.duration_since(at))
    }

    fn delivery(self, way: Way, to: &str) -> String {
        match way {
            Way::Going(Delivery::Waiting) => self.has_not_read_it(to),
            Way::Going(Delivery::HandedOver) => self.on_its_way_to(to),
            Way::Going(Delivery::Delivered) => self.has_read_it(to),
            Way::Going(Delivery::Unconfirmed) => self.perhaps_got_it(to),
            Way::Going(Delivery::Canceled) => self.taken_back().into(),
            Way::AwaitsAnswer => self.awaits_answer_from(to),
        }
    }
}
