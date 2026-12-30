//! Multi-axis durable memory vocabulary, visibility rules, salience scoring, and Markdown
//! budgeting/editing helpers.
//!
//! Pure logic only: callers persist records in the dedicated memory store while this module
//! defines scopes, temporal tiers, cognitive kinds, actor permissions, decay scoring, and
//! UTF-8-safe excerpts.

use std::{
    collections::HashSet,
    ffi::OsStr,
    path::{Component, Path},
};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{BotFile, BotId, MemoryId, ProjectId, SessionId, Space};

/// Hard ceiling for any single Markdown memory projection managed through structured edits.
pub const MAX_MEMORY_BYTES: usize = 128 * 1024;

/// Maximum explicit TTL in days for a short-term memory record.
pub const MAX_TTL_DAYS: u32 = 90;

/// Active entry ceiling per scope for short-term memory before salience eviction runs.
pub const SHORT_TERM_MAX_ITEMS: usize = 60;

/// Active byte ceiling per scope for short-term memory before salience eviction runs.
pub const SHORT_TERM_MAX_BYTES: usize = 24 * 1024;

/// Soft active entry threshold per scope for long-term consolidation hints.
pub const LONG_TERM_SOFT_MAX_ITEMS: usize = 500;

/// Soft active byte threshold per scope for long-term consolidation hints.
pub const LONG_TERM_SOFT_MAX_BYTES: usize = 256 * 1024;

/// Distinct sessions required before a short-term memory is flagged as a promotion candidate.
pub const PROMOTION_MIN_SESSIONS: u32 = 2;

/// Minimum recall/access count required alongside distinct sessions for promotion candidacy.
pub const PROMOTION_MIN_ACCESSES: u32 = 3;

impl MemoryId {
    /// Generates a new time-ordered UUIDv7 memory identifier.
    pub fn new() -> Self {
        Self::from(Uuid::now_v7())
    }

    /// Compact 8-hex-character tag from the high-entropy tail of the UUIDv7 identifier.
    pub fn short_tag(self) -> String {
        let hex = Uuid::from(self).simple().to_string();
        hex[hex.len() - 8..].to_owned()
    }
}

impl Default for MemoryId {
    fn default() -> Self {
        Self::new()
    }
}

/// Ownership and visibility namespace for a memory record.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum MemoryScope {
    /// User-wide preferences and environment facts shared across all projects.
    Global,
    /// Locale-invariant position/role expertise keyed by `template_id`.
    /// `project: None` is universal role craft; `project: Some(id)` is project-specific role notes.
    Role {
        template_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project: Option<ProjectId>,
    },
    /// Project-exclusive shared memory visible to all bots, workers, and rooms in the project.
    Project(ProjectId),
    /// Bot-instance continuity in one space (`project: None` is cross-project general memory).
    Bot(Space),
    /// Ephemeral active-task scratchpad strictly isolated to one session.
    Session(SessionId),
}

impl MemoryScope {
    pub fn project_id(&self) -> Option<ProjectId> {
        match self {
            Self::Global | Self::Session(_) => None,
            Self::Role { project, .. } => *project,
            Self::Project(project) => Some(*project),
            Self::Bot(space) => space.project,
        }
    }

    pub fn is_session(&self) -> bool {
        matches!(self, Self::Session(_))
    }

    /// Default TTL in days when storing a short-term memory in this scope.
    pub fn default_ttl_days(&self) -> u32 {
        match self {
            Self::Session(_) | Self::Bot(_) => 7,
            Self::Project(_) | Self::Role { .. } | Self::Global => 14,
        }
    }
}

/// Temporal lifecycle tier of a memory record.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum MemoryTier {
    /// Fast-capture working or recent notes subject to TTL expiry and salience eviction.
    ShortTerm,
    /// Durable curated knowledge with no automatic expiration.
    #[default]
    LongTerm,
}

/// Cognitive classification of a memory record.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum MemoryKind {
    /// Declarative facts, architecture invariants, and preferences.
    #[default]
    Semantic,
    /// Actionable rules, checklists, and how-to playbooks.
    Procedural,
    /// Timestamped resolved incidents, bugs, and decisions.
    Episodic,
}

/// Lifecycle state of a persisted memory record.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum MemoryStatus {
    #[default]
    Active,
    Superseded,
    Expired,
    Deleted,
}

/// Who or what created a memory record.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemorySource {
    User,
    #[default]
    Bot,
    WorkerReport,
    Automation,
    LegacyImport,
}

/// Trust classification used for write governance and retrieval presentation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryTrust {
    UserVerified,
    #[default]
    AgentVerified,
    Unverified,
}

/// Relative target scope accepted by agent `remember` and `promote_memory` tools.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryWriteScope {
    /// The bot's own memory in the active space.
    Bot,
    /// Project-wide shared memory for the active project.
    Project,
    /// Project-scoped position/role memory (or global role memory when outside a project).
    Role,
    /// Cross-project universal position/role memory for the bot's template.
    RoleGlobal,
    /// Ephemeral working scratchpad isolated to the active session.
    Session,
}

/// Which shared memory tier(s) an agent asks to read or search.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryReadScope {
    Bot,
    Project,
    General,
    Role,
    Global,
    Session,
    All,
}

/// How a structured memory mutation applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryEdit {
    Append,
    Replace,
    Remove,
    Upsert,
}

/// Canonical memory record stored in the dedicated memory database.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MemoryRecord {
    pub id: MemoryId,
    pub scope: MemoryScope,
    pub tier: MemoryTier,
    pub kind: MemoryKind,
    #[serde(default)]
    pub topic: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot_key: Option<String>,
    pub content: String,
    #[serde(default)]
    pub citations: Vec<String>,
    pub importance: f32,
    pub pinned: bool,
    pub access_count: u32,
    pub distinct_sessions: u32,
    pub promotion_candidate: bool,
    pub status: MemoryStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supersedes_id: Option<MemoryId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_by: Option<MemoryId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub promoted_from_id: Option<MemoryId>,
    pub source: MemorySource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_bot: Option<BotId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_session: Option<SessionId>,
    pub trust: MemoryTrust,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub last_accessed_at: Timestamp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<Timestamp>,
}

/// Parameters for creating or upserting a memory record.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MemoryDraft {
    pub scope: MemoryScope,
    #[serde(default)]
    pub tier: MemoryTier,
    #[serde(default)]
    pub kind: MemoryKind,
    #[serde(default)]
    pub topic: Option<String>,
    #[serde(default)]
    pub slot_key: Option<String>,
    pub content: String,
    #[serde(default)]
    pub citations: Vec<String>,
    #[serde(default)]
    pub importance: Option<f32>,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub ttl_days: Option<u32>,
    #[serde(default)]
    pub source: MemorySource,
    #[serde(default)]
    pub source_bot: Option<BotId>,
    #[serde(default)]
    pub source_session: Option<SessionId>,
    #[serde(default)]
    pub trust: MemoryTrust,
}

