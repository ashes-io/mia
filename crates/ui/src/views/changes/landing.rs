//! What the user can do with the changes they have looked through. Every button says what happens,
//! and what there is to write can be written by a helper first.

use gpui_kit::{
    component::{
        Disableable as _, StyledExt as _,
        input::{InputState, Textarea, TextareaState},
        menu::{DropdownMenu as _, PopupMenuItem},
    },
    prelude::*,
    *,
};
use mia_domain::{
    self as domain, Checks, Command, Deed, Fate, LandingState, Loss, PullRequest, PullRequestState,
    Refused, Reviewed, Session, SessionCommand, Snapshot, Standing,
};
use mia_models::{Draft, Helper};

use super::{comments, review::Review};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Icon, Language, Measures as _, TextSize as _, button,
    hint, icon_button, main_button, problem_note, pt, spoken, text_field, window::words::joined,
};

/// What the user is about to do with the changes, and what goes with it.
pub struct Form {
    goal: Goal,
    /// What they have looked at. If it is something else by the time they are done, nothing
    /// happens.
    seen: Snapshot,
    /// The title of a pull request.
    title: Entity<InputState>,
    /// The message of a commit, or the text of a pull request.
    text: Entity<TextareaState>,
    writing: Option<Task<()>>,
    /// Why the helper has written nothing.
    note: Option<Note>,
}

enum Note {
    Refused(Refused),
    Failed(String),
    NoWriter,
}

#[derive(Clone, Debug, PartialEq)]
enum Goal {
    Merge,
    Commit,
    Propose,
    /// `None` until Mia knows what would be lost.
    Discard(Option<Loss>),
}

/// Something that is being done with the changes, or why it was not done.
#[derive(Default)]
pub enum Doing {
    #[default]
    Nothing,
    Something {
        _task: Task<()>,
    },
    Failed(Refused),
}

