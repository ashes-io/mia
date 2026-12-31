//! Unified Project Room view: renders a trusted project's `ProjectRoom` projection, answers
//! inline decisions, and dispatches tasks with a chosen collaboration work mode.

use std::collections::{HashMap, HashSet};

use gpui_kit::{
    base::{self, SelectableText, TextSelection},
    component::{
        Disableable as _, StyledExt as _, button::ButtonVariants as _, text::TextViewState,
    },
    prelude::*,
    *,
};
use jiff::tz::TimeZone;
use mia_domain::{
    CustomDuty, MissionCommand, MissionId, MissionSettings, Presence, ProjectCommand, ProjectId,
    SessionCommand, SessionId, WishedMission, Words, Workbench,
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
    mission::{ProposalCard, task_mode_choice},
    portrait, pt, radius,
    room::{
        FeedItem, FeedTailSignature, ProjectRoom, ReplyItem, RoomDecision, RoomThread,
        ThreadTarget, role_portrait, session_in_thread,
    },
    sign, small_button, spoken,
    team::duty_tag,
    window::{
        desk::{Desk, Shown},
        entries, landing,
        pane::Content,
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
    thread: Option<ThreadTarget>,
    spectating: bool,
    watched: HashMap<SessionId, Subscription>,
    prose_cache: HashMap<String, (String, Entity<TextViewState>)>,
    proposals: HashMap<MissionId, Entity<ProposalCard>>,
    feed_signature: FeedTailSignature,
    spectator_step_count: usize,
    scroll: ScrollHandle,
    spectator_scroll: ScrollHandle,
    focus: FocusHandle,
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
        let (desk_mentions, of_files) = (desk.clone(), desk.clone());
        let words = cx.new(|cx| {
            let mut field = WordsField::new(LINES, draft, &album, window, cx);
            field.set_files(move |cx| Desk::list_files(&of_files, Some(project), None, cx));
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
            thread: None,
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

    fn session_in_scope(&self, session: &mia_domain::Session, workbench: &Workbench) -> bool {
        match self.thread {
            None => true,
            Some(target) => session_in_thread(session, target, workbench),
        }
    }

    fn target_session(&self, workbench: &Workbench) -> Option<SessionId> {
        match self.thread? {
            ThreadTarget::Session(sid) => workbench.session(sid).map(|s| s.id),
            ThreadTarget::Mission(mid) => workbench
                .mission(mid)
                .and_then(|m| workbench.mission_owner_session(m))
                .map(|s| s.id),
        }
    }

    /// Any open text question in this project (or active thread) waiting for a typed answer.
    fn open_text_question(&self, cx: &App) -> Option<(SessionId, asking::Asked)> {
        let state = self.desk.read(cx);
        let workbench = state.workbench();
        for session in workbench.project_sessions(self.project) {
            if !self.session_in_scope(session, workbench) {
                continue;
            }
            if let Some(asked) = state.text_question(session.id, cx) {
                return Some((session.id, asked));
            }
        }
        None
    }

    /// First open question (tool approval or decision) in this project (or active thread) for `Alt 1..9`.
    fn first_open_question(&self, cx: &App) -> Option<asking::Asked> {
        let state = self.desk.read(cx);
        let workbench = state.workbench();
        for session in workbench.project_sessions(self.project) {
            if !self.session_in_scope(session, workbench) {
                continue;
            }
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

        let target = {
            let workbench = self.desk.read(cx).workbench();
            self.target_session(workbench)
                .map(|sid| (sid, workbench.can_start_mission(sid)))
        };
        let wish = match target {
            Some((_, can_start)) => can_start.then_some(self.wish).flatten(),
            None => self.wish,
        };
        let words = Words {
            wish,
            ..self.words.read(cx).said(cx)
        };
        if words.is_empty() {
            return;
        }
        let saved_wish = self.wish;
        self.wish = None;
        self.write(Words::default(), window, cx);
        self.scroll.scroll_to_bottom();
        let command: mia_domain::Command = match target {
            Some((session, _)) => SessionCommand::Say {
                session,
                words: words.clone(),
                steer: false,
            }
            .into(),
            None => ProjectCommand::Say {
                project: self.project,
                words: words.clone(),
            }
            .into(),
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
        let thread = self.thread;
        self.desk.update(cx, |desk, cx| {
            let workbench = desk.workbench().clone();
            match thread {
                Some(ThreadTarget::Mission(mid)) => {
                    if workbench.mission(mid).is_some_and(|m| m.is_at_work()) {
                        desk.send(MissionCommand::Stop(mid), cx);
                        return;
                    }
                    for session in workbench.project_sessions(self.project) {
                        if session.state.is_running()
                            && session_in_thread(session, ThreadTarget::Mission(mid), &workbench)
                        {
                            desk.send(SessionCommand::Interrupt(session.id), cx);
                        }
                    }
                }
                Some(ThreadTarget::Session(sid)) => {
                    if workbench
                        .session(sid)
                        .is_some_and(|session| session.state.is_running())
                    {
                        desk.send(SessionCommand::Interrupt(sid), cx);
                        return;
                    }
                    for worker in workbench.workers_of_session(sid) {
                        if worker.state.is_running() {
                            desk.send(SessionCommand::Interrupt(worker.id), cx);
                        }
                    }
                }
                None => {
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
                        let running_sessions: Vec<_> = workbench
                            .project_sessions(self.project)
                            .into_iter()
                            .filter(|s| s.state.is_running())
                            .map(|s| s.id)
                            .collect();
                        for session in running_sessions {
                            desk.send(SessionCommand::Interrupt(session), cx);
                        }
                    }
                }
            }
        });
    }

    /// Watches every session in `self.project` so closeups stay live.
    fn watch_project_sessions(&mut self, workbench: &Workbench, cx: &mut Context<Self>) {
        let ids: HashSet<SessionId> = workbench
            .project_sessions(self.project)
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
            .project_proposals(self.project)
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

    fn render_threads_strip(
        &self,
        threads: &[RoomThread],
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if threads.len() < 2 {
            return None;
        }
        let l = cx.language();
        let p = cx.palette();

        let this_all = cx.weak_entity();
        let all_btn = thread_pill(
            "thread-all".into(),
            l.all_threads().into(),
            self.thread.is_none(),
            None,
            None,
            move |_, _, cx| {
                this_all
                    .update(cx, |this, cx| {
                        this.thread = None;
                        cx.notify();
                    })
                    .ok();
            },
            cx,
        );

        let thread_btns = threads.iter().enumerate().map(|(nth, item)| {
            let target = item.target;
            let selected = self.thread == Some(target);
            let label = item.title.spoken();
            let icon = match (target, item.portrait) {
                (ThreadTarget::Mission(_), _) => Some(
                    Icon::Team
                        .regular()
                        .size(pt(13.))
                        .text_color(p.soft)
                        .into_any_element(),
                ),
                (ThreadTarget::Session(_), Some(pic)) => {
                    Some(portrait(pic, pt(15.)).into_any_element())
                }
                (ThreadTarget::Session(_), None) => None,
            };
            let this = cx.weak_entity();
            let desk = self.desk.clone();
            thread_pill(
                ElementId::named_usize("thread", nth),
                label,
                selected,
                icon,
                item.sign,
                move |event, _, cx| {
                    if event.modifiers().secondary(cx) {
                        let content = match target {
                            ThreadTarget::Session(sid) => Content::Session(sid),
                            ThreadTarget::Mission(mid) => Content::Mission { mission: mid },
                        };
                        desk.update(cx, |desk, cx| desk.open_beside(content, cx));
                    } else {
                        this.update(cx, |this, cx| {
                            this.thread = Some(target);
                            cx.notify();
                        })
                        .ok();
                    }
                },
                cx,
            )
        });

        Some(
            div()
                .id("room-threads")
                .role(Role::Navigation)
                .test_support()
                .h_flex()
                .flex_none()
                .flex_wrap()
                .gap(pt(6.))
                .px(pt(16.))
                .py(pt(8.))
                .border_b_1()
                .border_color(p.line)
                .child(all_btn)
                .children(thread_btns)
                .into_any_element(),
        )
    }

    fn render_user_item(
        &self,
        key: &str,
        session_id: SessionId,
        words: &Words,
        show_thread_chip: bool,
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
        let thread_chip = show_thread_chip
            .then(|| workbench.session(session_id))
            .flatten()
            .map(|session| {
                let title = Called::session(session, workbench, l).spoken();
                let target = workbench
                    .mission_of_session(session_id)
                    .or_else(|| workbench.mission_of(session_id))
                    .map(|m| ThreadTarget::Mission(m.id))
                    .unwrap_or(ThreadTarget::Session(session_id));
                let this = cx.weak_entity();
                let desk = self.desk.clone();
                base::Button::new(ElementId::Name(format!("chip-{key}").into()))
                    .accessibility_label(title.clone())
                    .on_click(move |event, _, cx| {
                        if event.modifiers().secondary(cx) {
                            desk.update(cx, |desk, cx| desk.open_beside(session_id, cx));
                        } else {
                            this.update(cx, |this, cx| {
                                this.thread = Some(target);
                                cx.notify();
                            })
                            .ok();
                        }
                    })
                    .keyboard_ring(cx)
                    .px(pt(7.))
                    .py(pt(1.))
                    .rounded(radius::CONTROL)
                    .bg(p.quiet)
                    .hover(|it| it.bg(p.hover))
                    .label()
                    .text_color(p.faint)
                    .child(title)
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
        let foot = (thread_chip.is_some() || mode_badge.is_some()).then(|| {
            div()
                .h_flex()
                .gap(pt(6.))
                .children(thread_chip)
                .children(mode_badge)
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
            .children(foot)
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
            .map(|s| Called::speaker(s, workbench, l))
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
        room: &ProjectRoom<'_>,
        own_duties: &[CustomDuty],
        workbench: &Workbench,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !room.has_spectator() {
            return None;
        }
        let l = cx.language();
        let p = cx.palette();
        let now = self.desk.read(cx).now();
        let roles = &room.spectator_roles;
        let steps = &room.spectator_steps;
        let headline = room.spectator_headline(l);

        let tiny_portraits = roles
            .iter()
            .filter_map(|s| role_portrait(s, workbench))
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

        let mission_buttons: Vec<AnyElement> = match room.missions.as_slice() {
            [] => Vec::new(),
            [mission] => {
                let desk = self.desk.clone();
                let id = mission.id;
                vec![
                    small_button("open-mission-beside", l.open_mission_beside())
                        .ghost()
                        .icon(Icon::SplitRight.regular())
                        .on_click(move |_, _, cx| {
                            desk.update(cx, |desk, cx| {
                                desk.open_beside(Content::Mission { mission: id }, cx);
                            });
                        })
                        .into_any_element(),
                ]
            }
            many => many
                .iter()
                .map(|mission| {
                    let desk = self.desk.clone();
                    let id = mission.id;
                    let title = l.mission(mission, workbench);
                    small_button(ElementId::Name(format!("open-mission-{id}").into()), title)
                        .ghost()
                        .icon(Icon::SplitRight.regular())
                        .on_click(move |_, _, cx| {
                            desk.update(cx, |desk, cx| {
                                desk.open_beside(Content::Mission { mission: id }, cx);
                            });
                        })
                        .into_any_element()
                })
                .collect(),
        };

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
            .children(mission_buttons)
            .child(toggle_btn);

        let details = self.spectating.then(|| {
            let role_chips = (!roles.is_empty()).then(|| {
                let items = roles.iter().map(|session| {
                    let id = session.id;
                    let desk = self.desk.clone();
                    let called = Called::speaker(session, workbench, l);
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

    fn render_inline_decisions(
        &self,
        decisions: &[RoomDecision<'_>],
        tag_origin: bool,
        workbench: &Workbench,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let l = cx.language();
        let origin_label = |decision: &RoomDecision<'_>| {
            tag_origin
                .then(|| decision.origin_session(workbench))
                .flatten()
                .and_then(|sid| workbench.session(sid))
                .map(|session| Called::session(session, workbench, l).spoken())
        };
        let mut cards = Vec::new();
        for decision in decisions {
            let origin = origin_label(decision);
            match decision {
                RoomDecision::Proposal(id) => {
                    if let Some(card) = self.proposals.get(id) {
                        cards.push(card.clone().into_any_element());
                    }
                }
                RoomDecision::Inquiry {
                    session,
                    inquiry,
                    portrait,
                    asker,
                    numbered,
                } => {
                    let about = origin.filter(|label| *label != asker.spoken());
                    let mut card =
                        asking::card(&self.desk, *session, inquiry, Shown::InPlace, window, cx)
                            .asker(*portrait, asker.clone(), about)
                            .setting(asking::permission(&self.desk, *session, inquiry, cx));
                    if *numbered {
                        card = card.numbered();
                    }
                    cards.push(card.into_any_element());
                }
                RoomDecision::Session(session) => {
                    if let Some(mut card) = entries::dialog(&self.desk, *session, window, cx) {
                        if let Some(label) = origin {
                            card = card.about(label);
                        }
                        cards.push(card.into_any_element());
                    }
                }
                RoomDecision::Item(item) => {
                    if let Some(mut card) =
                        entries::decision(&self.desk, item, Shown::InList, window, cx)
                    {
                        if let Some(label) = origin {
                            card = card.about(label);
                        }
                        cards.push(card.into_any_element());
                    }
                }
                RoomDecision::Mission(mission) => {
                    if let Some(card) = entries::mission(&self.desk, *mission, Shown::InList, cx) {
                        cards.push(card.into_any_element());
                    }
                }
                RoomDecision::Landing { session, detail } => {
                    if let Some(mut card) = landing::changes(&self.desk, *session, cx) {
                        if let Some(label) = origin {
                            card = card.about(label);
                        }
                        if let Some(detail) = detail {
                            card = card.detail(detail.clone());
                        }
                        cards.push(card.into_any_element());
                    }
                }
            }
        }
        cards
    }

    fn render_input_bar(
        &self,
        any_running: bool,
        show_mode: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let l = cx.language();
        let is_empty = self.words.read(cx).is_empty(cx);

        let add = icon_button("add", Icon::Add.regular(), l.add_files()).on_click(cx.listener(
            |this, _, window, cx| {
                this.words
                    .update(cx, |words, cx| words.add_files(window, cx));
            },
        ));
        let mode = show_mode.then(|| {
            let this_wish = cx.weak_entity();
            task_mode_choice(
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
            )
        });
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
            .child(div().h_flex().gap(pt(4.)).child(add).children(mode))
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
        let room = {
            let state = self.desk.read(cx);
            let now = state.now();
            ProjectRoom::with_thread(
                self.project,
                self.thread,
                &workbench,
                |id| state.close_look(id).map(|c| c.read(cx).look()),
                now,
                l,
            )
        };
        if let Some(active) = self.thread
            && !room.threads.iter().any(|t| t.target == active)
        {
            self.thread = None;
        }
        let threads_strip = self.render_threads_strip(&room.threads, cx);
        let show_thread_chip = self.thread.is_none() && room.front_sessions >= 2;
        let tag_decisions = self.thread.is_none() && room.threads.len() >= 2;
        let show_mode = match self.target_session(&workbench) {
            Some(sid) => workbench.can_start_mission(sid),
            None => true,
        };

        let spectator = self.render_spectator_card(&room, &own_duties, &workbench, cx);
        let distance_from_end = self.scroll.max_offset().y + self.scroll.offset().y;
        let at_end = distance_from_end <= px(28.);
        let no_selection = !TextSelection::has_selection(window, cx);
        let step_count = room.spectator_steps.len();
        if self.spectating && step_count != self.spectator_step_count {
            let spectator_at_end = self.spectator_step_count == 0
                || self.spectator_scroll.max_offset().y + self.spectator_scroll.offset().y
                    <= px(28.);
            self.spectator_step_count = step_count;
            if spectator_at_end && no_selection {
                self.spectator_scroll.scroll_to_bottom();
            }
        }
        let sig = room.feed_tail_signature(self.spectating);
        if sig != self.feed_signature {
            let is_first = self.feed_signature.0 == 0
                && self.feed_signature.1.is_none()
                && !self.feed_signature.3;
            self.feed_signature = sig;
            if (is_first || at_end) && no_selection {
                self.scroll.scroll_to_bottom();
            }
        }
        let decisions =
            self.render_inline_decisions(&room.decisions, tag_decisions, &workbench, window, cx);
        let any_running = room.any_running;

        let mut rendered_feed: Vec<AnyElement> = Vec::with_capacity(room.feed.len() + 1);
        for item in &room.feed {
            match item {
                FeedItem::User {
                    key,
                    session,
                    words,
                    ..
                } => {
                    rendered_feed.push(self.render_user_item(
                        key,
                        *session,
                        words,
                        show_thread_chip,
                        &workbench,
                        cx,
                    ));
                }
                FeedItem::Reply(reply) => {
                    rendered_feed.push(self.render_reply_item(reply, &workbench, cx));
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
                        key,
                        *session,
                        branch,
                        commit.as_deref(),
                        extent,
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
            .children(threads_strip)
            .child(main_area)
            .child(
                div()
                    .flex_none()
                    .px(pt(12.))
                    .pb(pt(12.))
                    .children(decision_stack)
                    .child(self.render_input_bar(any_running, show_mode, cx)),
            )
            .into_any_element()
    }
}

fn thread_pill(
    id: ElementId,
    label: SharedString,
    selected: bool,
    icon: Option<AnyElement>,
    status: Option<Sign>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let p = cx.palette();
    base::Button::new(id)
        .accessibility_label(label.clone())
        .aria_selected(selected)
        .on_click(on_click)
        .keyboard_ring(cx)
        .h_flex()
        .flex_none()
        .max_w(pt(220.))
        .h(pt(26.))
        .px(pt(8.))
        .gap(pt(6.))
        .rounded(radius::CONTROL)
        .second()
        .map(|btn| match selected {
            true => btn.bg(p.card).text_color(p.ink).font_weight(STRONG),
            false => btn
                .bg(p.quiet)
                .text_color(p.soft)
                .hover(|it| it.bg(p.hover)),
        })
        .children(icon)
        .child(div().min_w_0().truncate().child(label))
        .children(status.map(|st| sign(st, pt(11.), cx)))
        .into_any_element()
}