impl MemoryDraft {
    /// Effective temporal tier enforcing that session-scoped records are always short-term.
    pub fn effective_tier(&self) -> MemoryTier {
        if self.scope.is_session() {
            MemoryTier::ShortTerm
        } else {
            self.tier
        }
    }
}

/// Filter criteria for listing records from the memory store.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryFilter {
    #[serde(default)]
    pub scopes: Vec<MemoryScope>,
    #[serde(default)]
    pub tier: Option<MemoryTier>,
    #[serde(default)]
    pub kind: Option<MemoryKind>,
    #[serde(default)]
    pub topic: Option<String>,
    #[serde(default)]
    pub include_expired: bool,
    #[serde(default)]
    pub limit: usize,
}

/// Query parameters for hybrid lexical and vector memory retrieval.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryQuery {
    pub query: String,
    #[serde(default)]
    pub scopes: Vec<MemoryScope>,
    #[serde(default)]
    pub tier: Option<MemoryTier>,
    #[serde(default)]
    pub kind: Option<MemoryKind>,
    #[serde(default)]
    pub limit: usize,
}

/// A single ranked result returned from hybrid memory search.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MemoryHit {
    pub id: MemoryId,
    pub scope: MemoryScope,
    pub tier: MemoryTier,
    pub kind: MemoryKind,
    #[serde(default)]
    pub topic: String,
    pub snippet: String,
    pub score: f32,
    #[serde(default)]
    pub citations: Vec<String>,
    pub updated_at: Timestamp,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub promotion_candidate: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<BotFile>,
}

/// Result of a canonical write, replacement, promotion, or removal in the memory store.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum MemoryMutationOutcome {
    Added(MemoryRecord),
    Superseded {
        previous: MemoryId,
        current: MemoryRecord,
    },
    Updated(MemoryRecord),
    Deduplicated {
        existing: MemoryId,
        near_duplicate: bool,
    },
    Removed(MemoryId),
    Promoted {
        from: MemoryId,
        record: MemoryRecord,
    },
    NoChange,
}

/// Role of the actor reading, searching, or writing memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemoryActorKind {
    User,
    Home,
    Automation { from_github_event: bool },
    Worker { is_mission_lead: bool },
}

/// Effective write grant authorized for an actor against a target scope and tier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemoryWriteGrant {
    pub tier: MemoryTier,
    pub source: MemorySource,
    pub trust: MemoryTrust,
}

/// Actor context enforcing the visibility and write permission matrix across all five scopes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryActorScope {
    pub actor: MemoryActorKind,
    pub space: Option<Space>,
    pub project: Option<ProjectId>,
    pub template_id: Option<String>,
    pub session: Option<SessionId>,
}

impl MemoryActorScope {
    pub fn user(
        space: Option<Space>,
        project: Option<ProjectId>,
        template_id: Option<String>,
    ) -> Self {
        Self {
            actor: MemoryActorKind::User,
            space,
            project: project.or_else(|| space.and_then(|s| s.project)),
            template_id,
            session: None,
        }
    }

    pub fn home(space: Space, template_id: Option<String>, session: SessionId) -> Self {
        Self {
            actor: MemoryActorKind::Home,
            space: Some(space),
            project: space.project,
            template_id,
            session: Some(session),
        }
    }

    pub fn automation(
        space: Space,
        template_id: Option<String>,
        session: SessionId,
        from_github_event: bool,
    ) -> Self {
        Self {
            actor: MemoryActorKind::Automation { from_github_event },
            space: Some(space),
            project: space.project,
            template_id,
            session: Some(session),
        }
    }

    pub fn worker(
        project: Option<ProjectId>,
        template_id: Option<String>,
        session: SessionId,
        is_mission_lead: bool,
    ) -> Self {
        Self {
            actor: MemoryActorKind::Worker { is_mission_lead },
            space: None,
            project,
            template_id,
            session: Some(session),
        }
    }

    /// All scopes this actor is permitted to read or search, ordered from most specific to broadest.
    pub fn readable_scopes(&self) -> Vec<MemoryScope> {
        let mut scopes = Vec::new();
        if let Some(session) = self.session {
            scopes.push(MemoryScope::Session(session));
        }
        if !matches!(self.actor, MemoryActorKind::Worker { .. })
            && let Some(space) = self.space
        {
            scopes.push(MemoryScope::Bot(space));
            if space.project.is_some() {
                scopes.push(MemoryScope::Bot(Space::without_project(space.bot)));
            }
        }
        if let Some(project) = self.project {
            scopes.push(MemoryScope::Project(project));
        }
        if let Some(template_id) = self.template_id.as_deref().filter(|t| !t.trim().is_empty()) {
            if let Some(project) = self.project {
                scopes.push(MemoryScope::Role {
                    template_id: template_id.to_owned(),
                    project: Some(project),
                });
            }
            scopes.push(MemoryScope::Role {
                template_id: template_id.to_owned(),
                project: None,
            });
        }
        scopes.push(MemoryScope::Global);
        scopes
    }

    /// Filters `readable_scopes` by a requested read/search selector, returning an error if the
    /// actor explicitly asked for a scope it is forbidden to read.
    pub fn resolve_read_scopes(
        &self,
        requested: MemoryReadScope,
    ) -> Result<Vec<MemoryScope>, MemoryError> {
        let is_worker = matches!(self.actor, MemoryActorKind::Worker { .. });
        match requested {
            MemoryReadScope::All => Ok(self.readable_scopes()),
            MemoryReadScope::Global => Ok(vec![MemoryScope::Global]),
            MemoryReadScope::Project => {
                let project = self.project.ok_or_else(|| {
                    MemoryError::Forbidden(
                        "this session belongs to no project, so there is no project memory".into(),
                    )
                })?;
                Ok(vec![MemoryScope::Project(project)])
            }
            MemoryReadScope::Role => {
                let Some(template_id) =
                    self.template_id.as_deref().filter(|t| !t.trim().is_empty())
                else {
                    return Ok(Vec::new());
                };
                let mut out = Vec::new();
                if let Some(project) = self.project {
                    out.push(MemoryScope::Role {
                        template_id: template_id.to_owned(),
                        project: Some(project),
                    });
                }
                out.push(MemoryScope::Role {
                    template_id: template_id.to_owned(),
                    project: None,
                });
                Ok(out)
            }
            MemoryReadScope::Bot => {
                if is_worker {
                    return Err(MemoryError::Forbidden(
                        "workers may only read global, role, and project memory, not bot-personal memory"
                            .into(),
                    ));
                }
                let space = self
                    .space
                    .ok_or_else(|| MemoryError::Forbidden("this session has no bot".into()))?;
                Ok(vec![MemoryScope::Bot(space)])
            }
            MemoryReadScope::General => {
                if is_worker {
                    return Err(MemoryError::Forbidden(
                        "workers may only read global, role, and project memory, not bot-personal memory"
                            .into(),
                    ));
                }
                let space = self
                    .space
                    .ok_or_else(|| MemoryError::Forbidden("this session has no bot".into()))?;
                Ok(vec![MemoryScope::Bot(Space::without_project(space.bot))])
            }
            MemoryReadScope::Session => {
                let session = self.session.ok_or_else(|| {
                    MemoryError::Forbidden("no active session is bound for working memory".into())
                })?;
                Ok(vec![MemoryScope::Session(session)])
            }
        }
    }

