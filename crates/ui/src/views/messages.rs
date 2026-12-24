use std::collections::HashMap;

use gpui_kit::{
    base::ScrollBounce,
    component::{
        StyledExt as _, Theme, WindowExt as _, dialog::DialogButtonProps, scroll::Scrollbar,
        text::TextViewState,
    },
    prelude::*,
    *,
};
use jiff::Timestamp;
use mia_domain::{
    BotId, ChainCommand, ChainId, Conversation, Delivery, Message, MessageCommand, MessageId,
    Party, Presence, Said, Word, Workbench,
};

use super::{has_room_for_both, side_by_side};
use crate::{
    ActiveLanguage as _, ActivePalette as _, BotFace, Icon, Language, Row, STRONG, TextSize as _,
    button, choice,
    conversation::{Flow, frame, prose},
    empty_state, heading, height, icon_button,
    language::amid,
    pt, radius, spoken,
    window::{
        desk::{Desk, Shown},
        entries::{self, PICTURE},
        tell::{Tell, To},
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
pub fn subject(conversation: &Conversation) -> SharedString {
    let text = match conversation.said.first() {
        Some(Said::Word(word)) => &word.text,
        Some(Said::Message(message)) => &message.text,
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
        div()
            .v_flex()
            .size_full()
            .child(
                div()
                    .h_flex()
                    .h(height::SMALL)
                    .px(pt(16.))
                    .mt(pt(12.))
                    .mb(pt(8.))
                    .child(heading(l.pick("Messages", "消息"))),
            )
            .child(
                div()
                    .id("conversations")
                    .role(Role::List)
                    .aria_label(l.pick("Conversations", "对话列表"))
                    .test_support()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(rows.track_scroll(&self.list).size_full().px(pt(6.)))
                    .child(Scrollbar::vertical(&self.list)),
            )
    }
}

impl Render for Messages {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let state = self.desk.read(cx);
        let workbench = state.workbench().clone();
        let conversations = workbench.conversations();
        if conversations.is_empty() {
            let title = l.pick("Nobody has written yet", "还没有人发消息");
            let hint = l.pick(
                "Whatever your bots and their workers say to each other can be followed here.",
                "bot 和 worker 之间说的话，都能在这里看到。",
            );
            return empty_state(title, hint, cx).size_full().into_any_element();
        }
        let has_room = has_room_for_both(window, cx);
        let chosen = state.chain();
        let chosen = chosen.filter(|id| conversations.iter().any(|it| it.chain.id == *id));
        let first = conversations.first().filter(|_| has_room);
        let shown = chosen.or(first.map(|it| it.chain.id));
        let talk = shown.map(|chain| self.talk(chain, window, cx));
        let list = (has_room || talk.is_none()).then(|| self.rows(shown, cx));
        side_by_side(list, talk, cx).into_any_element()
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
    let presence = match standing {
        Standing::Unconfirmed | Standing::AtLimit => Presence::NeedsYou,
        _ => Presence::Idle,
    };
    let details = [Some(l.bots_in(id, workbench)), l.conversation(standing)];
    let last = conversation.said.last().map(Said::at).unwrap_or_default();
    let desk = desk.clone();
    let row = Row::new(
        ElementId::Uuid(id.into()),
        subject(conversation),
        move |_, _, cx| desk.update(cx, |desk, cx| desk.open_chain(id, cx)),
    )
    .icon(faces(&workbench.bots_in(id), presence, workbench))
    .detail(joined(details.into_iter().flatten()))
    .time(l.ago(last));
    (id, row)
}

/// The faces of those who talk. Two of them share the room of one.
fn faces(bots: &[BotId], presence: Presence, workbench: &Workbench) -> impl IntoElement + use<> {
    let known = bots.iter().filter_map(|bot| workbench.bot(*bot));
    let faces: Vec<_> = known.map(|bot| bot.face).take(2).collect();
    let size = if faces.len() > 1 { pt(14.) } else { PICTURE };
    let faces = faces.into_iter().enumerate().map(move |(nth, face)| {
        let place = div().absolute();
        let place = match nth {
            0 => place.top_0().left_0(),
            _ => place.bottom_0().right_0(),
        };
        place.child(BotFace::new(("face", nth), face, presence, size))
    });
    div().relative().flex_none().size(PICTURE).children(faces)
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
    texts: HashMap<MessageId, Entity<TextViewState>>,
    /// Whom the user speaks to, once they have chosen.
    to: Option<Party>,
    tell: Option<Entity<Tell>>,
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
        cx.observe_global::<Theme>(|talk, _| talk.list.remeasure())
            .detach();
        let mut talk = Self {
            desk: desk.clone(),
            chain,
            lines: Vec::new(),
            // The newest stays in sight.
            list: ListState::new(0, ListAlignment::Bottom, px(400.)),
            texts: HashMap::new(),
            to: None,
            tell: None,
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
        let to = To::Chain(self.chain, to);
        match &self.tell {
            Some(tell) => tell.update(cx, |tell, cx| tell.address(to, window, cx)),
            None => self.tell = Some(cx.new(|cx| Tell::new(to, &self.desk, window, cx))),
        }
    }

    /// Stops everyone in the conversation, once the user knows what that means.
    fn stop(&self, window: &mut Window, cx: &mut App) {
        let l = cx.language();
        let (desk, chain) = (self.desk.clone(), self.chain);
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let desk = desk.clone();
            dialog
                .confirm()
                .title(l.pick("Stop all of this?", "把这些全部停下？"))
                .description(l.pick(
                    "Whoever works on it is interrupted, its workers are stopped, and messages \
                     that nobody has read are taken back. What has been done stays.",
                    "正在做的会被打断，相关的 worker 会停下，还没读的消息会收回。已经做完的都会留下。",
                ))
                .button_props(
                    DialogButtonProps::default()
                        .ok_text(l.pick("Stop it", "全部停下"))
                        .cancel_text(l.pick("Let it go on", "让它继续")),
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
        let is_stopped = shown.is_some_and(|it| it.chain.is_stopped());
        let desk = self.desk.clone();
        let back = (!has_list).then(|| {
            let name = l.pick("All conversations", "全部对话");
            icon_button("back", Icon::Back.regular(), name)
                .on_click(move |_, _, cx| desk.update(cx, |desk, cx| desk.leave_chain(cx)))
        });
        let stop = (!is_stopped).then(|| {
            button("stop", l.pick("Stop all of it…", "全部停下…"))
                .icon(Icon::Stop.regular())
                .on_click(cx.listener(|talk, _, window, cx| talk.stop(window, cx)))
        });
        div()
            .h_flex()
            .flex_none()
            .h(height::HEAD)
            .gap(pt(6.))
            .px(pt(12.))
            .border_b_1()
            .border_color(p.line)
            .children(back)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .list()
                    .truncate()
                    .font_weight(STRONG)
                    .children(shown.map(subject)),
            )
            .children(stop)
    }

    fn line(&mut self, line: Line, cx: &mut Context<Self>) -> Option<AnyElement> {
        let workbench = self.desk.read(cx).workbench().clone();
        Some(match line {
            Line::Word(nth) => {
                let chain = workbench.chains.iter().find(|it| it.id == self.chain)?;
                word(nth, chain.words.get(nth)?, &workbench, cx).into_any_element()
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
                let words = cx.language().pick(
                    "You have stopped this. It goes on when you say something.",
                    "你把这里停下了。你说句话，它就会继续。",
                );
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
        let text = self.texts.entry(message.id);
        let text = text.or_insert_with(|| cx.new(|cx| TextViewState::markdown(&message.text, cx)));
        let is_canceled = way == Way::Going(Delivery::Canceled);
        let from = l.party(message.from, workbench);
        let to = l.party(message.to, workbench);
        let how = l.message(message);
        let party = |id: &'static str, party: Party, name: &SharedString| {
            let bot = workbench.bot_of(party).and_then(|bot| workbench.bot(bot));
            let face = bot.map(|bot| BotFace::new("face", bot.face, Presence::Idle, pt(16.)));
            div()
                .id(id)
                .h_flex()
                .min_w_0()
                .gap(pt(6.))
                .children(face)
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_weight(STRONG)
                        .child(name.clone()),
                )
        };
        let arrow = Icon::Arrow.regular().flex_none().text_color(p.faint);
        let faint = || div().flex_none().text_color(p.faint);
        let head = div()
            .h_flex()
            .gap(pt(6.))
            .list()
            .child(party("from", message.from, &from))
            .child(arrow)
            .child(party("to", message.to, &to))
            .child(faint().child(how))
            .child(div().flex_1())
            .child(faint().label().child(l.ago(message.sent_at)));
        frame(("message", message.id.0), l.said_to(&from, &to, how), cx)
            .child(head)
            .child(
                div()
                    .reading()
                    .when(is_canceled, |it| it.text_color(p.faint))
                    .child(prose(text, Flow::Still, cx)),
            )
            .children(self.way(message.id, way, &to, cx))
    }

    /// How far a message has come, unless it has arrived, and what the user can do about that.
    fn way(&self, id: MessageId, way: Way, to: &str, cx: &App) -> Option<impl IntoElement + use<>> {
        let l = cx.language();
        let p = cx.palette();
        let act = |name: &'static str, words, command: fn(Vec<MessageId>) -> MessageCommand| {
            let desk = self.desk.clone();
            button(name, words).on_click(move |_, _, cx| {
                desk.update(cx, |desk, cx| desk.send(command(vec![id]), cx));
            })
        };
        let take_back = l.pick("Take it back", "收回");
        let take_back = || act("take-back", take_back, MessageCommand::TakeBack);
        let (color, risk, buttons) = match way {
            Way::Going(Delivery::Delivered) => return None,
            Way::Going(Delivery::Waiting) => (p.faint, None, vec![take_back()]),
            Way::Going(Delivery::Unconfirmed) => {
                let again = l.pick("Send again", "再发一次");
                let again = act("again", again, MessageCommand::SendAgain);
                (
                    p.coral.text,
                    Some(l.risk_of_twice()),
                    vec![again, take_back()],
                )
            }
            _ => (p.faint, None, Vec::new()),
        };
        let risk = risk.map(|risk| spoken(risk).w_full().list().text_color(p.soft));
        Some(
            div()
                .h_flex()
                .flex_wrap()
                .gap(pt(6.))
                .pt(pt(2.))
                .child(spoken(l.delivery(way, to)).list().text_color(color))
                .children(risk)
                .children(buttons),
        )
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
                .child(choice.aria_label(l.pick("Speak to", "对谁说")))
        });
        Some(
            div()
                .flex()
                .flex_none()
                .justify_center()
                .px(pt(20.))
                .py(pt(10.))
                .border_t_1()
                .border_color(cx.palette().line)
                .child(
                    div()
                        .v_flex()
                        .w_full()
                        .max_w(pt(620.))
                        .gap(pt(6.))
                        .children(choice)
                        .child(tell),
                ),
        )
    }
}

