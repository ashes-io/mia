//! Unified Project Room: a calm group-chat space for one trusted project where the user posts
//! tasks, chooses the task's collaboration work mode, answers inline decisions, sees completed
//! local merges, and unfolds background collaboration only when they want to spectate.

use std::collections::{BTreeMap, HashMap, HashSet};

use gpui_kit::{
    base::{self, SelectableText, TextSelection},
    component::{
        Disableable as _, StyledExt as _, button::ButtonVariants as _, text::TextViewState,
    },
    prelude::*,
    *,
};
use jiff::{Timestamp, tz::TimeZone};
use mia_domain::{
    Act, Duty, Entry, Fate, ItemState, LandingState, Mission, MissionCommand, MissionId,
    MissionSettings, Passage, Portrait, Presence, ProjectCommand, ProjectId, Role as SessionRole,
    Session, SessionCommand, SessionId, WishedMission, Words, Workbench,
};

use crate::{
    ActiveLanguage as _, ActivePalette as _, Called, Icon, KeyboardRing as _, Language, STRONG,
    Sign, Surfaces as _, TextSize as _,
    album::{Album, Thing, shown_pictures},
    asking, circle,
    closeup::Change,
    conversation::{
        Flow, GiveAnswer, KEYS, SPEAKS, bubble, pictured, project_room_mention_candidates,
        project_room_mentions, prose, speaker, with_links_and_mentions,
    },
    empty_state, icon_button, main_icon_button,
    mission::{MissionStands, ProposalCard, task_mode_choice},
    portrait, pt, radius, sign, small_button, spoken,
    team::duty_tag,
    window::{
        desk::{Desk, Shown},
        entries, landing,
        pane::Content,
        words::joined,
    },
    words_field::{WordsField, Wrote},
};

const LINES: usize = 10;

pub struct RoomView {
    desk: Entity<Desk>,
    project: ProjectId,
    album: Entity<Album>,
    words: Entity<WordsField>,
    wish: Option<WishedMission>,
    invitation: SharedString,
    spectating: bool,
    watched: HashMap<SessionId, Subscription>,
    prose_cache: HashMap<String, (String, Entity<TextViewState>)>,
    proposals: HashMap<MissionId, Entity<ProposalCard>>,
    feed_signature: (usize, Option<String>, usize, bool, bool),
    spectator_step_count: usize,
    scroll: ScrollHandle,
    spectator_scroll: ScrollHandle,
    focus: FocusHandle,
}

/// One chronological item in the Project Room main feed.
enum FeedItem {
    User {
        key: String,
        at: Timestamp,
        words: Words,
    },
    Reply(ReplyItem),
    Merged {
        key: String,
        at: Timestamp,
        session: SessionId,
        branch: String,
        commit: Option<String>,
        extent: String,
    },
}

struct ReplyItem {
    key: String,
    at: Timestamp,
    session: SessionId,
    text: String,
    streaming: bool,
}

/// One compact entry inside the unfolded spectator timeline.
struct SpectatorStep {
    at: Timestamp,
    portrait: Option<Portrait>,
    who: Called,
    duty: Option<Duty>,
    summary: String,
    session: Option<SessionId>,
}

impl RoomView {
    pub fn new(
        project: ProjectId,
        desk: &Entity<Desk>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let host = desk.read(cx).host().clone();
        let album = cx.new(|_| Album::new(None, host));
        let draft = desk.read(cx).room_draft(project);
        let wish = draft.wish;
        let desk_mentions = desk.clone();
        let words = cx.new(|cx| {
            let mut field = WordsField::new(LINES, draft, &album, window, cx);
            field.set_mentions(move |cx| {
                let workbench = desk_mentions.read(cx).workbench();
                project_room_mention_candidates(Some(project), workbench, cx.language())
            });
            field
        });
        cx.observe(&words, |_, _, cx| cx.notify()).detach();
        cx.observe(&album, |_, _, cx| cx.notify()).detach();
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        cx.observe_global::<Language>(|this, cx| {
            this.invitation = SharedString::default();
            cx.notify();
        })
        .detach();
        cx.subscribe_in(&words, window, |this, _, event, window, cx| match event {
            Wrote::Change => this.keep_draft(cx),
            Wrote::Go { .. } => this.say(window, cx),
            Wrote::Refused(refused) => {
                this.desk
                    .update(cx, |desk, cx| desk.refuse(refused.clone(), cx));
            }
        })
        .detach();
        let view_id = cx.entity_id();
        cx.on_release(move |view, cx| {
            view.desk
                .update(cx, |desk, cx| desk.oversee(view_id, HashSet::new(), cx));
        })
        .detach();

        Self {
            desk: desk.clone(),
            project,
            album,
            words,
            wish,
            invitation: SharedString::default(),
            spectating: false,
            watched: HashMap::new(),
            prose_cache: HashMap::new(),
            proposals: HashMap::new(),
            feed_signature: (0, None, 0, false, false),
            spectator_step_count: 0,
            scroll: ScrollHandle::new(),
            spectator_scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
        }
    }

