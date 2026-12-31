//! A walk through the changes of one session: its files, and one of them line by line.

use std::collections::HashSet;

use gpui_kit::{
    base::{Tree, TreeEntry, TreeEntryState, TreeEvent, TreeState},
    component::{StyledExt as _, scroll::ScrollableElement as _},
    prelude::*,
    *,
};
use mia_domain::{
    self as domain, ChangeKind, ChangedFile, Content, Fate, Hurdle, LandingState, Refused,
    SessionId, Snapshot, Standing, Worktree,
};

use super::{
    comments::Writing,
    files::{self, Files},
    landing::{Doing, Form},
    lines::Lines,
    notes::Notes,
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Icon, Language, Measures as _, Palette, STRONG,
    TextSize as _, empty_state, height, icon_button, line_counts,
    link::open_link,
    pt, radius, spoken,
    terminal::FindText,
    theme::focus_ring,
    window::{
        desk::{Desk, Steps},
        words::joined,
    },
};

actions!(
    review,
    [
        /// Marks the file as seen, or as not seen, and goes on.
        See,
        /// Moves the keyboard from the files to the lines.
        Read,
        /// Writes about the selected lines.
        Comment,
    ]
);

/// Among the lines, but not where a comment is written between them.
const LINES: &str = "(Review > Diff) && !Input";

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("space", See, Some("Review > Tree")),
        KeyBinding::new("space", See, Some(LINES)),
        KeyBinding::new("enter", Read, Some("Review > Tree")),
        KeyBinding::new("c", Comment, Some(LINES)),
    ]);
}

/// From this width on the files stand beside the lines instead of above them.
const WIDE: f32 = 720.;
const FILES_WIDTH: Rems = pt(260.);

pub struct Review {
    pub(super) desk: Entity<Desk>,
    pub(super) session: SessionId,
    following: Option<Task<()>>,
    /// `None` until mia has looked for the first time.
    known: Option<Result<domain::Review, Refused>>,
    pub(super) files: Files,
    /// How many of the files the user has seen as they are now.
    seen: usize,
    tree: Entity<TreeState>,
    /// The folders whose files the user does not want to see.
    folded: HashSet<SharedString>,
    pub(super) tree_hidden: bool,
    pub(super) notes: Notes,
    pub(super) lines: Lines,
    pub(super) writing: Option<Writing>,
    pub(super) form: Option<Form>,
    pub(super) doing: Doing,
    /// The room there is.
    size: Size<Pixels>,
}

impl Review {
    pub fn new(session: SessionId, desk: &Entity<Desk>, cx: &mut Context<Self>) -> Self {
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        cx.observe_global::<Language>(|this, cx| {
            this.list(cx);
            cx.notify();
        })
        .detach();
        cx.subscribe(desk, |this, _, Steps(steps), cx| {
            if this.following.is_some() {
                this.step(*steps, cx);
            }
        })
        .detach();
        let tree = cx.new(|cx| TreeState::new(cx));
        cx.observe(&tree, |this, tree, cx| {
            let selected = tree.read(cx).selected_item().map(|entry| entry.id.clone());
            if let Some(file) = selected.and_then(|id| this.files.get(&id).cloned()) {
                this.read(file, cx);
            }
            cx.notify();
        })
        .detach();
        cx.subscribe(&tree, |this, _, event, _| match event {
            TreeEvent::Expanded(folder) => drop(this.folded.remove(folder)),
            TreeEvent::Collapsed(folder) => drop(this.folded.insert(folder.clone())),
        })
        .detach();
        Self {
            desk: desk.clone(),
            session,
            following: None,
            known: None,
            files: Files::default(),
            seen: 0,
            tree,
            folded: HashSet::new(),
            tree_hidden: false,
            notes: Notes::of(session, desk.read(cx)),
            lines: Lines::new(cx),
            writing: None,
            form: None,
            doing: Doing::default(),
            size: Size::default(),
        }
    }

    /// Hears of every change for as long as the user is here.
    pub fn follow(&mut self, is_here: bool, cx: &mut Context<Self>) {
        if is_here && self.lines.is_ready() {
            let session = self.session;
            if let Some(steps) = self
                .desk
                .update(cx, |desk, _| desk.take_pending_step(session))
            {
                self.step(steps, cx);
            }
        }
        if is_here == self.following.is_some() {
            return;
        }
        self.following = is_here.then(|| {
            let this = cx.weak_entity();
            let tell = move |known, cx: &mut App| {
                this.update(cx, |this, cx| this.hear(known, cx)).ok();
            };
            let host = self.desk.read(cx).host().clone();
            host.follow_review(self.session, Box::new(tell), cx)
        });
    }

