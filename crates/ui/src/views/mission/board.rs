//! The board of a Swarm mission: what everybody says, questions and answers, judgements with their
//! faults and rounds, the user's own remarks, and the field below to write to everybody or to
//! those named with `@`.

use std::{collections::HashMap, ops::Range, sync::Arc};

use gpui_kit::{
    base::{self, Disableable as _, ScrollBounce, SelectableText},
    component::{
        StyledExt as _, Theme,
        scroll::Scrollbar,
        text::{RangeHighlight, TextViewState},
    },
    prelude::*,
    *,
};
use jiff::{Timestamp, tz::TimeZone};
use mia_domain::{
    Command, Duty, Gate, Judgement, Kind, Leads, Message, MessageId, Mission, MissionId, Named,
    OnBoard, Party, Post, SessionId, Speaker, Words, Workbench,
};

use super::{gate::fault_line, members::opens};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Called, Icon, KeyboardRing as _, Language, STRONG,
    Sign, Surfaces as _, TextSize as _, Tones,
    album::{Album, Thing, shown_pictures},
    circle,
    conversation::{
        Bar, Flow, MENTION_LINK, SPEAKS, board_mentions, bubble, composer_targets, pictured,
        prepare_markdown, prose_with_links, speaker, with_links_and_mentions,
    },
    icon_button,
    link::open_link,
    main_icon_button, portrait, pt, radius, sign, spoken, tag,
    team::duty_tag,
    window::{desk::Desk, words::joined},
    words_field::{WordsField, Wrote},
};

/// How many lines the board's composer shows before it scrolls.
const LINES: usize = 6;

pub(super) struct BoardView {
    desk: Entity<Desk>,
    mission: MissionId,
    lines: Vec<BoardLine>,
    list: ListState,
    texts: HashMap<MessageId, PreparedBoardText>,
    albums: HashMap<Option<SessionId>, Entity<Album>>,
    words: Entity<WordsField>,
    hint: SharedString,
    posting: Option<Task<()>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BoardLine {
    id: MessageId,
    is_post: bool,
}

struct EntryFrame<'a> {
    id: MessageId,
    from: Party,
    kind: Option<&'static str>,
    answers: Option<MessageId>,
    at: Timestamp,
    raw_text: &'a str,
    label: String,
}

struct PreparedBoardText {
    raw: String,
    language: Language,
    state: Entity<TextViewState>,
    sessions: Arc<Vec<SessionId>>,
    plain_blue: Vec<Range<usize>>,
}

impl BoardView {
    pub fn new(
        mission: MissionId,
        desk: &Entity<Desk>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe_in(desk, window, |board, _, window, cx| {
            board.follow(window, cx)
        })
        .detach();
        cx.observe_global::<Theme>(|board, cx| {
            board.refresh_highlights(cx);
            board.list.remeasure();
            cx.notify();
        })
        .detach();
        let host = desk.read(cx).host().clone();
        let hint: SharedString = cx.language().write_on_the_board().into();
        let words = cx.new(|cx| WordsField::empty(LINES, hint.clone(), &host, window, cx));
        cx.observe(&words, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(&words, window, |board, _, event, window, cx| match event {
            Wrote::Go { .. } => board.post(window, cx),
            Wrote::Refused(refused) => {
                board
                    .desk
                    .update(cx, |desk, cx| desk.refuse(refused.clone(), cx));
            }
            Wrote::Change => cx.notify(),
        })
        .detach();
        let mut board = Self {
            desk: desk.clone(),
            mission,
            lines: Vec::new(),
            list: ListState::new(0, ListAlignment::Bottom, px(400.)),
            texts: HashMap::new(),
            albums: HashMap::new(),
            words,
            hint,
            posting: None,
        };
        board.follow(window, cx);
        board
    }

    fn refresh_highlights(&mut self, cx: &mut App) {
        let blue = cx.palette().blue.text;
        for entry in self.texts.values() {
            apply_plain_blue(&entry.state, &entry.plain_blue, blue, cx);
        }
    }

    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let hint: SharedString = cx.language().write_on_the_board().into();
        if self.hint != hint {
            self.hint = hint.clone();
            self.words
                .update(cx, |words, cx| words.invite(hint, window, cx));
            self.texts.clear();
        }
        let workbench = self.desk.read(cx).workbench().clone();
        let lines: Vec<_> = match workbench.board(self.mission) {
            Some(board) => board
                .all()
                .into_iter()
                .map(|entry| BoardLine {
                    id: entry.id(),
                    is_post: matches!(entry, OnBoard::Post(_)),
                })
                .collect(),
            None => Vec::new(),
        };
        let kept = self
            .lines
            .iter()
            .zip(&lines)
            .take_while(|(old, new)| old == new)
            .count();
        self.list.splice(kept..self.lines.len(), lines.len() - kept);
        self.lines = lines;
        cx.notify();
    }

