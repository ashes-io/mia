//! The texts and tiered memories of a bot or project: identity, curated memory, role craft,
//! short-term/working notes, topic files, and hybrid search.

use std::{collections::BTreeSet, time::Duration};

use gpui_kit::{
    base,
    component::{
        Sizable as _, StyledExt as _,
        button::ButtonVariants as _,
        input::{Escape, Input, InputEvent, InputState},
    },
    prelude::*,
    *,
};
use mia_domain::{
    BotFile, BotId, MemoryActorScope, MemoryCommand, MemoryFilter, MemoryHit, MemoryId,
    MemoryQuery, MemoryRecord, MemoryScope, MemoryTier, ProjectId, SessionId, Space, Workbench,
};

use super::section;
use crate::{
    ActiveLanguage as _, ActivePalette as _, Icon, KeyboardRing as _, Language, STRONG,
    Surfaces as _, TextSize as _,
    bot::{Files, show_instructions},
    button, form_name, height, hint, icon_button, problem_note, pt, radius, small_button, spoken,
    window::{
        desk::{Desk, Panel as DeskPanel, Spot},
        pane::Content,
        words::joined,
    },
};

/// Debounce delay before issuing hybrid memory search on typing.
const SEARCH_DEBOUNCE: Duration = Duration::from_millis(180);

/// What the Files panel is currently showing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FilesTarget {
    Space {
        space: Space,
        session: Option<SessionId>,
    },
    Project {
        project: ProjectId,
        session: Option<SessionId>,
    },
}

impl FilesTarget {
    fn from_desk(desk: &Desk) -> Option<Self> {
        if let Some(space) = desk.space() {
            return Some(Self::Space {
                space,
                session: desk.current().map(|s| s.id),
            });
        }
        match desk.shown()? {
            Content::Room { project } => Some(Self::Project {
                project,
                session: None,
            }),
            Content::Session(_) | Content::Page(..) => {
                let session = desk.current()?;
                Some(Self::Project {
                    project: session.project?,
                    session: Some(session.id),
                })
            }
            Content::Mission { .. } => None,
        }
    }

    fn space(self) -> Option<Space> {
        match self {
            Self::Space { space, .. } => Some(space),
            Self::Project { .. } => None,
        }
    }

    fn project(self) -> Option<ProjectId> {
        match self {
            Self::Space { space, .. } => space.project,
            Self::Project { project, .. } => Some(project),
        }
    }

    fn session(self) -> Option<SessionId> {
        match self {
            Self::Space { session, .. } | Self::Project { session, .. } => session,
        }
    }
}

/// Those of the bot or project in the active pane, in the side panel.
pub fn open(desk: &Entity<Desk>, _: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        cx.observe(desk, |panel: &mut Panel, desk, cx| {
            let state = desk.read(cx);
            let is_visible = state.page().is_none() && state.side() == Some(DeskPanel::Files);
            let target = FilesTarget::from_desk(state);
            if is_visible
                && let Some((shown, files)) = &panel.shown
                && Some(*shown) == target
            {
                files.update(cx, BotFiles::look);
            }
            cx.notify();
        })
        .detach();
        Panel {
            desk: desk.clone(),
            shown: None,
        }
    })
    .into()
}

struct Panel {
    desk: Entity<Desk>,
    shown: Option<(FilesTarget, Entity<BotFiles>)>,
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let target = FilesTarget::from_desk(self.desk.read(cx));
        self.shown.take_if(|(shown, _)| Some(*shown) != target);
        if let (None, Some(target)) = (&self.shown, target) {
            let files = cx.new(|cx| BotFiles::new_target(target, &self.desk, true, window, cx));
            self.shown = Some((target, files));
        }
        let files = self.shown.as_ref().map(|(_, files)| files.clone());
        div()
            .id("files")
            .test_support()
            .size_full()
            .overflow_y_scroll()
            .px(pt(12.))
            .py(pt(10.))
            .children(files)
    }
}