    /// Resolves a relative write target (`bot`, `project`, `role`, `role_global`, `session`) to a
    /// concrete [`MemoryScope`].
    pub fn resolve_write_scope(
        &self,
        target: MemoryWriteScope,
    ) -> Result<MemoryScope, MemoryError> {
        match target {
            MemoryWriteScope::Bot => {
                let space = self.space.ok_or_else(|| {
                    MemoryError::Forbidden("this session has no bot space".into())
                })?;
                Ok(MemoryScope::Bot(space))
            }
            MemoryWriteScope::Project => {
                let project = self.project.ok_or_else(|| {
                    MemoryError::Forbidden(
                        "this session belongs to no project, so there is no project memory".into(),
                    )
                })?;
                Ok(MemoryScope::Project(project))
            }
            MemoryWriteScope::Role => {
                let template_id = self
                    .template_id
                    .as_deref()
                    .filter(|t| !t.trim().is_empty())
                    .ok_or_else(|| {
                        MemoryError::Forbidden(
                            "this bot has no role template, so there is no role memory".into(),
                        )
                    })?;
                Ok(MemoryScope::Role {
                    template_id: template_id.to_owned(),
                    project: self.project,
                })
            }
            MemoryWriteScope::RoleGlobal => {
                let template_id = self
                    .template_id
                    .as_deref()
                    .filter(|t| !t.trim().is_empty())
                    .ok_or_else(|| {
                        MemoryError::Forbidden(
                            "this bot has no role template, so there is no role memory".into(),
                        )
                    })?;
                Ok(MemoryScope::Role {
                    template_id: template_id.to_owned(),
                    project: None,
                })
            }
            MemoryWriteScope::Session => {
                let session = self.session.ok_or_else(|| {
                    MemoryError::Forbidden("no active session is bound for working memory".into())
                })?;
                Ok(MemoryScope::Session(session))
            }
        }
    }

    /// Authorizes a write to `scope` at `requested_tier`, returning the effective tier, source,
    /// and trust level (capping GitHub-event runs to short-term unverified and rejecting forbidden
    /// scopes).
    pub fn authorize_write(
        &self,
        scope: &MemoryScope,
        requested_tier: MemoryTier,
    ) -> Result<MemoryWriteGrant, MemoryError> {
        let effective_tier = if scope.is_session() {
            MemoryTier::ShortTerm
        } else {
            requested_tier
        };
        match self.actor {
            MemoryActorKind::User => Ok(MemoryWriteGrant {
                tier: effective_tier,
                source: MemorySource::User,
                trust: MemoryTrust::UserVerified,
            }),
            MemoryActorKind::Home => {
                self.check_home_write_scope(scope)?;
                Ok(MemoryWriteGrant {
                    tier: effective_tier,
                    source: MemorySource::Bot,
                    trust: MemoryTrust::AgentVerified,
                })
            }
            MemoryActorKind::Automation { from_github_event } => {
                self.check_automation_write_scope(scope, from_github_event, effective_tier)
            }
            MemoryActorKind::Worker { is_mission_lead } => {
                if !is_mission_lead {
                    return Err(MemoryError::Forbidden(
                        "workers cannot edit shared memory directly; include durable findings in your `report`"
                            .into(),
                    ));
                }
                match scope {
                    MemoryScope::Project(project) if Some(*project) == self.project => {
                        Ok(MemoryWriteGrant {
                            tier: effective_tier,
                            source: MemorySource::Bot,
                            trust: MemoryTrust::AgentVerified,
                        })
                    }
                    MemoryScope::Role {
                        template_id,
                        project: Some(project),
                    } if self.matches_role(template_id) && Some(*project) == self.project => {
                        Ok(MemoryWriteGrant {
                            tier: MemoryTier::ShortTerm,
                            source: MemorySource::Bot,
                            trust: MemoryTrust::AgentVerified,
                        })
                    }
                    MemoryScope::Session(session) if Some(*session) == self.session => {
                        Ok(MemoryWriteGrant {
                            tier: MemoryTier::ShortTerm,
                            source: MemorySource::Bot,
                            trust: MemoryTrust::AgentVerified,
                        })
                    }
                    _ => Err(MemoryError::Forbidden(
                        "mission leads may only write active project memory, project-scoped role short-term notes, or own session memory"
                            .into(),
                    )),
                }
            }
        }
    }

    fn check_home_write_scope(&self, scope: &MemoryScope) -> Result<(), MemoryError> {
        match scope {
            MemoryScope::Global => Err(MemoryError::Forbidden(
                "global memory is managed by the user; write to project, role, or bot memory instead"
                    .into(),
            )),
            MemoryScope::Role {
                template_id,
                project,
            } => {
                if !self.matches_role(template_id) {
                    return Err(MemoryError::Forbidden(
                        "bots may only update memory for their own role template".into(),
                    ));
                }
                if project.is_some() && *project != self.project {
                    return Err(MemoryError::Forbidden(
                        "cannot write role memory belonging to another project".into(),
                    ));
                }
                Ok(())
            }
            MemoryScope::Project(project) => {
                if Some(*project) != self.project {
                    return Err(MemoryError::Forbidden(
                        "cannot write memory belonging to another project".into(),
                    ));
                }
                Ok(())
            }
            MemoryScope::Bot(space) => {
                if Some(*space) != self.space {
                    return Err(MemoryError::Forbidden(
                        "bots may only update their own active space memory".into(),
                    ));
                }
                Ok(())
            }
            MemoryScope::Session(session) => {
                if Some(*session) != self.session {
                    return Err(MemoryError::Forbidden(
                        "cannot write working memory belonging to another session".into(),
                    ));
                }
                Ok(())
            }
        }
    }