    fn post(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.posting.is_some() || self.words.read(cx).is_empty(cx) {
            return;
        }
        let l = cx.language();
        let words = self.words.read(cx).said(cx);
        let names = {
            let workbench = self.desk.read(cx).workbench();
            match workbench.board(self.mission) {
                Some(board) => composer_targets(&words.text, &board, workbench, l),
                None => vec![Named::Everybody],
            }
        };
        let cmd = Command::Post {
            mission: self.mission,
            words,
            names,
            answers: None,
        };
        let ordered = self.desk.update(cx, |desk, cx| desk.order(cmd, cx));
        self.posting = Some(cx.spawn_in(window, async move |board, cx| {
            let ok = ordered.await;
            board
                .update_in(cx, |board, window, cx| {
                    board.posting = None;
                    if ok {
                        board
                            .words
                            .update(cx, |field, cx| field.write(Words::default(), window, cx));
                    }
                })
                .ok();
        }));
    }

    fn album(&mut self, session: Option<SessionId>, cx: &mut Context<Self>) -> Entity<Album> {
        let host = self.desk.read(cx).host().clone();
        self.albums
            .entry(session)
            .or_insert_with(|| {
                let album = cx.new(|_| Album::new(session, host));
                cx.observe(&album, |_, _, cx| cx.notify()).detach();
                album
            })
            .clone()
    }

    fn prose_for(
        &mut self,
        id: MessageId,
        raw: &str,
        mission: &Mission,
        workbench: &Workbench,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (l, p) = (cx.language(), cx.palette());
        let needs_build = self
            .texts
            .get(&id)
            .is_none_or(|kept| kept.raw != raw || kept.language != l);
        if needs_build {
            let mentions = board_mentions(raw, mission, workbench, l);
            let prepared = prepare_markdown(raw, &mentions);
            let state = cx.new(|cx| TextViewState::markdown(&prepared.markdown, cx));
            apply_plain_blue(&state, &prepared.plain_blue, p.blue.text, cx);
            let plain_blue = prepared.plain_blue.clone();
            if state.read(cx).is_parsing() {
                let state_clone = state.clone();
                let ranges = plain_blue.clone();
                cx.observe(&state, move |_, _, cx| {
                    apply_plain_blue(&state_clone, &ranges, cx.palette().blue.text, cx);
                })
                .detach();
            }
            self.texts.insert(
                id,
                PreparedBoardText {
                    raw: raw.to_owned(),
                    language: l,
                    state,
                    sessions: prepared.sessions,
                    plain_blue,
                },
            );
        }
        let kept = self.texts.get(&id).expect("inserted above");
        let state = kept.state.clone();
        let sessions = kept.sessions.clone();
        let desk = self.desk.clone();
        let mission_ref = mission.clone();
        let on_link =
            move |url: &SharedString, event: &ClickEvent, window: &mut Window, cx: &mut App| {
                if let Some(nth) = url.strip_prefix(MENTION_LINK) {
                    if let Ok(nth) = nth.parse::<usize>()
                        && let Some(&session) = sessions.get(nth)
                    {
                        opens(&desk, session, &mission_ref)(event, window, cx);
                    }
                    return;
                }
                open_link(url, cx);
            };
        prose_with_links(&state, Flow::Still, on_link, cx).into_any_element()
    }