impl Review {
    fn session<'a>(&self, cx: &'a App) -> Option<&'a Session> {
        self.desk.read(cx).workbench().session(self.session)
    }

    fn open_form(
        &mut self,
        goal: Goal,
        seen: Snapshot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let l = cx.language();
        let (default_title, default_body, default_commit) = {
            let workbench = self.desk.read(cx).workbench();
            match workbench.landed_mission(self.session) {
                Some(mission) => {
                    let (title, body) = l.mission_draft(mission, workbench);
                    let commit = l.mission_commit_message(mission, workbench);
                    (title, Some(body), commit)
                }
                None => {
                    let name = self
                        .session(cx)
                        .map_or_else(String::new, |session| session.title.clone());
                    (name.clone(), None, name)
                }
            }
        };
        let is_proposal = goal == Goal::Propose;
        let title = cx.new(|cx| InputState::new(window, cx).default_value(default_title));
        let text = cx.new(|cx| {
            let text = TextareaState::new(window, cx).auto_grow(3, 12);
            match (is_proposal, default_body) {
                (true, Some(body)) if !body.is_empty() => text.default_value(body),
                (true, _) => text,
                (false, _) => text.default_value(default_commit),
            }
        });
        if is_proposal {
            hint(&text, |l| l.what_to_write_about_changes(), window, cx);
        }
        match goal {
            Goal::Merge | Goal::Commit => text.update(cx, |text, cx| text.focus(window, cx)),
            Goal::Propose => title.update(cx, |title, cx| title.focus(window, cx)),
            Goal::Discard(_) => {}
        }
        let is_loss_wanted = matches!(goal, Goal::Discard(None));
        self.doing = Doing::Nothing;
        self.form = Some(Form {
            goal,
            seen,
            title,
            text,
            writing: None,
            note: None,
        });
        if is_loss_wanted {
            self.ask_what_is_lost(cx);
        }
        cx.notify();
    }

    pub(super) fn propose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(seen) = self.snapshot() {
            self.open_form(Goal::Propose, seen, window, cx);
        }
    }

    fn close_form(&mut self, cx: &mut Context<Self>) {
        self.form = None;
        self.doing = Doing::Nothing;
        cx.notify();
    }

    fn ask_what_is_lost(&mut self, cx: &mut Context<Self>) {
        let host = self.desk.read(cx).host().clone();
        let loss = host.loss(self.session, cx);
        let asking = cx.spawn(async move |this, cx| {
            let loss = loss.await;
            this.update(cx, |this, cx| {
                match (loss, &mut this.form) {
                    (Ok(loss), Some(form)) => {
                        form.goal = Goal::Discard(Some(loss));
                        this.doing = Doing::Nothing;
                    }
                    (Err(refused), _) => this.doing = Doing::Failed(refused),
                    (Ok(_), None) => {}
                }
                cx.notify();
            })
            .ok();
        });
        self.doing = Doing::Something { _task: asking };
    }

    /// Has a helper write what the open form needs.
    fn have_written(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let host = self.desk.read(cx).host().clone();
        let Some(form) = &mut self.form else {
            return;
        };
        let helper = match form.goal {
            Goal::Propose => Helper::PullRequest,
            _ => Helper::CommitMessage,
        };
        let draft = host.draft_about_changes(self.session, helper, cx);
        form.note = None;
        form.writing = Some(cx.spawn_in(window, async move |this, cx| {
            let draft = draft.await;
            this.update_in(cx, |this, window, cx| this.take_draft(draft, window, cx))
                .ok();
        }));
        cx.notify();
    }

    fn take_draft(
        &mut self,
        draft: Result<Draft, Refused>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(form) = &mut self.form else {
            return;
        };
        form.writing = None;
        let draft = match draft {
            Ok(draft) => draft,
            Err(refused) => {
                form.note = Some(Note::Refused(refused));
                cx.notify();
                return;
            }
        };
        let text = draft.text.trim();
        if let Some(fallback) = &draft.fallback {
            form.note = Some(Note::Failed(fallback.error.to_string()));
        } else if text.is_empty() {
            form.note = Some(Note::NoWriter);
        }
        if !text.is_empty() {
            let (title, rest) = text.split_once('\n').unwrap_or((text, ""));
            let text = match form.goal {
                Goal::Propose => {
                    let title = SharedString::from(title.trim().to_owned());
                    let field = &form.title;
                    field.update(cx, |field, cx| field.set_value(title, window, cx));
                    rest.trim()
                }
                _ => text,
            };
            let text = SharedString::from(text.to_owned());
            form.text
                .update(cx, |field, cx| field.set_value(text, window, cx));
        }
        cx.notify();
    }

    /// Does what the form is about.
    fn submit(&mut self, cx: &mut Context<Self>) {
        let Some(form) = &self.form else {
            return;
        };
        let seen = form.seen.clone();
        let text = form.text.read(cx).value().trim().to_owned();
        let deed = match &form.goal {
            Goal::Merge => Deed::Merge {
                seen,
                message: text,
            },
            Goal::Commit => Deed::Commit {
                seen,
                message: text,
            },
            Goal::Propose => {
                let title = form.title.read(cx).value().trim().to_owned();
                Deed::Propose {
                    seen,
                    message: title.clone(),
                    title,
                    text,
                }
            }
            Goal::Discard(Some(loss)) => Deed::Discard(loss.clone()),
            Goal::Discard(None) => return,
        };
        self.act(deed, |_| {}, cx);
    }

    /// Does something with the changes, and `then` something here if that has worked.
    fn act(&mut self, deed: Deed, then: impl FnOnce(&mut Self) + 'static, cx: &mut Context<Self>) {
        let command = Command::Changes {
            worker: self.session,
            deed,
        };
        self.order(command, then, cx);
    }

    fn order(
        &mut self,
        command: Command,
        then: impl FnOnce(&mut Self) + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.is_busy() {
            return;
        }
        let host = self.desk.read(cx).host().clone();
        let done = host.send(command, cx);
        let doing = cx.spawn(async move |this, cx| {
            let done = done.await;
            this.update(cx, |this, cx| {
                match done {
                    Ok(()) => {
                        this.form = None;
                        this.doing = Doing::Nothing;
                        then(this);
                        this.notes.keep(this.session, &this.desk, cx);
                        this.list(cx);
                    }
                    Err(refused) => this.doing = Doing::Failed(refused),
                }
                cx.notify();
            })
            .ok();
        });
        self.doing = Doing::Something { _task: doing };
        cx.notify();
    }

    /// Sends all comments: by file to a mission's builders (or lead), or as one message to a
    /// worker, to its bot, or to whoever works in the project's own folder.
    fn send_comments(&mut self, to_bot: bool, cx: &mut Context<Self>) {
        let sent = self.notes.comments.clone();
        let l = cx.language();
        let forget = {
            let sent = sent.clone();
            move |this: &mut Self| this.notes.comments.retain(|it| !sent.contains(it))
        };
        if self.session(cx).is_some_and(Session::changes_in_place) {
            let say = SessionCommand::Say {
                session: self.session,
                words: comments::message(&sent, l).into(),
                steer: false,
            };
            return self.order(say.into(), forget, cx);
        }
        let workbench = self.desk.read(cx).workbench();
        let is_mission = workbench.landed_mission(self.session).is_some();
        let deed = match (to_bot, is_mission) {
            (true, _) => Deed::Discuss(comments::message(&sent, l)),
            (false, true) => Deed::Revise(comments::notes(&sent, l)),
            (false, false) => Deed::SendBack(comments::message(&sent, l)),
        };
        self.act(deed, forget, cx);
    }

    /// The lower edge of the panel: what can be done now. `None` if that is nothing.
    pub(super) fn foot(
        &self,
        review: &domain::Review,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let p = cx.palette();
        let session = self.session(cx)?.clone();
        let content = match &self.form {
            Some(form) => self.form(form, &session, cx),
            None => self.choices(review, &session, cx)?,
        };
        let l = cx.language();
        let problem = match &self.doing {
            Doing::Failed(refused) => Some(problem_note(l.refused(refused), cx)),
            _ => None,
        };
        let foot = div()
            .id("landing")
            .role(Role::Group)
            .aria_label(l.what_becomes_of_the_changes())
            .test_support()
            .v_flex()
            .flex_none()
            .gap(pt(10.))
            .px(pt(10.))
            .py(pt(10.))
            .border_t_1()
            .border_color(p.line)
            .children(problem)
            .child(content);
        Some(foot.into_any_element())
    }

    fn is_busy(&self) -> bool {
        matches!(self.doing, Doing::Something { .. })
    }

    fn choices(
        &self,
        review: &domain::Review,
        session: &Session,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let l = cx.language();
        let is_busy = self.is_busy();
        let is_writing_comment = self.writing.is_some();
        let held_back = is_busy || is_writing_comment;
        let row = div().flex().flex_wrap().items_center().gap(pt(6.));
        let workbench = self.desk.read(cx).workbench().clone();
        let landed_mission = workbench.landed_mission(session.id);
        if !self.notes.comments.is_empty() {
            let count = self.notes.comments.len();
            if session.changes_in_place() {
                let who = self.desk.read(cx).who(session, cx);
                let send = main_button("send-back", l.send_comments_to(count, &who));
                let send = send.disabled(is_busy);
                let send = send.on_click(cx.listener(|this, _, _, cx| {
                    this.send_comments(false, cx);
                }));
                return Some(row.child(send).into_any_element());
            }
            let bot = session.bot().and_then(|bot| workbench.bot(bot));
            let bot = bot.map(|bot| l.bot(bot));
            let label = match landed_mission.is_some() {
                true => l.send_comments_to_mission(count),
                false => l.send_comments(count),
            };
            let row = row
                .child(
                    main_button("send-back", label)
                        .disabled(is_busy)
                        .on_click(cx.listener(|this, _, _, cx| this.send_comments(false, cx))),
                )
                .children(bot.map(|bot| {
                    button("discuss", l.discuss_with(&bot))
                        .disabled(is_busy)
                        .on_click(cx.listener(|this, _, _, cx| this.send_comments(true, cx)))
                }));
            return Some(row.into_any_element());
        }
        let landing = session.landing.as_ref()?;
        if session.has_open_job() || landing.is_over() {
            return None;
        }
        let target = session.worktree.as_ref().and_then(|it| it.target.clone());
        let target = target.unwrap_or_default();
        let seen = review.changes.snapshot.clone();
        let is_committed = review.changes.uncommitted.is_empty();
        let default_message = match landed_mission {
            Some(mission) => l.mission_commit_message(mission, &workbench),
            None => session.title.clone(),
        };
        let open = |goal: Goal| {
            let seen = seen.clone();
            cx.listener(move |this: &mut Self, _: &ClickEvent, window, cx| {
                this.open_form(goal.clone(), seen.clone(), window, cx);
            })
        };
        let first =
            match &review.standing {
                Standing::Clean { target_has_moved } => {
                    let merge = main_button("merge", l.merge_into(&target)).disabled(held_back);
                    // Without a commit to be made there is nothing to write.
                    let needs_words = !is_committed || *target_has_moved;
                    Some(if needs_words {
                        merge.on_click(open(Goal::Merge))
                    } else {
                        let seen = seen.clone();
                        let message = default_message.clone();
                        merge.on_click(cx.listener(move |this, _, _, cx| {
                            let (seen, message) = (seen.clone(), message.clone());
                            this.act(Deed::Merge { seen, message }, |_| {}, cx);
                        }))
                    })
                }
                Standing::Conflicts(files) => {
                    let text = l.resolve_conflicts(&target, files);
                    let label = match landed_mission.is_some() {
                        true => l.have_the_mission_resolve_it(),
                        false => l.have_the_worker_resolve_it(),
                    };
                    let resolve = main_button("resolve", label);
                    Some(resolve.disabled(held_back).on_click(cx.listener(
                        move |this, _, _, cx| this.act(Deed::SendBack(text.clone()), |_| {}, cx),
                    )))
                }
                Standing::NoTarget if !is_committed => {
                    let commit = main_button("commit", l.commit_the_changes()).disabled(held_back);
                    Some(commit.on_click(open(Goal::Commit)))
                }
                Standing::NoTarget
                | Standing::Nothing
                | Standing::Contained
                | Standing::InPlace { .. } => None,
            };
        let proposed = landing.state == LandingState::Decided(Fate::Proposed);
        let pull_request = landing.pull_request.as_ref().filter(|_| proposed);
        let propose = match pull_request {
            None => Some(
                button("propose", l.open_a_pull_request())
                    .disabled(held_back)
                    .on_click(open(Goal::Propose)),
            ),
            Some(it) if landing.extent.snapshot != seen => {
                let (seen, number) = (seen.clone(), it.number);
                let message = session.title.clone();
                let update = button("update", l.update_pull_request(&number.to_string()))
                    .disabled(held_back);
                Some(update.on_click(cx.listener(move |this, _, _, cx| {
                    let deed = Deed::Propose {
                        seen: seen.clone(),
                        message: message.clone(),
                        title: message.clone(),
                        text: String::new(),
                    };
                    this.act(deed, |_| {}, cx);
                })))
            }
            Some(_) => None,
        };
        let more = self.more(&seen, is_committed, landing.state, held_back, cx);
        let rest = div()
            .h_flex()
            .items_center()
            .gap(pt(6.))
            .children(propose)
            .child(more);
        let row = row.children(first).child(rest);
        Some(match is_writing_comment {
            true => div()
                .v_flex()
                .gap(pt(6.))
                .child(
                    spoken(l.finish_comment_before_landing())
                        .label()
                        .text_color(cx.palette().soft),
                )
                .child(row)
                .into_any_element(),
            false => row.into_any_element(),
        })
    }

    /// What is wanted less often.
    fn more(
        &self,
        seen: &Snapshot,
        is_committed: bool,
        state: LandingState,
        disabled: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let l = cx.language();
        let this = cx.weak_entity();
        let seen = seen.clone();
        let is_open = !matches!(state, LandingState::Decided(_));
        let menu = icon_button("more", Icon::More, l.more_choices());
        menu.disabled(disabled).dropdown_menu_with_anchor(
            Anchor::BottomRight,
            crate::live_menu(move |menu, l, _, cx| {
                let item = |name: &'static str, goal: Goal| {
                    let (this, seen) = (this.clone(), seen.clone());
                    PopupMenuItem::new(name).on_click(move |_, window, cx| {
                        let (goal, seen) = (goal.clone(), seen.clone());
                        this.update(cx, |this, cx| this.open_form(goal, seen, window, cx))
                            .ok();
                    })
                };
                let later = {
                    let this = this.clone();
                    PopupMenuItem::new(l.put_the_changes_off()).on_click(move |_, _, cx| {
                        this.update(cx, |this, cx| this.act(Deed::PutOff, |_| {}, cx))
                            .ok();
                    })
                };
                let menu = menu.min_w(cx.pixels(pt(140.)));
                let menu = match is_committed {
                    true => menu,
                    false => menu.item(item(l.commit_only(), Goal::Commit)),
                };
                let menu = if is_open { menu.item(later) } else { menu };
                menu.item(item(l.discard_the_changes_and_ask(), Goal::Discard(None)))
            }),
        )
    }

    fn form(&self, form: &Form, session: &Session, cx: &mut Context<Self>) -> AnyElement {
        let l = cx.language();
        let p = cx.palette();
        let is_busy = self.is_busy();
        let target = session.worktree.as_ref().and_then(|it| it.target.clone());
        let target = target.unwrap_or_default();
        let (label, about) = match &form.goal {
            Goal::Merge => (l.merge_into(&target), None),
            Goal::Commit => (l.commit_the_changes().into(), None),
            Goal::Propose => (l.open_pull_request_to(&target), None),
            Goal::Discard(loss) => (
                l.discard_the_changes().into(),
                Some(match loss {
                    None => l.looking_at_what_is_lost().into(),
                    Some(loss) => l.what_is_lost(loss),
                }),
            ),
        };
        let has_words = match form.goal {
            Goal::Merge | Goal::Commit => !form.text.read(cx).value().trim().is_empty(),
            Goal::Propose => !form.title.read(cx).value().trim().is_empty(),
            Goal::Discard(ref loss) => loss.is_some(),
        };
        let name = l.title_of_the_pull_request();
        let title = (form.goal == Goal::Propose).then(|| text_field(&form.title, name, cx));
        let text = (!matches!(form.goal, Goal::Discard(_))).then(|| {
            let name = match form.goal {
                Goal::Propose => l.text_of_the_pull_request(),
                _ => l.commit_message(),
            };
            Textarea::new(&form.text).aria_label(name).bg(p.card).list()
        });
        let write = text.is_some().then(|| {
            let is_writing = form.writing.is_some();
            let label = match is_writing {
                true => l.being_written(),
                false => l.have_it_written(),
            };
            button("draft", label)
                .disabled(is_busy || is_writing)
                .on_click(cx.listener(|this, _, window, cx| this.have_written(window, cx)))
        });
        // To throw work away is never what the view is for.
        let go = match form.goal {
            Goal::Discard(_) => button("go", label),
            _ => main_button("go", label),
        };
        div()
            .v_flex()
            .gap(pt(8.))
            .children(about.map(|about| spoken(about).list().text_color(p.ink)))
            .children(title)
            .children(text)
            .children(form.note.as_ref().map(|note| {
                let words: SharedString = match note {
                    Note::Refused(refused) => l.refused(refused).into(),
                    Note::Failed(error) => l.writer_failed(error).into(),
                    Note::NoWriter => l.no_writer(),
                };
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(pt(8.))
                    .child(spoken(words).label().text_color(p.soft))
            }))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(pt(8.))
                    .child(
                        go.disabled(is_busy || !has_words)
                            .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
                    )
                    .children(write)
                    .child(
                        button("back", l.cancel())
                            .on_click(cx.listener(|this, _, _, cx| this.close_form(cx))),
                    ),
            )
            .into_any_element()
    }
}