    fn hear(&mut self, known: Result<domain::Review, Refused>, cx: &mut Context<Self>) {
        let session = self.session;
        let pending = self
            .desk
            .update(cx, |desk, _| desk.take_pending_step(session));
        let files = known.as_ref().map(|it| it.changes.files.as_slice());
        let files = files.unwrap_or_default();
        if files != self.files.all {
            self.files = Files::new(files);
            if let Some(steps) = pending {
                self.lines.enter_from(steps);
            }
            // The user stays with the file they read, for as long as there is something to it.
            let open = self.lines.file().map(files::id);
            let open = open.and_then(|id| self.files.get(&id));
            let initial = || match pending {
                Some(steps) if steps < 0 => self.files.get(self.files.last()?),
                _ => self.files.get(self.files.first()?),
            };
            match open.or_else(initial).cloned() {
                Some(file) => self.read(file, cx),
                None => self.lines.close(cx),
            }
            self.list(cx);
        } else if let Some(steps) = pending {
            self.step(steps, cx);
        }
        self.known = Some(known);
        cx.notify();
    }

    /// Opens the form of a pull request if the user has asked for that elsewhere.
    fn follow_wish(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_known = matches!(self.known, Some(Ok(_)));
        let session = self.session;
        if is_known && (self.desk).update(cx, |desk, _| desk.take_proposal(session)) {
            cx.defer_in(window, Self::propose);
        }
    }

    /// Draws up the tree. The file that is open stays selected.
    pub(super) fn list(&mut self, cx: &mut Context<Self>) {
        let l = cx.language();
        let seen = self.files.all.iter().filter(|it| self.notes.is_seen(it));
        self.seen = seen.count();
        let notes = &self.notes;
        let entries = (self.files).tree(&self.folded, |file| {
            let id = files::id(file);
            let comments = notes
                .comments
                .iter()
                .filter(|it| it.file == id.as_ref())
                .count();
            l.entry(file, notes.is_seen(file), comments)
        });
        let open = self.lines.file().map(files::id);
        self.tree.update(cx, |tree, cx| {
            tree.set_items(entries, cx);
            let selected = open.and_then(|id| tree.index_of(&id));
            tree.set_selected_index(selected, cx);
        });
    }

    /// Selects a file in the tree, which opens it.
    pub(super) fn select(&self, id: &SharedString, cx: &mut Context<Self>) {
        self.tree.update(cx, |tree, cx| {
            tree.reveal_item(id, ScrollStrategy::Nearest, cx);
            tree.set_selected_index(tree.index_of(id), cx);
        });
    }

    /// Goes to the next group of changed lines, or the one before.
    pub(super) fn step(&mut self, steps: isize, cx: &mut Context<Self>) {
        if self.lines.step(steps, cx) {
            return;
        }
        let open = self.lines.file().map(files::id);
        let next = open.and_then(|id| self.files.next(&id, steps).cloned());
        if let Some(next) = next {
            self.lines.enter_from(steps);
            self.select(&next, cx);
        }
    }

    /// What is on screen now.
    pub(super) fn snapshot(&self) -> Option<Snapshot> {
        let review = self.known.as_ref()?.as_ref().ok()?;
        Some(review.changes.snapshot.clone())
    }

    pub(super) fn is_seen(&self) -> bool {
        self.lines.file().is_some_and(|it| self.notes.is_seen(it))
    }

    /// Marks the open file as seen and goes on to the next unseen one, or takes the mark off again.
    pub(super) fn see(&mut self, cx: &mut Context<Self>) {
        let Some(file) = self.lines.file().cloned() else {
            return;
        };
        let seen = !self.notes.is_seen(&file);
        self.notes.see(&file, seen);
        self.notes.keep(self.session, &self.desk, cx);
        self.list(cx);
        let next = seen.then(|| {
            let notes = &self.notes;
            self.files
                .next_unseen(&files::id(&file), |it| notes.is_seen(it))
                .cloned()
        });
        if let Some(Some(next)) = next {
            self.select(&next, cx);
        }
        cx.notify();
    }

    pub(super) fn toggle_tree(&mut self, cx: &mut Context<Self>) {
        self.tree_hidden = !self.tree_hidden;
        self.lines.arrange(self.room_for_lines(cx), cx);
        cx.notify();
    }

