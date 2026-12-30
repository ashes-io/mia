//! Dedicated multi-layer memory orchestration: MCP tools (`read_memory`, `search_memory`,
//! `remember`, `promote_memory`), UI/service RPCs (`files`, `project_files`, `search_memory`,
//! `list_memory`, `Command::Memory`), non-blocking per-turn `<recalled-memory>`, and monotonic
//! revision tracking for zero-restart freshness hints across concurrent sessions.

use std::collections::{BTreeMap, HashMap};

use jiff::Timestamp;
use mia_bridge::{Responder, ToolResult};
use mia_domain::{
    Act, BotFile, MemoryActorScope, MemoryCommand, MemoryDraft, MemoryEdit, MemoryFilter,
    MemoryHit, MemoryKind, MemoryMutationOutcome, MemoryQuery, MemoryReadScope, MemoryRecord,
    MemoryScope, MemorySource, MemoryTier, MemoryTrust, MemoryWriteScope, ProjectId, Refused, Role,
    Session, SessionId, Space, Wake, Written,
};
use mia_memory::{
    BucketReplaceRequest, MemoryStore, MemoryStoreError, MemoryTarget, PromoteRequest,
};
use mia_store::BotFileError;

use crate::{core::Core, launch::Sender};

/// Structured arguments for an offline hybrid `search_memory` tool call.
pub struct MemorySearchRequest {
    pub query: String,
    pub scope: Option<MemoryReadScope>,
    pub tier: Option<MemoryTier>,
    pub kind: Option<MemoryKind>,
    pub limit: Option<usize>,
}

/// Structured arguments for an atomic `remember` tool call.
pub struct MemoryUpdate {
    pub scope: MemoryWriteScope,
    pub topic: Option<String>,
    pub mode: MemoryEdit,
    pub text: String,
    pub tier: Option<MemoryTier>,
    pub kind: Option<MemoryKind>,
    pub key: Option<String>,
    pub target_id: Option<String>,
    pub target: Option<String>,
    pub ttl_days: Option<u32>,
    pub citations: Vec<String>,
}

/// Structured arguments for an atomic `promote_memory` tool call.
pub struct MemoryPromotion {
    pub id: String,
    pub target_tier: Option<MemoryTier>,
    pub target_scope: Option<MemoryWriteScope>,
    pub topic: Option<String>,
    pub kind: Option<MemoryKind>,
}

/// Identifies one mutable shared memory bucket tracked for freshness notifications.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum MemoryBucket {
    Global,
    Role {
        template_id: String,
        project: Option<ProjectId>,
    },
    Project(ProjectId),
    Space(Space),
}

/// Monotonic in-memory revision counters per shared memory bucket.
#[derive(Default)]
pub struct MemoryVersions {
    revs: HashMap<MemoryBucket, u64>,
}

/// Last-seen shared memory revisions for one running session program.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemorySnapshot {
    pub global: u64,
    pub role_global: u64,
    pub role_project: u64,
    pub project: u64,
    pub space: u64,
    pub general: u64,
}

impl MemoryVersions {
    pub fn bump_bucket(&mut self, bucket: MemoryBucket) -> u64 {
        let rev = self.revs.entry(bucket).or_insert(0);
        *rev += 1;
        *rev
    }

    pub fn bump_scope(&mut self, scope: &MemoryScope) {
        match scope {
            MemoryScope::Global => {
                self.bump_bucket(MemoryBucket::Global);
            }
            MemoryScope::Role {
                template_id,
                project,
            } => {
                self.bump_bucket(MemoryBucket::Role {
                    template_id: template_id.to_lowercase(),
                    project: *project,
                });
            }
            MemoryScope::Project(project) => {
                self.bump_bucket(MemoryBucket::Project(*project));
            }
            MemoryScope::Bot(space) => {
                self.bump_bucket(MemoryBucket::Space(*space));
            }
            MemoryScope::Session(_) => {}
        }
    }

    fn rev(&self, bucket: &MemoryBucket) -> u64 {
        self.revs.get(bucket).copied().unwrap_or_default()
    }

    pub fn snapshot(&self, actor: &MemoryActorScope) -> MemorySnapshot {
        let is_worker = matches!(actor.actor, mia_domain::MemoryActorKind::Worker { .. });
        let role_global = actor
            .template_id
            .as_deref()
            .filter(|t| !t.trim().is_empty())
            .map_or(0, |t| {
                self.rev(&MemoryBucket::Role {
                    template_id: t.to_lowercase(),
                    project: None,
                })
            });
        let role_project = match (
            actor
                .template_id
                .as_deref()
                .filter(|t| !t.trim().is_empty()),
            actor.project,
        ) {
            (Some(t), Some(project)) => self.rev(&MemoryBucket::Role {
                template_id: t.to_lowercase(),
                project: Some(project),
            }),
            _ => 0,
        };
        let project = actor
            .project
            .map_or(0, |id| self.rev(&MemoryBucket::Project(id)));
        let (space, general) = if is_worker {
            (0, 0)
        } else {
            match actor.space {
                Some(sp) => (
                    self.rev(&MemoryBucket::Space(sp)),
                    self.rev(&MemoryBucket::Space(Space::without_project(sp.bot))),
                ),
                None => (0, 0),
            }
        };
        MemorySnapshot {
            global: self.rev(&MemoryBucket::Global),
            role_global,
            role_project,
            project,
            space,
            general,
        }
    }
}