/// All texts and tiered memories of a bot space or project.
pub struct BotFiles {
    desk: Entity<Desk>,
    target: FilesTarget,
    files: Entity<Files>,
    _changes: Subscription,
    /// Whether this view stands in the active session's side panel rather than on a profile page.
    in_panel: bool,
    /// The bot topics shown in full.
    unfolded_topics: BTreeSet<String>,
    /// The project topics shown in full.
    unfolded_project_topics: BTreeSet<String>,
    role_open: bool,
    short_term_open: bool,
    role_records: Vec<MemoryRecord>,
    short_term_records: Vec<MemoryRecord>,
    listing: Option<Task<()>>,
    search: Entity<InputState>,
    search_hits: Vec<MemoryHit>,
    _search_task: Option<Task<()>>,
}

/// The project space of a bot when it belongs to one, or its projectless space otherwise.
fn profile_space(bot: BotId, workbench: &Workbench) -> Space {
    workbench
        .spaces_of(bot)
        .find(|space| space.project.is_some())
        .unwrap_or_else(|| Space::without_project(bot))
}

impl BotFiles {
    /// Those of a bot on its profile page: its project space when it works in a project, or its
    /// projectless space otherwise.
    pub fn for_profile(
        bot: BotId,
        desk: &Entity<Desk>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let space = profile_space(bot, desk.read(cx).workbench());
        Self::new_target(
            FilesTarget::Space {
                space,
                session: None,
            },
            desk,
            false,
            window,
            cx,
        )
    }

    fn new_target(
        target: FilesTarget,
        desk: &Entity<Desk>,
        in_panel: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let files = match target {
            FilesTarget::Space { space, .. } => desk.update(cx, |desk, cx| desk.files(space, cx)),
            FilesTarget::Project { project, .. } => {
                desk.update(cx, |desk, cx| desk.project_files(project, cx))
            }
        };
        files.update(cx, Files::look);
        let search = cx.new(|cx| InputState::new(window, cx));
        hint(&search, |l| l.search_memory(), window, cx);
        cx.subscribe_in(&search, window, |this, _, event, window, cx| match event {
            InputEvent::Change => this.schedule_search(true, cx),
            InputEvent::PressEnter { .. } => this.schedule_search(false, cx),
            _ => {
                let _ = window;
            }
        })
        .detach();
        let mut view = Self {
            desk: desk.clone(),
            target,
            _changes: cx.observe(&files, |_, _, cx| cx.notify()),
            files,
            in_panel,
            unfolded_topics: BTreeSet::new(),
            unfolded_project_topics: BTreeSet::new(),
            role_open: false,
            short_term_open: false,
            role_records: Vec::new(),
            short_term_records: Vec::new(),
            listing: None,
            search,
            search_hits: Vec::new(),
            _search_task: None,
        };
        view.refresh_records(cx);
        view
    }

    /// Reads them again, because the bot writes them too.
    pub fn look(&mut self, cx: &mut Context<Self>) {
        if !self.in_panel
            && let FilesTarget::Space { space, .. } = self.target
        {
            let wanted = profile_space(space.bot, self.desk.read(cx).workbench());
            if wanted != space {
                return self.rebind_space(wanted, cx);
            }
        }
        match self.target {
            FilesTarget::Space { space, .. } => {
                if self.desk.read(cx).workbench().has_space(space) {
                    self.files.update(cx, Files::look);
                } else {
                    return self.rebind_space(Space::without_project(space.bot), cx);
                }
            }
            FilesTarget::Project { .. } => self.files.update(cx, Files::look),
        }
        self.refresh_records(cx);
    }

    fn refresh_after_mutation(&mut self, cx: &mut Context<Self>) {
        self.listing = None;
        self.look(cx);
        if !self.search.read(cx).value().trim().is_empty() {
            self.schedule_search(false, cx);
        }
    }

