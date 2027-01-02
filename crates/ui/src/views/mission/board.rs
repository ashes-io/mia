//! The board of a Swarm mission: what everybody says, questions and answers, judgements with their
//! faults and rounds, the user's own remarks, and the field below to write to everybody or to
//! those named with `@`.

use std::collections::{HashMap, HashSet};

use gpui_kit::{
    base::{self, Disableable as _, ScrollBounce, SelectableText},
    component::{StyledExt as _, Theme, button::ButtonVariants as _, scroll::Scrollbar},
    prelude::*,
    *,
};
use jiff::{Timestamp, tz::TimeZone};
use mia_domain::{
    Command, Duty, Gate, Judgement, Kind, Leads, Message, MessageId, Mission, MissionId, Named,
    OnBoard, Party, Post, SessionId, Speaker, Words, Workbench,
};

use super::{
    gate::{FaultTarget, fault_line},
    members::opens,
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Called, Drawn as _, Icon, KeyboardRing as _, Language,
    STRONG, Sign, Surfaces as _, TextSize as _, Tones,
    album::{Album, Thing, shown_pictures},
    choice, circle,
    conversation::{
        Bar, Prose, ProseBook, SPEAKS, board_mention_candidates, board_mentions, bubble,
        composer_targets, pictured, speaker, with_links_and_mentions, written,
    },
    icon_button, main_icon_button, portrait, pt, radius, sign, small_button, spoken, tag,
    team::duty_tag,
    window::{desk::Desk, words::joined},
    words_field::{WordsField, Wrote},
};

/// How many lines the board's composer shows before it scrolls.
const LINES: usize = 6;
/// Long posts fold after 12 lines or 720 characters into a 10-line preview.
const FOLD_AFTER_LINES: usize = 12;
const FOLD_AFTER_CHARS: usize = 720;
const PREVIEW_LINES: usize = 10;
const PREVIEW_CHARS: usize = 600;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum BoardFilter {
    #[default]
    All,
    Judgements,
    Mentions,
}