impl Core {
    /// Resolves the memory actor policy for `session`, including locale-invariant `template_id`
    /// and GitHub-event automation detection.
    pub fn memory_actor_for(&self, session: &Session) -> Option<MemoryActorScope> {
        let workbench = self.ledger.workbench();
        match session.role {
            Role::Direct => None,
            Role::Home(space) => {
                let template_id = self.resolve_session_template(session, space);
                Some(MemoryActorScope::home(space, template_id, session.id))
            }
            Role::Run { space, automation } => {
                let template_id = self.resolve_session_template(session, space);
                let from_github_event = workbench
                    .automation(automation)
                    .is_some_and(|auto| matches!(auto.plan.wake, Wake::On(_)));
                Some(MemoryActorScope::automation(
                    space,
                    template_id,
                    session.id,
                    from_github_event,
                ))
            }
            Role::Worker { space, .. } => {
                let project = session.project.or(space.project);
                let template_id = session.template.clone().or_else(|| {
                    workbench
                        .bot(space.bot)
                        .and_then(|bot| bot.template.clone())
                });
                let is_mission_lead = workbench.mission_led_from(session).is_some();
                Some(MemoryActorScope::worker(
                    project,
                    template_id,
                    session.id,
                    is_mission_lead,
                ))
            }
        }
    }

    fn resolve_session_template(&self, session: &Session, space: Space) -> Option<String> {
        let workbench = self.ledger.workbench();
        session
            .template
            .clone()
            .or_else(|| workbench.bot(space.bot).and_then(|b| b.template.clone()))
            .or_else(|| {
                workbench
                    .sessions
                    .iter()
                    .find(|s| s.space() == Some(space) && s.template.is_some())
                    .and_then(|s| s.template.clone())
            })
    }

    pub fn memory_snapshot_for(&self, id: SessionId) -> MemorySnapshot {
        self.known(id)
            .ok()
            .and_then(|session| self.memory_actor_for(session))
            .map(|actor| self.memory_versions.snapshot(&actor))
            .unwrap_or_default()
    }

    /// Performs strictly non-blocking in-memory auto-recall (`try_read()`, zero disk I/O) on user
    /// prompts to bot sessions, excluding startup-injected IDs and scheduling async access bumps.
    pub fn take_auto_recall(&mut self, id: SessionId, prompt_text: &str) -> String {
        let Ok(session) = self.known(id) else {
            return String::new();
        };
        if !matches!(session.role, Role::Home(_)) {
            return String::new();
        }
        let Some(actor) = self.memory_actor_for(session) else {
            return String::new();
        };
        let Some(program) = self.programs.get(&id) else {
            return String::new();
        };
        let scopes = actor.readable_scopes();
        let now = self.now();
        let Some(recall) =
            self.memory
                .try_auto_recall(prompt_text, &scopes, &program.injected_memory_ids, now)
        else {
            return String::new();
        };
        let memory = self.memory.clone();
        let hit_ids = recall.hit_ids;
        self.in_background(
            move || {
                let _ = memory.record_access(&hit_ids, Some(id), now);
            },
            |_, ()| {},
        );
        recall.block
    }

    /// Returns a 1-line freshness hint if any shared memory tier watched by `id` changed since
    /// this session's program last saw it, advancing the program's seen snapshot.
    pub fn take_memory_freshness_note(&mut self, id: SessionId) -> String {
        let current = self.memory_snapshot_for(id);
        let Some(program) = self.programs.get_mut(&id) else {
            return String::new();
        };
        if program.seen_memory == current {
            return String::new();
        }
        program.seen_memory = current;
        "\n\n(Mia: shared memory was updated — call `search_memory` or `read_memory` if needed.)"
            .into()
    }

    pub fn note_bot_file_written(&mut self, space: Space, file: &BotFile) {
        match file {
            BotFile::Identity => {}
            BotFile::Memory | BotFile::ShortTermMemory | BotFile::Topic(_) => {
                self.memory_versions.bump_scope(&MemoryScope::Bot(space));
            }
            BotFile::ProjectMemory | BotFile::ProjectShortTermMemory | BotFile::ProjectTopic(_) => {
                if let Some(project) = space.project {
                    self.memory_versions
                        .bump_scope(&MemoryScope::Project(project));
                }
            }
        }
    }

    /// Routes non-Identity `BotCommand::Write` edits into canonical `memory.db` via CAS Markdown
    /// writeback.
    pub fn write_memory_file(
        &mut self,
        space: Space,
        file: &BotFile,
        seen: Option<&str>,
        text: &str,
    ) -> Result<(), Refused> {
        let (scope, tier, topic) = match file {
            BotFile::Identity => return Err(Refused::NotWritten("identity is not memory".into())),
            BotFile::Memory => (MemoryScope::Bot(space), MemoryTier::LongTerm, None),
            BotFile::ShortTermMemory => (MemoryScope::Bot(space), MemoryTier::ShortTerm, None),
            BotFile::Topic(topic) => (
                MemoryScope::Bot(space),
                MemoryTier::LongTerm,
                Some(topic.as_str()),
            ),
            BotFile::ProjectMemory => {
                let project = space.project.ok_or_else(|| {
                    Refused::NotWritten("this space belongs to no project".into())
                })?;
                (MemoryScope::Project(project), MemoryTier::LongTerm, None)
            }
            BotFile::ProjectShortTermMemory => {
                let project = space.project.ok_or_else(|| {
                    Refused::NotWritten("this space belongs to no project".into())
                })?;
                (MemoryScope::Project(project), MemoryTier::ShortTerm, None)
            }
            BotFile::ProjectTopic(topic) => {
                let project = space.project.ok_or_else(|| {
                    Refused::NotWritten("this space belongs to no project".into())
                })?;
                (
                    MemoryScope::Project(project),
                    MemoryTier::LongTerm,
                    Some(topic.as_str()),
                )
            }
        };
        self.memory
            .apply_markdown_cas(&scope, tier, topic, seen, text, self.now())
            .map_err(map_memory_store_error)?;
        self.memory_versions.bump_scope(&scope);
        Ok(())
    }