    fn line(&mut self, entry: BoardLine, cx: &mut Context<Self>) -> Option<AnyElement> {
        let workbench = self.desk.read(cx).workbench().clone();
        let mission = workbench.mission(self.mission)?;
        match entry.is_post {
            true => {
                let post = workbench.post(entry.id)?;
                Some(match post.from {
                    Speaker::User => self.user_post(post, mission, &workbench, cx),
                    Speaker::Party(from) => self.party_post(post, from, mission, &workbench, cx),
                })
            }
            false => {
                let message = workbench.message(entry.id)?;
                Some(self.message_entry(message, mission, &workbench, cx))
            }
        }
    }

    fn user_post(
        &mut self,
        post: &Post,
        mission: &Mission,
        workbench: &Workbench,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (l, p) = (cx.language(), cx.palette());
        let album = self.album(None, cx);
        let pictures = shown_pictures(&album, &post.words, cx);
        let tones = workbench
            .portrait_of(Party::Bot(mission.space))
            .map(|whose| Tones::of(whose.tones(), p));
        let text = (!post.words.text.is_empty()).then(|| {
            let mentions = board_mentions(&post.words.text, mission, workbench, l);
            let words = SelectableText::new(("board-user", post.id.0), post.words.text.clone());
            let desk = self.desk.clone();
            let mission_ref = mission.clone();
            with_links_and_mentions(
                &post.words.text,
                words,
                false,
                mentions,
                move |session, event, window, cx| {
                    opens(&desk, session, &mission_ref)(event, window, cx);
                },
            )
        });
        let there_count = workbench
            .board(self.mission)
            .map_or(0, |board| board.there().len());
        let to = if post.wakes.is_empty() || (there_count > 1 && post.wakes.len() >= there_count) {
            l.you_to_everybody().to_string()
        } else {
            let woken: Vec<_> = post
                .wakes
                .iter()
                .map(|party| l.party(*party, workbench))
                .collect();
            l.you_to(&l.list(&woken))
        };
        let clock = l.said_at(post.at, Timestamp::now(), &TimeZone::system());
        let number = format!("#{}", post.id.0);
        let caption = joined([&to, &clock, &number]);
        div()
            .id(("board-post", post.id.0))
            .role(Role::Group)
            .aria_label(l.words_of(&to, &l.words(&post.words)))
            .test_support()
            .v_flex()
            .items_end()
            .gap(pt(3.))
            .py(pt(6.))
            .child(bubble(tones, cx).children(pictures).children(text))
            .child(div().label().text_color(p.faint).child(spoken(caption)))
            .into_any_element()
    }

    fn party_post(
        &mut self,
        post: &Post,
        from: Party,
        mission: &Mission,
        workbench: &Workbench,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let l = cx.language();
        let session = match from {
            Party::Bot(space) => workbench.home(space).map(|it| it.id),
            Party::Worker(session) => Some(session),
        };
        let album = self.album(session, cx);
        let pictures = shown_pictures(&album, &post.words, cx);
        let prose = (!post.words.text.is_empty())
            .then(|| self.prose_for(post.id, &post.words.text, mission, workbench, cx));
        let body = div()
            .v_flex()
            .max_w_full()
            .gap(pt(6.))
            .px(pt(12.))
            .py(pt(8.))
            .card(cx)
            .reading()
            .children(pictures)
            .children(prose);
        self.framed(
            EntryFrame {
                id: post.id,
                from,
                kind: None,
                answers: post.answers,
                at: post.at,
                raw_text: &post.words.text,
                label: l.party(from, workbench),
            },
            body,
            mission,
            workbench,
            cx,
        )
    }