    pub fn take_focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.words.focus_handle(cx), cx);
    }

    fn keep_draft(&self, cx: &mut Context<Self>) {
        let draft = Words {
            wish: self.wish,
            ..self.words.read(cx).words(cx)
        };
        self.desk
            .update(cx, |desk, cx| desk.set_room_draft(self.project, draft, cx));
        cx.notify();
    }

    fn write(&mut self, words: Words, window: &mut Window, cx: &mut Context<Self>) {
        self.wish = words.wish;
        self.words
            .update(cx, |field, cx| field.write(words, window, cx));
        self.keep_draft(cx);
    }

    /// Any open text question in this project waiting for a typed answer.
    fn open_text_question(&self, cx: &App) -> Option<(SessionId, asking::Asked)> {
        let state = self.desk.read(cx);
        let workbench = state.workbench();
        for session in project_sessions(self.project, workbench) {
            if let Some(asked) = state.text_question(session.id, cx) {
                return Some((session.id, asked));
            }
        }
        None
    }

    /// First open question (tool approval or decision) in this project for `Alt 1..9`.
    fn first_open_question(&self, cx: &App) -> Option<asking::Asked> {
        let state = self.desk.read(cx);
        let workbench = state.workbench();
        for session in project_sessions(self.project, workbench) {
            if let Some(asked) = state.question(session.id, cx) {
                return Some(asked);
            }
        }
        None
    }

    fn give_answer(&mut self, GiveAnswer(number): &GiveAnswer, cx: &mut Context<Self>) {
        if let Some(asked) = self.first_open_question(cx) {
            self.desk
                .update(cx, |desk, cx| desk.answer_by_number(&asked, *number, cx));
        }
    }

    fn say(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((_, asked)) = self.open_text_question(cx) {
            let words = self.words.read(cx).said(cx);
            if words.is_empty() {
                return;
            }
            self.write(Words::default(), window, cx);
            let answered = self.desk.update(cx, |desk, cx| {
                desk.answer_in_words(&asked, words.clone(), window, cx)
            });
            cx.spawn_in(window, async move |this, cx| {
                if !answered.await {
                    this.update_in(cx, |this, window, cx| {
                        this.words
                            .update(cx, |field, cx| field.put_back(words, window, cx));
                        this.keep_draft(cx);
                    })
                    .ok();
                }
            })
            .detach();
            return;
        }

        let words = Words {
            wish: self.wish,
            ..self.words.read(cx).said(cx)
        };
        if words.is_empty() {
            return;
        }
        let saved_wish = self.wish;
        self.wish = None;
        self.write(Words::default(), window, cx);
        self.scroll.scroll_to_bottom();
        let command = ProjectCommand::Say {
            project: self.project,
            words: words.clone(),
        };
        let sent = self.desk.update(cx, |desk, cx| desk.order(command, cx));
        cx.spawn_in(window, async move |this, cx| {
            if !sent.await {
                this.update_in(cx, |this, window, cx| {
                    this.wish = saved_wish;
                    this.words
                        .update(cx, |field, cx| field.put_back(words, window, cx));
                    this.keep_draft(cx);
                })
                .ok();
            }
        })
        .detach();
    }

    fn stop_running(&self, cx: &mut Context<Self>) {
        self.desk.update(cx, |desk, cx| {
            let workbench = desk.workbench().clone();
            let active_missions: Vec<_> = workbench
                .missions
                .iter()
                .filter(|m| m.space.project == Some(self.project) && m.is_at_work())
                .map(|m| m.id)
                .collect();
            for mission in &active_missions {
                desk.send(MissionCommand::Stop(*mission), cx);
            }
            if active_missions.is_empty() {
                let running_sessions: Vec<_> = project_sessions(self.project, &workbench)
                    .into_iter()
                    .filter(|s| s.state.is_running())
                    .map(|s| s.id)
                    .collect();
                for session in running_sessions {
                    desk.send(SessionCommand::Interrupt(session), cx);
                }
            }
        });
    }

    /// Watches every session in `self.project` so closeups stay live.
    fn watch_project_sessions(&mut self, workbench: &Workbench, cx: &mut Context<Self>) {
        let ids: HashSet<SessionId> = project_sessions(self.project, workbench)
            .into_iter()
            .map(|s| s.id)
            .collect();
        self.watched.retain(|id, _| ids.contains(id));
        for &id in &ids {
            if self.watched.contains_key(&id) {
                continue;
            }
            let closeup = self.desk.update(cx, |desk, cx| desk.closeup(id, cx));
            let sub = cx.subscribe(&closeup, |_, _, _: &Change, cx| {
                cx.notify();
            });
            self.watched.insert(id, sub);
        }
        let view_id = cx.entity_id();
        self.desk
            .update(cx, |desk, cx| desk.oversee(view_id, ids, cx));
    }

    fn sync_proposals(
        &mut self,
        workbench: &Workbench,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let open_ids: HashSet<MissionId> = workbench
            .proposals
            .iter()
            .filter(|p| {
                workbench.session(p.session).is_none_or(|s| !s.archived)
                    && (p.space.project == Some(self.project)
                        || workbench.session(p.session).and_then(|s| s.project)
                            == Some(self.project))
            })
            .map(|p| p.id)
            .collect();
        self.proposals.retain(|id, _| open_ids.contains(id));
        for proposal in &workbench.proposals {
            if !open_ids.contains(&proposal.id) || self.proposals.contains_key(&proposal.id) {
                continue;
            }
            let card = ProposalCard::new(proposal, &self.desk, window, cx);
            cx.observe(&card, |_, _, cx| cx.notify()).detach();
            self.proposals.insert(proposal.id, card);
        }
    }

    fn update_invitation(
        &mut self,
        project_name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let l = cx.language();
        let desk = self.desk.read(cx);
        let invitation: SharedString = match self.open_text_question(cx) {
            Some((_, asked)) if desk.reply_has_choices(&asked, cx) => {
                l.or_say_what_you_think().into()
            }
            Some(_) => l.in_your_own_words().into(),
            None => l.write_in_project_room(project_name).into(),
        };
        if self.invitation != invitation {
            self.invitation = invitation.clone();
            self.words
                .update(cx, |words, cx| words.invite(invitation, window, cx));
        }
    }

    fn markdown_view(
        &mut self,
        key: &str,
        text: &str,
        cx: &mut Context<Self>,
    ) -> Entity<TextViewState> {
        if let Some((cached, view)) = self.prose_cache.get_mut(key) {
            if cached != text {
                *cached = text.to_owned();
                view.update(cx, |v, cx| v.set_text(text, cx));
            }
            return view.clone();
        }
        let owned = text.to_owned();
        let view = cx.new(|cx| TextViewState::markdown(&owned, cx));
        cx.observe(&view, |_, _, cx| cx.notify()).detach();
        self.prose_cache
            .insert(key.to_owned(), (owned, view.clone()));
        view
    }

    fn collect_feed_and_spectator<'a>(
        &self,
        workbench: &'a Workbench,
        l: Language,
        cx: &App,
    ) -> (Vec<FeedItem>, Vec<&'a Session>, Vec<SpectatorStep>) {
        let sessions = project_sessions(self.project, workbench);
        let has_front = sessions.iter().any(|s| is_front_stage(s, workbench));

        let mut feed = Vec::new();
        let mut background_roles: Vec<&Session> = Vec::new();
        let mut steps: Vec<SpectatorStep> = Vec::new();
        let state = self.desk.read(cx);
        let now = state.now();

        for session in &sessions {
            let front = if has_front {
                is_front_stage(session, workbench)
            } else {
                true
            };
            let is_auto_role = workbench.landed_mission(session.id).is_none()
                && (session.portrait.is_some()
                    || session.position.is_some()
                    || session.template.is_some()
                    || workbench.mission_of(session.id).is_some()
                    || matches!(session.role, SessionRole::Worker { .. }));
            if is_auto_role && (!front || workbench.mission_of(session.id).is_some()) {
                background_roles.push(session);
            }

            if let Some(landing) = &session.landing
                && landing.state == LandingState::Decided(Fate::Merged)
            {
                let branch = landing
                    .target_branch
                    .clone()
                    .or_else(|| session.worktree.as_ref().and_then(|w| w.target.clone()))
                    .unwrap_or_else(|| "main".into());
                let commit = landing
                    .merged_commit
                    .as_ref()
                    .map(|c| c.0.chars().take(7).collect::<String>())
                    .filter(|s| !s.is_empty());
                feed.push(FeedItem::Merged {
                    key: format!("merged-{}", session.id),
                    at: landing.since,
                    session: session.id,
                    branch,
                    commit,
                    extent: l.extent(&landing.extent),
                });
            }

            let Some(closeup) = state.close_look(session.id) else {
                continue;
            };
            let closeup_ref = closeup.read(cx);
            let who = Called::session(session, workbench, l);
            let member = workbench
                .mission_of(session.id)
                .and_then(|m| m.member(session.id));
            let duty = member.map(|m| m.duty.clone());
            let pic = session
                .portrait
                .or_else(|| member.map(|m| m.portrait))
                .or_else(|| {
                    session
                        .bot()
                        .and_then(|b| workbench.bot(b))
                        .map(|b| b.portrait)
                });

            for (place, event) in closeup_ref.events() {
                match &event.entry {
                    Entry::User(words) if front => {
                        feed.push(FeedItem::User {
                            key: format!("user-{}-{place}", session.id),
                            at: event.at,
                            words: words.clone(),
                        });
                    }
                    Entry::Passage(Passage::Text(text)) if front && !text.trim().is_empty() => {
                        feed.push(FeedItem::Reply(ReplyItem {
                            key: format!("reply-{}-{place}", session.id),
                            at: event.at,
                            session: session.id,
                            text: text.clone(),
                            streaming: false,
                        }));
                    }
                    Entry::Passage(Passage::Text(text)) if !front && !text.trim().is_empty() => {
                        let first_line = text.lines().find(|line| !line.trim().is_empty());
                        if let Some(line) = first_line {
                            steps.push(SpectatorStep {
                                at: event.at,
                                portrait: pic,
                                who: who.clone(),
                                duty: duty.clone(),
                                summary: truncate_line(line, 140),
                                session: Some(session.id),
                            });
                        }
                    }
                    Entry::Tool { call, .. } => {
                        if !call.title.trim().is_empty() {
                            steps.push(SpectatorStep {
                                at: event.at,
                                portrait: pic,
                                who: who.clone(),
                                duty: duty.clone(),
                                summary: truncate_line(&call.title, 120),
                                session: Some(session.id),
                            });
                        }
                    }
                    Entry::Act(act) => {
                        if let Some(summary) = summarize_act(act, workbench, l) {
                            steps.push(SpectatorStep {
                                at: event.at,
                                portrait: pic,
                                who: who.clone(),
                                duty: duty.clone(),
                                summary,
                                session: Some(session.id),
                            });
                        }
                    }
                    _ => {}
                }
            }

            if front
                && let Some(Passage::Text(writing)) = &closeup_ref.live().writing
                && !writing.trim().is_empty()
            {
                feed.push(FeedItem::Reply(ReplyItem {
                    key: format!("live-{}", session.id),
                    at: now,
                    session: session.id,
                    text: writing.clone(),
                    streaming: true,
                }));
            }
        }

        // Swarm board posts in this project.
        let project_mission_ids: HashSet<MissionId> = workbench
            .missions
            .iter()
            .filter(|m| m.space.project == Some(self.project))
            .map(|m| m.id)
            .collect();
        for post in workbench
            .posts
            .iter()
            .filter(|p| project_mission_ids.contains(&p.mission))
        {
            let mia_domain::Speaker::Party(author) = post.from else {
                continue;
            };
            let first = post
                .words
                .text
                .lines()
                .find(|line| !line.trim().is_empty())
                .unwrap_or(&post.words.text);
            steps.push(SpectatorStep {
                at: post.at,
                portrait: workbench.portrait_of(author),
                who: Called::party(author, workbench, l),
                duty: match author {
                    mia_domain::Party::Worker(sid) => workbench
                        .mission(post.mission)
                        .and_then(|m| m.member(sid))
                        .map(|m| m.duty.clone()),
                    mia_domain::Party::Bot(_) => Some(Duty::Lead),
                },
                summary: truncate_line(first, 140),
                session: match author {
                    mia_domain::Party::Worker(sid) => Some(sid),
                    mia_domain::Party::Bot(sp) => workbench.home(sp).map(|h| h.id),
                },
            });
        }

        // Gate judgements on items in this project.
        for item in workbench.items.iter().filter(|it| {
            it.owner.project == Some(self.project)
                || it
                    .part
                    .as_ref()
                    .is_some_and(|part| project_mission_ids.contains(&part.mission))
        }) {
            let Some(part) = &item.part else {
                continue;
            };
            for round in part.gate.rounds() {
                for judge in round.judges() {
                    let Some(judgement) = &judge.said else {
                        continue;
                    };
                    let judge_session = workbench.session(judge.session);
                    let who = judge_session
                        .map(|s| Called::session(s, workbench, l))
                        .unwrap_or_else(|| l.someone_who_is_gone().into());
                    let pic = judge_session.and_then(|s| {
                        s.portrait.or_else(|| {
                            workbench
                                .mission_of(s.id)
                                .and_then(|m| m.member(s.id))
                                .map(|m| m.portrait)
                        })
                    });
                    let verdict = l.judged(match judgement.faults.is_empty() {
                        true => Sign::Done,
                        false => Sign::Failed,
                    });
                    let detail = judgement
                        .faults
                        .first()
                        .map(|f| f.text.as_str())
                        .unwrap_or(judgement.checked.as_str());
                    let first = detail
                        .lines()
                        .find(|line| !line.trim().is_empty())
                        .unwrap_or_default();
                    let summary = if first.is_empty() {
                        format!("{} · {verdict}", item.title)
                    } else {
                        format!("{verdict}: {}", truncate_line(first, 120))
                    };
                    steps.push(SpectatorStep {
                        at: judgement.at,
                        portrait: pic,
                        who,
                        duty: Some(judge.duty.clone()),
                        summary,
                        session: Some(judge.session),
                    });
                }
            }
        }

        // Inter-bot chain messages in this project.
        let party_in_project = |party: mia_domain::Party| match party {
            mia_domain::Party::Bot(sp) => sp.project == Some(self.project),
            mia_domain::Party::Worker(sid) => workbench.session(sid).is_some_and(|s| {
                s.project == Some(self.project)
                    || s.space().and_then(|sp| sp.project) == Some(self.project)
            }),
        };
        for conversation in workbench.conversations() {
            for said in &conversation.said {
                if let mia_domain::Said::Message(msg) = said
                    && (party_in_project(msg.from) || party_in_project(msg.to))
                {
                    let first = msg
                        .text
                        .lines()
                        .find(|line| !line.trim().is_empty())
                        .unwrap_or_default();
                    steps.push(SpectatorStep {
                        at: msg.sent_at,
                        portrait: workbench.portrait_of(msg.from),
                        who: Called::party(msg.from, workbench, l),
                        duty: None,
                        summary: format!("{}: {}", l.message(msg), truncate_line(first, 120)),
                        session: match msg.from {
                            mia_domain::Party::Worker(sid) => Some(sid),
                            mia_domain::Party::Bot(sp) => workbench.home(sp).map(|h| h.id),
                        },
                    });
                }
            }
        }

        feed.sort_by_key(|item| match item {
            FeedItem::User { at, .. } | FeedItem::Merged { at, .. } => *at,
            FeedItem::Reply(reply) => reply.at,
        });
        steps.sort_by_key(|step| step.at);

        // Deduplicate background roles by session id while keeping all spawned sessions in project.
        if background_roles.is_empty() {
            for session in &sessions {
                if workbench.landed_mission(session.id).is_none()
                    && (session.portrait.is_some() || session.position.is_some())
                {
                    background_roles.push(session);
                }
            }
        }
        let mut seen = HashSet::new();
        background_roles.retain(|s| seen.insert(s.id));

        (feed, background_roles, steps)
    }

    fn render_user_item(
        &self,
        key: &str,
        words: &Words,
        workbench: &Workbench,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let l = cx.language();
        let p = cx.palette();
        let pictures = shown_pictures(&self.album, words, cx);
        let text = &words.text;
        let mentions = project_room_mentions(text, self.project, workbench, l);
        let desk = self.desk.clone();
        let base_text =
            SelectableText::new(ElementId::Name(format!("text-{key}").into()), text.clone());
        let body = (!text.is_empty()).then(|| {
            with_links_and_mentions(
                text,
                base_text,
                false,
                mentions,
                move |session, event, window, cx| {
                    (entries::opens(&desk, session.into()))(event, window, cx);
                },
            )
        });
        let mode_badge = words.wish.map(|wish| {
            div()
                .px(pt(7.))
                .py(pt(1.))
                .rounded(radius::CONTROL)
                .bg(p.quiet)
                .label()
                .text_color(p.soft)
                .child(l.formation(wish.formation))
        });
        div()
            .id(ElementId::Name(key.to_owned().into()))
            .role(Role::Group)
            .aria_label(l.you_said(&l.words(words)))
            .test_support()
            .v_flex()
            .items_end()
            .gap(pt(4.))
            .py(pt(6.))
            .child(
                bubble(None, cx)
                    .v_flex()
                    .gap(pt(6.))
                    .children(pictures)
                    .children(body),
            )
            .children(mode_badge)
            .into_any_element()
    }

    fn render_reply_item(
        &mut self,
        reply: &ReplyItem,
        workbench: &Workbench,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ReplyItem {
            key,
            at,
            session: session_id,
            text,
            streaming,
        } = reply;
        let (at, session_id, streaming) = (*at, *session_id, *streaming);
        let l = cx.language();
        let p = cx.palette();
        let now = self.desk.read(cx).now();
        let session = workbench.session(session_id);
        let called = session
            .map(|s| Called::session(s, workbench, l))
            .unwrap_or_else(|| l.someone_who_is_gone().into());
        let spoken_name = called.spoken();
        let pic = match session {
            Some(s) => entries::picture(s, workbench, SPEAKS, cx),
            None => pictured(Icon::Agent, cx),
        };
        let clock = l.said_at(at, now, &TimeZone::system());
        let desk = self.desk.clone();
        let who_btn = base::Button::new(ElementId::Name(format!("open-{key}").into()))
            .accessibility_label(spoken_name.clone())
            .on_click(move |_, _, cx| {
                desk.update(cx, |desk, cx| desk.open_beside(session_id, cx));
            })
            .keyboard_ring(cx)
            .rounded(radius::CONTROL)
            .hover(|it| it.bg(p.hover))
            .child(called.drawn(p.soft).font_weight(STRONG));
        let head = div()
            .child(who_btn)
            .child(div().flex_none().second().text_color(p.faint).child(clock));
        let view = self.markdown_view(key, text, cx);
        let flow = if streaming {
            Flow::Streaming
        } else {
            Flow::Still
        };
        speaker(
            ElementId::Name(key.to_owned().into()),
            spoken_name,
            pic,
            head,
        )
        .child(div().reading().child(prose(&view, flow, cx)))
        .into_any_element()
    }

    fn render_merged_item(
        &self,
        key: &str,
        session_id: SessionId,
        branch: &str,
        commit: Option<&str>,
        extent: &str,
        cx: &App,
    ) -> AnyElement {
        let l = cx.language();
        let p = cx.palette();
        let summary = match commit {
            Some(sha) => l.merged_into_branch_commit(branch, sha),
            None => l.merged_into_branch(branch),
        };
        let desk = self.desk.clone();
        let inspect = small_button(
            ElementId::Name(format!("inspect-{key}").into()),
            l.show_changes(),
        )
        .ghost()
        .on_click(move |_, _, cx| {
            desk.update(cx, |desk, cx| desk.show_changes(session_id, cx));
        });
        div()
            .id(ElementId::Name(key.to_owned().into()))
            .role(Role::Group)
            .aria_label(format!("{summary}  ·  {extent}"))
            .test_support()
            .h_flex()
            .flex_wrap()
            .gap(pt(8.))
            .px(pt(12.))
            .py(pt(8.))
            .my(pt(4.))
            .rounded(radius::CARD)
            .bg(p.quiet)
            .child(sign(Sign::Done, pt(14.), cx))
            .child(Icon::Branch.regular().size(pt(14.)).text_color(p.soft))
            .child(spoken(summary).list().font_weight(STRONG))
            .child(spoken(extent.to_owned()).second().text_color(p.soft))
            .child(div().flex_1())
            .child(inspect)
            .into_any_element()
    }

    fn render_spectator_card(
        &self,
        roles: &[&Session],
        steps: &[SpectatorStep],
        missions: &[&Mission],
        own_duties: &[mia_domain::CustomDuty],
        workbench: &Workbench,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if roles.is_empty() && steps.is_empty() && missions.is_empty() {
            return None;
        }
        let l = cx.language();
        let p = cx.palette();
        let now = self.desk.read(cx).now();
        let role_count = roles.len().max(usize::from(!steps.is_empty()));
        let headline = l.background_collaboration(role_count, steps.len());

        let tiny_portraits = roles
            .iter()
            .filter_map(|s| {
                s.portrait
                    .or_else(|| {
                        workbench
                            .mission_of(s.id)
                            .and_then(|m| m.member(s.id))
                            .map(|m| m.portrait)
                    })
                    .or_else(|| s.bot().and_then(|b| workbench.bot(b)).map(|b| b.portrait))
            })
            .take(5)
            .map(|pic| portrait(pic, pt(18.)));

        let toggle_text = match self.spectating {
            true => l.collapse_spectator(),
            false => l.expand_spectator(),
        };
        let caret = match self.spectating {
            true => Icon::Down.regular(),
            false => Icon::Forward.regular(),
        };
        let toggle_btn = small_button("toggle-spectator", toggle_text)
            .ghost()
            .on_click(cx.listener(|this, _, _, cx| {
                this.spectating = !this.spectating;
                if this.spectating {
                    this.spectator_scroll.scroll_to_bottom();
                }
                cx.notify();
            }));

        let latest_mission = missions.last().copied();
        let open_mission = latest_mission.map(|mission| {
            let desk = self.desk.clone();
            let id = mission.id;
            small_button("open-mission-beside", l.open_mission_beside())
                .ghost()
                .icon(Icon::SplitRight.regular())
                .on_click(move |_, _, cx| {
                    desk.update(cx, |desk, cx| {
                        desk.open_beside(Content::Mission { mission: id }, cx);
                    });
                })
        });

        let bar = div()
            .h_flex()
            .flex_wrap()
            .gap(pt(8.))
            .px(pt(12.))
            .py(pt(8.))
            .child(caret.size(pt(13.)).text_color(p.soft))
            .children(tiny_portraits)
            .child(
                div()
                    .flex_1()
                    .min_w(pt(160.))
                    .list()
                    .text_color(p.soft)
                    .child(spoken(headline.clone())),
            )
            .children(open_mission)
            .child(toggle_btn);

        let details = self.spectating.then(|| {
            let role_chips = (!roles.is_empty()).then(|| {
                let items = roles.iter().map(|session| {
                    let id = session.id;
                    let desk = self.desk.clone();
                    let called = Called::session(session, workbench, l);
                    let spoken_label = format!("{}, {}", called.spoken(), l.progress(session, now));
                    let duty = workbench
                        .mission_of(id)
                        .and_then(|m| m.member(id))
                        .map(|m| m.duty.clone());
                    let stands = Sign::of(Presence::of(&session.state, now));
                    base::Button::new(ElementId::Uuid(id.into()))
                        .accessibility_label(spoken_label)
                        .on_click(move |event, _, cx| {
                            let beside = event.modifiers().secondary(cx);
                            desk.update(cx, |desk, cx| match beside {
                                true => desk.open_beside(id, cx),
                                false => desk.open(id, cx),
                            });
                        })
                        .keyboard_ring(cx)
                        .h_flex()
                        .gap(pt(6.))
                        .px(pt(8.))
                        .py(pt(4.))
                        .rounded(radius::CONTROL)
                        .bg(p.quiet)
                        .hover(|it| it.bg(p.hover))
                        .child(entries::picture(session, workbench, pt(18.), cx))
                        .child(called.drawn(p.soft).label().font_weight(STRONG))
                        .children(duty.as_ref().map(|d| duty_tag(d, own_duties, cx)))
                        .children(stands.map(|st| sign(st, pt(12.), cx)))
                });
                div()
                    .h_flex()
                    .flex_wrap()
                    .gap(pt(6.))
                    .px(pt(12.))
                    .pb(pt(8.))
                    .children(items)
            });

            let recent_steps = steps
                .iter()
                .rev()
                .take(24)
                .rev()
                .enumerate()
                .map(|(nth, step)| {
                    let pic = match step.portrait {
                        Some(pic) => portrait(pic, pt(18.)).into_any_element(),
                        None => Icon::Agent
                            .regular()
                            .size(pt(14.))
                            .text_color(p.faint)
                            .into_any_element(),
                    };
                    let row = div()
                        .id(("spectator-step", nth))
                        .h_flex()
                        .gap(pt(8.))
                        .px(pt(12.))
                        .py(pt(4.))
                        .child(pic)
                        .child(step.who.clone().drawn(p.soft).second().font_weight(STRONG))
                        .children(step.duty.as_ref().map(|d| duty_tag(d, own_duties, cx)))
                        .child(
                            spoken(step.summary.clone())
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .second()
                                .text_color(p.soft),
                        );
                    match step.session {
                        Some(sid) => {
                            let desk = self.desk.clone();
                            row.cursor_pointer()
                                .rounded(radius::CONTROL)
                                .hover(|r| r.bg(p.hover))
                                .on_click(move |_, _, cx| {
                                    desk.update(cx, |desk, cx| desk.open_beside(sid, cx));
                                })
                                .into_any_element()
                        }
                        None => row.into_any_element(),
                    }
                });

            let steps_list = (!steps.is_empty()).then(|| {
                div()
                    .id("spectator-steps")
                    .v_flex()
                    .max_h(pt(210.))
                    .overflow_y_scroll()
                    .track_scroll(&self.spectator_scroll)
                    .children(recent_steps)
            });

            div()
                .id("spectator-details")
                .v_flex()
                .border_t_1()
                .border_color(p.line)
                .pt(pt(8.))
                .pb(pt(8.))
                .children(role_chips)
                .children(steps_list)
        });

        Some(
            div()
                .id("background-collaboration")
                .role(Role::Group)
                .aria_label(headline)
                .test_support()
                .v_flex()
                .my(pt(6.))
                .card(cx)
                .child(bar)
                .children(details)
                .into_any_element(),
        )
    }

    /// Inline decisions right above the input field: open proposals, tool approvals / questions
    /// from any auto-spawned bot in this project, open item decisions, halted missions, and
    /// conflict or undecided landings.
    fn render_inline_decisions(
        &self,
        workbench: &Workbench,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let l = cx.language();
        let mut cards: Vec<AnyElement> = Vec::new();

        for proposal in &workbench.proposals {
            let in_proj = workbench
                .session(proposal.session)
                .is_none_or(|s| !s.archived)
                && (proposal.space.project == Some(self.project)
                    || workbench.session(proposal.session).and_then(|s| s.project)
                        == Some(self.project));
            if in_proj && let Some(card) = self.proposals.get(&proposal.id) {
                cards.push(card.clone().into_any_element());
            }
        }

        // Open inquiries or failed / cannot-start / unresponsive sessions in this project.
        let now = self.desk.read(cx).now();
        let mut is_first_inquiry = true;
        for session in project_sessions(self.project, workbench) {
            if workbench.landed_mission(session.id).is_some() {
                continue;
            }
            let inquiry = self
                .desk
                .read(cx)
                .close_look(session.id)
                .and_then(|closeup| closeup.read(cx).live().inquiries.first().cloned());
            if let Some(inquiry) = inquiry {
                let mut card =
                    asking::card(&self.desk, session.id, &inquiry, Shown::InPlace, window, cx)
                        .asker(
                            session.portrait.or_else(|| {
                                workbench
                                    .mission_of(session.id)
                                    .and_then(|m| m.member(session.id))
                                    .map(|m| m.portrait)
                            }),
                            Called::session(session, workbench, l),
                            None,
                        );
                if is_first_inquiry {
                    card = card.numbered();
                    is_first_inquiry = false;
                }
                cards.push(card.into_any_element());
            } else if session.state.needs_user(now)
                && let Some(card) = entries::dialog(&self.desk, session.id, window, cx)
            {
                cards.push(card.into_any_element());
            }
        }

        // Open item decisions in this project.
        for item in &workbench.items {
            if item.owner.project == Some(self.project)
                && matches!(item.state(), ItemState::NeedsYou(_))
                && let Some(card) = entries::decision(&self.desk, item, Shown::InList, window, cx)
            {
                cards.push(card.into_any_element());
            }
        }

        // Halted missions (including conflict Standstill::Hurdle) in this project.
        for mission in &workbench.missions {
            if mission.space.project == Some(self.project)
                && let Some(card) = entries::mission(&self.desk, mission.id, Shown::InList, cx)
            {
                cards.push(card.into_any_element());
            }
        }

        // Unmerged or conflict landings in this project (completed Fate::Merged landings render as
        // clean feed notices above and never block the user here).
        for session in project_sessions(self.project, workbench) {
            let Some(landing_state) = &session.landing else {
                continue;
            };
            let is_completed = matches!(
                landing_state.state,
                LandingState::Decided(Fate::Merged | Fate::Discarded)
            );
            let needs_decision =
                !is_completed && (session.is_undecided() || landing_state.hurdle.is_some());
            if needs_decision && let Some(mut card) = landing::changes(&self.desk, session.id, cx) {
                if let Some(hurdle) = &landing_state.hurdle {
                    card = card.detail(joined([l.hurdle(hurdle), l.extent(&landing_state.extent)]));
                }
                cards.push(card.into_any_element());
            }
        }

        cards
    }

    fn render_input_bar(
        &self,
        workbench: &Workbench,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let l = cx.language();
        let is_empty = self.words.read(cx).is_empty(cx);
        let any_running = workbench
            .missions
            .iter()
            .any(|m| m.space.project == Some(self.project) && m.is_at_work())
            || project_sessions(self.project, workbench)
                .into_iter()
                .any(|s| s.state.is_running());

        let add = icon_button("add", Icon::Add.regular(), l.add_files()).on_click(cx.listener(
            |this, _, window, cx| {
                this.words
                    .update(cx, |words, cx| words.add_files(window, cx));
            },
        ));
        let this_wish = cx.weak_entity();
        let mode = task_mode_choice(
            self.wish,
            move |wish, _, cx| {
                this_wish
                    .update(cx, |room, cx| {
                        room.wish = wish;
                        room.keep_draft(cx);
                    })
                    .ok();
            },
            cx,
        );
        let stop = any_running.then(|| {
            let stop_btn = match is_empty {
                true => main_icon_button("stop", Icon::Stop.filled(), l.stop_with_escape()),
                false => icon_button("stop", Icon::Stop.filled(), l.stop_with_escape()),
            };
            circle(stop_btn)
                .accessibility_label(l.stop_the_turn())
                .on_click(cx.listener(|this, _, _, cx| this.stop_running(cx)))
        });
        let send = (!is_empty || !any_running).then(|| {
            circle(main_icon_button("send", Icon::Send.filled(), l.send()))
                .accessibility_label(l.send())
                .disabled(is_empty)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.words.update(cx, |words, cx| words.go(false, cx));
                }))
        });

        let pictures = WordsField::pictures(&self.words, cx).map(|p| p.px(pt(13.)).pt(pt(12.)));
        let field = div().px(pt(5.)).pt(pt(5.)).child(
            WordsField::text(&self.words, cx)
                .appearance(false)
                .aria_label(l.what_to_say())
                .reading(),
        );
        let foot = div()
            .h_flex()
            .flex_wrap()
            .justify_between()
            .gap(pt(6.))
            .px(pt(7.))
            .pt(pt(3.))
            .pb(pt(7.))
            .child(div().h_flex().gap(pt(4.)).child(add).child(mode))
            .child(div().h_flex().gap(pt(6.)).children(stop).children(send));

        div()
            .v_flex()
            .overflow_hidden()
            .field_card(cx)
            .children(pictures)
            .child(field)
            .child(foot)
    }
}