    pub fn write_project_memory(
        &mut self,
        project: ProjectId,
        tier: MemoryTier,
        topic: Option<&str>,
        seen: Option<&str>,
        text: &str,
    ) -> Result<(), Refused> {
        self.ledger
            .workbench()
            .project(project)
            .ok_or(Refused::Gone)?;
        let scope = MemoryScope::Project(project);
        self.memory
            .apply_markdown_cas(&scope, tier, topic, seen, text, self.now())
            .map_err(map_memory_store_error)?;
        self.memory_versions.bump_scope(&scope);
        Ok(())
    }

    /// Handles structured user `Command::Memory` operations against the dedicated memory store.
    pub fn memory_command(&mut self, command: MemoryCommand) -> Result<(), Refused> {
        let now = self.now();
        let user = MemoryActorScope::user(None, None, None);
        match command {
            MemoryCommand::Upsert {
                scope,
                tier,
                kind,
                topic,
                slot_key,
                content,
                citations,
                ttl_days,
                pinned,
            } => {
                let draft = MemoryDraft {
                    scope: scope.clone(),
                    tier,
                    kind,
                    topic,
                    slot_key,
                    content,
                    citations,
                    importance: None,
                    pinned,
                    ttl_days,
                    source: MemorySource::User,
                    source_bot: None,
                    source_session: None,
                    trust: MemoryTrust::UserVerified,
                };
                self.memory
                    .upsert(draft, now)
                    .map_err(map_memory_store_error)?;
                self.memory_versions.bump_scope(&scope);
                Ok(())
            }
            MemoryCommand::Update {
                id,
                content,
                citations,
            } => {
                let outcome = self
                    .memory
                    .replace(MemoryTarget::Id(id), &content, citations, &user, now)
                    .map_err(map_memory_store_error)?;
                if let MemoryMutationOutcome::Superseded { current, .. } = outcome {
                    self.memory_versions.bump_scope(&current.scope);
                }
                Ok(())
            }
            MemoryCommand::Remove { id } => {
                let scope = self
                    .memory
                    .get(id)
                    .map_err(map_memory_store_error)?
                    .map(|rec| rec.scope);
                self.memory
                    .remove(MemoryTarget::Id(id), &user, now)
                    .map_err(map_memory_store_error)?;
                if let Some(scope) = scope {
                    self.memory_versions.bump_scope(&scope);
                }
                Ok(())
            }
            MemoryCommand::Promote {
                id,
                target_tier,
                target_scope,
                topic,
                kind,
            } => {
                let old_scope = self
                    .memory
                    .get(id)
                    .map_err(map_memory_store_error)?
                    .map(|rec| rec.scope);
                let outcome = self
                    .memory
                    .promote(
                        PromoteRequest {
                            target: MemoryTarget::Id(id),
                            target_tier,
                            target_scope,
                            topic,
                            kind,
                        },
                        &user,
                        now,
                    )
                    .map_err(map_memory_store_error)?;
                if let Some(old_scope) = old_scope {
                    self.memory_versions.bump_scope(&old_scope);
                }
                if let MemoryMutationOutcome::Promoted { record, .. } = outcome {
                    self.memory_versions.bump_scope(&record.scope);
                }
                Ok(())
            }
            MemoryCommand::Pin { id, pinned } => {
                let outcome = self
                    .memory
                    .set_pinned(id, pinned, now)
                    .map_err(map_memory_store_error)?;
                if let MemoryMutationOutcome::Updated(record) = outcome {
                    self.memory_versions.bump_scope(&record.scope);
                }
                Ok(())
            }
            MemoryCommand::PurgeSession { session } => {
                self.memory
                    .purge_session(session, now)
                    .map_err(map_memory_store_error)?;
                Ok(())
            }
        }
    }

    /// Combines `IDENTITY.md` (from `SpaceFolder`) with canonical Markdown projections from
    /// `MemoryStore` for a bot space (and its project when applicable) on a background thread.
    pub fn files_for_space(&mut self, space: Space, answer: Sender<BTreeMap<BotFile, Written>>) {
        if !self.ledger.workbench().has_space(space) {
            let _ = answer.try_send(Err(Refused::Gone));
            return;
        }
        let folder = match self.ledger.space_folder(space) {
            Ok(folder) => folder,
            Err(error) => {
                let _ = answer.try_send(Err(Refused::Unreadable(error.to_string())));
                return;
            }
        };
        let memory = self.memory.clone();
        let now = self.now();
        self.in_background(
            move || collect_space_files(&folder, &memory, space, now),
            move |_, files| {
                let _ = answer.try_send(files);
            },
        );
    }