    fn message_entry(
        &mut self,
        message: &Message,
        mission: &Mission,
        workbench: &Workbench,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let l = cx.language();
        let kind_label = match message.kind {
            Kind::Judgement { .. } => Some(l.board_judgement()),
            Kind::Reply {
                automatic: false, ..
            } => None,
            _ => Some(l.message(message)),
        };
        let answers = match message.kind {
            Kind::Reply { to, .. } => Some(to),
            _ => None,
        };
        let body = match message.kind {
            Kind::Judgement { passed } => {
                self.judgement_card(message, passed, mission, workbench, cx)
            }
            _ => {
                let prose = self.prose_for(message.id, &message.text, mission, workbench, cx);
                div()
                    .max_w_full()
                    .px(pt(12.))
                    .py(pt(8.))
                    .card(cx)
                    .reading()
                    .child(prose)
            }
        };
        let label = match kind_label {
            Some(kind) => format!("{}, {kind}", l.party(message.from, workbench)),
            None => l.party(message.from, workbench),
        };
        self.framed(
            EntryFrame {
                id: message.id,
                from: message.from,
                kind: kind_label,
                answers,
                at: message.sent_at,
                raw_text: &message.text,
                label,
            },
            body,
            mission,
            workbench,
            cx,
        )
    }

    fn judgement_card(
        &mut self,
        message: &Message,
        passed: bool,
        mission: &Mission,
        workbench: &Workbench,
        cx: &mut Context<Self>,
    ) -> Div {
        let (l, p) = (cx.language(), cx.palette());
        let item = message.item.and_then(|id| workbench.item(id));
        let matched = item
            .and_then(|it| it.part.as_ref())
            .and_then(|part| match_judgement(&part.gate, message, passed));

        let stands = if passed { Sign::Done } else { Sign::Failed };
        let verdict = if passed {
            l.judgement_passed()
        } else {
            l.judgement_sent_back()
        };
        let headline = div()
            .h_flex()
            .gap(pt(6.))
            .child(sign(stands, pt(14.), cx))
            .child(spoken(verdict).list().font_weight(STRONG));

        let details = match matched {
            Some((_, said)) => {
                let with_sign = said.faults.len() > 1;
                let faults = said.faults.iter().map(|it| fault_line(it, with_sign, cx));
                let checked = (!said.checked.trim().is_empty()).then(|| {
                    div()
                        .detail()
                        .text_color(p.soft)
                        .child(spoken(said.checked.clone()))
                });
                div()
                    .v_flex()
                    .gap(pt(4.))
                    .children(faults)
                    .children(checked)
                    .into_any_element()
            }
            None => self.prose_for(message.id, &message.text, mission, workbench, cx),
        };

        let item_pill = item.map(|item| {
            let label = format!("#{} {}", item.number, item.title);
            let desk = self.desk.clone();
            let item_id = item.id;
            let mission_ref = mission.clone();
            let worker = workbench
                .workers(item.id)
                .find(|it| it.has_open_job())
                .map(|it| it.id);
            base::Button::new(("judged-item", message.id.0 as usize))
                .accessibility_label(label.clone())
                .on_click(move |event, window, cx| match worker {
                    Some(session) => opens(&desk, session, &mission_ref)(event, window, cx),
                    None => desk.update(cx, |desk, cx| desk.open_item_beside(item_id, cx)),
                })
                .keyboard_ring(cx)
                .h_flex()
                .h(pt(22.))
                .max_w(pt(260.))
                .gap(pt(5.))
                .px(pt(7.))
                .rounded(radius::CONTROL)
                .bg(p.quiet)
                .hover(|it| it.bg(p.hover))
                .detail()
                .child(sign(item.state(), pt(11.), cx))
                .child(div().min_w_0().truncate().child(label))
        });
        let round_word = matched.map(|(nth, _)| {
            div()
                .flex_none()
                .label()
                .text_color(p.faint)
                .child(spoken(l.round(nth)))
        });
        let footer = (item_pill.is_some() || round_word.is_some()).then(|| {
            div()
                .h_flex()
                .flex_wrap()
                .gap(pt(8.))
                .pt(pt(2.))
                .children(item_pill)
                .children(round_word)
        });

        div()
            .v_flex()
            .max_w_full()
            .gap(pt(6.))
            .px(pt(12.))
            .py(pt(8.))
            .card(cx)
            .reading()
            .child(headline)
            .child(details)
            .children(footer)
    }