impl Render for Talk {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let has_list = has_room_for_both(window, cx);
        let talk = cx.weak_entity();
        let lines = list(self.list.clone(), move |nth, _, cx| {
            let line = talk.update(cx, |talk, cx| {
                let line = *talk.lines.get(nth)?;
                talk.line(line, cx)
            });
            // The list takes all the width there is, so that it can be scrolled everywhere.
            div()
                .flex()
                .w_full()
                .justify_center()
                .px(pt(20.))
                .child(div().w_full().max_w(pt(620.)).children(line.ok().flatten()))
                .into_any_element()
        });
        div()
            .id("talk")
            .role(Role::Region)
            .aria_label(cx.language().pick("Conversation", "对话"))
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

/// What the user has said: at the right and on a ground of its own, like everywhere.
fn word(nth: usize, word: &Word, workbench: &Workbench, cx: &App) -> impl IntoElement + use<> {
    let l = cx.language();
    let p = cx.palette();
    let to = l.you_to(&l.party(word.to, workbench));
    div()
        .id(("word", nth))
        .role(Role::Group)
        .aria_label(format!("{to}{}{}", l.pick(": ", "："), word.text))
        .test_support()
        .v_flex()
        .items_end()
        .gap(pt(4.))
        .py(pt(8.))
        .child(
            div()
                .label()
                .text_color(p.faint)
                .child(joined([to, l.ago(word.at)])),
        )
        .child(
            div()
                .max_w(relative(0.86))
                .px(pt(12.))
                .py(pt(6.))
                .rounded(radius::CARD)
                .bg(p.selected)
                .reading()
                .child(word.text.clone()),
        )
}

impl Language {
    fn conversation(self, standing: Standing) -> Option<SharedString> {
        Some(match standing {
            Standing::Unconfirmed => self.pick("Perhaps not received", "可能没收到").into(),
            Standing::AtLimit => self.pick("Waits for you", "等你决定").into(),
            Standing::Stopped => self.pick("Stopped", "已停下").into(),
            Standing::Unread(count) => match self {
                Self::English => format!("{count} not read yet").into(),
                Self::Chinese => format!("{count} 条还没读").into(),
            },
            Standing::AwaitsAnswer => self.pick("Waits for an answer", "在等回复").into(),
            Standing::Over => return None,
        })
    }