impl Focusable for RoomView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.words.focus_handle(cx)
    }
}

impl Render for RoomView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let workbench = self.desk.read(cx).workbench().clone();
        let Some(project) = workbench.project(self.project).cloned() else {
            return div().into_any_element();
        };
        let l = cx.language();
        let p = cx.palette();

        self.watch_project_sessions(&workbench, cx);
        self.sync_proposals(&workbench, window, cx);
        self.update_invitation(&project.name, window, cx);

        let own_duties = self
            .desk
            .read(cx)
            .part::<MissionSettings>(MissionSettings::NAME)
            .duties;
        let project_missions: Vec<&Mission> = workbench
            .missions
            .iter()
            .filter(|m| m.space.project == Some(self.project))
            .collect();

        let (feed, roles, steps) = self.collect_feed_and_spectator(&workbench, l, cx);
        let spectator = self.render_spectator_card(
            &roles,
            &steps,
            &project_missions,
            &own_duties,
            &workbench,
            cx,
        );
        let distance_from_end = self.scroll.max_offset().y + self.scroll.offset().y;
        let at_end = distance_from_end <= px(28.);
        let no_selection = !TextSelection::has_selection(window, cx);
        if self.spectating && steps.len() != self.spectator_step_count {
            let spectator_at_end = self.spectator_step_count == 0
                || self.spectator_scroll.max_offset().y + self.spectator_scroll.offset().y
                    <= px(28.);
            self.spectator_step_count = steps.len();
            if spectator_at_end && no_selection {
                self.spectator_scroll.scroll_to_bottom();
            }
        }
        let sig = feed_tail_signature(&feed, spectator.is_some(), self.spectating);
        if sig != self.feed_signature {
            let is_first = self.feed_signature.0 == 0
                && self.feed_signature.1.is_none()
                && !self.feed_signature.3;
            self.feed_signature = sig;
            if (is_first || at_end) && no_selection {
                self.scroll.scroll_to_bottom();
            }
        }
        let decisions = self.render_inline_decisions(&workbench, window, cx);

        let mut rendered_feed: Vec<AnyElement> = Vec::with_capacity(feed.len() + 1);
        for item in feed {
            match item {
                FeedItem::User { key, words, .. } => {
                    rendered_feed.push(self.render_user_item(&key, &words, &workbench, cx));
                }
                FeedItem::Reply(reply) => {
                    rendered_feed.push(self.render_reply_item(&reply, &workbench, cx));
                }
                FeedItem::Merged {
                    key,
                    session,
                    branch,
                    commit,
                    extent,
                    ..
                } => {
                    rendered_feed.push(self.render_merged_item(
                        &key,
                        session,
                        &branch,
                        commit.as_deref(),
                        &extent,
                        cx,
                    ));
                }
            }
        }
        if let Some(spectator) = spectator {
            rendered_feed.push(spectator);
        }

        let is_empty_room = rendered_feed.is_empty() && decisions.is_empty();
        let main_area = if is_empty_room {
            empty_state(
                l.empty_project_room(&project.name),
                l.empty_project_room_about(),
                cx,
            )
            .flex_1()
            .into_any_element()
        } else {
            div()
                .id("room-feed")
                .v_flex()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .px(pt(16.))
                .py(pt(12.))
                .gap(pt(4.))
                .children(rendered_feed)
                .into_any_element()
        };

        let decision_stack = (!decisions.is_empty()).then(|| {
            let max_h = (window.viewport_size().height - px(220.)).max(px(180.));
            div()
                .id("room-decisions")
                .v_flex()
                .max_h(max_h)
                .overflow_y_scroll()
                .gap(pt(8.))
                .pb(pt(8.))
                .children(decisions)
        });

        div()
            .id("project-room")
            .role(Role::Region)
            .aria_label(project.name.clone())
            .test_support()
            .key_context(KEYS)
            .on_action(cx.listener(|this, answer, _, cx| this.give_answer(answer, cx)))
            .track_focus(&self.focus)
            .v_flex()
            .size_full()
            .text_color(p.ink)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    this.stop_running(cx);
                }
            }))
            .drag_over::<ExternalPaths>(|over, _, _, cx| over.bg(cx.palette().quiet))
            .on_drop(cx.listener(|this, files: &ExternalPaths, window, cx| {
                this.words
                    .update(cx, |words, cx| words.add(Thing::files(files), window, cx));
            }))
            .child(main_area)
            .child(
                div()
                    .flex_none()
                    .px(pt(12.))
                    .pb(pt(12.))
                    .children(decision_stack)
                    .child(self.render_input_bar(&workbench, cx)),
            )
            .into_any_element()
    }
}