    fn check_automation_write_scope(
        &self,
        scope: &MemoryScope,
        from_github_event: bool,
        requested_tier: MemoryTier,
    ) -> Result<MemoryWriteGrant, MemoryError> {
        match scope {
            MemoryScope::Global => Err(MemoryError::Forbidden(
                "automation runs cannot modify global memory".into(),
            )),
            MemoryScope::Role { project: None, .. } => Err(MemoryError::Forbidden(
                "automation runs cannot modify cross-project role memory".into(),
            )),
            MemoryScope::Role {
                template_id,
                project: Some(project),
            } => {
                if !self.matches_role(template_id) || Some(*project) != self.project {
                    return Err(MemoryError::Forbidden(
                        "cannot write role memory outside the active project and role".into(),
                    ));
                }
                let (tier, trust) = if from_github_event {
                    (MemoryTier::ShortTerm, MemoryTrust::Unverified)
                } else {
                    (MemoryTier::ShortTerm, MemoryTrust::AgentVerified)
                };
                Ok(MemoryWriteGrant {
                    tier,
                    source: MemorySource::Automation,
                    trust,
                })
            }
            MemoryScope::Project(project) => {
                if Some(*project) != self.project {
                    return Err(MemoryError::Forbidden(
                        "cannot write memory belonging to another project".into(),
                    ));
                }
                let (tier, trust) = if from_github_event {
                    (MemoryTier::ShortTerm, MemoryTrust::Unverified)
                } else {
                    (requested_tier, MemoryTrust::AgentVerified)
                };
                Ok(MemoryWriteGrant {
                    tier,
                    source: MemorySource::Automation,
                    trust,
                })
            }
            MemoryScope::Bot(space) => {
                if Some(*space) != self.space {
                    return Err(MemoryError::Forbidden(
                        "automation runs may only write to their own bot space".into(),
                    ));
                }
                Ok(MemoryWriteGrant {
                    tier: requested_tier,
                    source: MemorySource::Automation,
                    trust: if from_github_event {
                        MemoryTrust::Unverified
                    } else {
                        MemoryTrust::AgentVerified
                    },
                })
            }
            MemoryScope::Session(session) => {
                if Some(*session) != self.session {
                    return Err(MemoryError::Forbidden(
                        "cannot write working memory belonging to another session".into(),
                    ));
                }
                Ok(MemoryWriteGrant {
                    tier: MemoryTier::ShortTerm,
                    source: MemorySource::Automation,
                    trust: if from_github_event {
                        MemoryTrust::Unverified
                    } else {
                        MemoryTrust::AgentVerified
                    },
                })
            }
        }
    }

    fn matches_role(&self, template_id: &str) -> bool {
        self.template_id
            .as_deref()
            .is_some_and(|own| own.eq_ignore_ascii_case(template_id.trim()))
    }
}

/// Line and byte bounds for injecting one memory tier into startup instructions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemoryBudget {
    pub max_lines: usize,
    pub max_bytes: usize,
}

impl MemoryBudget {
    pub const GLOBAL: Self = Self {
        max_lines: 20,
        max_bytes: 2 * 1024,
    };
    pub const GLOBAL_WORKER: Self = Self {
        max_lines: 10,
        max_bytes: 1024,
    };
    pub const ROLE_PROJECT: Self = Self {
        max_lines: 24,
        max_bytes: 3584,
    };
    pub const ROLE_GLOBAL: Self = Self {
        max_lines: 16,
        max_bytes: 2560,
    };
    pub const ROLE_PROJECT_WORKER: Self = Self {
        max_lines: 15,
        max_bytes: 2560,
    };
    pub const ROLE_GLOBAL_WORKER: Self = Self {
        max_lines: 10,
        max_bytes: 1536,
    };
    pub const PROJECT: Self = Self {
        max_lines: 60,
        max_bytes: 10 * 1024,
    };
    pub const PROJECT_WORKER: Self = Self {
        max_lines: 35,
        max_bytes: 6 * 1024,
    };
    pub const PROJECT_SHORT_TERM: Self = Self {
        max_lines: 20,
        max_bytes: 3 * 1024,
    };
    pub const PROJECT_SHORT_TERM_WORKER: Self = Self {
        max_lines: 10,
        max_bytes: 1536,
    };
    pub const BOT_SPACE: Self = Self {
        max_lines: 40,
        max_bytes: 6 * 1024,
    };
    pub const BOT_GENERAL: Self = Self {
        max_lines: 20,
        max_bytes: 3 * 1024,
    };
    pub const WORKING: Self = Self {
        max_lines: 20,
        max_bytes: 3 * 1024,
    };
    pub const WORKING_WORKER: Self = Self {
        max_lines: 10,
        max_bytes: 1024,
    };
}

/// Default initial importance score based on authorship, temporal tier, and cognitive kind.
pub fn default_importance(
    source: MemorySource,
    tier: MemoryTier,
    kind: MemoryKind,
    pinned: bool,
) -> f32 {
    if pinned {
        return 1.0;
    }
    if source == MemorySource::User {
        return 0.85;
    }
    match (tier, kind) {
        (MemoryTier::ShortTerm, _) => 0.40,
        (MemoryTier::LongTerm, MemoryKind::Procedural) => 0.75,
        (MemoryTier::LongTerm, MemoryKind::Semantic) => 0.60,
        (MemoryTier::LongTerm, MemoryKind::Episodic) => 0.50,
    }
}

/// Computes bounded salience in `[0.0, 1.0]` combining importance, log-access frequency, and
/// kind-specific exponential recency decay.
pub fn salience_score(
    tier: MemoryTier,
    kind: MemoryKind,
    importance: f32,
    pinned: bool,
    access_count: u32,
    age_days: f32,
) -> f32 {
    let pin_floor = if pinned { 0.85 } else { 0.0 };
    let imp = importance.clamp(0.0, 1.0);
    let freq = ((1.0 + access_count as f32).ln() / 20.0_f32.ln()).min(1.0);
    let days = age_days.max(0.0);
    let recency = match (tier, kind) {
        (MemoryTier::ShortTerm, _) => (-std::f32::consts::LN_2 * days / 3.0).exp(),
        (MemoryTier::LongTerm, MemoryKind::Procedural) => 1.0,
        (MemoryTier::LongTerm, MemoryKind::Semantic) => {
            (-std::f32::consts::LN_2 * days / 180.0).exp()
        }
        (MemoryTier::LongTerm, MemoryKind::Episodic) => {
            (-std::f32::consts::LN_2 * days / 45.0).exp()
        }
    };
    let raw = 0.50 * imp + 0.25 * freq + 0.25 * recency;
    raw.max(pin_floor).clamp(0.0, 1.0)
}

/// Specificity tie-breaker weight applied during hybrid retrieval reranking.
pub fn scope_prior(scope: &MemoryScope) -> f32 {
    match scope {
        MemoryScope::Session(_) => 1.12,
        MemoryScope::Project(_) => 1.10,
        MemoryScope::Role {
            project: Some(_), ..
        } => 1.08,
        MemoryScope::Bot(space) if space.project.is_some() => 1.05,
        MemoryScope::Role { project: None, .. } => 1.00,
        MemoryScope::Bot(_) => 0.95,
        MemoryScope::Global => 0.92,
    }
}