pub(super) struct BoardView {
    desk: Entity<Desk>,
    mission: MissionId,
    lines: Vec<BoardLine>,
    filter: BoardFilter,
    has_entries: bool,
    expanded: HashSet<MessageId>,
    replying_to: Option<MessageId>,
    list: ListState,
    texts: ProseBook<(MessageId, bool)>,
    albums: HashMap<Option<SessionId>, Entity<Album>>,
    words: Entity<WordsField>,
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

impl BoardView {
    pub fn new(
        mission: MissionId,
        desk: &Entity<Desk>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(desk, |board, _, cx| board.follow(cx)).detach();
        cx.observe_global::<Language>(|board, cx| {
            board.list.remeasure();
            cx.notify();
        })
        .detach();
        cx.observe_global::<Theme>(|board, cx| {
            board.list.remeasure();
            cx.notify();
        })
        .detach();
        let host = desk.read(cx).host().clone();
        let words = cx
            .new(|cx| WordsField::with_hint(LINES, |l| l.write_on_the_board(), &host, window, cx));
        let (desk_for_mentions, of_files) = (desk.clone(), desk.clone());
        words.update(cx, |words, _| {
            words.set_files(move |cx| {
                let mission = of_files.read(cx).workbench().mission(mission);
                let project = mission.and_then(|it| it.space.project);
                Desk::list_files(&of_files, project, None, cx)
            });
            words.set_mentions(move |cx| {
                let workbench = desk_for_mentions.read(cx).workbench();
                let Some(mission) = workbench.mission(mission) else {
                    return Vec::new();
                };
                board_mention_candidates(mission, workbench, *cx.language())
            });
        });
        cx.observe(&words, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(&words, window, |board, _, event, window, cx| match event {
            Wrote::Go { .. } => board.post(window, cx),
            Wrote::Refused(refused) => {
                board
                    .desk
                    .update(cx, |desk, cx| desk.refuse(refused.clone(), cx));
            }
            Wrote::Change => cx.notify(),
            Wrote::Wants(_) => {}
        })
        .detach();
        let mut board = Self {
            desk: desk.clone(),
            mission,
            lines: Vec::new(),
            filter: BoardFilter::All,
            has_entries: false,
            expanded: HashSet::new(),
            replying_to: None,
            list: ListState::new(0, ListAlignment::Bottom, px(400.)),
            texts: ProseBook::default(),
            albums: HashMap::new(),
            words,
            posting: None,
        };
        board.follow(cx);
        board
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        let workbench = self.desk.read(cx).workbench().clone();
        let mut has_entries = false;
        let lines: Vec<_> = match workbench.board(self.mission) {
            Some(board) => {
                let all = board.all();
                has_entries = !all.is_empty();
                let filter = self.filter;
                all.into_iter()
                    .filter(|entry| matches_filter(entry, filter))
                    .map(|entry| BoardLine {
                        id: entry.id(),
                        is_post: matches!(entry, OnBoard::Post(_)),
                    })
                    .collect()
            }
            None => Vec::new(),
        };
        self.has_entries = has_entries;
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

    pub(super) fn filter_choice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.has_entries {
            return None;
        }
        let l = cx.language();
        let current = match self.filter {
            BoardFilter::All => 0,
            BoardFilter::Judgements => 1,
            BoardFilter::Mentions => 2,
        };
        let view = cx.weak_entity();
        Some(
            choice(
                "board-filter",
                [
                    l.board_filter_all(),
                    l.board_filter_judgements(),
                    l.board_filter_mentions(),
                ],
                current,
                move |nth, _, cx| {
                    let picked = match nth {
                        1 => BoardFilter::Judgements,
                        2 => BoardFilter::Mentions,
                        _ => BoardFilter::All,
                    };
                    view.update(cx, |board, cx| board.set_filter(picked, cx))
                        .ok();
                },
                cx,
            )
            .into_any_element(),
        )
    }

    fn set_filter(&mut self, filter: BoardFilter, cx: &mut Context<Self>) {
        if self.filter != filter {
            self.filter = filter;
            self.follow(cx);
        }
    }

    fn scroll_to_entry(&mut self, target: MessageId, cx: &mut Context<Self>) {
        if !self.lines.iter().any(|line| line.id == target) && self.filter != BoardFilter::All {
            self.filter = BoardFilter::All;
            self.follow(cx);
        }
        if let Some(index) = self.lines.iter().position(|line| line.id == target) {
            self.list.scroll_to_reveal_item(index);
            cx.notify();
        }
    }

    fn reply_to(&mut self, target: MessageId, window: &mut Window, cx: &mut Context<Self>) {
        self.replying_to = Some(target);
        window.focus(&self.words.focus_handle(cx), cx);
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
                Some(board) => composer_targets(&words.text, &board, workbench, *l),
                None => vec![Named::Everybody],
            }
        };
        let cmd = Command::Post {
            mission: self.mission,
            words,
            names,
            answers: self.replying_to,
        };
        let ordered = self.desk.update(cx, |desk, cx| desk.order(cmd, cx));
        self.posting = Some(cx.spawn_in(window, async move |board, cx| {
            let ok = ordered.await;
            board
                .update_in(cx, |board, window, cx| {
                    board.posting = None;
                    if ok {
                        board.replying_to = None;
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
        key: (MessageId, bool),
        raw: &str,
        mission: &Mission,
        workbench: &Workbench,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mentions = board_mentions(raw, mission, workbench, *cx.language());
        let desk = self.desk.clone();
        let mission_ref = mission.clone();
        self.texts.draw(
            key,
            Prose::still(raw, mentions),
            |this, (id, expanded), cx| {
                this.list.remeasure();
                if expanded && let Some(idx) = this.lines.iter().position(|line| line.id == id) {
                    this.list.scroll_to_reveal_item(idx);
                }
                cx.notify();
            },
            move |session, event, window, cx| {
                opens(&desk, session, &mission_ref)(event, window, cx);
            },
            cx,
        )
    }

    fn prose_with_fold(
        &mut self,
        id: MessageId,
        raw: &str,
        mission: &Mission,
        workbench: &Workbench,
        cx: &mut Context<Self>,
    ) -> (AnyElement, Option<AnyElement>) {
        let folded = fold_post(raw);
        let is_expanded = self.expanded.contains(&id);
        let shown = match (&folded, is_expanded) {
            (Some(preview), false) => preview.as_str(),
            _ => raw,
        };
        let prose = self.prose_for((id, is_expanded), shown, mission, workbench, cx);
        let toggle = folded.map(|_| {
            let l = cx.language();
            let label = if is_expanded {
                l.show_less()
            } else {
                l.show_all()
            };
            div()
                .flex()
                .child(
                    small_button(("fold-post", id.0 as usize), label)
                        .ghost()
                        .on_click(cx.listener(move |board, _, _, cx| {
                            let expanded = if !board.expanded.remove(&id) {
                                board.expanded.insert(id);
                                true
                            } else {
                                false
                            };
                            board.list.remeasure();
                            if expanded
                                && let Some(idx) = board.lines.iter().position(|line| line.id == id)
                            {
                                board.list.scroll_to_reveal_item(idx);
                            }
                            cx.notify();
                        })),
                )
                .into_any_element()
        });
        (prose, toggle)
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
            let mentions = board_mentions(&post.words.text, mission, workbench, *l);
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
        let clock = l.said_at(post.at, self.desk.read(cx).now(), &TimeZone::system());
        let id = post.id;
        let number = format!("#{}", id.0);
        let caption = joined([&to, &clock]);
        let jump_parent = post.answers.map(|parent| {
            let parent_text = format!("↩ #{}", parent.0);
            base::Button::new(("jump-user-parent", id.0 as usize))
                .accessibility_label(parent_text.clone())
                .on_click(cx.listener(move |board, _, _, cx| board.scroll_to_entry(parent, cx)))
                .keyboard_ring(cx)
                .px(pt(4.))
                .rounded(radius::CONTROL)
                .hover(|it| it.bg(p.hover))
                .label()
                .text_color(p.faint)
                .child(parent_text)
        });
        let jump_self = base::Button::new(("jump-user-self", id.0 as usize))
            .accessibility_label(number.clone())
            .on_click(cx.listener(move |board, _, _, cx| board.scroll_to_entry(id, cx)))
            .keyboard_ring(cx)
            .px(pt(4.))
            .rounded(radius::CONTROL)
            .hover(|it| it.bg(p.hover))
            .label()
            .text_color(p.faint)
            .child(number);
        div()
            .id(("board-post", id.0))
            .role(Role::Group)
            .aria_label(l.words_of(&to, &l.words(&post.words)))
            .test_support()
            .v_flex()
            .items_end()
            .gap(pt(3.))
            .py(pt(6.))
            .child(bubble(tones, cx).children(pictures).children(text))
            .child(
                div()
                    .h_flex()
                    .gap(pt(4.))
                    .label()
                    .text_color(p.faint)
                    .child(spoken(caption))
                    .children(jump_parent)
                    .child(jump_self),
            )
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
            Party::Bot(space) => workbench
                .mission_owner_session(mission)
                .filter(|it| it.space() == Some(space))
                .or_else(|| workbench.home(space))
                .map(|it| it.id),
            Party::Session(session) | Party::Worker(session) => Some(session),
        };
        let album = self.album(session, cx);
        let pictures = shown_pictures(&album, &post.words, cx);
        let (prose, toggle) = (!post.words.text.is_empty())
            .then(|| self.prose_with_fold(post.id, &post.words.text, mission, workbench, cx))
            .map_or((None, None), |(p, t)| (Some(p), t));
        let body = div()
            .v_flex()
            .max_w_full()
            .gap(pt(6.))
            .px(pt(12.))
            .py(pt(8.))
            .card(cx)
            .reading()
            .children(pictures)
            .children(prose)
            .children(toggle);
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
                let (prose, toggle) =
                    self.prose_with_fold(message.id, &message.text, mission, workbench, cx);
                div()
                    .v_flex()
                    .max_w_full()
                    .gap(pt(6.))
                    .px(pt(12.))
                    .py(pt(8.))
                    .card(cx)
                    .reading()
                    .child(prose)
                    .children(toggle)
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
                let worker_with_worktree = item.and_then(|it| {
                    workbench
                        .workers(it.id)
                        .rfind(|session| session.worktree.is_some())
                        .map(|session| session.id)
                });
                let target = FaultTarget {
                    desk: self.desk.clone(),
                    mission: mission.clone(),
                    worker_with_worktree,
                };
                let id = |part: String| {
                    ElementId::NamedChild(
                        ElementId::from(message.id.0 as usize).into(),
                        part.into(),
                    )
                };
                let faults = said.faults.iter().enumerate().map(|(which, it)| {
                    fault_line(id(format!("fault-{which}")), it, with_sign, &target, cx)
                });
                let checked = (!said.checked.trim().is_empty()).then(|| {
                    div()
                        .detail()
                        .text_color(p.soft)
                        .child(written(id("checked".into()), said.checked.clone()))
                });
                div()
                    .v_flex()
                    .gap(pt(4.))
                    .children(faults)
                    .children(checked)
                    .into_any_element()
            }
            None => self.prose_for((message.id, true), &message.text, mission, workbench, cx),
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
            Party::Bot(_) | Party::Session(_) => workbench.portrait_of(from),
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
            Party::Session(session)
                if mission.session == Some(session)
                    && mission.terms.formation.arrangement().lead == Leads::Bot =>
            {
                Some(duty_tag(&Duty::Lead, &mission.terms.duties, cx))
            }
            _ => None,
        };
        let clock = l.said_at(at, self.desk.read(cx).now(), &TimeZone::system());
        let jump_parent = answers.map(|to| {
            let text = format!("↩ #{}", to.0);
            base::Button::new(("jump-parent", id.0 as usize))
                .accessibility_label(text.clone())
                .on_click(cx.listener(move |board, _, _, cx| board.scroll_to_entry(to, cx)))
                .keyboard_ring(cx)
                .px(pt(4.))
                .rounded(radius::CONTROL)
                .hover(|it| it.bg(p.hover))
                .second()
                .text_color(p.faint)
                .child(text)
        });
        let self_number = format!("#{}", id.0);
        let jump_self = base::Button::new(("jump-self", id.0 as usize))
            .accessibility_label(self_number.clone())
            .on_click(cx.listener(move |board, _, _, cx| board.scroll_to_entry(id, cx)))
            .keyboard_ring(cx)
            .px(pt(4.))
            .rounded(radius::CONTROL)
            .hover(|it| it.bg(p.hover))
            .second()
            .text_color(p.faint)
            .child(self_number);
        let reply_label = l.reply_to_post(id.0);
        let reply_button = base::Button::new(("reply-post", id.0 as usize))
            .accessibility_label(reply_label.clone())
            .on_click(cx.listener(move |board, _, window, cx| board.reply_to(id, window, cx)))
            .keyboard_ring(cx)
            .size(pt(20.))
            .rounded(radius::CONTROL)
            .hover(|it| it.bg(p.hover))
            .text_color(p.faint)
            .child(Icon::Undo.regular().size(pt(12.)));
        let head = div()
            .w_full()
            .child(
                Called::party(from, workbench, *l)
                    .drawn(p.soft)
                    .font_weight(STRONG),
            )
            .children(duty.map(|it| it.flex_none()))
            .children(kind.map(|kind| tag(kind, cx)))
            .child(div().flex_none().second().text_color(p.faint).child(clock))
            .child(
                div()
                    .ml_auto()
                    .h_flex()
                    .flex_none()
                    .gap(pt(2.))
                    .children(jump_parent)
                    .child(jump_self)
                    .child(reply_button),
            );
        let quoted: SharedString = raw_text.to_owned().into();
        let words_field = self.words.clone();
        let view = cx.weak_entity();
        let bar = Bar::new(quoted.clone())
            .key(("board-bar", id.0))
            .on_quote(move |window, cx| {
                view.update(cx, |board, cx| {
                    board.replying_to = Some(id);
                    cx.notify();
                })
                .ok();
                words_field.update(cx, |field, cx| field.quote(&quoted, window, cx));
            });
        speaker(("board-entry", id.0), label, picture, head)
            .child(
                div()
                    .relative()
                    .flex()
                    .child(body)
                    .child(div().absolute().top(pt(4.)).right(pt(4.)).child(bar)),
            )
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
            Some(board) => composer_targets(&typed, &board, workbench, *l),
            None => vec![Named::Everybody],
        };
        let to_label = if targets == [Named::Everybody] {
            l.to_everybody().to_string()
        } else {
            let names: Vec<_> = targets
                .iter()
                .map(|target| match target {
                    Named::Everybody => l.to_everybody().to_string(),
                    Named::Duty(duty) => l.duty(duty, &mission.terms.duties),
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
            .aria_label(l.write_on_the_board())
            .appearance(false)
            .reading();
        let input = div()
            .v_flex()
            .px(pt(5.))
            .pt(pt(5.))
            .children(pictures.map(|it| it.px(pt(8.)).pt(pt(7.))))
            .child(field);

        let reply_chip = self.replying_to.map(|target| {
            let spoken_label = l.replying_to_post(target.0);
            let badge = format!("↩ #{}", target.0);
            base::Button::new("clear-reply")
                .accessibility_label(spoken_label)
                .on_click(cx.listener(|board, _, _, cx| {
                    board.replying_to = None;
                    cx.notify();
                }))
                .keyboard_ring(cx)
                .h_flex()
                .flex_none()
                .h(pt(22.))
                .px(pt(7.))
                .gap(pt(4.))
                .rounded(radius::CONTROL)
                .bg(p.quiet)
                .hover(|it| it.bg(p.hover))
                .detail()
                .text_color(p.soft)
                .child(badge)
                .child(Icon::Close.regular().size(pt(10.)))
        });

        let to_pill = div()
            .h_flex()
            .min_w_0()
            .gap(pt(6.))
            .px(pt(4.))
            .detail()
            .text_color(p.soft)
            .children(reply_chip)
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
        self.texts.begin_frame();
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

fn fold_post(raw: &str) -> Option<String> {
    if raw.lines().count() <= FOLD_AFTER_LINES && raw.chars().count() <= FOLD_AFTER_CHARS {
        return None;
    }
    let mut preview = String::new();
    let mut chars = 0;
    let mut open_fence: Option<&'static str> = None;
    for (idx, line) in raw.lines().enumerate() {
        if idx >= PREVIEW_LINES || chars >= PREVIEW_CHARS {
            break;
        }
        if idx > 0 {
            preview.push('\n');
        }
        let trimmed = line.trim_start();
        let fence = if trimmed.starts_with("```") {
            Some("```")
        } else if trimmed.starts_with("~~~") {
            Some("~~~")
        } else {
            None
        };
        let remaining = PREVIEW_CHARS.saturating_sub(chars);
        let line_chars = line.chars().count();
        if line_chars > remaining && fence.is_none() {
            let cut: String = line.chars().take(remaining).collect();
            preview.push_str(cut.trim_end());
            preview.push('…');
            break;
        }
        preview.push_str(line);
        chars += line_chars;
        if let Some(marker) = fence {
            match open_fence {
                Some(open) if open == marker => open_fence = None,
                None => open_fence = Some(marker),
                _ => {}
            }
        }
    }
    if let Some(marker) = open_fence {
        preview.push('\n');
        preview.push_str(marker);
    }
    Some(preview)
}

fn matches_filter(entry: &OnBoard<'_>, filter: BoardFilter) -> bool {
    match filter {
        BoardFilter::All => true,
        BoardFilter::Judgements => matches!(
            entry,
            OnBoard::Message(msg) if matches!(msg.kind, Kind::Judgement { .. })
        ),
        BoardFilter::Mentions => match entry {
            OnBoard::Post(post) => {
                post.from == Speaker::User || post.answers.is_some() || !post.wakes.is_empty()
            }
            OnBoard::Message(msg) => matches!(msg.kind, Kind::Question | Kind::Reply { .. }),
        },
    }
}

/// Finds the round and structured judgement on `gate` that corresponds to `message`.
fn match_judgement<'a>(
    gate: &'a Gate,
    message: &Message,
    passed: bool,
) -> Option<(usize, &'a Judgement)> {
    let from = match message.from {
        Party::Worker(session) => Some(session),
        Party::Bot(_) | Party::Session(_) => None,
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