    fn framed(
        &self,
        frame: EntryFrame<'_>,
        body: Div,
        mission: &Mission,
        workbench: &Workbench,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let EntryFrame {
            id,
            from,
            kind,
            answers,
            at,
            raw_text,
            label,
        } = frame;
        let (l, p) = (cx.language(), cx.palette());
        let whose = match from {
            Party::Worker(session) => mission
                .member(session)
                .map(|member| member.portrait)
                .or_else(|| workbench.portrait_of(from)),
            Party::Bot(_) => workbench.portrait_of(from),
        };
        let picture = match whose {
            Some(whose) => portrait(whose, SPEAKS).into_any_element(),
            None => pictured(Icon::Agent, cx),
        };
        let duty = match from {
            Party::Worker(session) => mission
                .member(session)
                .map(|member| duty_tag(&member.duty, &mission.terms.duties, cx)),
            Party::Bot(space)
                if space == mission.space
                    && mission.terms.formation.arrangement().lead == Leads::Bot =>
            {
                Some(duty_tag(&Duty::Lead, &mission.terms.duties, cx))
            }
            _ => None,
        };
        let clock = l.said_at(at, Timestamp::now(), &TimeZone::system());
        let number = match answers {
            Some(to) => format!("↩ #{}  ·  #{}", to.0, id.0),
            None => format!("#{}", id.0),
        };
        let head = div()
            .w_full()
            .child(
                Called::party(from, workbench, l)
                    .drawn(p.soft)
                    .font_weight(STRONG),
            )
            .children(duty.map(|it| it.flex_none()))
            .children(kind.map(|kind| tag(kind, cx)))
            .child(div().flex_none().second().text_color(p.faint).child(clock))
            .child(
                div()
                    .ml_auto()
                    .flex_none()
                    .second()
                    .text_color(p.faint)
                    .child(number),
            );
        let quoted: SharedString = raw_text.to_owned().into();
        let words_field = self.words.clone();
        let bar = Bar::new(quoted.clone()).on_quote(move |window, cx| {
            words_field.update(cx, |field, cx| field.quote(&quoted, window, cx));
        });
        speaker(("board-entry", id.0), label, picture, head)
            .child(div().flex().child(body))
            .child(div().absolute().top_0().right_0().child(bar))
            .into_any_element()
    }

    fn composer(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let (l, p) = (cx.language(), cx.palette());
        let workbench = self.desk.read(cx).workbench();
        let mission = workbench.mission(self.mission)?;
        if mission.is_over() {
            return None;
        }
        let typed = self.words.read(cx).said(cx).text;
        let targets = match workbench.board(self.mission) {
            Some(board) => composer_targets(&typed, &board, workbench, l),
            None => vec![Named::Everybody],
        };
        let to_label = if targets == [Named::Everybody] {
            l.to_everybody().to_string()
        } else {
            let names: Vec<_> = targets
                .iter()
                .map(|target| match target {
                    Named::Everybody => l.to_everybody().to_string(),
                    Named::Duty(duty) => l.duty(duty, &mission.terms.duties).to_string(),
                    Named::One(party) => l.party(*party, workbench),
                })
                .collect();
            l.to_named(&l.list(&names))
        };
        let bot_face = workbench
            .portrait_of(Party::Bot(mission.space))
            .map(|whose| portrait(whose, pt(14.)));

        let words = self.words.clone();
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
        let is_empty = self.words.read(cx).is_empty(cx) || self.posting.is_some();
        let send = main_icon_button("send", Icon::Send.filled(), l.send()).disabled(is_empty);
        let send =
            circle(send).on_click(cx.listener(|board, _, window, cx| board.post(window, cx)));

        let pictures = WordsField::pictures(&self.words, cx);
        let field = WordsField::text(&self.words, cx)
            .aria_label(self.hint.clone())
            .appearance(false)
            .reading();
        let input = div()
            .v_flex()
            .px(pt(5.))
            .pt(pt(5.))
            .children(pictures.map(|it| it.px(pt(8.)).pt(pt(7.))))
            .child(field);

        let to_pill = div()
            .h_flex()
            .min_w_0()
            .gap(pt(6.))
            .px(pt(4.))
            .detail()
            .text_color(p.soft)
            .children(bot_face)
            .child(spoken(to_label).truncate());

        let foot = div()
            .h_flex()
            .gap(pt(8.))
            .px(pt(7.))
            .pb(pt(7.))
            .child(add)
            .child(div().flex_1().min_w_0().child(to_pill))
            .child(send);

        let card = div()
            .v_flex()
            .overflow_hidden()
            .field_card(cx)
            .drag_over::<ExternalPaths>(|over, _, _, cx| over.bg(cx.palette().quiet))
            .on_drop(on_drop)
            .child(input)
            .child(foot);

        Some(div().flex_none().px(pt(10.)).pb(pt(12.)).child(card))
    }
}