fn belongs_to_project(session: &Session, project: ProjectId) -> bool {
    match session.role {
        SessionRole::Home(space) => space.project == Some(project),
        _ => {
            session.project == Some(project)
                || session.space().and_then(|sp| sp.project) == Some(project)
        }
    }
}

/// All non-archived sessions working in or belonging to `project`, in creation/workbench order.
pub(crate) fn project_sessions(project: ProjectId, workbench: &Workbench) -> Vec<&Session> {
    workbench
        .sessions
        .iter()
        .filter(|s| !s.archived && belongs_to_project(s, project))
        .collect()
}

/// Whether the user may archive, unarchive, or delete `session` outside of an active mission.
pub(crate) fn can_manage_session(session: &Session, workbench: &Workbench) -> bool {
    workbench
        .mission_of(session.id)
        .is_none_or(Mission::is_over)
        && workbench.mission_led_from(session).is_none()
        && workbench.landed_mission(session.id).is_none()
}

/// Archived sessions belonging to `project` that are not part of an ongoing or landed mission.
pub(crate) fn archived_project_sessions(
    project: ProjectId,
    workbench: &Workbench,
) -> Vec<&Session> {
    workbench
        .sessions
        .iter()
        .filter(|s| {
            s.archived
                && belongs_to_project(s, project)
                && workbench.mission_of(s.id).is_none_or(Mission::is_over)
                && workbench.landed_mission(s.id).is_none()
        })
        .collect()
}