    /// Projects all shared memory files of a project from `MemoryStore` on a background thread.
    pub fn files_for_project(
        &mut self,
        project: ProjectId,
        answer: Sender<BTreeMap<BotFile, Written>>,
    ) {
        if self.ledger.workbench().project(project).is_none() {
            let _ = answer.try_send(Err(Refused::Gone));
            return;
        }
        let memory = self.memory.clone();
        let now = self.now();
        self.in_background(
            move || collect_project_files(&memory, project, now),
            move |_, files| {
                let _ = answer.try_send(files);
            },
        );
    }

    /// Runs hybrid lexical+vector memory search off the engine thread for UI / service callers.
    pub fn search_memory(&mut self, query: MemoryQuery, answer: Sender<Vec<MemoryHit>>) {
        let memory = self.memory.clone();
        let now = self.now();
        self.in_background(
            move || {
                memory
                    .search(&query, now)
                    .map_err(|error| Refused::Unreadable(error.to_string()))
            },
            move |_, hits| {
                let _ = answer.try_send(hits);
            },
        );
    }

    /// Lists memory records off the engine thread for UI / service callers.
    pub fn list_memory(&mut self, filter: MemoryFilter, answer: Sender<Vec<MemoryRecord>>) {
        let memory = self.memory.clone();
        let now = self.now();
        self.in_background(
            move || {
                memory
                    .list(&filter, now)
                    .map_err(|error| Refused::Unreadable(error.to_string()))
            },
            move |_, records| {
                let _ = answer.try_send(records);
            },
        );
    }

    /// Reads authorized memory buckets on a background thread for an agent `read_memory` call.
    pub fn read_memory(
        &mut self,
        session: SessionId,
        scope: Option<MemoryReadScope>,
        tier: Option<MemoryTier>,
        topic: Option<String>,
        answer: Responder<ToolResult>,
    ) {
        let known = match self.known(session).cloned() {
            Ok(session) => session,
            Err(_) => {
                return self.answer_call(session, Err("This session is over.".into()), answer);
            }
        };
        let Some(actor) = self.memory_actor_for(&known) else {
            return self.answer_call(session, Err("This session has no bot.".into()), answer);
        };
        let requested = scope.unwrap_or(if known.is_worker() {
            MemoryReadScope::Project
        } else {
            MemoryReadScope::All
        });
        let scopes = match actor.resolve_read_scopes(requested) {
            Ok(scopes) => scopes,
            Err(error) => return self.answer_call(session, Err(error.to_string()), answer),
        };
        let memory = self.memory.clone();
        let now = self.now();
        self.in_background(
            move || render_read_response(&memory, &scopes, requested, tier, topic.as_deref(), now),
            move |core, result| {
                if result.is_ok() {
                    let current = core.memory_snapshot_for(session);
                    if let Some(program) = core.programs.get_mut(&session) {
                        advance_seen_snapshot(&mut program.seen_memory, current, requested);
                    }
                }
                core.answer_call(
                    session,
                    result.map(|text| (Act::LookedAround, text)),
                    answer,
                );
            },
        );
    }

    /// Executes offline bilingual hybrid vector+FTS5 search for an agent `search_memory` call.
    pub fn search_memory_call(
        &mut self,
        session: SessionId,
        request: MemorySearchRequest,
        answer: Responder<ToolResult>,
    ) {
        let MemorySearchRequest {
            query,
            scope,
            tier,
            kind,
            limit,
        } = request;
        let known = match self.known(session).cloned() {
            Ok(session) => session,
            Err(_) => {
                return self.answer_call(session, Err("This session is over.".into()), answer);
            }
        };
        let Some(actor) = self.memory_actor_for(&known) else {
            return self.answer_call(session, Err("This session has no bot.".into()), answer);
        };
        let requested = scope.unwrap_or(MemoryReadScope::All);
        let scopes = match actor.resolve_read_scopes(requested) {
            Ok(scopes) => scopes,
            Err(error) => return self.answer_call(session, Err(error.to_string()), answer),
        };
        let memory = self.memory.clone();
        let now = self.now();
        let limit = limit.unwrap_or(8).clamp(1, 25);
        self.in_background(
            move || {
                let hits = memory
                    .search(
                        &MemoryQuery {
                            query: query.clone(),
                            scopes,
                            tier,
                            kind,
                            limit,
                        },
                        now,
                    )
                    .map_err(|error| format!("Memory search failed: {error}."))?;
                let hit_ids: Vec<_> = hits.iter().map(|h| h.id).collect();
                let _ = memory.record_access(&hit_ids, Some(session), now);
                Ok(format_search_results(&query, &hits))
            },
            move |core, result| {
                core.answer_call(
                    session,
                    result.map(|text| (Act::LookedAround, text)),
                    answer,
                );
            },
        );
    }