    fn rebind_space(&mut self, space: Space, cx: &mut Context<Self>) {
        let files = self.desk.update(cx, |desk, cx| desk.files(space, cx));
        files.update(cx, Files::look);
        self.target = FilesTarget::Space {
            space,
            session: self.target.session(),
        };
        self._changes = cx.observe(&files, |_, _, cx| cx.notify());
        self.files = files;
        self.listing = None;
        self.refresh_records(cx);
        if !self.search.read(cx).value().trim().is_empty() {
            self.schedule_search(false, cx);
        }
        cx.notify();
    }

    fn template_id(&self, workbench: &Workbench) -> Option<String> {
        self.target
            .session()
            .and_then(|sid| workbench.session(sid))
            .and_then(|s| s.template.clone())
            .or_else(|| {
                self.target
                    .space()
                    .and_then(|sp| workbench.bot(sp.bot))
                    .and_then(|bot| bot.template.clone())
            })
    }

    fn role_position_label(&self, workbench: &Workbench, l: Language) -> Option<String> {
        let template_id = self.template_id(workbench)?;
        if let Some(pos) = l.builtin_position(&template_id) {
            return Some(pos.to_owned());
        }
        self.target
            .space()
            .and_then(|sp| workbench.bot(sp.bot))
            .map(|bot| bot.position.trim().to_owned())
            .filter(|pos| !pos.is_empty())
            .or(Some(template_id))
    }

    fn readable_scopes(&self, workbench: &Workbench) -> Vec<MemoryScope> {
        let template_id = self.template_id(workbench);
        let mut actor =
            MemoryActorScope::user(self.target.space(), self.target.project(), template_id);
        if self.in_panel {
            actor.session = self.target.session();
        }
        actor.readable_scopes()
    }

    fn refresh_records(&mut self, cx: &mut Context<Self>) {
        if self.listing.is_some() {
            return;
        }
        let (host, role_scopes, short_term_scopes) = {
            let state = self.desk.read(cx);
            let workbench = state.workbench();
            let template_id = self.template_id(workbench);
            let mut role_scopes = Vec::new();
            if let Some(tid) = template_id {
                if let Some(project) = self.target.project() {
                    role_scopes.push(MemoryScope::Role {
                        template_id: tid.clone(),
                        project: Some(project),
                    });
                }
                role_scopes.push(MemoryScope::Role {
                    template_id: tid,
                    project: None,
                });
            }
            let mut short_term_scopes = Vec::new();
            if self.in_panel
                && let Some(session) = self.target.session()
            {
                short_term_scopes.push(MemoryScope::Session(session));
            }
            if let Some(space) = self.target.space() {
                short_term_scopes.push(MemoryScope::Bot(space));
            }
            if let Some(project) = self.target.project() {
                short_term_scopes.push(MemoryScope::Project(project));
            }
            (state.host().clone(), role_scopes, short_term_scopes)
        };

        let role_task = (!role_scopes.is_empty()).then(|| {
            host.list_memory(
                MemoryFilter {
                    scopes: role_scopes,
                    tier: None,
                    kind: None,
                    topic: None,
                    include_expired: false,
                    limit: 60,
                },
                cx,
            )
        });
        let short_task = (!short_term_scopes.is_empty()).then(|| {
            host.list_memory(
                MemoryFilter {
                    scopes: short_term_scopes,
                    tier: Some(MemoryTier::ShortTerm),
                    kind: None,
                    topic: None,
                    include_expired: false,
                    limit: 60,
                },
                cx,
            )
        });

        self.listing = Some(cx.spawn(async move |this, cx| {
            let roles = match role_task {
                Some(task) => task.await.unwrap_or_default(),
                None => Vec::new(),
            };
            let short = match short_task {
                Some(task) => task.await.unwrap_or_default(),
                None => Vec::new(),
            };
            this.update(cx, |this, cx| {
                this.listing = None;
                this.role_records = roles;
                this.short_term_records = short;
                cx.notify();
            })
            .ok();
        }));
    }

