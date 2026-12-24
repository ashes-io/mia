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
    Refused, Reviewed, Session, Snapshot, Standing,
};
use mia_models::{Draft, Helper};

use super::{comments, review::Review};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Icon, Language, Measures as _, TextSize as _, button,
    icon_button, main_button, problem_note, pt, spoken, text_field, window::words::joined,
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
    note: Option<SharedString>,
}

#[derive(Clone, Debug, PartialEq)]
enum Goal {
    Merge,
    Commit,
    Propose,
    /// `None` until mia knows what would be lost.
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
        let name = self.session(cx).map(|session| session.title.clone());
        let name = name.unwrap_or_default();
        let is_proposal = goal == Goal::Propose;
        let title = cx.new(|cx| InputState::new(window, cx).default_value(name.clone()));
        let text = cx.new(|cx| {
            let text = TextareaState::new(window, cx).auto_grow(3, 12);
            match is_proposal {
                true => text
                    .placeholder(l.pick("What the change does, and why", "这次改了什么，为什么")),
                false => text.default_value(name),
            }
        });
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
        let l = cx.language();
        let Some(form) = &mut self.form else {
            return;
        };
        form.writing = None;
        let draft = match draft {
            Ok(draft) => draft,
            Err(refused) => {
                form.note = Some(l.refused(&refused).into());
                cx.notify();
                return;
            }
        };
        let text = draft.text.trim();
        if let Some(fallback) = &draft.fallback {
            form.note = Some(l.not_written(&fallback.error.to_string()));
        } else if text.is_empty() {
            form.note = Some(l.no_writer());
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
        if self.is_busy() {
            return;
        }
        let command = Command::Changes {
            worker: self.session,
            deed,
        };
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

    /// Sends all comments as one message, to the worker or to its bot.
    fn send_comments(&mut self, to_bot: bool, cx: &mut Context<Self>) {
        let sent = self.notes.comments.clone();
        let text = comments::message(&sent, cx.language());
        let deed = match to_bot {
            true => Deed::Discuss(text),
            false => Deed::SendBack(text),
        };
        let forget = move |this: &mut Self| this.notes.comments.retain(|it| !sent.contains(it));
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
            .aria_label(l.pick("What becomes of the changes", "怎么处理这些改动"))
            .test_support()
            .v_flex()
            .flex_none()
            .gap(pt(10.))
            .px(pt(14.))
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
        let row = div().flex().flex_wrap().items_center().gap(pt(8.));
        if !self.notes.comments.is_empty() {
            let workbench = self.desk.read(cx).workbench();
            let bot = session.bot().and_then(|bot| workbench.bot(bot));
            let bot = bot.map(|bot| l.bot(bot));
            let row = row
                .child(
                    main_button("send-back", l.send_comments(self.notes.comments.len()))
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
        let open = |goal: Goal| {
            let seen = seen.clone();
            cx.listener(move |this: &mut Self, _: &ClickEvent, window, cx| {
                this.open_form(goal.clone(), seen.clone(), window, cx);
            })
        };
        let first = match &review.standing {
            Standing::Clean { target_has_moved } => {
                let merge = main_button("merge", l.merge_into(&target)).disabled(is_busy);
                // Without a commit to be made there is nothing to write.
                let needs_words = !is_committed || *target_has_moved;
                Some(if needs_words {
                    merge.on_click(open(Goal::Merge))
                } else {
                    let seen = seen.clone();
                    let message = session.title.clone();
                    merge.on_click(cx.listener(move |this, _, _, cx| {
                        let (seen, message) = (seen.clone(), message.clone());
                        this.act(Deed::Merge { seen, message }, |_| {}, cx);
                    }))
                })
            }
            Standing::Conflicts(files) => {
                let text = l.resolve_conflicts(&target, files);
                let resolve = main_button(
                    "resolve",
                    l.pick("Have the worker resolve it", "让 worker 解决冲突"),
                );
                Some(
                    resolve
                        .disabled(is_busy)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.act(Deed::SendBack(text.clone()), |_| {}, cx)
                        })),
                )
            }
            Standing::NoTarget if !is_committed => {
                let commit = main_button("commit", l.pick("Commit", "提交")).disabled(is_busy);
                Some(commit.on_click(open(Goal::Commit)))
            }
            Standing::NoTarget | Standing::Nothing | Standing::Contained => None,
        };
        let proposed = landing.state == LandingState::Decided(Fate::Proposed);
        let pull_request = landing.pull_request.as_ref().filter(|_| proposed);
        let propose = match pull_request {
            None => Some(
                button("propose", l.pick("Open a pull request", "提 PR"))
                    .disabled(is_busy)
                    .on_click(open(Goal::Propose)),
            ),
            Some(it) if landing.extent.snapshot != seen => {
                let (seen, number) = (seen.clone(), it.number);
                let message = session.title.clone();
                let update = button("update", l.update_pull_request(number)).disabled(is_busy);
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
        let more = self.more(&seen, is_committed, landing.state, cx);
        let row = row.children(first).children(propose).child(more);
        Some(row.into_any_element())
    }

    /// What is wanted less often.
    fn more(
        &self,
        seen: &Snapshot,
        is_committed: bool,
        state: LandingState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let l = cx.language();
        let this = cx.weak_entity();
        let seen = seen.clone();
        let is_open = !matches!(state, LandingState::Decided(_));
        let menu = icon_button("more", Icon::More, l.pick("More", "更多"));
        menu.disabled(self.is_busy()).dropdown_menu_with_anchor(
            Anchor::BottomRight,
            move |menu, _, cx| {
                let l = cx.language();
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
                    PopupMenuItem::new(l.pick("Not yet", "先放着")).on_click(move |_, _, cx| {
                        this.update(cx, |this, cx| this.act(Deed::PutOff, |_| {}, cx))
                            .ok();
                    })
                };
                let menu = menu.min_w(cx.pixels(pt(140.)));
                let menu = match is_committed {
                    true => menu,
                    false => menu.item(item(l.pick("Commit only", "只提交"), Goal::Commit)),
                };
                let menu = if is_open { menu.item(later) } else { menu };
                menu.item(item(l.pick("Discard…", "丢弃…"), Goal::Discard(None)))
            },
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
            Goal::Commit => (l.pick("Commit", "提交").into(), None),
            Goal::Propose => (l.open_pull_request_to(&target), None),
            Goal::Discard(loss) => (
                l.pick("Discard", "丢弃").into(),
                Some(match loss {
                    None => l
                        .pick("Looking at what would be lost", "正在查看会失去什么")
                        .into(),
                    Some(loss) => l.what_is_lost(loss),
                }),
            ),
        };
        let has_words = match form.goal {
            Goal::Merge | Goal::Commit => !form.text.read(cx).value().trim().is_empty(),
            Goal::Propose => !form.title.read(cx).value().trim().is_empty(),
            Goal::Discard(ref loss) => loss.is_some(),
        };
        let name = l.pick("Title", "标题");
        let title = (form.goal == Goal::Propose).then(|| text_field(&form.title, name, cx));
        let text = (!matches!(form.goal, Goal::Discard(_))).then(|| {
            let name = match form.goal {
                Goal::Propose => l.pick("Text", "正文"),
                _ => l.pick("Commit message", "提交说明"),
            };
            Textarea::new(&form.text).aria_label(name).bg(p.card).list()
        });
        let write = text.is_some().then(|| {
            let is_writing = form.writing.is_some();
            let label = match is_writing {
                true => l.pick("Being written", "正在写"),
                false => l.pick("Have it written", "代写"),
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
            .children(
                form.note
                    .clone()
                    .map(|note| spoken(note).label().text_color(p.soft)),
            )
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
                        button("back", l.pick("Cancel", "取消"))
                            .on_click(cx.listener(|this, _, _, cx| this.close_form(cx))),
                    ),
            )
            .into_any_element()
    }
}

impl Language {
    fn merge_into(self, target: &str) -> SharedString {
        match self {
            Self::English => format!("Merge into {target}"),
            Self::Chinese => format!("合并到 {target}"),
        }
        .into()
    }

    fn open_pull_request_to(self, target: &str) -> SharedString {
        match self {
            Self::English => format!("Open a pull request to {target}"),
            Self::Chinese => format!("向 {target} 提 PR"),
        }
        .into()
    }

    fn update_pull_request(self, number: u64) -> SharedString {
        match self {
            Self::English => format!("Push it to pull request #{number}"),
            Self::Chinese => format!("推送到 PR #{number}"),
        }
        .into()
    }

    fn send_comments(self, count: usize) -> SharedString {
        match (self, count) {
            (Self::English, 1) => "Send 1 comment to the worker".into(),
            (Self::English, _) => format!("Send {count} comments to the worker").into(),
            (Self::Chinese, _) => format!("把 {count} 条评论发给 worker").into(),
        }
    }

    fn discuss_with(self, bot: &str) -> SharedString {
        match self {
            Self::English => format!("Send to {bot}"),
            Self::Chinese => format!("发给{bot}"),
        }
        .into()
    }

    /// What the worker is told about conflicts.
    fn resolve_conflicts(self, target: &str, files: &[std::path::PathBuf]) -> String {
        let files: Vec<_> = files
            .iter()
            .map(|it| format!("- `{}`", it.display()))
            .collect();
        let files = files.join("\n");
        match self {
            Self::English => format!(
                "`{target}` has moved on, and both it and your branch have changed the same places \
                 in these files:\n\n{files}\n\nMerge `{target}` into your branch, resolve the \
                 conflicts so that both sides keep their meaning, test the result, commit it, and \
                 report again."
            ),
            Self::Chinese => format!(
                "`{target}` 有了新的提交，和你的分支改到了下面这些文件的同一处：\n\n{files}\n\n\
                 请把 `{target}` 合并到你的分支，解决冲突并保留双方的意图，测试通过后提交，再报告一次。"
            ),
        }
    }

    /// What nobody can bring back once the changes are discarded.
    fn what_is_lost(self, loss: &Loss) -> SharedString {
        let count = |count: usize, one: &str, many: &str, chinese: &str| match (self, count) {
            (_, 0) => None,
            (Self::English, 1) => Some(one.to_owned()),
            (Self::English, _) => Some(format!("{count} {many}")),
            (Self::Chinese, _) => Some(format!("{count} {chinese}")),
        };
        let lost = [
            count(
                loss.files.len(),
                "1 file that is not committed",
                "files that are not committed",
                "个没提交的文件",
            ),
            count(
                loss.commits.len(),
                "1 commit that exists only here",
                "commits that exist only here",
                "个只在这里有的提交",
            ),
            count(
                loss.repositories.len(),
                "1 folder with a repository of its own",
                "folders with repositories of their own",
                "个自带仓库的文件夹",
            ),
        ];
        let lost: Vec<_> = lost.into_iter().flatten().collect();
        let lost = lost.join(self.pick(", ", "、"));
        match (self, lost.is_empty()) {
            (_, true) => self
                .pick(
                    "All of it is also somewhere else, so nothing is lost.",
                    "这些内容别处都有，不会失去什么。",
                )
                .into(),
            (Self::English, false) => format!("This is lost for good: {lost}.").into(),
            (Self::Chinese, false) => format!("以下内容将彻底丢失：{lost}。").into(),
        }
    }

    fn not_written(self, error: &str) -> SharedString {
        match self {
            Self::English => format!("Nobody could write it: {error}"),
            Self::Chinese => format!("没能代写：{error}"),
        }
        .into()
    }

    fn no_writer(self) -> SharedString {
        self.pick(
            "Nobody is set up to write this. You can choose who does in the settings, under Helpers.",
            "还没有设置由谁来写。可以在设置的“代写”里选择。",
        )
        .into()
    }

    /// How a pull request is doing.
    pub(super) fn pull_request(self, it: &PullRequest) -> SharedString {
        let state = match it.state {
            PullRequestState::Draft => self.pick("a draft", "草稿"),
            PullRequestState::Open => self.pick("open", "进行中"),
            PullRequestState::Merged => self.pick("merged", "已合并"),
            PullRequestState::Closed => self.pick("closed", "已关闭"),
        };
        let checks = match &it.checks {
            Checks::None => None,
            Checks::Running => Some(self.pick("checks running", "检查进行中").to_owned()),
            Checks::Passing => Some(self.pick("checks passed", "检查通过").to_owned()),
            Checks::Failing(names) => Some(match self {
                Self::English => format!("failed: {}", names.join(", ")),
                Self::Chinese => format!("没通过：{}", names.join("、")),
            }),
        };
        let review = match it.review {
            Reviewed::NotAsked => None,
            Reviewed::Wanted => Some(self.pick("waits for a review", "等待审查")),
            Reviewed::Approved => Some(self.pick("approved", "已批准")),
            Reviewed::ChangesRequested => Some(self.pick("changes requested", "要求修改")),
        };
        let state = match self {
            Self::English => format!("Pull request #{}: {state}", it.number),
            Self::Chinese => format!("PR #{}：{state}", it.number),
        };
        let parts = [Some(state), checks, review.map(str::to_owned)];
        joined(parts.into_iter().flatten()).into()
    }
}