    /// Atomically updates dedicated tiered memory on a background thread for `remember`.
    pub fn remember(
        &mut self,
        session: SessionId,
        update: MemoryUpdate,
        answer: Responder<ToolResult>,
    ) {
        let known = match self.known(session).cloned() {
            Ok(session) => session,
            Err(_) => {
                return self.answer_call(session, Err("This session is over.".into()), answer);
            }
        };
        let Some(actor) = self.memory_actor_for(&known) else {
            return self.answer_call(session, Err("This session has no bot.".into()), answer);
        };
        let target_scope = match actor.resolve_write_scope(update.scope) {
            Ok(scope) => scope,
            Err(error) => {
                return self.answer_call(
                    session,
                    Err(format!("Nothing was remembered: {error}.")),
                    answer,
                );
            }
        };
        let requested_tier = update.tier.unwrap_or(if target_scope.is_session() {
            MemoryTier::ShortTerm
        } else {
            MemoryTier::LongTerm
        });
        let grant = match actor.authorize_write(&target_scope, requested_tier) {
            Ok(grant) => grant,
            Err(error) => {
                return self.answer_call(
                    session,
                    Err(format!("Nothing was remembered: {error}.")),
                    answer,
                );
            }
        };

        let memory = self.memory.clone();
        let now = self.now();
        let scope_for_version = target_scope.clone();
        let act_file = projected_bot_file(&target_scope, grant.tier, update.topic.as_deref());
        let label = describe_scope(&target_scope, grant.tier, update.topic.as_deref());

        self.in_background(
            move || apply_remember(&memory, &actor, &target_scope, grant, update, now),
            move |core, result| {
                let told = match result {
                    Ok(RememberSummary { changed, detail }) => {
                        if changed {
                            core.memory_versions.bump_scope(&scope_for_version);
                            let current = core.memory_snapshot_for(session);
                            if let Some(program) = core.programs.get_mut(&session) {
                                advance_seen_for_scope(
                                    &mut program.seen_memory,
                                    current,
                                    &scope_for_version,
                                );
                            }
                            let act = act_file.map_or(Act::LookedAround, Act::Noted);
                            Ok((act, format!("Updated {label}{detail}.")))
                        } else {
                            Ok((
                                Act::LookedAround,
                                format!("No changes needed in {label}{detail}."),
                            ))
                        }
                    }
                    Err(error) => Err(format!("Nothing was remembered: {error}.")),
                };
                core.answer_call(session, told, answer);
            },
        );
    }

    /// Atomically promotes a memory record across tiers and/or scopes for `promote_memory`.
    pub fn promote_memory(
        &mut self,
        session: SessionId,
        promotion: MemoryPromotion,
        answer: Responder<ToolResult>,
    ) {
        let known = match self.known(session).cloned() {
            Ok(session) => session,
            Err(_) => {
                return self.answer_call(session, Err("This session is over.".into()), answer);
            }
        };
        let Some(actor) = self.memory_actor_for(&known) else {
            return self.answer_call(session, Err("This session has no bot.".into()), answer);
        };
        let dest_scope = match promotion.target_scope {
            Some(scope) => match actor.resolve_write_scope(scope) {
                Ok(resolved) => Some(resolved),
                Err(error) => {
                    return self.answer_call(
                        session,
                        Err(format!("Nothing was promoted: {error}.")),
                        answer,
                    );
                }
            },
            None => None,
        };
        let memory = self.memory.clone();
        let now = self.now();
        self.in_background(
            move || {
                let req = PromoteRequest {
                    target: MemoryTarget::IdOrTag(promotion.id),
                    target_tier: promotion.target_tier,
                    target_scope: dest_scope,
                    topic: promotion.topic,
                    kind: promotion.kind,
                };
                memory.promote(req, &actor, now)
            },
            move |core, result| {
                let told = match result {
                    Ok(MemoryMutationOutcome::Promoted { from, record }) => {
                        core.memory_versions.bump_scope(&record.scope);
                        let current = core.memory_snapshot_for(session);
                        if let Some(program) = core.programs.get_mut(&session) {
                            advance_seen_for_scope(
                                &mut program.seen_memory,
                                current,
                                &record.scope,
                            );
                        }
                        let file = projected_bot_file(
                            &record.scope,
                            record.tier,
                            (!record.topic.is_empty()).then_some(record.topic.as_str()),
                        );
                        let act = file.map_or(Act::LookedAround, Act::Noted);
                        let dest = describe_scope(
                            &record.scope,
                            record.tier,
                            (!record.topic.is_empty()).then_some(record.topic.as_str()),
                        );
                        Ok((
                            act,
                            format!(
                                "Promoted m:{} to {dest} as m:{}.",
                                from.short_tag(),
                                record.id.short_tag()
                            ),
                        ))
                    }
                    Ok(_) => Ok((Act::LookedAround, "No promotion changes needed.".into())),
                    Err(error) => Err(format!("Nothing was promoted: {error}.")),
                };
                core.answer_call(session, told, answer);
            },
        );
    }
}

pub(crate) fn map_bot_file_error(error: BotFileError) -> Refused {
    match error {
        BotFileError::Changed => Refused::Changed,
        error => Refused::NotWritten(error.to_string()),
    }
}

pub(crate) fn map_memory_store_error(error: MemoryStoreError) -> Refused {
    match error {
        MemoryStoreError::Changed => Refused::Changed,
        MemoryStoreError::Domain(mia_domain::MemoryError::TargetNotFound) => Refused::Gone,
        error => Refused::NotWritten(error.to_string()),
    }
}

struct RememberSummary {
    changed: bool,
    detail: String,
}