/// Active auto-spawned bots and sessions currently working or asking in `project`.
pub(crate) fn active_project_roles(
    project: ProjectId,
    workbench: &Workbench,
    now: Timestamp,
) -> Vec<&Session> {
    let mut roles: BTreeMap<SessionId, &Session> = BTreeMap::new();
    for session in project_sessions(project, workbench) {
        if workbench.landed_mission(session.id).is_none()
            && (session.state.is_running() || session.state.needs_user(now))
        {
            roles.insert(session.id, session);
        }
    }
    for mission in workbench
        .missions
        .iter()
        .filter(|m| m.space.project == Some(project) && !m.is_over())
    {
        for member in &mission.members {
            let is_replaced = mission
                .members
                .iter()
                .any(|other| other.takes_over == Some(member.session));
            if !is_replaced && let Some(session) = workbench.session(member.session) {
                roles.insert(session.id, session);
            }
        }
    }
    roles.into_values().collect()
}

/// Aggregate status `Sign` of a project for the sidebar and room header.
pub(crate) fn project_sign(
    project: ProjectId,
    workbench: &Workbench,
    now: Timestamp,
    l: Language,
) -> Option<Sign> {
    let mut best: Option<Sign> = None;
    let rank = |sign: Sign| match sign {
        Sign::NeedsYou => 4,
        Sign::Failed => 3,
        Sign::AtWork => 2,
        Sign::Waiting => 1,
        Sign::Done | Sign::Planned | Sign::Stopped | Sign::Unknown => 0,
    };
    let mut consider = |candidate: Option<Sign>| {
        if let Some(c) = candidate
            && best.is_none_or(|b| rank(c) > rank(b))
        {
            best = Some(c);
        }
    };
    for session in project_sessions(project, workbench) {
        consider(Sign::of(Presence::of(&session.state, now)));
        if session.is_undecided()
            || session
                .landing
                .as_ref()
                .is_some_and(|ld| ld.hurdle.is_some())
        {
            consider(Some(Sign::NeedsYou));
        }
    }
    for mission in workbench
        .missions
        .iter()
        .filter(|m| m.space.project == Some(project) && !m.is_over())
    {
        consider(Some(MissionStands::of(mission, workbench, l).sign));
    }
    for proposal in &workbench.proposals {
        if proposal.space.project == Some(project)
            && workbench
                .session(proposal.session)
                .is_none_or(|s| !s.archived)
        {
            consider(Some(Sign::NeedsYou));
        }
    }
    for item in &workbench.items {
        if item.owner.project == Some(project) && matches!(item.state(), ItemState::NeedsYou(_)) {
            consider(Some(Sign::NeedsYou));
        }
    }
    best
}