    fn schedule_search(&mut self, debounce: bool, cx: &mut Context<Self>) {
        let query = self.search.read(cx).value().trim().to_owned();
        if query.is_empty() {
            self.search_hits.clear();
            self._search_task = None;
            return cx.notify();
        }
        let (host, scopes) = {
            let state = self.desk.read(cx);
            (
                state.host().clone(),
                self.readable_scopes(state.workbench()),
            )
        };
        let req = MemoryQuery {
            query,
            scopes,
            tier: None,
            kind: None,
            limit: 12,
        };
        self._search_task = Some(cx.spawn(async move |this, cx| {
            if debounce {
                cx.background_executor().timer(SEARCH_DEBOUNCE).await;
            }
            let task = cx.update(|cx| host.search_memory(req, cx));
            let hits = task.await.unwrap_or_default();
            this.update(cx, |this, cx| {
                this._search_task = None;
                this.search_hits = hits;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.search_hits.clear();
        self._search_task = None;
        cx.notify();
    }

    fn pin(&mut self, id: MemoryId, pinned: bool, cx: &mut Context<Self>) {
        let ordered = self.desk.update(cx, |desk, cx| {
            desk.order(MemoryCommand::Pin { id, pinned }, cx)
        });
        cx.spawn(async move |this, cx| {
            if ordered.await {
                this.update(cx, |this, cx| this.refresh_after_mutation(cx))
                    .ok();
            }
        })
        .detach();
    }

    fn promote(&mut self, id: MemoryId, scope: MemoryScope, cx: &mut Context<Self>) {
        let target_scope = match scope {
            MemoryScope::Session(_) => self
                .target
                .space()
                .map(MemoryScope::Bot)
                .or_else(|| self.target.project().map(MemoryScope::Project)),
            _ => None,
        };
        let ordered = self.desk.update(cx, |desk, cx| {
            desk.order(
                MemoryCommand::Promote {
                    id,
                    target_tier: Some(MemoryTier::LongTerm),
                    target_scope,
                    topic: None,
                    kind: None,
                },
                cx,
            )
        });
        cx.spawn(async move |this, cx| {
            if ordered.await {
                this.update(cx, |this, cx| this.refresh_after_mutation(cx))
                    .ok();
            }
        })
        .detach();
    }

    fn jump_to_hit(&mut self, hit: &MemoryHit, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_search(window, cx);
        match (&hit.file, &hit.scope, hit.tier) {
            (_, MemoryScope::Global, _) => {
                self.desk
                    .update(cx, |desk, cx| desk.open_settings(Spot::You, cx));
            }
            (Some(BotFile::Topic(topic)), _, _) => {
                self.unfolded_topics.insert(topic.clone());
            }
            (Some(BotFile::ProjectTopic(topic)), _, _) => {
                self.unfolded_project_topics.insert(topic.clone());
            }
            (None, MemoryScope::Role { .. }, _) => {
                self.role_open = true;
            }
            (Some(BotFile::ShortTermMemory | BotFile::ProjectShortTermMemory), _, _)
            | (None, _, MemoryTier::ShortTerm) => {
                self.short_term_open = true;
            }
            (Some(file), _, _) => {
                self.files.update(cx, |files, cx| files.unfold(file, cx));
            }
            (None, _, MemoryTier::LongTerm) => {}
        }
        cx.notify();
    }

    /// One editable Markdown card (`Identity`, `Memory`, or `Project memory`).
    fn file(
        &self,
        file: &BotFile,
        name: impl Into<SharedString>,
        about: &'static str,
        nothing: &'static str,
        cx: &mut Context<Self>,
    ) -> Div {
        let holds = self.files.read(cx).holds(file, cx);
        let (buttons, text) = self.files.update(cx, |files, cx| {
            (files.buttons(file, cx), files.text(file, cx))
        });
        let is_shown = holds || text.is_none();
        let buttons = div().h_flex().gap(pt(6.)).children(buttons);
        section(name, about, Some(buttons), cx).children(text.map(|text| match is_shown {
            true => sheet(text, cx),
            false => sheet(text, cx).child(spoken(nothing).list().text_color(cx.palette().faint)),
        }))
    }

    /// Search bar at top of the panel when any memory exists or a query is active.
    fn search_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let query = self.search.read(cx).value();
        let has_any = !query.trim().is_empty()
            || self.files.read(cx).has_any_memory(cx)
            || !self.role_records.is_empty()
            || !self.short_term_records.is_empty();
        if !has_any {
            return None;
        }
        let l = cx.language();
        let clear = (!query.is_empty()).then(|| {
            icon_button("clear-memory-search", Icon::Close, l.clear_search())
                .on_click(cx.listener(|this, _, window, cx| this.clear_search(window, cx)))
        });
        Some(
            div()
                .h_flex()
                .gap(pt(6.))
                .on_action(cx.listener(|this, _: &Escape, window, cx| {
                    this.clear_search(window, cx);
                }))
                .child(
                    div().flex_1().min_w_0().child(
                        Input::new(&self.search)
                            .small()
                            .aria_label(l.search_memory()),
                    ),
                )
                .children(clear)
                .into_any_element(),
        )
    }

    /// Ranked search results shown in place of the card stack while searching.
    fn search_results(&self, cx: &mut Context<Self>) -> AnyElement {
        let l = cx.language();
        let p = cx.palette();
        let now = self.desk.read(cx).now();
        if self.search_hits.is_empty() {
            return div()
                .p(pt(12.))
                .card(cx)
                .child(spoken(l.no_memory_matches()).list().text_color(p.faint))
                .into_any_element();
        }
        let mut list = div()
            .id("memory-search-results")
            .test_support()
            .v_flex()
            .card(cx);
        for (nth, hit) in self.search_hits.iter().enumerate() {
            if nth > 0 {
                list = list.child(div().h(pt(1.)).bg(p.line));
            }
            let age = l.elapsed(now.duration_since(hit.updated_at));
            let scope_tag = quiet_pill(l.memory_scope_label(&hit.scope), false, cx);
            let tier_tag = (hit.tier == MemoryTier::ShortTerm && !hit.scope.is_session())
                .then(|| quiet_pill(l.memory_tier_short_term(), false, cx));
            let promo_tag = hit
                .promotion_candidate
                .then(|| quiet_pill(l.memory_promotion_ready(), true, cx));
            let id = hit.id;
            let pinned = hit.pinned;
            let pin_label = if pinned {
                l.unpin_memory()
            } else {
                l.pin_memory()
            };
            let pin_btn = small_button(ElementId::named_usize("hit-pin", nth), pin_label)
                .ghost()
                .on_click(cx.listener(move |this, _, _, cx| this.pin(id, !pinned, cx)));
            let promote_btn = (hit.tier == MemoryTier::ShortTerm).then(|| {
                let scope = hit.scope.clone();
                small_button(
                    ElementId::named_usize("hit-promote", nth),
                    l.promote_memory(),
                )
                .ghost()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.promote(id, scope.clone(), cx);
                }))
            });
            let jump_hit = hit.clone();
            let jump_btn =
                small_button(ElementId::named_usize("hit-jump", nth), l.jump_to_memory())
                    .ghost()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.jump_to_hit(&jump_hit, window, cx);
                    }));
            list = list.child(
                div()
                    .v_flex()
                    .gap(pt(6.))
                    .px(pt(12.))
                    .py(pt(10.))
                    .child(
                        div()
                            .h_flex()
                            .flex_wrap()
                            .gap(pt(6.))
                            .child(scope_tag)
                            .children(tier_tag)
                            .children(promo_tag)
                            .child(div().flex_1())
                            .child(spoken(age).label().text_color(p.faint)),
                    )
                    .child(spoken(hit.snippet.clone()).list().text_color(p.ink))
                    .child(
                        div()
                            .h_flex()
                            .flex_wrap()
                            .gap(pt(4.))
                            .child(pin_btn)
                            .children(promote_btn)
                            .child(jump_btn),
                    ),
            );
        }
        list.into_any_element()
    }

    /// Folded disclosure for structured Role memory records (hidden when empty).
    fn role_memory_section(
        &self,
        workbench: &Workbench,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.role_records.is_empty() {
            return None;
        }
        let l = cx.language();
        let p = cx.palette();
        let now = self.desk.read(cx).now();
        let position = self.role_position_label(workbench, l);
        let title: SharedString =
            joined([l.role_memory().to_owned()].into_iter().chain(position)).into();
        let is_open = self.role_open;
        let caret = if is_open { Icon::Down } else { Icon::Forward };
        let head = base::Button::new("toggle-role-memory")
            .accessibility_label(title.clone())
            .aria_expanded(is_open)
            .keyboard_ring(cx)
            .on_click(cx.listener(|this, _, _, cx| {
                this.role_open = !this.role_open;
                cx.notify();
            }))
            .w_full()
            .justify_start()
            .gap(pt(6.))
            .h(height::SMALL)
            .rounded(radius::CONTROL)
            .child(caret.regular().text_color(p.faint))
            .child(div().list().font_weight(STRONG).truncate().child(title));
        let body = is_open.then(|| {
            let mut rows = div().v_flex().pt(pt(6.));
            for (nth, rec) in self.role_records.iter().enumerate() {
                if nth > 0 {
                    rows = rows.child(div().h(pt(1.)).bg(p.line));
                }
                let id = rec.id;
                let pinned = rec.pinned;
                let pin_label = if pinned {
                    l.unpin_memory()
                } else {
                    l.pin_memory()
                };
                let scope_tag = match &rec.scope {
                    MemoryScope::Role {
                        project: Some(_), ..
                    } => l.memory_scope_project(),
                    _ => l.memory_scope_global(),
                };
                let age = l.elapsed(now.duration_since(rec.updated_at));
                rows = rows.child(
                    div()
                        .v_flex()
                        .gap(pt(4.))
                        .py(pt(8.))
                        .child(
                            div()
                                .h_flex()
                                .gap(pt(6.))
                                .child(quiet_pill(scope_tag, false, cx))
                                .child(div().flex_1())
                                .child(spoken(age).label().text_color(p.faint))
                                .child(
                                    small_button(
                                        ElementId::named_usize("role-pin", nth),
                                        pin_label,
                                    )
                                    .ghost()
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.pin(id, !pinned, cx);
                                        },
                                    )),
                                ),
                        )
                        .child(spoken(rec.content.clone()).list().text_color(p.ink)),
                );
            }
            rows
        });
        Some(
            div()
                .id("role-memory")
                .test_support()
                .v_flex()
                .px(pt(12.))
                .py(pt(6.))
                .card(cx)
                .child(head)
                .children(body)
                .into_any_element(),
        )
    }

    /// Folded disclosure for short-term and working session notes (hidden when empty).
    fn short_term_section(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.short_term_records.is_empty() {
            return None;
        }
        let l = cx.language();
        let p = cx.palette();
        let now = self.desk.read(cx).now();
        let count = self.short_term_records.len();
        let title: SharedString = l.short_term_and_working(count).into();
        let is_open = self.short_term_open;
        let caret = if is_open { Icon::Down } else { Icon::Forward };
        let head = base::Button::new("toggle-short-term-memory")
            .accessibility_label(title.clone())
            .aria_expanded(is_open)
            .keyboard_ring(cx)
            .on_click(cx.listener(|this, _, _, cx| {
                this.short_term_open = !this.short_term_open;
                cx.notify();
            }))
            .w_full()
            .justify_start()
            .gap(pt(6.))
            .h(height::SMALL)
            .rounded(radius::CONTROL)
            .child(caret.regular().text_color(p.faint))
            .child(div().list().font_weight(STRONG).truncate().child(title));
        let body = is_open.then(|| {
            let mut rows = div().v_flex().pt(pt(6.));
            for (nth, rec) in self.short_term_records.iter().enumerate() {
                if nth > 0 {
                    rows = rows.child(div().h(pt(1.)).bg(p.line));
                }
                let id = rec.id;
                let pinned = rec.pinned;
                let scope = rec.scope.clone();
                let pin_label = if pinned {
                    l.unpin_memory()
                } else {
                    l.pin_memory()
                };
                let age = l.elapsed(now.duration_since(rec.updated_at));
                let promo_pill = rec
                    .promotion_candidate
                    .then(|| quiet_pill(l.memory_promotion_ready(), true, cx));
                rows = rows.child(
                    div()
                        .v_flex()
                        .gap(pt(6.))
                        .py(pt(8.))
                        .child(
                            div()
                                .h_flex()
                                .flex_wrap()
                                .gap(pt(6.))
                                .child(quiet_pill(l.memory_scope_label(&rec.scope), false, cx))
                                .children(promo_pill)
                                .child(div().flex_1())
                                .child(spoken(age).label().text_color(p.faint)),
                        )
                        .child(spoken(rec.content.clone()).list().text_color(p.ink))
                        .child(
                            div()
                                .h_flex()
                                .gap(pt(4.))
                                .child(
                                    small_button(
                                        ElementId::named_usize("short-promote", nth),
                                        l.promote_memory(),
                                    )
                                    .ghost()
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.promote(id, scope.clone(), cx);
                                        },
                                    )),
                                )
                                .child(
                                    small_button(
                                        ElementId::named_usize("short-pin", nth),
                                        pin_label,
                                    )
                                    .ghost()
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.pin(id, !pinned, cx);
                                        },
                                    )),
                                ),
                        ),
                );
            }
            rows
        });
        Some(
            div()
                .id("short-term-memory")
                .test_support()
                .v_flex()
                .px(pt(12.))
                .py(pt(6.))
                .card(cx)
                .child(head)
                .children(body)
                .into_any_element(),
        )
    }

    /// Folded list of bot or project topic files.
    fn topic_list(
        &self,
        is_project: bool,
        heading: &'static str,
        about: &'static str,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let p = cx.palette();
        let topics: Vec<String> = {
            let files = self.files.read(cx);
            match is_project {
                false => files.topics().map(str::to_owned).collect(),
                true => files.project_topics().map(str::to_owned).collect(),
            }
        };
        if topics.is_empty() {
            return None;
        }
        let unfolded = match is_project {
            false => &self.unfolded_topics,
            true => &self.unfolded_project_topics,
        };
        let mut list = div().v_flex().card(cx);
        for (nth, topic) in topics.into_iter().enumerate() {
            if nth > 0 {
                list = list.child(div().h(pt(1.)).bg(p.line));
            }
            let is_open = unfolded.contains(&topic);
            let icon = match is_open {
                true => Icon::Down,
                false => Icon::Forward,
            };
            let file = match is_project {
                false => BotFile::Topic(topic.clone()),
                true => BotFile::ProjectTopic(topic.clone()),
            };
            let toggle = {
                let topic = topic.clone();
                cx.listener(move |this, _: &ClickEvent, _, cx| {
                    let set = match is_project {
                        false => &mut this.unfolded_topics,
                        true => &mut this.unfolded_project_topics,
                    };
                    if !set.remove(&topic) {
                        set.insert(topic.clone());
                    }
                    cx.notify();
                })
            };
            let (buttons, text) = match is_open {
                true => self.files.update(cx, |files, cx| {
                    (files.buttons(&file, cx), files.text(&file, cx))
                }),
                false => (None, None),
            };
            let elem_id = match is_project {
                false => ElementId::Name(topic.clone().into()),
                true => ElementId::Name(format!("project-topic-{topic}").into()),
            };
            let head = base::Button::new(elem_id)
                .accessibility_label(topic.clone())
                .aria_expanded(is_open)
                .keyboard_ring(cx)
                .on_click(toggle)
                .flex_1()
                .min_w_0()
                .justify_start()
                .gap(pt(6.))
                .h(height::SMALL)
                .rounded(radius::CONTROL)
                .child(icon.regular().text_color(p.faint))
                .child(div().list().truncate().child(topic));
            list = list.child(
                div()
                    .v_flex()
                    .px(pt(12.))
                    .py(pt(6.))
                    .gap(pt(6.))
                    .child(div().h_flex().gap(pt(6.)).child(head).children(buttons))
                    .children(text.map(|text| text.pl(pt(18.)).pb(pt(6.)))),
            );
        }
        Some(
            div()
                .v_flex()
                .gap(pt(8.))
                .child(form_name(heading, Some(about), cx))
                .child(list)
                .into_any_element(),
        )
    }
}