/// Whether `name` is a safe single-segment topic name with no path traversal or control chars.
pub fn is_valid_topic(name: &str) -> bool {
    let mut components = Path::new(name).components();
    let is_single_normal = matches!(
        components.next(),
        Some(Component::Normal(part)) if part == OsStr::new(name)
    ) && components.next().is_none();
    !name.is_empty()
        && name.len() <= 64
        && !name.starts_with('.')
        && !name.contains(['/', '\\', '\0'])
        && !name.contains("..")
        && !name.chars().any(char::is_control)
        && is_single_normal
}

/// Canonicalized single-line representation used for deterministic exact deduplication.
pub fn canonical_content(text: &str) -> String {
    let normalized = normalize_fragment(text);
    normalized
        .lines()
        .map(|line| {
            let trimmed = line.trim();
            let stripped = trimmed
                .strip_prefix("- ")
                .or_else(|| trimmed.strip_prefix("* "))
                .unwrap_or(trimmed);
            stripped.split_whitespace().collect::<Vec<_>>().join(" ")
        })
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// A prompt-ready view of a memory file after applying a [`MemoryBudget`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryExcerpt {
    pub text: String,
    pub total_lines: usize,
    pub total_bytes: usize,
    pub omitted_lines: usize,
    pub truncated: bool,
}

/// Result of applying a [`MemoryEdit`] to a memory file's contents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryOutcome {
    pub content: String,
    pub changed: bool,
    pub added_lines: usize,
    pub skipped_duplicates: usize,
}

/// Why a structured memory operation was refused.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum MemoryError {
    #[error("the memory entry is empty")]
    Empty,
    #[error("a non-empty target text or id is required")]
    TargetRequired,
    #[error("the target memory entry was not found")]
    TargetNotFound,
    #[error("the target matches more than once; give an id or more context")]
    AmbiguousTarget,
    #[error("memory would exceed the {limit}-byte limit ({bytes} bytes)")]
    TooLarge { bytes: usize, limit: usize },
    #[error("`{0}` cannot be the name of a topic")]
    InvalidTopic(String),
    #[error("{0}")]
    Forbidden(String),
    #[error("never store secrets, tokens, or private keys in memory")]
    SecretDetected,
    #[error("memory cannot contain instruction-override directives")]
    PromptInjection,
    #[error("ttl_days must be between 1 and {MAX_TTL_DAYS}")]
    InvalidTtl,
}

/// Applies a normalized, deduplicated, size-bounded edit to a Markdown memory file.
pub fn apply_memory_edit(
    existing: Option<&str>,
    edit: MemoryEdit,
    text: &str,
    target: Option<&str>,
) -> Result<MemoryOutcome, MemoryError> {
    let raw_existing = existing.unwrap_or_default();
    match edit {
        MemoryEdit::Append | MemoryEdit::Upsert => append_memory(raw_existing, text),
        MemoryEdit::Replace => replace_memory(raw_existing, text, target),
        MemoryEdit::Remove => remove_memory(raw_existing, target),
    }
}

fn append_memory(raw_existing: &str, text: &str) -> Result<MemoryOutcome, MemoryError> {
    let incoming = normalize_fragment(text);
    if incoming.is_empty() {
        return Err(MemoryError::Empty);
    }
    let existing = normalize_fragment(raw_existing);
    let mut seen: HashSet<String> = existing
        .lines()
        .map(canonical_line)
        .filter(|line| !line.is_empty())
        .collect();

    let mut kept: Vec<&str> = Vec::new();
    let mut added_lines = 0;
    let mut skipped_duplicates = 0;
    for line in incoming.lines() {
        let key = canonical_line(line);
        if key.is_empty() {
            if kept.last().is_some_and(|last| !last.is_empty()) {
                kept.push("");
            }
            continue;
        }
        if seen.insert(key) {
            kept.push(line);
            added_lines += 1;
        } else {
            skipped_duplicates += 1;
        }
    }
    while kept.last().is_some_and(|last| last.is_empty()) {
        kept.pop();
    }

    if added_lines == 0 {
        return Ok(MemoryOutcome {
            content: raw_existing.to_owned(),
            changed: false,
            added_lines: 0,
            skipped_duplicates,
        });
    }

    let combined = if existing.is_empty() {
        kept.join("\n")
    } else {
        format!("{existing}\n{}", kept.join("\n"))
    };
    let content = normalize_document(&combined);
    require_within_limit(&content)?;
    Ok(MemoryOutcome {
        changed: content != raw_existing,
        content,
        added_lines,
        skipped_duplicates,
    })
}

fn replace_memory(
    raw_existing: &str,
    text: &str,
    target: Option<&str>,
) -> Result<MemoryOutcome, MemoryError> {
    let replacement = normalize_fragment(text);
    if replacement.is_empty() {
        return Err(MemoryError::Empty);
    }
    let content = match target {
        Some(raw_target) => {
            let needle = normalize_fragment(raw_target);
            if needle.is_empty() {
                return Err(MemoryError::TargetRequired);
            }
            let base = normalize_fragment(raw_existing);
            let (start, end) = unique_match(&base, &needle)?;
            let mut updated =
                String::with_capacity(base.len() - (end - start) + replacement.len() + 1);
            updated.push_str(&base[..start]);
            updated.push_str(&replacement);
            updated.push_str(&base[end..]);
            normalize_document(&updated)
        }
        None => normalize_document(&replacement),
    };
    require_within_limit(&content)?;
    let added_lines = content
        .lines()
        .filter(|line| !line.trim().is_empty())
        .count();
    Ok(MemoryOutcome {
        changed: content != raw_existing,
        content,
        added_lines,
        skipped_duplicates: 0,
    })
}

fn remove_memory(raw_existing: &str, target: Option<&str>) -> Result<MemoryOutcome, MemoryError> {
    let raw_target = target.ok_or(MemoryError::TargetRequired)?;
    let needle = normalize_fragment(raw_target);
    if needle.is_empty() {
        return Err(MemoryError::TargetRequired);
    }
    let base = normalize_fragment(raw_existing);
    let (start, mut end) = unique_match(&base, &needle)?;
    let starts_line = start == 0 || base.as_bytes()[start - 1] == b'\n';
    if starts_line && end < base.len() && base.as_bytes()[end] == b'\n' {
        end += 1;
    }
    let mut updated = String::with_capacity(base.len());
    updated.push_str(&base[..start]);
    updated.push_str(&base[end..]);
    let content = normalize_document(&updated);
    Ok(MemoryOutcome {
        changed: content != raw_existing,
        content,
        added_lines: 0,
        skipped_duplicates: 0,
    })
}