    /// Finds room for everything.
    fn arrange(&mut self, size: Size<Pixels>, cx: &mut Context<Self>) {
        if self.size != size {
            self.size = size;
            self.lines.arrange(self.room_for_lines(cx), cx);
            cx.notify();
        }
    }

    pub(super) fn is_wide(&self, cx: &App) -> bool {
        cx.points(self.size.width) >= WIDE
    }

    fn room_for_lines(&self, cx: &App) -> Pixels {
        match self.is_wide(cx) && !self.tree_hidden {
            true => self.size.width - cx.pixels(FILES_WIDTH),
            false => self.size.width,
        }
    }

    fn files_and_lines(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let p = cx.palette();
        let line = p.line;
        let lines = self.open_file(cx).flex_1().min_w_0().min_h_0();
        let both = div().flex_1().min_h_0();
        if self.is_wide(cx) && self.tree_hidden {
            return both.flex().child(lines.h_full()).into_any_element();
        }
        let files = self.files(window, cx).flex_none().border_color(line);
        let both = if self.is_wide(cx) {
            both.flex()
                .child(files.w(FILES_WIDTH).h_full().border_r_1())
                .child(lines.h_full())
        } else {
            // Few files take little room, and many leave most of it to the lines.
            let tree = self.tree.read(cx);
            let row = cx.pixels(height::ROW);
            let most = (self.size.height * 0.35).max(row * 3.);
            let count = (0..100)
                .take_while(|nth| tree.entry(*nth).is_some())
                .count();
            let height = (row * count as f32 + cx.pixels(pt(9.))).min(most);
            both.v_flex()
                .child(files.w_full().h(height).border_b_1())
                .child(lines.w_full())
        };
        both.into_any_element()
    }

    /// Why there is nothing to look at.
    fn nothing(&self, refused: &Refused, cx: &App) -> Div {
        let l = cx.language();
        let workbench = self.desk.read(cx).workbench();
        let session = workbench.session(self.session);
        let landing = session.and_then(|session| session.landing.as_ref());
        let fate = landing.filter(|landing| landing.is_over());
        let (title, hint) = match (refused, fate.map(|landing| landing.state)) {
            (Refused::Landing(Hurdle::Gone), Some(LandingState::Decided(Fate::Merged))) => {
                (l.these_changes_are_merged(), SharedString::default())
            }
            (Refused::Landing(Hurdle::Gone), Some(_)) => {
                (l.these_changes_are_discarded(), SharedString::default())
            }
            (Refused::Landing(Hurdle::Gone), None) => (l.no_changes(), SharedString::default()),
            (Refused::Landing(Hurdle::NoRepository), _) => {
                (l.changes_need_git(), l.why_changes_need_git().into())
            }
            _ => (l.the_changes_cannot_be_shown(), l.refused(refused).into()),
        };
        empty_state(title, hint, cx).size_full()
    }

    /// What the changes are and where they can go.
    fn head(&self, review: &domain::Review, cx: &App) -> impl IntoElement + use<> {
        let l = cx.language();
        let p = cx.palette();
        let workbench = self.desk.read(cx).workbench();
        let session = workbench.session(self.session);
        let worktree = session.and_then(|session| session.worktree.as_ref());
        let extent = review.changes.extent();
        let seen = (self.seen > 0).then(|| l.files_seen(extent.files, self.seen));
        // That there are none is said where the files would be.
        let summary = (extent.files > 0)
            .then(|| joined([Some(l.extent(&extent)), seen].into_iter().flatten()));
        let project = workbench.project_name(session.and_then(|session| session.project));
        let standing = l.where_it_stands(&review.standing, worktree, project);
        let landing = session.and_then(|session| session.landing.as_ref());
        let pull_request = landing.and_then(|landing| landing.pull_request.as_ref());
        let left_out = worktree.map(|it| it.left_out).filter(|count| *count > 0);
        let summary_room = (self.size.height * 0.42).max(cx.pixels(pt(180.)));
        let mission_summary = workbench
            .landed_mission(self.session)
            .and_then(|mission| crate::mission::report(mission, workbench, cx))
            .map(|summary| {
                div()
                    .id("mission-summary")
                    .mt(pt(6.))
                    .max_h(summary_room)
                    .overflow_y_scroll()
                    .child(summary)
            });
        div()
            .v_flex()
            .flex_none()
            .gap(pt(2.))
            .px(pt(14.))
            .py(pt(10.))
            .border_b_1()
            .border_color(p.line)
            .child(
                div()
                    .h_flex()
                    .justify_between()
                    .gap(pt(8.))
                    .child(div().children(summary.map(|it| spoken(it).list().font_weight(STRONG))))
                    .child(self.widen(cx)),
            )
            .children(standing.map(|text| spoken(text).label().text_color(p.soft)))
            .children(pull_request.map(|it| {
                let url = it.url.clone();
                let name = l.open_on_github();
                let open = icon_button("open-pull-request", Icon::Open, name);
                div()
                    .h_flex()
                    .gap(pt(4.))
                    .child(spoken(l.pull_request(it)).label().text_color(p.soft))
                    .child(open.on_click(move |_, _, cx| open_link(&url, cx)))
            }))
            .children(
                left_out.map(|count| spoken(l.files_left_out(count)).label().text_color(p.faint)),
            )
            .children(mission_summary)
    }