fn sheet(text: Stateful<Div>, cx: &App) -> Stateful<Div> {
    text.px(pt(14.)).py(pt(12.)).card(cx)
}

/// Quiet neutral or blue pill (never coral — coral is reserved exclusively for NeedsYou).
fn quiet_pill(label: &'static str, highlight_blue: bool, cx: &App) -> impl IntoElement + use<> {
    let p = cx.palette();
    let fg = match highlight_blue {
        true => p.blue.text,
        false => p.soft,
    };
    spoken(label)
        .px(pt(6.))
        .py(pt(1.))
        .rounded(radius::CONTROL)
        .bg(p.quiet)
        .label()
        .text_color(fg)
}

impl Language {
    fn memory_scope_label(self, scope: &MemoryScope) -> &'static str {
        match scope {
            MemoryScope::Global => self.memory_scope_global(),
            MemoryScope::Role { .. } => self.memory_scope_role(),
            MemoryScope::Project(_) => self.memory_scope_project(),
            MemoryScope::Bot(_) => self.memory_scope_bot(),
            MemoryScope::Session(_) => self.memory_scope_working(),
        }
    }
}

impl Render for BotFiles {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let workbench = self.desk.read(cx).workbench().clone();
        let is_searching = !self.search.read(cx).value().trim().is_empty();
        let search_bar = self.search_bar(cx);
        let problem = self.files.read(cx).problem().map(|it| l.refused(it));