impl Language {
    /// What the worker is told about conflicts.
    fn resolve_conflicts(self, target: &str, files: &[std::path::PathBuf]) -> String {
        let files: Vec<_> = files
            .iter()
            .map(|it| format!("- `{}`", it.display()))
            .collect();
        self.please_resolve_conflicts(&files.join("\n"), target)
    }

    /// What nobody can bring back once the changes are discarded.
    fn what_is_lost(self, loss: &Loss) -> String {
        let (files, commits) = (loss.files.len(), loss.commits.len());
        let repositories = loss.repositories.len();
        let lost = [
            (files > 0).then(|| self.files_without_a_commit(files)),
            (commits > 0).then(|| self.commits_only_here(commits)),
            (repositories > 0).then(|| self.folders_with_a_repository(repositories)),
        ];
        let lost: Vec<_> = lost.into_iter().flatten().collect();
        match lost.is_empty() {
            true => self.nothing_is_lost().into(),
            false => self.lost_for_good(&self.row(&lost)),
        }
    }

    fn no_writer(self) -> SharedString {
        self.no_writer_is_chosen().into()
    }

    /// How a pull request is doing.
    pub(super) fn pull_request(self, it: &PullRequest) -> String {
        let state = match it.state {
            PullRequestState::Draft => self.pull_request_is_a_draft(),
            PullRequestState::Open => self.pull_request_is_open(),
            PullRequestState::Merged => self.was_merged(),
            PullRequestState::Closed => self.pull_request_is_closed(),
        };
        let checks = match &it.checks {
            Checks::None => None,
            Checks::Running => Some(self.checks_running().to_owned()),
            Checks::Passing => Some(self.checks_have_passed().to_owned()),
            Checks::Failing(names) => Some(self.checks_failed(&self.row(names))),
        };
        let review = match it.review {
            Reviewed::NotAsked => None,
            Reviewed::Wanted => Some(self.waits_for_a_review()),
            Reviewed::Approved => Some(self.changes_are_approved()),
            Reviewed::ChangesRequested => Some(self.changes_requested()),
        };
        let state = self.pull_request_is(&it.number.to_string(), state);
        let parts = [Some(state), checks, review.map(str::to_owned)];
        joined(parts.into_iter().flatten())
    }
}