fn apply_remember(
    memory: &MemoryStore,
    actor: &MemoryActorScope,
    scope: &MemoryScope,
    grant: mia_domain::MemoryWriteGrant,
    update: MemoryUpdate,
    now: Timestamp,
) -> Result<RememberSummary, MemoryStoreError> {
    match update.mode {
        MemoryEdit::Append | MemoryEdit::Upsert => {
            let kind = update.kind.unwrap_or(MemoryKind::Semantic);
            let lines: Vec<String> = if update.mode == MemoryEdit::Append && update.key.is_none() {
                update
                    .text
                    .lines()
                    .map(str::trim_end)
                    .filter(|line| !line.trim().is_empty())
                    .map(str::to_owned)
                    .collect()
            } else {
                vec![update.text.clone()]
            };
            if lines.is_empty() {
                return Err(mia_domain::MemoryError::Empty.into());
            }
            let mut added = 0_usize;
            let mut superseded = 0_usize;
            let mut duplicates = 0_usize;
            let mut last_tag = None;
            let mut dup_tag = None;

            for line in lines {
                let draft = MemoryDraft {
                    scope: scope.clone(),
                    tier: grant.tier,
                    kind,
                    topic: update.topic.clone(),
                    slot_key: update.key.clone(),
                    content: line,
                    citations: update.citations.clone(),
                    importance: None,
                    pinned: false,
                    ttl_days: update.ttl_days,
                    source: grant.source,
                    source_bot: actor.space.map(|s| s.bot),
                    source_session: actor.session,
                    trust: grant.trust,
                };
                match memory.upsert(draft, now)? {
                    MemoryMutationOutcome::Added(rec) => {
                        added += 1;
                        last_tag = Some(rec.id.short_tag());
                    }
                    MemoryMutationOutcome::Superseded { current, .. } => {
                        superseded += 1;
                        last_tag = Some(current.id.short_tag());
                    }
                    MemoryMutationOutcome::Deduplicated { existing, .. } => {
                        duplicates += 1;
                        dup_tag = Some(existing.short_tag());
                    }
                    _ => {}
                }
            }
            let changed = added > 0 || superseded > 0;
            let detail = if changed {
                let mut parts = Vec::new();
                if added > 0 {
                    parts.push(format!("{added} added"));
                }
                if superseded > 0 {
                    parts.push(format!("{superseded} superseded"));
                }
                if duplicates > 0 {
                    parts.push(format!("{duplicates} duplicate skipped"));
                }
                if let Some(tag) = last_tag
                    && added + superseded == 1
                {
                    parts.push(format!("m:{tag}"));
                }
                format!(" ({})", parts.join(", "))
            } else if duplicates > 0 {
                match dup_tag {
                    Some(tag) => {
                        format!(" ({duplicates} duplicate already present, existing m:{tag})")
                    }
                    None => format!(" ({duplicates} duplicate already present)"),
                }
            } else {
                String::new()
            };
            Ok(RememberSummary { changed, detail })
        }
        MemoryEdit::Replace => {
            if update.target_id.is_none() && update.target.is_none() {
                let lines: Vec<String> = update
                    .text
                    .lines()
                    .map(str::trim_end)
                    .filter(|line| !line.trim().is_empty())
                    .map(str::to_owned)
                    .collect();
                let added = memory.replace_bucket(
                    BucketReplaceRequest {
                        scope: scope.clone(),
                        tier: grant.tier,
                        kind: update.kind.unwrap_or(MemoryKind::Semantic),
                        topic: update.topic,
                        lines,
                        citations: update.citations,
                        ttl_days: update.ttl_days,
                        source: grant.source,
                        source_bot: actor.space.map(|s| s.bot),
                        source_session: actor.session,
                        trust: grant.trust,
                    },
                    now,
                )?;
                let changed = !added.is_empty();
                let detail = match &added[..] {
                    [only] => format!(" (m:{})", only.id.short_tag()),
                    many if !many.is_empty() => format!(" ({} entries)", many.len()),
                    _ => String::new(),
                };
                return Ok(RememberSummary { changed, detail });
            }
            let target = match update.target_id.as_deref() {
                Some(id) if !id.trim().is_empty() => MemoryTarget::IdOrTag(id.to_owned()),
                Some(_) => return Err(mia_domain::MemoryError::TargetRequired.into()),
                None => match update.target.as_deref() {
                    Some(needle) if !needle.trim().is_empty() => MemoryTarget::Text {
                        scope: scope.clone(),
                        tier: update.tier,
                        topic: update.topic.clone(),
                        needle: needle.to_owned(),
                    },
                    _ => return Err(mia_domain::MemoryError::TargetRequired.into()),
                },
            };
            let cites = (!update.citations.is_empty()).then_some(update.citations);
            let outcome = memory.replace(target, &update.text, cites, actor, now)?;
            let detail = match outcome {
                MemoryMutationOutcome::Superseded { current, .. } => {
                    format!(" (m:{})", current.id.short_tag())
                }
                _ => String::new(),
            };
            Ok(RememberSummary {
                changed: true,
                detail,
            })
        }
        MemoryEdit::Remove => {
            let target = match update.target_id.as_deref() {
                Some(id) => MemoryTarget::IdOrTag(id.to_owned()),
                None => match update.target.as_deref() {
                    Some(needle) => MemoryTarget::Text {
                        scope: scope.clone(),
                        tier: update.tier,
                        topic: update.topic.clone(),
                        needle: needle.to_owned(),
                    },
                    None => return Err(mia_domain::MemoryError::TargetRequired.into()),
                },
            };
            memory.remove(target, actor, now)?;
            Ok(RememberSummary {
                changed: true,
                detail: String::new(),
            })
        }
    }
}