/// Returns an excerpt that fits within both `budget.max_lines` and `budget.max_bytes`, keeping
/// roughly the first 40% (structure/headings) and last 60% (newest facts) when truncated.
pub fn excerpt_memory(raw: &str, budget: MemoryBudget) -> MemoryExcerpt {
    let normalized = normalize_fragment(raw);
    if normalized.is_empty() {
        return MemoryExcerpt {
            text: String::new(),
            total_lines: 0,
            total_bytes: 0,
            omitted_lines: 0,
            truncated: false,
        };
    }

    let lines: Vec<&str> = normalized.lines().collect();
    let total_lines = lines.len();
    let total_bytes = normalized.len();

    if total_lines <= budget.max_lines && total_bytes <= budget.max_bytes {
        return MemoryExcerpt {
            text: normalized,
            total_lines,
            total_bytes,
            omitted_lines: 0,
            truncated: false,
        };
    }

    if budget.max_lines == 0 || budget.max_bytes == 0 {
        return MemoryExcerpt {
            text: String::new(),
            total_lines,
            total_bytes,
            omitted_lines: total_lines,
            truncated: true,
        };
    }

    let reserve = omission_marker(total_lines).len() + 2;
    if budget.max_bytes <= reserve + 8 {
        let clipped = truncate_utf8(&normalized, budget.max_bytes);
        let kept_lines = clipped.lines().count();
        return MemoryExcerpt {
            text: clipped,
            total_lines,
            total_bytes,
            omitted_lines: total_lines.saturating_sub(kept_lines),
            truncated: true,
        };
    }

    let usable_bytes = budget.max_bytes - reserve;
    let head_line_cap = if budget.max_lines >= 2 {
        ((budget.max_lines * 2) / 5).max(1)
    } else {
        0
    };
    let tail_line_cap = budget.max_lines - head_line_cap;
    let head_byte_cap = if head_line_cap > 0 {
        (usable_bytes * 2) / 5
    } else {
        0
    };
    let tail_byte_cap = usable_bytes - head_byte_cap;

    let mut head_count = 0;
    let mut head_bytes = 0;
    while head_count < head_line_cap && head_count < total_lines {
        let cost = line_cost(lines[head_count], head_count > 0);
        if head_bytes + cost > head_byte_cap {
            break;
        }
        head_bytes += cost;
        head_count += 1;
    }

    let mut tail_count = 0;
    let mut tail_bytes = 0;
    while tail_count < tail_line_cap && head_count + tail_count < total_lines {
        let index = total_lines - 1 - tail_count;
        let cost = line_cost(lines[index], tail_count > 0);
        if tail_bytes + cost > tail_byte_cap {
            break;
        }
        tail_bytes += cost;
        tail_count += 1;
    }

    while head_count + tail_count < budget.max_lines && head_count + tail_count < total_lines {
        let index = total_lines - 1 - tail_count;
        let cost = line_cost(lines[index], tail_count > 0);
        if head_bytes + tail_bytes + cost > usable_bytes {
            break;
        }
        tail_bytes += cost;
        tail_count += 1;
    }
    while head_count + tail_count < budget.max_lines && head_count + tail_count < total_lines {
        let cost = line_cost(lines[head_count], head_count > 0);
        if head_bytes + tail_bytes + cost > usable_bytes {
            break;
        }
        head_bytes += cost;
        head_count += 1;
    }

    let mut head_part: Vec<String> = lines[..head_count]
        .iter()
        .map(|line| (*line).to_owned())
        .collect();
    let mut tail_part: Vec<String> = lines[total_lines - tail_count..]
        .iter()
        .map(|line| (*line).to_owned())
        .collect();

    if head_part.is_empty() && tail_part.is_empty() {
        if head_line_cap > 0 && head_byte_cap >= 4 {
            head_part.push(truncate_utf8_ellipsis(lines[0], head_byte_cap));
            head_count = 1;
        }
        if total_lines > head_count && tail_byte_cap >= 4 {
            tail_part.push(truncate_utf8_ellipsis(
                lines[total_lines - 1],
                tail_byte_cap,
            ));
            tail_count = 1;
        } else if head_part.is_empty() {
            tail_part.push(truncate_utf8_ellipsis(lines[total_lines - 1], usable_bytes));
            tail_count = 1;
        }
    } else if head_part.is_empty() && head_line_cap > 0 && head_count + tail_count < total_lines {
        let remaining = usable_bytes.saturating_sub(tail_bytes);
        if remaining >= 8 {
            head_part.push(truncate_utf8_ellipsis(
                lines[0],
                remaining.min(head_byte_cap),
            ));
            head_count = 1;
        }
    } else if tail_part.is_empty() && tail_line_cap > 0 && head_count + tail_count < total_lines {
        let remaining = usable_bytes.saturating_sub(head_bytes);
        if remaining >= 8 {
            tail_part.push(truncate_utf8_ellipsis(
                lines[total_lines - 1],
                remaining.min(tail_byte_cap),
            ));
            tail_count = 1;
        }
    }

    let omitted_lines = total_lines.saturating_sub(head_count + tail_count);
    let mut parts = Vec::new();
    if !head_part.is_empty() {
        parts.push(head_part.join("\n"));
    }
    if omitted_lines > 0 {
        parts.push(omission_marker(omitted_lines));
    }
    if !tail_part.is_empty() {
        parts.push(tail_part.join("\n"));
    }
    let text = parts.join("\n");

    MemoryExcerpt {
        text,
        total_lines,
        total_bytes,
        omitted_lines,
        truncated: true,
    }
}

fn require_within_limit(content: &str) -> Result<(), MemoryError> {
    if content.len() > MAX_MEMORY_BYTES {
        return Err(MemoryError::TooLarge {
            bytes: content.len(),
            limit: MAX_MEMORY_BYTES,
        });
    }
    Ok(())
}

fn unique_match(haystack: &str, needle: &str) -> Result<(usize, usize), MemoryError> {
    let mut matches = haystack.match_indices(needle);
    let Some((start, matched)) = matches.next() else {
        return Err(MemoryError::TargetNotFound);
    };
    if matches.next().is_some() {
        return Err(MemoryError::AmbiguousTarget);
    }
    Ok((start, start + matched.len()))
}

pub fn normalize_fragment(raw: &str) -> String {
    let unified = raw.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = Vec::new();
    let mut blank_run = 0_usize;
    for line in unified.lines() {
        let trimmed = line.trim_end();
        if trimmed.is_empty() {
            if !out.is_empty() && blank_run == 0 {
                out.push("");
                blank_run = 1;
            }
        } else {
            out.push(trimmed);
            blank_run = 0;
        }
    }
    while out.last().is_some_and(|line| line.is_empty()) {
        out.pop();
    }
    out.join("\n")
}

fn normalize_document(raw: &str) -> String {
    let body = normalize_fragment(raw);
    if body.is_empty() {
        String::new()
    } else {
        format!("{body}\n")
    }
}