impl Render for BoardView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (l, p) = (cx.language(), cx.palette());
        let is_empty = self.lines.is_empty();
        let view = cx.weak_entity();
        let entries = list(self.list.clone(), move |nth, _, cx| {
            let line = view.update(cx, |board, cx| {
                let entry = *board.lines.get(nth)?;
                board.line(entry, cx)
            });
            div()
                .w_full()
                .px(pt(12.))
                .children(line.ok().flatten())
                .into_any_element()
        });
        let middle = match is_empty {
            true => div()
                .flex_1()
                .min_h_0()
                .flex()
                .items_center()
                .justify_center()
                .px(pt(16.))
                .second()
                .text_color(p.faint)
                .child(spoken(l.board_is_quiet()))
                .into_any_element(),
            false => div()
                .relative()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .child(
                    ScrollBounce::new("board-bounce", &self.list, entries.size_full().py(pt(6.)))
                        .enabled(false),
                )
                .child(Scrollbar::vertical(&self.list))
                .into_any_element(),
        };
        div()
            .id("board")
            .role(Role::Region)
            .aria_label(l.the_board())
            .test_support()
            .v_flex()
            .size_full()
            .overflow_hidden()
            .child(middle)
            .children(self.composer(cx))
    }
}

fn apply_plain_blue(
    state: &Entity<TextViewState>,
    ranges: &[Range<usize>],
    blue: Rgba,
    cx: &mut App,
) {
    if ranges.is_empty() {
        return;
    }
    let rendered = state.read(cx).rendered_text();
    let highlights: Vec<_> = ranges
        .iter()
        .filter_map(|range| {
            let range = rendered.range_for_source(range.clone())?;
            Some(RangeHighlight::new(range, gpui_kit::transparent_black()).with_foreground(blue))
        })
        .collect();
    state.update(cx, |state, cx| {
        state.set_range_highlights(highlights, cx).ok();
    });
}

/// Finds the round and structured judgement on `gate` that corresponds to `message`.
fn match_judgement<'a>(
    gate: &'a Gate,
    message: &Message,
    passed: bool,
) -> Option<(usize, &'a Judgement)> {
    let from = match message.from {
        Party::Worker(session) => Some(session),
        Party::Bot(_) => None,
    };
    let mut best: Option<(usize, &'a Judgement, i64)> = None;
    for (idx, round) in gate.rounds().iter().enumerate() {
        for judge in round.judges() {
            let Some(said) = judge.said.as_ref() else {
                continue;
            };
            if said.faults.is_empty() != passed {
                continue;
            }
            if from.is_some_and(|session| judge.session != session) {
                continue;
            }
            let distance = message.sent_at.duration_since(said.at).as_secs().abs();
            if best.is_none_or(|(_, _, best_dist)| distance <= best_dist) {
                best = Some((idx + 1, said, distance));
            }
        }
    }
    best.map(|(nth, said, _)| (nth, said))
}