fn collect_space_files(
    folder: &mia_store::SpaceFolder,
    memory: &MemoryStore,
    space: Space,
    now: Timestamp,
) -> Result<BTreeMap<BotFile, Written>, Refused> {
    let mut files = BTreeMap::new();
    // Identity remains owned by SpaceFolder (`IDENTITY.md`).
    if let Ok(Some(text)) = folder.read(&BotFile::Identity) {
        let changed_at = folder
            .files()
            .ok()
            .and_then(|map| map.get(&BotFile::Identity).and_then(|w| w.changed_at));
        files.insert(BotFile::Identity, Written { text, changed_at });
    }

    let bot_scope = MemoryScope::Bot(space);
    if let Some(written) = memory
        .render_markdown(&bot_scope, MemoryTier::LongTerm, None, now)
        .map_err(|e| Refused::Unreadable(e.to_string()))?
    {
        files.insert(BotFile::Memory, written);
    }
    if let Some(written) = memory
        .render_markdown(&bot_scope, MemoryTier::ShortTerm, None, now)
        .map_err(|e| Refused::Unreadable(e.to_string()))?
    {
        files.insert(BotFile::ShortTermMemory, written);
    }
    for topic in memory.topics(&bot_scope, now) {
        if let Some(written) = memory
            .render_markdown(&bot_scope, MemoryTier::LongTerm, Some(&topic), now)
            .map_err(|e| Refused::Unreadable(e.to_string()))?
        {
            files.insert(BotFile::Topic(topic), written);
        }
    }
    if let Some(project) = space.project {
        files.extend(collect_project_files(memory, project, now)?);
    }
    Ok(files)
}

fn collect_project_files(
    memory: &MemoryStore,
    project: ProjectId,
    now: Timestamp,
) -> Result<BTreeMap<BotFile, Written>, Refused> {
    let mut files = BTreeMap::new();
    let scope = MemoryScope::Project(project);
    if let Some(written) = memory
        .render_markdown(&scope, MemoryTier::LongTerm, None, now)
        .map_err(|e| Refused::Unreadable(e.to_string()))?
    {
        files.insert(BotFile::ProjectMemory, written);
    }
    if let Some(written) = memory
        .render_markdown(&scope, MemoryTier::ShortTerm, None, now)
        .map_err(|e| Refused::Unreadable(e.to_string()))?
    {
        files.insert(BotFile::ProjectShortTermMemory, written);
    }
    for topic in memory.topics(&scope, now) {
        if let Some(written) = memory
            .render_markdown(&scope, MemoryTier::LongTerm, Some(&topic), now)
            .map_err(|e| Refused::Unreadable(e.to_string()))?
        {
            files.insert(BotFile::ProjectTopic(topic), written);
        }
    }
    Ok(files)
}

fn render_read_response(
    memory: &MemoryStore,
    scopes: &[MemoryScope],
    requested: MemoryReadScope,
    tier: Option<MemoryTier>,
    topic: Option<&str>,
    now: Timestamp,
) -> Result<String, String> {
    let mut sections = Vec::new();
    for scope in scopes {
        let records = memory
            .list(
                &MemoryFilter {
                    scopes: vec![scope.clone()],
                    tier,
                    kind: None,
                    topic: topic.map(str::to_owned),
                    include_expired: false,
                    limit: 200,
                },
                now,
            )
            .map_err(|error| format!("Memory could not be read: {error}."))?;
        let filtered: Vec<_> = if topic.is_some() {
            records
        } else {
            records
                .into_iter()
                .filter(|rec| rec.topic.is_empty())
                .collect()
        };
        let topics = if topic.is_none() {
            memory.topics(scope, now)
        } else {
            Vec::new()
        };
        if filtered.is_empty() && topics.is_empty() {
            continue;
        }
        let tag = scope_xml_tag(scope, topic);
        let mut section = String::new();
        if !filtered.is_empty() {
            let lines: Vec<String> = filtered
                .iter()
                .map(|rec| {
                    let tier_mark = match rec.tier {
                        MemoryTier::ShortTerm => " [short_term]",
                        MemoryTier::LongTerm => "",
                    };
                    format!("- [m:{}]{tier_mark} {}", rec.id.short_tag(), rec.content)
                })
                .collect();
            section.push_str(&format!("<{tag}>\n{}\n</{tag}>", lines.join("\n")));
        }
        if !topics.is_empty() {
            if !section.is_empty() {
                section.push('\n');
            }
            section.push_str(&format!("Topics: {}", topics.join(", ")));
        }
        sections.push(section);
    }

    if sections.is_empty() {
        if let Some(topic) = topic {
            let mut available = Vec::new();
            for scope in scopes {
                available.extend(memory.topics(scope, now));
            }
            available.sort();
            available.dedup();
            if available.is_empty() {
                return Ok(format!("There is no topic `{topic}` yet."));
            }
            return Ok(format!(
                "There is no topic `{topic}`. Available topics: {}.",
                available.join(", ")
            ));
        }
        return Ok(match requested {
            MemoryReadScope::Project => "Project memory is empty.".into(),
            MemoryReadScope::Bot => "Bot memory is empty.".into(),
            MemoryReadScope::General => "General memory is empty.".into(),
            MemoryReadScope::Role => "Role memory is empty.".into(),
            MemoryReadScope::Global => "Global memory is empty.".into(),
            MemoryReadScope::Session => "Working session memory is empty.".into(),
            MemoryReadScope::All => "No memory has been noted yet.".into(),
        });
    }

    Ok(sections.join("\n\n"))
}

