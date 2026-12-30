//! Shared 3-tier memory tools (`read_memory`, `remember`), project memory writes, and
//! lightweight revision tracking for zero-restart freshness hints across concurrent sessions.

use std::collections::HashMap;

use mia_bridge::{Responder, ToolResult};
use mia_domain::{
    Act, BotFile, MemoryEdit, MemoryReadScope, MemoryScope, ProjectId, Refused, Session, SessionId,
    Space,
};
use mia_store::BotFileError;

use crate::core::Core;

/// Structured arguments for an atomic `remember` tool call.
pub struct MemoryUpdate {
    pub scope: MemoryScope,
    pub topic: Option<String>,
    pub mode: MemoryEdit,
    pub text: String,
    pub target: Option<String>,
}

/// Identifies one mutable shared memory bucket tracked for freshness notifications.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MemoryKey {
    Space(Space),
    Project(ProjectId),
}

/// Monotonic in-memory revision counters per bot space and per project.
#[derive(Default)]
pub struct MemoryVersions {
    revs: HashMap<MemoryKey, u64>,
}

/// Last-seen shared memory revisions for one running session program.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemorySnapshot {
    pub space: u64,
    pub general: u64,
    pub project: u64,
}

impl MemoryVersions {
    pub fn bump_space(&mut self, space: Space) -> u64 {
        let rev = self.revs.entry(MemoryKey::Space(space)).or_insert(0);
        *rev += 1;
        *rev
    }

    pub fn bump_project(&mut self, project: ProjectId) -> u64 {
        let rev = self.revs.entry(MemoryKey::Project(project)).or_insert(0);
        *rev += 1;
        *rev
    }

    fn space_rev(&self, space: Space) -> u64 {
        self.revs
            .get(&MemoryKey::Space(space))
            .copied()
            .unwrap_or_default()
    }

    fn project_rev(&self, project: ProjectId) -> u64 {
        self.revs
            .get(&MemoryKey::Project(project))
            .copied()
            .unwrap_or_default()
    }

    pub fn snapshot(&self, session: &Session) -> MemorySnapshot {
        let project = session
            .project
            .or_else(|| session.space().and_then(|space| space.project));
        if session.is_worker() {
            return MemorySnapshot {
                space: 0,
                general: 0,
                project: project.map_or(0, |id| self.project_rev(id)),
            };
        }
        let Some(space) = session.space() else {
            return MemorySnapshot::default();
        };
        MemorySnapshot {
            space: self.space_rev(space),
            general: self.space_rev(Space::without_project(space.bot)),
            project: project.map_or(0, |id| self.project_rev(id)),
        }
    }
}

impl Core {
    pub fn memory_snapshot_for(&self, id: SessionId) -> MemorySnapshot {
        self.known(id)
            .map(|session| self.memory_versions.snapshot(session))
            .unwrap_or_default()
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
        "\n\n(Mia: shared memory was updated — call `read_memory` if needed.)".into()
    }

    pub fn note_bot_file_written(&mut self, space: Space, file: &BotFile) {
        match file {
            BotFile::Identity => {}
            BotFile::Memory | BotFile::Topic(_) => {
                self.memory_versions.bump_space(space);
            }
            BotFile::ProjectMemory | BotFile::ProjectTopic(_) => {
                if let Some(project) = space.project {
                    self.memory_versions.bump_project(project);
                }
            }
        }
    }

    pub fn write_project_memory(
        &mut self,
        project: ProjectId,
        topic: Option<&str>,
        seen: Option<&str>,
        text: &str,
    ) -> Result<(), Refused> {
        self.ledger
            .workbench()
            .project(project)
            .ok_or(Refused::Gone)?;
        let folder = self
            .ledger
            .project_folder(project)
            .map_err(BotFileError::from);
        let written = folder.and_then(|folder| folder.write(topic, seen, text));
        written.map_err(map_bot_file_error)?;
        self.memory_versions.bump_project(project);
        Ok(())
    }