    /// Gives the panel all the room, or puts it back to the side.
    fn widen(&self, cx: &App) -> impl IntoElement + use<> {
        let l = cx.language();
        let (icon, name) = match self.desk.read(cx).is_side_wide() {
            true => (Icon::Shrink, l.back_to_the_side()),
            false => (Icon::Enlarge, l.enlarge()),
        };
        let desk = self.desk.clone();
        icon_button("widen-side", icon, name)
            .on_click(move |_, _, cx| desk.update(cx, Desk::toggle_side_width))
    }

    fn files(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + Styled + use<> {
        let l = cx.language();
        let tree = self.tree.read(cx);
        let focus = tree.focus_handle(cx);
        let is_focused = focus.is_focused(window);
        let has_keyboard = is_focused && window.last_input_was_keyboard();
        let scroll = tree.scroll_handle().clone();
        let this = cx.weak_entity();
        let row =
            move |_, entry: &TreeEntry, state: TreeEntryState, _: &mut Window, cx: &mut App| {
                let row = this.read_with(cx, |this, cx| {
                    this.row(entry, state.is_selected(), has_keyboard, cx)
                });
                row.map_or_else(|_| div().into_any_element(), IntoElement::into_any_element)
            };
        div()
            .id("files")
            .role(Role::Group)
            .aria_label(l.files_that_changed())
            .test_support()
            // The tree itself cannot be reached with Tab.
            .when(!is_focused, |files| {
                files.track_focus(&focus.tab_stop(true))
            })
            .relative()
            .p(pt(4.))
            .child(
                Tree::new(&self.tree)
                    .item(row)
                    .list_style(StyleRefinement::default().size_full())
                    .size_full(),
            )
            .vertical_scrollbar(&scroll)
    }

    /// A folder or a file in the tree.
    fn row(&self, entry: &TreeEntry, is_selected: bool, has_keyboard: bool, cx: &App) -> Div {
        let p = cx.palette();
        let file = self.files.get(&entry.item().id);
        let is_seen = file.is_some_and(|file| self.notes.is_seen(file));
        let (icon, color) = match file {
            Some(file) => sign(&file.kind, p),
            None if entry.is_expanded() => (Icon::Down, p.faint),
            None => (Icon::Forward, p.faint),
        };
        let name = match file {
            Some(file) => name(file),
            None => entry.item().label.clone(),
        };
        let comments = file
            .map(|file| {
                let id = files::id(file);
                self.notes
                    .comments
                    .iter()
                    .filter(|it| it.file == id.as_ref())
                    .count()
            })
            .unwrap_or(0);
        let comment_badge = (comments > 0).then(|| {
            div()
                .flex_none()
                .px(pt(5.))
                .rounded(radius::CONTROL)
                .bg(p.quiet)
                .label()
                .tabular()
                .text_color(p.blue.text)
                .child(comments.to_string())
        });
        let counts = file.map(|file| match file.content {
            Content::Text { added, removed } => line_counts((added, removed), cx),
            _ => div(),
        });
        div()
            .h_flex()
            .h(height::ROW)
            .gap(pt(6.))
            .pl(pt(6. + 14. * entry.depth() as f32))
            .pr(pt(8.))
            .rounded(radius::CONTROL)
            .list()
            .text_color(if file.is_none() || is_seen {
                p.faint
            } else {
                p.ink
            })
            .map(|row| match is_selected {
                true => row.bg(p.quiet),
                false => row.hover(|row| row.bg(p.hover)),
            })
            .when(is_selected && has_keyboard, |row| {
                row.shadow(focus_ring(cx))
            })
            .child(icon.regular().flex_none().text_color(color))
            .child(div().flex_1().min_w_0().truncate().child(name))
            .children(comment_badge)
            .children(counts)
            .children(is_seen.then(|| {
                let check = Icon::Done.regular();
                check.flex_none().text_color(p.green.sign)
            }))
    }
}

/// How a file is marked in the tree. The colour never tells more than the sign.
fn sign(kind: &ChangeKind, p: &Palette) -> (Icon, Rgba) {
    match kind {
        ChangeKind::Created => (Icon::Add, p.green.sign),
        ChangeKind::Edited => (Icon::Edited, p.amber.sign),
        ChangeKind::Deleted => (Icon::Remove, p.red.sign),
        ChangeKind::Moved { .. } => (Icon::Arrow, p.faint),
    }
}

/// The name of a file without its folder.
pub(super) fn name(file: &ChangedFile) -> SharedString {
    let name = file.path.file_name().unwrap_or(file.path.as_os_str());
    name.to_string_lossy().into_owned().into()
}

impl Focusable for Review {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.tree.focus_handle(cx)
    }
}