fn format_search_results(query: &str, hits: &[MemoryHit]) -> String {
    if hits.is_empty() {
        return format!("No memory entries matched `{query}`.");
    }
    let lines: Vec<String> = hits
        .iter()
        .map(|hit| {
            let scope = describe_scope(
                &hit.scope,
                hit.tier,
                (!hit.topic.is_empty()).then_some(hit.topic.as_str()),
            );
            let promo = if hit.promotion_candidate {
                " [promotion-candidate]"
            } else {
                ""
            };
            format!(
                "- [m:{} | {scope} | score {:.2}]{promo} {}",
                hit.id.short_tag(),
                hit.score,
                hit.snippet
            )
        })
        .collect();
    format!(
        "<memory-search query=\"{query}\">\n{}\n</memory-search>",
        lines.join("\n")
    )
}

fn scope_xml_tag(scope: &MemoryScope, topic: Option<&str>) -> String {
    if let Some(topic) = topic {
        return match scope {
            MemoryScope::Project(_) => format!("project-topic name=\"{topic}\""),
            MemoryScope::Role { template_id, .. } => {
                format!("role-topic template=\"{template_id}\" name=\"{topic}\"")
            }
            MemoryScope::Bot(space) if space.project.is_none() => {
                format!("general-topic name=\"{topic}\"")
            }
            _ => format!("topic name=\"{topic}\""),
        };
    }
    match scope {
        MemoryScope::Global => "global-memory".into(),
        MemoryScope::Role { template_id, .. } => format!("role-memory template=\"{template_id}\""),
        MemoryScope::Project(_) => "project-memory".into(),
        MemoryScope::Bot(space) if space.project.is_none() => "memory-of-all-projects".into(),
        MemoryScope::Bot(_) => "memory".into(),
        MemoryScope::Session(_) => "working-memory".into(),
    }
}

fn projected_bot_file(
    scope: &MemoryScope,
    tier: MemoryTier,
    topic: Option<&str>,
) -> Option<BotFile> {
    let topic = topic.map(str::trim).filter(|t| !t.is_empty());
    match (scope, tier, topic) {
        (MemoryScope::Bot(_), MemoryTier::LongTerm, None) => Some(BotFile::Memory),
        (MemoryScope::Bot(_), MemoryTier::ShortTerm, None) => Some(BotFile::ShortTermMemory),
        (MemoryScope::Bot(_), _, Some(t)) => Some(BotFile::Topic(t.to_owned())),
        (MemoryScope::Project(_), MemoryTier::LongTerm, None) => Some(BotFile::ProjectMemory),
        (MemoryScope::Project(_), MemoryTier::ShortTerm, None) => {
            Some(BotFile::ProjectShortTermMemory)
        }
        (MemoryScope::Project(_), _, Some(t)) => Some(BotFile::ProjectTopic(t.to_owned())),
        _ => None,
    }
}

fn describe_scope(scope: &MemoryScope, tier: MemoryTier, topic: Option<&str>) -> String {
    let tier_prefix = match tier {
        MemoryTier::ShortTerm if !scope.is_session() => "short-term ",
        _ => "",
    };
    let topic_suffix = topic
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map_or(String::new(), |t| format!(" topic `{t}`"));
    match scope {
        MemoryScope::Global => format!("{tier_prefix}global memory{topic_suffix}"),
        MemoryScope::Role {
            template_id,
            project: Some(_),
        } => format!("{tier_prefix}project role memory (`{template_id}`){topic_suffix}"),
        MemoryScope::Role {
            template_id,
            project: None,
        } => format!("{tier_prefix}role memory (`{template_id}`){topic_suffix}"),
        MemoryScope::Project(_) => format!("{tier_prefix}project memory{topic_suffix}"),
        MemoryScope::Bot(space) if space.project.is_none() => {
            format!("{tier_prefix}general bot memory{topic_suffix}")
        }
        MemoryScope::Bot(_) => format!("{tier_prefix}bot memory{topic_suffix}"),
        MemoryScope::Session(_) => format!("working session memory{topic_suffix}"),
    }
}

fn advance_seen_snapshot(
    seen: &mut MemorySnapshot,
    current: MemorySnapshot,
    requested: MemoryReadScope,
) {
    match requested {
        MemoryReadScope::All => *seen = current,
        MemoryReadScope::Global => seen.global = current.global,
        MemoryReadScope::Role => {
            seen.role_global = current.role_global;
            seen.role_project = current.role_project;
        }
        MemoryReadScope::Project => seen.project = current.project,
        MemoryReadScope::Bot => seen.space = current.space,
        MemoryReadScope::General => seen.general = current.general,
        MemoryReadScope::Session => {}
    }
}

fn advance_seen_for_scope(seen: &mut MemorySnapshot, current: MemorySnapshot, scope: &MemoryScope) {
    match scope {
        MemoryScope::Global => seen.global = current.global,
        MemoryScope::Role { project: None, .. } => seen.role_global = current.role_global,
        MemoryScope::Role {
            project: Some(_), ..
        } => seen.role_project = current.role_project,
        MemoryScope::Project(_) => seen.project = current.project,
        MemoryScope::Bot(space) if space.project.is_some() => seen.space = current.space,
        MemoryScope::Bot(_) => seen.general = current.general,
        MemoryScope::Session(_) => {}
    }
}