    /// Reads shared memory files on a background thread and returns the latest on-disk contents.
    pub fn read_memory(
        &mut self,
        session: SessionId,
        scope: Option<MemoryReadScope>,
        topic: Option<String>,
        answer: Responder<ToolResult>,
    ) {
        let known = match self.known(session).cloned() {
            Ok(session) => session,
            Err(_) => {
                return self.answer_call(session, Err("This session is over.".into()), answer);
            }
        };
        if known.is_worker() {
            let scope = scope.unwrap_or(MemoryReadScope::Project);
            if scope != MemoryReadScope::Project {
                return self.answer_call(
                    session,
                    Err(
                        "Workers may only read `project` shared memory, not bot-personal memory."
                            .into(),
                    ),
                    answer,
                );
            }
            let Some(project) = known
                .project
                .or_else(|| known.space().and_then(|space| space.project))
            else {
                return self.answer_call(
                    session,
                    Err("This worker belongs to no project, so there is no project memory.".into()),
                    answer,
                );
            };
            let folder = match self.ledger.project_folder(project) {
                Ok(folder) => folder,
                Err(error) => {
                    return self.answer_call(
                        session,
                        Err(format!("Project memory could not be opened: {error}.")),
                        answer,
                    );
                }
            };
            return self.in_background(
                move || read_project_memory(&folder, topic.as_deref()),
                move |core, result| {
                    if result.is_ok() {
                        let current = core.memory_snapshot_for(session);
                        if let Some(program) = core.programs.get_mut(&session) {
                            program.seen_memory.project = current.project;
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

        let Some(space) = known.space() else {
            return self.answer_call(session, Err("This session has no bot.".into()), answer);
        };
        let requested_scope = scope.unwrap_or(MemoryReadScope::All);
        if requested_scope == MemoryReadScope::Project && space.project.is_none() {
            return self.answer_call(
                session,
                Err("This session belongs to no project, so there is no project memory.".into()),
                answer,
            );
        }
        let folder = match self.ledger.space_folder(space) {
            Ok(folder) => folder,
            Err(error) => {
                return self.answer_call(
                    session,
                    Err(format!("Memory could not be opened: {error}.")),
                    answer,
                );
            }
        };
        let general = match space.project {
            Some(_) => match self.ledger.space_folder(Space::without_project(space.bot)) {
                Ok(folder) => Some(folder),
                Err(error) => {
                    return self.answer_call(
                        session,
                        Err(format!("General memory could not be opened: {error}.")),
                        answer,
                    );
                }
            },
            None => None,
        };
        self.in_background(
            move || read_bot_memory(&folder, general.as_ref(), requested_scope, topic.as_deref()),
            move |core, result| {
                if result.is_ok() {
                    let current = core.memory_snapshot_for(session);
                    if let Some(program) = core.programs.get_mut(&session) {
                        match requested_scope {
                            MemoryReadScope::All => program.seen_memory = current,
                            MemoryReadScope::Bot => {
                                program.seen_memory.space = current.space;
                                if space.project.is_none() {
                                    program.seen_memory.general = current.general;
                                }
                            }
                            MemoryReadScope::Project => {
                                program.seen_memory.project = current.project;
                            }
                            MemoryReadScope::General => {
                                program.seen_memory.general = current.general;
                            }
                        }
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

    /// Atomically updates shared bot or project memory on a background thread.
    pub fn remember(
        &mut self,
        session: SessionId,
        update: MemoryUpdate,
        answer: Responder<ToolResult>,
    ) {
        let MemoryUpdate {
            scope,
            topic,
            mode,
            text,
            target,
        } = update;
        let known = match self.known(session).cloned() {
            Ok(session) => session,
            Err(_) => {
                return self.answer_call(session, Err("This session is over.".into()), answer);
            }
        };
        if known.is_worker() {
            return self.answer_call(
                session,
                Err(
                    "Nothing was remembered: workers cannot edit shared memory directly. Include \
                     durable findings in your `report` so your bot can record them."
                        .into(),
                ),
                answer,
            );
        }
        let Some(space) = known.space() else {
            return self.answer_call(session, Err("This session has no bot.".into()), answer);
        };
        let file = match (scope, topic) {
            (MemoryScope::Bot, None) => BotFile::Memory,
            (MemoryScope::Bot, Some(topic)) => BotFile::Topic(topic),
            (MemoryScope::Project, None) => {
                if space.project.is_none() {
                    return self.answer_call(
                        session,
                        Err(
                            "Nothing was remembered: this session belongs to no project, so there \
                             is no project memory. Use scope `bot` instead."
                                .into(),
                        ),
                        answer,
                    );
                }
                BotFile::ProjectMemory
            }
            (MemoryScope::Project, Some(topic)) => {
                if space.project.is_none() {
                    return self.answer_call(
                        session,
                        Err(
                            "Nothing was remembered: this session belongs to no project, so there \
                             is no project memory. Use scope `bot` instead."
                                .into(),
                        ),
                        answer,
                    );
                }
                BotFile::ProjectTopic(topic)
            }
        };
        let folder = match self.ledger.space_folder(space) {
            Ok(folder) => folder,
            Err(error) => {
                return self.answer_call(
                    session,
                    Err(format!("Nothing was remembered: {error}.")),
                    answer,
                );
            }
        };
        let edited_file = file.clone();
        self.in_background(
            move || folder.edit(&edited_file, mode, &text, target.as_deref()),
            move |core, result| {
                let told = match result {
                    Ok(outcome) => {
                        let label = describe_file(&file);
                        if outcome.changed {
                            core.note_bot_file_written(space, &file);
                            let current = core.memory_snapshot_for(session);
                            if let Some(program) = core.programs.get_mut(&session) {
                                match scope {
                                    MemoryScope::Bot => {
                                        program.seen_memory.space = current.space;
                                        if space.project.is_none() {
                                            program.seen_memory.general = current.general;
                                        }
                                    }
                                    MemoryScope::Project => {
                                        program.seen_memory.project = current.project;
                                    }
                                }
                            }
                            let detail = match mode {
                                MemoryEdit::Append if outcome.skipped_duplicates > 0 => format!(
                                    " ({} added, {} duplicate skipped)",
                                    outcome.added_lines, outcome.skipped_duplicates
                                ),
                                MemoryEdit::Append => format!(" ({} added)", outcome.added_lines),
                                MemoryEdit::Replace | MemoryEdit::Remove => String::new(),
                            };
                            Ok((Act::Noted(file), format!("Updated {label}{detail}.")))
                        } else {
                            let detail = if outcome.skipped_duplicates > 0 {
                                format!(
                                    " ({} duplicate already present)",
                                    outcome.skipped_duplicates
                                )
                            } else {
                                String::new()
                            };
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
}

pub(crate) fn map_bot_file_error(error: BotFileError) -> Refused {
    match error {
        BotFileError::Changed => Refused::Changed,
        error => Refused::NotWritten(error.to_string()),
    }
}

fn read_project_memory(
    folder: &mia_store::ProjectFolder,
    topic: Option<&str>,
) -> Result<String, String> {
    if let Some(topic) = topic {
        let text = folder
            .read(Some(topic))
            .map_err(|error| format!("Project topic could not be read: {error}."))?;
        return match text {
            Some(text) if !text.trim().is_empty() => Ok(format!(
                "<project-topic name=\"{topic}\">\n{}\n</project-topic>",
                text.trim_end()
            )),
            _ => {
                let topics = folder.topics().unwrap_or_default();
                Ok(missing_topic(topic, "project", &topics))
            }
        };
    }
    let text = folder
        .read(None)
        .map_err(|error| format!("Project memory could not be read: {error}."))?
        .unwrap_or_default();
    let topics = folder.topics().unwrap_or_default();
    let mut out = if text.trim().is_empty() {
        "Project memory is empty.".to_owned()
    } else {
        format!("<project-memory>\n{}\n</project-memory>", text.trim_end())
    };
    if !topics.is_empty() {
        out += &format!("\nProject topics: {}", topics.join(", "));
    }
    Ok(out)
}

fn read_bot_memory(
    folder: &mia_store::SpaceFolder,
    general: Option<&mia_store::SpaceFolder>,
    scope: MemoryReadScope,
    topic: Option<&str>,
) -> Result<String, String> {
    if let Some(topic) = topic {
        return read_bot_topic(folder, general, scope, topic);
    }
    let mut sections = Vec::new();
    let include_project = matches!(scope, MemoryReadScope::Project | MemoryReadScope::All);
    let include_general = matches!(scope, MemoryReadScope::General | MemoryReadScope::All);
    let include_bot = matches!(scope, MemoryReadScope::Bot | MemoryReadScope::All);

    if include_project && let Some(project) = folder.project() {
        sections.push(read_project_memory(project, None)?);
    }
    if include_general && (general.is_some() || scope == MemoryReadScope::General) {
        let general_folder = general.unwrap_or(folder);
        let text = general_folder
            .read(&BotFile::Memory)
            .map_err(|error| format!("General memory could not be read: {error}."))?
            .unwrap_or_default();
        let topics = general_folder.topics().unwrap_or_default();
        if !text.trim().is_empty() || !topics.is_empty() || scope == MemoryReadScope::General {
            let mut section = if text.trim().is_empty() {
                "General memory is empty.".to_owned()
            } else {
                format!(
                    "<memory-of-all-projects>\n{}\n</memory-of-all-projects>",
                    text.trim_end()
                )
            };
            if !topics.is_empty() {
                section += &format!("\nGeneral topics: {}", topics.join(", "));
            }
            sections.push(section);
        }
    }
    if include_bot {
        let text = folder
            .read(&BotFile::Memory)
            .map_err(|error| format!("Bot memory could not be read: {error}."))?
            .unwrap_or_default();
        let topics = folder.topics().unwrap_or_default();
        let mut section = if text.trim().is_empty() {
            "Bot memory is empty.".to_owned()
        } else {
            format!("<memory>\n{}\n</memory>", text.trim_end())
        };
        if !topics.is_empty() {
            section += &format!("\nBot topics: {}", topics.join(", "));
        }
        sections.push(section);
    }
    if sections.is_empty() {
        return Ok("No memory has been noted yet.".into());
    }
    Ok(sections.join("\n\n"))
}

fn read_bot_topic(
    folder: &mia_store::SpaceFolder,
    general: Option<&mia_store::SpaceFolder>,
    scope: MemoryReadScope,
    topic: &str,
) -> Result<String, String> {
    match scope {
        MemoryReadScope::Project => {
            let project = folder
                .project()
                .ok_or_else(|| "This session belongs to no project.".to_owned())?;
            read_project_memory(project, Some(topic))
        }
        MemoryReadScope::Bot => {
            let text = folder
                .read(&BotFile::Topic(topic.into()))
                .map_err(|error| format!("Topic could not be read: {error}."))?;
            match text {
                Some(text) if !text.trim().is_empty() => Ok(format!(
                    "<topic name=\"{topic}\">\n{}\n</topic>",
                    text.trim_end()
                )),
                _ => {
                    let topics = folder.topics().unwrap_or_default();
                    Ok(missing_topic(topic, "bot", &topics))
                }
            }
        }
        MemoryReadScope::General => {
            let general_folder = general.unwrap_or(folder);
            let text = general_folder
                .read(&BotFile::Topic(topic.into()))
                .map_err(|error| format!("Topic could not be read: {error}."))?;
            match text {
                Some(text) if !text.trim().is_empty() => Ok(format!(
                    "<general-topic name=\"{topic}\">\n{}\n</general-topic>",
                    text.trim_end()
                )),
                _ => {
                    let topics = general_folder.topics().unwrap_or_default();
                    Ok(missing_topic(topic, "general", &topics))
                }
            }
        }
        MemoryReadScope::All => {
            let mut found = Vec::new();
            if let Some(project) = folder.project()
                && let Some(text) = project
                    .read(Some(topic))
                    .map_err(|error| format!("Project topic could not be read: {error}."))?
                && !text.trim().is_empty()
            {
                found.push(format!(
                    "<project-topic name=\"{topic}\">\n{}\n</project-topic>",
                    text.trim_end()
                ));
            }
            if let Some(text) = folder
                .read(&BotFile::Topic(topic.into()))
                .map_err(|error| format!("Topic could not be read: {error}."))?
                && !text.trim().is_empty()
            {
                found.push(format!(
                    "<topic name=\"{topic}\">\n{}\n</topic>",
                    text.trim_end()
                ));
            }
            if let Some(general_folder) = general
                && let Some(text) = general_folder
                    .read(&BotFile::Topic(topic.into()))
                    .map_err(|error| format!("Topic could not be read: {error}."))?
                && !text.trim().is_empty()
            {
                found.push(format!(
                    "<general-topic name=\"{topic}\">\n{}\n</general-topic>",
                    text.trim_end()
                ));
            }
            if !found.is_empty() {
                return Ok(found.join("\n\n"));
            }
            let mut available = folder.topics().unwrap_or_default();
            available.extend(folder.project_topics().unwrap_or_default());
            if let Some(general_folder) = general {
                available.extend(general_folder.topics().unwrap_or_default());
            }
            available.sort();
            available.dedup();
            Ok(missing_topic(topic, "shared", &available))
        }
    }
}

fn missing_topic(topic: &str, scope: &str, available: &[String]) -> String {
    if available.is_empty() {
        format!("There is no {scope} topic `{topic}` yet.")
    } else {
        format!(
            "There is no {scope} topic `{topic}`. Available topics: {}.",
            available.join(", ")
        )
    }
}

fn describe_file(file: &BotFile) -> String {
    match file {
        BotFile::Identity => "identity".into(),
        BotFile::Memory => "bot memory".into(),
        BotFile::Topic(topic) => format!("bot topic `{topic}`"),
        BotFile::ProjectMemory => "project memory".into(),
        BotFile::ProjectTopic(topic) => format!("project topic `{topic}`"),
    }
}