impl Render for Review {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.follow_wish(window, cx);
        let l = cx.language();
        let content = match &self.known {
            None => empty_state(l.looking_at_the_changes(), "", cx)
                .size_full()
                .into_any_element(),
            Some(Err(refused)) => self.nothing(refused, cx).into_any_element(),
            Some(Ok(review)) => {
                let head = self.head(review, cx).into_any_element();
                let is_empty = review.changes.files.is_empty();
                let rest = if is_empty {
                    let title = l.no_changes();
                    let hint = match review.standing {
                        Standing::InPlace { .. } => l.uncommitted_changes_appear_here(),
                        _ => l.changes_appear_here(),
                    };
                    empty_state(title, hint, cx).flex_1().into_any_element()
                } else {
                    self.files_and_lines(window, cx)
                };
                let foot = self.foot(review, cx);
                let content = div().v_flex().size_full();
                let content = content.child(head).child(rest).children(foot);
                content.into_any_element()
            }
        };
        let this = cx.weak_entity();
        let measure = canvas(
            move |bounds, window, cx| {
                let measured = bounds.size;
                window.defer(cx, move |_, cx| {
                    this.update(cx, |this, cx| this.arrange(measured, cx)).ok();
                });
            },
            |_, (), _, _| {},
        );
        div()
            .key_context("Review")
            .relative()
            .size_full()
            .on_action(cx.listener(|this, _: &See, _, cx| this.see(cx)))
            .on_action(cx.listener(|this, _: &Read, window, cx| {
                window.focus(&this.lines.focus_handle(cx), cx);
            }))
            .on_action(cx.listener(|this, _: &Comment, window, cx| this.comment_here(window, cx)))
            .on_action(cx.listener(|this, _: &FindText, window, cx| this.open_find(window, cx)))
            .child(measure.absolute().size_full())
            .child(content)
    }
}

impl Language {
    /// A file in the tree as it is read out: also whether the user has seen it.
    fn entry(self, file: &ChangedFile, is_seen: bool, comments: usize) -> SharedString {
        let what = self.change(&file.kind);
        let words = match file.content {
            Content::Text { added, removed } => {
                self.changed_file(&name(file), what.as_deref(), added, removed)
            }
            _ => [Some(name(file)), what]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(self.between_clauses()),
        };
        let words = match comments > 0 {
            true => self.file_with_comments(comments, &words),
            false => words,
        };
        match is_seen {
            true => self.file_that_is_seen(&words).into(),
            false => words.into(),
        }
    }

    /// Whether the changes fit into the branch they are for, or what they are if they are for none.
    fn where_it_stands(
        self,
        standing: &Standing,
        worktree: Option<&Worktree>,
        project: Option<String>,
    ) -> Option<String> {
        let target = worktree.map(|it| it.target.as_deref().unwrap_or_default());
        Some(match standing {
            Standing::Nothing => self.nothing_new_for(target?),
            Standing::Contained => self.target_has_all_of_it(target?),
            Standing::Clean {
                target_has_moved: false,
            } => self.fits_into(target?),
            Standing::Clean {
                target_has_moved: true,
            } => self.still_fits_into(target?),
            Standing::Conflicts(files) => self.conflicts_with(&self.files(files), target?),
            Standing::NoTarget => self.target_is_missing().into(),
            Standing::InPlace { branch } => {
                let place = joined([project, branch.clone()].into_iter().flatten());
                self.everything_not_committed_in(&place)
            }
        })
    }
}