    fn ago(self, at: Timestamp) -> SharedString {
        self.elapsed(Timestamp::now().duration_since(at)).into()
    }

    fn you_to(self, to: &str) -> SharedString {
        match self {
            Self::English => format!("You to {to}").into(),
            Self::Chinese => format!("你对{}说", amid(to)).into(),
        }
    }

    fn said_to(self, from: &str, to: &str, how: &str) -> String {
        match self {
            Self::English => format!("{from} to {to}, {how}"),
            Self::Chinese => format!(
                "{}对{}，{how}",
                amid(from).trim_start(),
                amid(to).trim_end()
            ),
        }
    }

    fn delivery(self, way: Way, to: &str) -> String {
        match (self, way) {
            (Self::English, Way::Going(Delivery::Waiting)) => format!("{to} has not read it yet"),
            (Self::Chinese, Way::Going(Delivery::Waiting)) => {
                format!("{}还没读", amid(to).trim_start())
            }
            (Self::English, Way::Going(Delivery::HandedOver)) => format!("On its way to {to}"),
            (Self::Chinese, Way::Going(Delivery::HandedOver)) => {
                format!("正在交给{}", amid(to).trim_end())
            }
            (Self::English, Way::Going(Delivery::Delivered)) => format!("{to} has read it"),
            (Self::Chinese, Way::Going(Delivery::Delivered)) => {
                format!("{}读过了", amid(to).trim_start())
            }
            (Self::English, Way::Going(Delivery::Unconfirmed)) => {
                format!("Nobody knows whether {to} got it")
            }
            (Self::Chinese, Way::Going(Delivery::Unconfirmed)) => {
                format!("不确定{}收到没有", amid(to))
            }
            (_, Way::Going(Delivery::Canceled)) => self.pick("Taken back", "已收回").into(),
            (Self::English, Way::AwaitsAnswer) => format!("Waits for an answer from {to}"),
            (Self::Chinese, Way::AwaitsAnswer) => format!("在等{}回复", amid(to)),
        }
    }
}