fn canonical_line(line: &str) -> String {
    line.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn line_cost(line: &str, has_previous: bool) -> usize {
    line.len() + usize::from(has_previous)
}

fn omission_marker(omitted: usize) -> String {
    format!("... ({omitted} lines omitted) ...")
}

fn truncate_utf8(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_owned();
    }
    let end = text.floor_char_boundary(max_bytes);
    text[..end].to_owned()
}

fn truncate_utf8_ellipsis(text: &str, max_bytes: usize) -> String {
    const ELLIPSIS: &str = "…";
    if text.len() <= max_bytes {
        return text.to_owned();
    }
    if max_bytes <= ELLIPSIS.len() {
        return truncate_utf8(text, max_bytes);
    }
    let end = text.floor_char_boundary(max_bytes - ELLIPSIS.len());
    format!("{}{ELLIPSIS}", &text[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id<T: From<Uuid>>(n: u128) -> T {
        T::from(Uuid::from_u128(n))
    }

    #[test]
    fn session_scope_always_enforces_short_term_tier() {
        let draft = MemoryDraft {
            scope: MemoryScope::Session(id(1)),
            tier: MemoryTier::LongTerm,
            kind: MemoryKind::Semantic,
            topic: None,
            slot_key: None,
            content: "Active debug clue".into(),
            citations: Vec::new(),
            importance: None,
            pinned: false,
            ttl_days: None,
            source: MemorySource::Bot,
            source_bot: None,
            source_session: Some(id(1)),
            trust: MemoryTrust::AgentVerified,
        };
        assert_eq!(draft.effective_tier(), MemoryTier::ShortTerm);
    }

    #[test]
    fn actor_scope_enforces_visibility_and_write_permission_matrix() {
        let project_a: ProjectId = id(10);
        let project_b: ProjectId = id(11);
        let bot_a: BotId = id(20);
        let session_a: SessionId = id(30);
        let space_a = Space::in_project(bot_a, project_a);

        // Home bot reads all own tiers, writes own space/project/role/session, never Global or foreign project.
        let home = MemoryActorScope::home(space_a, Some("security-auditor".into()), session_a);
        assert!(
            home.authorize_write(&MemoryScope::Global, MemoryTier::LongTerm)
                .is_err()
        );
        assert!(
            home.authorize_write(&MemoryScope::Project(project_b), MemoryTier::LongTerm)
                .is_err()
        );
        assert!(
            home.authorize_write(
                &MemoryScope::Role {
                    template_id: "frontend-engineer".into(),
                    project: None,
                },
                MemoryTier::LongTerm,
            )
            .is_err()
        );
        assert!(
            home.authorize_write(
                &MemoryScope::Role {
                    template_id: "security-auditor".into(),
                    project: Some(project_a),
                },
                MemoryTier::LongTerm,
            )
            .is_ok()
        );
        assert!(
            home.authorize_write(
                &MemoryScope::Role {
                    template_id: "security-auditor".into(),
                    project: None,
                },
                MemoryTier::LongTerm,
            )
            .is_ok()
        );

        // Worker reads Global, Role (project + global), and Project, never Bot; cannot write directly.
        let worker = MemoryActorScope::worker(
            Some(project_a),
            Some("security-auditor".into()),
            id(31),
            false,
        );
        let readable = worker.readable_scopes();
        assert!(readable.contains(&MemoryScope::Global));
        assert!(readable.contains(&MemoryScope::Project(project_a)));
        assert!(readable.contains(&MemoryScope::Role {
            template_id: "security-auditor".into(),
            project: Some(project_a),
        }));
        assert!(readable.contains(&MemoryScope::Role {
            template_id: "security-auditor".into(),
            project: None,
        }));
        assert!(!readable.iter().any(|s| matches!(s, MemoryScope::Bot(_))));
        assert!(worker.resolve_read_scopes(MemoryReadScope::Bot).is_err());
        assert!(
            worker
                .authorize_write(&MemoryScope::Project(project_a), MemoryTier::ShortTerm)
                .is_err()
        );

        // Mission lead member may write active project memory and project-scoped role short-term notes.
        let lead =
            MemoryActorScope::worker(Some(project_a), Some("tech-lead".into()), id(32), true);
        assert!(
            lead.authorize_write(&MemoryScope::Project(project_a), MemoryTier::LongTerm)
                .is_ok()
        );
        let role_grant = lead
            .authorize_write(
                &MemoryScope::Role {
                    template_id: "tech-lead".into(),
                    project: Some(project_a),
                },
                MemoryTier::LongTerm,
            )
            .unwrap();
        assert_eq!(role_grant.tier, MemoryTier::ShortTerm);

        // GitHub-event automation run is capped to ShortTerm + Unverified on Project and cannot write RoleGlobal.
        let gh_run =
            MemoryActorScope::automation(space_a, Some("issue-sorter".into()), id(33), true);
        let gh_grant = gh_run
            .authorize_write(&MemoryScope::Project(project_a), MemoryTier::LongTerm)
            .unwrap();
        assert_eq!(gh_grant.tier, MemoryTier::ShortTerm);
        assert_eq!(gh_grant.trust, MemoryTrust::Unverified);
        assert!(
            gh_run
                .authorize_write(
                    &MemoryScope::Role {
                        template_id: "issue-sorter".into(),
                        project: None,
                    },
                    MemoryTier::ShortTerm,
                )
                .is_err()
        );

        // User may write everywhere including Global with UserVerified trust.
        let user = MemoryActorScope::user(Some(space_a), Some(project_a), None);
        let user_grant = user
            .authorize_write(&MemoryScope::Global, MemoryTier::LongTerm)
            .unwrap();
        assert_eq!(user_grant.trust, MemoryTrust::UserVerified);
        assert_eq!(user_grant.source, MemorySource::User);
    }

    #[test]
    fn salience_respects_pin_floor_procedural_permanence_and_short_term_decay() {
        let fresh_st = salience_score(
            MemoryTier::ShortTerm,
            MemoryKind::Semantic,
            0.4,
            false,
            0,
            0.0,
        );
        let week_st = salience_score(
            MemoryTier::ShortTerm,
            MemoryKind::Semantic,
            0.4,
            false,
            0,
            7.0,
        );
        assert!(fresh_st > week_st);

        let proc_day0 = salience_score(
            MemoryTier::LongTerm,
            MemoryKind::Procedural,
            0.75,
            false,
            0,
            0.0,
        );
        let proc_year = salience_score(
            MemoryTier::LongTerm,
            MemoryKind::Procedural,
            0.75,
            false,
            0,
            365.0,
        );
        assert!((proc_day0 - proc_year).abs() < 1e-6);

        let pinned_old = salience_score(
            MemoryTier::ShortTerm,
            MemoryKind::Episodic,
            0.1,
            true,
            0,
            100.0,
        );
        assert!(pinned_old >= 0.85);

        let reinforced = salience_score(
            MemoryTier::LongTerm,
            MemoryKind::Semantic,
            0.6,
            false,
            10,
            30.0,
        );
        let untouched = salience_score(
            MemoryTier::LongTerm,
            MemoryKind::Semantic,
            0.6,
            false,
            0,
            30.0,
        );
        assert!(reinforced > untouched);
    }

    #[test]
    fn append_normalizes_whitespace_and_deduplicates_lines() {
        let first = apply_memory_edit(
            None,
            MemoryEdit::Append,
            "\r\n- Build with   `cargo test`  \r\n\r\n\r\n- Use SQLite WAL.\n",
            None,
        )
        .unwrap();
        assert!(first.changed);
        assert_eq!(first.added_lines, 2);
        assert_eq!(first.skipped_duplicates, 0);
        assert_eq!(
            first.content,
            "- Build with   `cargo test`\n\n- Use SQLite WAL.\n"
        );

        let second = apply_memory_edit(
            Some(&first.content),
            MemoryEdit::Append,
            "-  Build with `cargo test`\n- Never push to main.\n- Never push to main.\n",
            None,
        )
        .unwrap();
        assert!(second.changed);
        assert_eq!(second.added_lines, 1);
        assert_eq!(second.skipped_duplicates, 2);
        assert_eq!(
            second.content,
            "- Build with   `cargo test`\n\n- Use SQLite WAL.\n- Never push to main.\n"
        );

        let third = apply_memory_edit(
            Some(&second.content),
            MemoryEdit::Append,
            "- Use SQLite WAL.",
            None,
        )
        .unwrap();
        assert!(!third.changed);
        assert_eq!(third.added_lines, 0);
        assert_eq!(third.skipped_duplicates, 1);
        assert_eq!(third.content, second.content);
    }

    #[test]
    fn targeted_replace_and_remove_require_exact_unique_match() {
        let existing = "- Build with make\n- Test with cargo\n- Build with make\n";
        assert_eq!(
            apply_memory_edit(
                Some(existing),
                MemoryEdit::Replace,
                "- Build with just",
                Some("- Build with make"),
            ),
            Err(MemoryError::AmbiguousTarget)
        );
        assert_eq!(
            apply_memory_edit(
                Some(existing),
                MemoryEdit::Replace,
                "- Build with just",
                Some("- Missing line"),
            ),
            Err(MemoryError::TargetNotFound)
        );
        assert_eq!(
            apply_memory_edit(Some(existing), MemoryEdit::Remove, "", None),
            Err(MemoryError::TargetRequired)
        );
        assert_eq!(
            apply_memory_edit(Some(existing), MemoryEdit::Remove, "", Some("   ")),
            Err(MemoryError::TargetRequired)
        );

        let replaced = apply_memory_edit(
            Some(existing),
            MemoryEdit::Replace,
            "- Test with scripts/check",
            Some("- Test with cargo"),
        )
        .unwrap();
        assert!(replaced.changed);
        assert_eq!(
            replaced.content,
            "- Build with make\n- Test with scripts/check\n- Build with make\n"
        );

        let removed = apply_memory_edit(
            Some(&replaced.content),
            MemoryEdit::Remove,
            "",
            Some("- Test with scripts/check"),
        )
        .unwrap();
        assert!(removed.changed);
        assert_eq!(removed.content, "- Build with make\n- Build with make\n");

        let cleared = apply_memory_edit(
            Some("- Sole fact\n"),
            MemoryEdit::Remove,
            "",
            Some("- Sole fact"),
        )
        .unwrap();
        assert!(cleared.changed);
        assert_eq!(cleared.content, "");
    }

    #[test]
    fn whole_replace_and_empty_checks_and_size_limit_are_enforced() {
        assert_eq!(
            apply_memory_edit(None, MemoryEdit::Append, " \n\t ", None),
            Err(MemoryError::Empty)
        );
        assert_eq!(
            apply_memory_edit(Some("old\n"), MemoryEdit::Replace, "  ", None),
            Err(MemoryError::Empty)
        );

        let whole =
            apply_memory_edit(Some("old\n"), MemoryEdit::Replace, "# Fresh\n- Fact", None).unwrap();
        assert!(whole.changed);
        assert_eq!(whole.content, "# Fresh\n- Fact\n");

        let huge = "x".repeat(MAX_MEMORY_BYTES + 1);
        let err = apply_memory_edit(None, MemoryEdit::Append, &huge, None).unwrap_err();
        assert!(matches!(
            err,
            MemoryError::TooLarge {
                limit: MAX_MEMORY_BYTES,
                ..
            }
        ));
    }

    #[test]
    fn excerpt_keeps_head_and_tail_within_line_and_byte_budgets_utf8_safely() {
        let lines: Vec<String> = (1..=100)
            .map(|n| format!("- 第{n}条记录：系统模块说明"))
            .collect();
        let raw = lines.join("\n");

        let full = excerpt_memory(&raw, MemoryBudget::PROJECT);
        assert!(full.truncated);

        let by_lines = excerpt_memory(
            &raw,
            MemoryBudget {
                max_lines: 20,
                max_bytes: 16 * 1024,
            },
        );
        assert!(by_lines.truncated);
        assert_eq!(by_lines.total_lines, 100);
        assert_eq!(by_lines.omitted_lines, 80);
        assert!(by_lines.text.contains("第1条记录"));
        assert!(by_lines.text.contains("第8条记录"));
        assert!(!by_lines.text.contains("第9条记录"));
        assert!(!by_lines.text.contains("第88条记录"));
        assert!(by_lines.text.contains("第89条记录"));
        assert!(by_lines.text.contains("第100条记录"));
        assert!(by_lines.text.contains("80 lines omitted"));

        let by_bytes = excerpt_memory(
            &raw,
            MemoryBudget {
                max_lines: 120,
                max_bytes: 512,
            },
        );
        assert!(by_bytes.truncated);
        assert!(by_bytes.text.len() <= 512);
        assert!(by_bytes.text.contains("第1条记录"));
        assert!(by_bytes.text.contains("第100条记录"));

        let giant = format!("{}\n{}", "中".repeat(500), "文".repeat(500));
        let clipped = excerpt_memory(
            &giant,
            MemoryBudget {
                max_lines: 10,
                max_bytes: 120,
            },
        );
        assert!(clipped.truncated);
        assert!(clipped.text.len() <= 120);
    }

    #[test]
    fn topic_validation_blocks_traversal_and_control_characters() {
        assert!(is_valid_topic("architecture"));
        assert!(is_valid_topic("rust-memory_v2"));
        assert!(!is_valid_topic(""));
        assert!(!is_valid_topic(".hidden"));
        assert!(!is_valid_topic("../escape"));
        assert!(!is_valid_topic("a/b"));
        assert!(!is_valid_topic("a\\b"));
        assert!(!is_valid_topic("bad\nname"));
    }
}