fn feed_tail_signature(
    feed: &[FeedItem],
    has_spectator: bool,
    spectating: bool,
) -> (usize, Option<String>, usize, bool, bool) {
    let (last_key, last_len) = match feed.last() {
        Some(FeedItem::User { key, words, .. }) => (Some(key.clone()), words.text.len()),
        Some(FeedItem::Reply(reply)) => (Some(reply.key.clone()), reply.text.len()),
        Some(FeedItem::Merged { key, commit, .. }) => {
            (Some(key.clone()), commit.as_ref().map_or(0, String::len))
        }
        None => (None, 0),
    };
    (feed.len(), last_key, last_len, has_spectator, spectating)
}

fn is_front_stage(session: &Session, workbench: &Workbench) -> bool {
    match session.role {
        SessionRole::Direct | SessionRole::Home(_) => true,
        SessionRole::Run { .. } => false,
        SessionRole::Worker { .. } => workbench
            .mission_of(session.id)
            .and_then(|m| m.member(session.id))
            .is_some_and(|member| member.duty == Duty::Lead),
    }
}

fn truncate_line(line: &str, max_chars: usize) -> String {
    let trimmed = line.trim();
    let count = trimmed.chars().count();
    if count <= max_chars {
        trimmed.to_owned()
    } else {
        let prefix: String = trimmed.chars().take(max_chars).collect();
        format!("{prefix}…")
    }
}

fn summarize_act(act: &Act, workbench: &Workbench, l: Language) -> Option<String> {
    match act {
        Act::Began(id) => workbench
            .mission(*id)
            .map(|m| l.mission(m, workbench).to_string()),
        Act::Created(id) => workbench.item(*id).map(|it| it.title.clone()),
        _ => None,
    }
}