        if is_searching {
            return div()
                .v_flex()
                .gap(pt(12.))
                .children(problem.map(|problem| problem_note(problem, cx)))
                .children(search_bar)
                .child(self.search_results(cx));
        }

        let active_session = self.in_panel.then(|| self.target.session()).flatten();
        let instructions = active_session.map(|session| {
            let desk = self.desk.clone();
            let open = button("view-instructions", l.view_instructions()).on_click(
                move |_, window, cx| {
                    show_instructions(&desk, session, window, cx);
                },
            );
            section(l.instructions(), l.what_instructions_are(), Some(open), cx)
        });
        let project = workbench.project_name(self.target.project());
        let is_bot = self.target.space().is_some();
        let identity = is_bot.then(|| {
            self.file(
                &BotFile::Identity,
                l.identity(),
                l.what_an_identity_is(),
                l.nothing_yet(),
                cx,
            )
        });
        let memory = is_bot.then(|| {
            self.file(
                &BotFile::Memory,
                joined([l.memory().to_owned()].into_iter().chain(project.clone())),
                l.what_a_memory_is(),
                l.nothing_noted_yet(),
                cx,
            )
        });
        let project_memory = self.target.project().map(|_| {
            self.file(
                &BotFile::ProjectMemory,
                joined([l.project_memory().to_owned()].into_iter().chain(project)),
                l.what_project_memory_is(),
                l.nothing_noted_yet(),
                cx,
            )
        });
        let role_memory = self.role_memory_section(&workbench, cx);
        let short_term = self.short_term_section(cx);
        let topics = is_bot
            .then(|| self.topic_list(false, l.topics(), l.what_topics_are(), cx))
            .flatten();
        let project_topics = self.target.project().and_then(|_| {
            self.topic_list(true, l.project_topics(), l.what_project_topics_are(), cx)
        });

        div()
            .v_flex()
            .gap(pt(10.))
            .children(problem.map(|problem| problem_note(problem, cx)))
            .children(search_bar)
            .children(instructions)
            .children(identity)
            .children(memory)
            .children(project_memory)
            .children(role_memory)
            .children(short_term)
            .children(topics)
            .children(project_topics)
    }
}
