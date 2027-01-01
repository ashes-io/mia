//! Template-driven specialist resolution, gender-matched name and portrait generation, automatic
//! project coordinator creation, and `@`-mention routing for `ProjectCommand::Say`.

use std::sync::atomic::{AtomicU64, Ordering};

use mia_domain::{
    AgentChoice, AgentId, AgentSettings, Bot, BotFile, BotTemplate, Duty, Gender, MissionSettings,
    Mode, Obstacle, PermissionMode, Portrait, ProjectId, Refused, Role, Selection, Session,
    SessionId, Setup, Space, TemplateSettings, Words,
};
use mia_language::{Language, is_cjk};
use uuid::Uuid;

use crate::{
    bots::is_same_name,
    core::{Core, all_agents, new_id},
    launch::find,
};

struct Rng(u64);

impl Rng {
    fn new(seed: u128) -> Self {
        Self((seed as u64) ^ ((seed >> 64) as u64).rotate_left(32))
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn index(&mut self, len: usize) -> usize {
        (self.next_u64() as usize) % len
    }
}

/// Fresh entropy mixed with a monotonic counter so rapid successive spawns never collide.
pub fn next_seed() -> u128 {
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let step = COUNTER.fetch_add(1, Ordering::Relaxed) as u128;
    Uuid::now_v7().as_u128() ^ step.wrapping_mul(0x9E37_79B9_7F4A_7C15_F39C_C060_5CED_C835)
}

pub fn hash_hint(text: &str) -> u128 {
    let mut h: u128 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        h ^= byte as u128;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h
}

impl Core {
    /// Active language for localized built-in template positions/jobs and auto-generated bot names.
    pub fn template_language(&self) -> Language {
        let settings: TemplateSettings = self.setting(TemplateSettings::NAME);
        let chosen = settings
            .language
            .as_deref()
            .map(str::trim)
            .filter(|it| !it.is_empty());
        match chosen {
            Some(tag) => Language::of_tag(tag),
            None => Language::of_user(self.ledger.workbench()),
        }
    }

    /// Effective templates (`BUILTIN_TEMPLATES` localized in the active language with user
    /// overrides + `custom` templates).
    pub fn effective_templates(&self) -> Vec<BotTemplate> {
        let settings: TemplateSettings = self.setting(TemplateSettings::NAME);
        self.template_language().effective_templates(&settings)
    }

    /// Enabled templates (`effective_templates` with user-disabled built-in templates filtered
    /// out). `tech-lead` is always included.
    pub fn enabled_templates(&self) -> Vec<BotTemplate> {
        let settings: TemplateSettings = self.setting(TemplateSettings::NAME);
        self.template_language()
            .effective_enabled_templates(&settings)
    }

    pub fn template_by_id(&self, id: &str) -> Option<BotTemplate> {
        let wanted = id.trim();
        self.effective_templates()
            .into_iter()
            .find(|tpl| is_same_name(&tpl.id, wanted))
    }

    /// Whether `space` is driven by template auto-generation.
    pub fn is_template_space(&self, space: Space) -> bool {
        self.ledger
            .workbench()
            .homes(space)
            .any(|home| home.template.is_some())
    }

    /// Whether `session` (or its space) is driven by template auto-generation.
    pub fn is_template_session(&self, session: SessionId) -> bool {
        self.known(session).is_ok_and(|known| {
            known.template.is_some()
                || known
                    .space()
                    .is_some_and(|space| self.is_template_space(space))
        })
    }

    /// Resolves the best-fitting [`BotTemplate`] by explicit `requested` ID/position, or else by
    /// `duty` and keyword affinity against `hint`.
    pub fn resolve_template(
        &self,
        requested: Option<&str>,
        duty: Option<&Duty>,
        hint: &str,
        seed: u128,
    ) -> BotTemplate {
        let effective = self.effective_templates();
        let enabled = self.enabled_templates();
        if let Some(req) = requested.map(str::trim).filter(|it| !it.is_empty()) {
            if let Some(exact) = effective.iter().find(|tpl| is_same_name(&tpl.id, req)) {
                return exact.clone();
            }
            if let Some(by_pos) = effective
                .iter()
                .find(|tpl| template_matches_label(tpl, req))
            {
                return by_pos.clone();
            }
        }

        let candidates: Vec<&BotTemplate> = match duty {
            Some(wanted) => {
                let matching: Vec<_> = enabled.iter().filter(|tpl| tpl.duty == *wanted).collect();
                if !matching.is_empty() {
                    matching
                } else {
                    let all_matching: Vec<_> =
                        effective.iter().filter(|tpl| tpl.duty == *wanted).collect();
                    if !all_matching.is_empty() {
                        all_matching
                    } else {
                        let MissionSettings { duties, .. } = self.setting(MissionSettings::NAME);
                        let manner = wanted.manner(&duties);
                        enabled
                            .iter()
                            .filter(|tpl| {
                                tpl.duty.manner(&duties) == manner && tpl.id != "tech-lead"
                            })
                            .collect()
                    }
                }
            }
            None => enabled.iter().filter(|tpl| tpl.id != "tech-lead").collect(),
        };
        let pool = if candidates.is_empty() {
            effective.iter().collect()
        } else {
            candidates
        };

        let mut best_score = 0_u32;
        let mut best: Vec<&BotTemplate> = Vec::new();
        for tpl in &pool {
            let score = affinity_score(tpl, hint);
            if score > best_score {
                best_score = score;
                best.clear();
                best.push(*tpl);
            } else if score > 0 && score == best_score {
                best.push(*tpl);
            }
        }
        let mix = seed ^ hash_hint(hint);
        if !best.is_empty() {
            return best[(mix as usize) % best.len()].clone();
        }
        if duty.is_none()
            && let Some(builder) = pool.iter().copied().find(|tpl| tpl.duty == Duty::Build)
        {
            return builder.clone();
        }
        pool[0].clone()
    }

    /// Generates a collision-free, gender-matched `(given_name, Person portrait)`.
    pub fn generate_persona(&self, project: Option<ProjectId>, seed: u128) -> (String, Portrait) {
        let language = self.template_language();
        let workbench = self.ledger.workbench();
        let mut rng = Rng::new(seed);
        let gender = Gender::ALL[rng.index(Gender::ALL.len())];

        let mut taken_portraits: Vec<Portrait> =
            workbench.bots.iter().map(|bot| bot.portrait).collect();
        let mut taken_names: Vec<String> = workbench
            .bots
            .iter()
            .map(|bot| bot.name.trim().to_lowercase())
            .collect();

        for session in &workbench.sessions {
            if project.is_none_or(|proj| session.in_project(proj)) {
                if let Some(portrait) = session.portrait {
                    taken_portraits.push(portrait);
                }
                let title = session.title.trim();
                if !title.is_empty() {
                    taken_names.push(title.to_lowercase());
                }
            }
        }
        for mission in &workbench.missions {
            if project.is_none() || mission.space.project == project {
                for member in &mission.members {
                    taken_portraits.push(member.portrait);
                }
            }
        }

        let portrait = Portrait::random_person(gender, rng.next_u64() as u128, &taken_portraits);
        let all_names: Vec<&str> = language.given_names(gender).collect();
        let is_taken = |candidate: &str| {
            let lower = candidate.to_lowercase();
            taken_names.contains(&lower)
        };
        let free: Vec<&str> = all_names
            .iter()
            .copied()
            .filter(|it| !is_taken(it))
            .collect();
        let name = if !free.is_empty() {
            free[rng.index(free.len())].to_owned()
        } else {
            let base = all_names[rng.index(all_names.len())];
            (2..)
                .map(|number| format!("{base} {number}"))
                .find(|candidate| !is_taken(candidate))
                .expect("numbered fallback terminates")
        };
        (name, portrait)
    }

    /// Whether `id` is a known, tool-capable agent whose CLI is installed.
    pub fn is_agent_able(&self, id: &AgentId) -> bool {
        let Some((agent, profile)) = self.agent(id) else {
            return false;
        };
        let has_tools = [&profile.chat, &profile.terminal]
            .into_iter()
            .flatten()
            .any(|cap| cap.has_tools);
        if !has_tools {
            return false;
        }
        let mut settings: AgentSettings = self.setting(AgentSettings::NAME);
        let prefs = settings.agents.remove(id).unwrap_or_default();
        find(&*agent, prefs, &*self.keyring).is_ok()
    }

    pub fn setup_for_agent(
        &self,
        choice: AgentChoice,
    ) -> Result<(AgentChoice, Mode, PermissionMode), Refused> {
        let (_, profile) = self
            .agent(&choice.agent)
            .ok_or_else(|| Obstacle::UnknownAgent(choice.agent.0.clone()))?;
        let settings: AgentSettings = self.setting(AgentSettings::NAME);
        let mode = self.mode(&choice.agent, None)?;
        let mut permission = settings
            .agents
            .get(&choice.agent)
            .map(|p| p.permission)
            .unwrap_or_default();
        if self
            .check_permission(&choice.agent, mode, permission)
            .is_err()
        {
            permission = profile
                .capabilities(mode)
                .and_then(|cap| cap.permissions.first().copied())
                .unwrap_or_default();
        }
        Ok((choice, mode, permission))
    }

    pub fn default_setup_for_template(
        &self,
        template: &BotTemplate,
    ) -> Result<(AgentChoice, Mode, PermissionMode), Refused> {
        if let Some(choice) = &template.agent
            && self.is_agent_able(&choice.agent)
        {
            return self.setup_for_agent(choice.clone());
        }
        self.usual_setup()
    }

    /// A bot as it begins something new: as the user has set it up, or with the usual agent while
    /// they have blocked its own. It may do no more then than before.
    pub fn as_it_runs(&self, bot: &Bot) -> Bot {
        let mut bot = bot.clone();
        if self.is_blocked(&bot.agent.agent)
            && let Ok((agent, mode, _)) = self.usual_setup()
        {
            if self
                .check_permission(&agent.agent, mode, bot.permission)
                .is_err()
            {
                bot.permission = PermissionMode::Ask;
            }
            (bot.agent, bot.mode) = (agent, Some(mode));
        }
        bot
    }

    /// How somebody is run for whom nothing is chosen.
    fn usual_setup(&self) -> Result<(AgentChoice, Mode, PermissionMode), Refused> {
        let settings: AgentSettings = self.setting(AgentSettings::NAME);
        if let Some(default_id) = settings.usual_agent()
            && self.agent(default_id).is_some()
        {
            let choice = AgentChoice {
                agent: default_id.clone(),
                selection: Selection::default(),
            };
            return self.setup_for_agent(choice);
        }
        if let Some(existing) = self
            .ledger
            .workbench()
            .bots
            .last()
            .map(|bot| bot.agent.clone())
            && self.is_agent_able(&existing.agent)
        {
            return self.setup_for_agent(AgentChoice {
                agent: existing.agent,
                selection: Selection::default(),
            });
        }
        let known = all_agents(&self.agents, &settings);
        let known = known.iter().map(|agent| agent.profile().id);
        let known: Vec<_> = known.filter(|id| !settings.is_blocked(id)).collect();
        let able = known.iter().find(|id| self.is_agent_able(id));
        let agent = able.or(known.first()).ok_or(Obstacle::Blocked)?.clone();
        self.setup_for_agent(AgentChoice {
            agent,
            selection: Selection::default(),
        })
    }

    fn find_project_bot_home(&self, project: ProjectId, template_id: &str) -> Option<SessionId> {
        let workbench = self.ledger.workbench();
        let by_template = workbench
            .spaces_in(project)
            .filter_map(|space| workbench.home(space))
            .find(|home| {
                !home.archived
                    && home
                        .template
                        .as_deref()
                        .is_some_and(|id| is_same_name(id, template_id))
            })
            .map(|home| home.id);
        by_template.or_else(|| {
            (template_id == "tech-lead")
                .then(|| {
                    workbench
                        .spaces_in(project)
                        .filter_map(|space| workbench.home(space))
                        .find(|home| home.template.is_none())
                        .map(|home| home.id)
                })
                .flatten()
        })
    }

    fn spawn_template_bot_session(
        &mut self,
        project: ProjectId,
        tpl: BotTemplate,
        id: SessionId,
        title: Option<String>,
        setup: Option<Setup>,
    ) -> Result<SessionId, Refused> {
        let (agent, mode, permission) = match setup {
            Some(setup) => {
                let mode = self.mode(&setup.agent.agent, setup.mode)?;
                self.check_permission(&setup.agent.agent, mode, setup.permission)?;
                (setup.agent, mode, setup.permission)
            }
            None => self.default_setup_for_template(&tpl)?,
        };
        let (name, portrait) = self.generate_persona(Some(project), next_seed());
        let bot_id = new_id();
        let bot = Bot {
            id: bot_id,
            name: name.clone(),
            position: tpl.position.clone(),
            job: tpl.job.clone(),
            portrait,
            agent: agent.clone(),
            mode: Some(mode),
            permission,
            paused: false,
            paused_in: Default::default(),
            browser: true,
            template: Some(tpl.id.clone()),
        };
        let space = Space::in_project(bot_id, project);
        self.write_bot_file(space, &BotFile::Identity, None, &tpl.identity)?;
        self.ledger.add(bot);
        let session = Session {
            title: title.unwrap_or(name),
            mode,
            permission,
            portrait: Some(portrait),
            position: (!tpl.position.trim().is_empty()).then(|| tpl.position.clone()),
            template: Some(tpl.id),
            ..Session::new(id, Role::Home(space), agent, self.now())
        };
        self.ledger.add(session);
        Ok(id)
    }

    /// Opens a new concurrent `Role::Home(space)` session on an existing bot, sharing only its
    /// Identity and Memory.
    pub(crate) fn open_bot_home_session(
        &mut self,
        id: SessionId,
        space: Space,
        title: String,
    ) -> Result<SessionId, Refused> {
        let (agent, mode, permission, portrait, position, template) = {
            let workbench = self.ledger.workbench();
            let bot = workbench.bot(space.bot).ok_or(Refused::Gone)?;
            let bot = self.as_it_runs(bot);
            let mode = self.mode(&bot.agent.agent, bot.mode)?;
            let template = bot.template.clone().or_else(|| {
                workbench
                    .sessions
                    .iter()
                    .find(|s| s.space() == Some(space) && s.template.is_some())
                    .and_then(|s| s.template.clone())
            });
            (
                bot.agent.clone(),
                mode,
                bot.permission,
                Some(bot.portrait),
                (!bot.position.trim().is_empty()).then(|| bot.position.clone()),
                template,
            )
        };
        let session = Session {
            title,
            mode,
            permission,
            portrait,
            position,
            template,
            ..Session::new(id, Role::Home(space), agent, self.now())
        };
        self.ledger.add(session);
        Ok(id)
    }

    fn session_is_in_mission_or_proposal(&self, session: SessionId) -> bool {
        let workbench = self.ledger.workbench();
        workbench.mission_of_session(session).is_some()
            || workbench.proposal_of_session(session).is_some()
    }

    /// Ensures an active `Bot` + `Space::in_project(bot, project)` + `Home` session exists in
    /// `project` for `template_id`, creating one automatically on demand if absent.
    pub fn ensure_project_bot(
        &mut self,
        project: ProjectId,
        template_id: &str,
    ) -> Result<SessionId, Refused> {
        let tpl = self
            .template_by_id(template_id)
            .unwrap_or_else(|| self.resolve_template(Some(template_id), Some(&Duty::Lead), "", 1));

        if let Some(home_id) = self.find_project_bot_home(project, &tpl.id) {
            let bot_info = self
                .known(home_id)
                .ok()
                .and_then(Session::bot)
                .and_then(|id| self.ledger.workbench().bot(id))
                .map(|bot| (bot.id, bot.portrait, bot.position.clone()));
            if let Some((bot_id, _, _)) = &bot_info
                && let Some(bot) = self.ledger.edit::<Bot>(*bot_id)
                && bot.template.is_none()
            {
                bot.template = Some(tpl.id.clone());
            }
            if let Ok(home) = self.existing(home_id) {
                if let Some((_, portrait, pos)) = bot_info {
                    home.portrait.get_or_insert(portrait);
                    if home.position.is_none() {
                        let label = if pos.trim().is_empty() {
                            tpl.position.clone()
                        } else {
                            pos
                        };
                        home.position = Some(label);
                    }
                }
                home.template.get_or_insert_with(|| tpl.id.clone());
            }
            let space = self.known(home_id)?.space();
            return space.map_or(Ok(home_id), |space| self.home(space));
        }

        self.spawn_template_bot_session(project, tpl, new_id(), None, None)
    }

    /// Handles `ProjectCommand::StartSession { id, project, words }`: opens a brand-new isolated
    /// task session with caller-chosen `id`. An `@<ExistingBot>` prefix opens a new concurrent
    /// `Role::Home` line on that existing bot (sharing only Identity & Memory); otherwise Mia
    /// auto-spawns a fresh dedicated Bot from the `@`-mentioned template or `"tech-lead"`.
    /// `setup` says how that one is run. Whoever is there already keeps their agent, and may do
    /// in this session what the user allows, as far as their agent knows it.
    pub fn start_project_session(
        &mut self,
        id: SessionId,
        project: ProjectId,
        words: Words,
        setup: Option<Setup>,
    ) -> Result<(), Refused> {
        let known = self
            .ledger
            .workbench()
            .project(project)
            .ok_or(Refused::Gone)?;
        if !known.trusted {
            return Err(Obstacle::NotTrusted.into());
        }
        if words.is_empty() {
            return Err(Refused::Empty);
        }

        if let Some((_, existing_space)) = self.match_existing_mention(project, &words.text) {
            if self.ledger.workbench().is_paused(existing_space) {
                return Err(Refused::BotPaused);
            }
            self.take_pictures(id, &words)?;
            self.open_bot_home_session(id, existing_space, String::new())?;
            if let Some(Setup { permission, .. }) = setup {
                let line = self.known(id)?;
                let known = self.check_permission(&line.agent.agent, line.mode, permission);
                if known.is_ok() {
                    self.existing(id)?.permission = permission;
                }
            }
            return self.say(id, words, false);
        }

        let tpl_id = self
            .match_template_mention(&words.text)
            .unwrap_or_else(|| "tech-lead".into());
        let tpl = self
            .template_by_id(&tpl_id)
            .unwrap_or_else(|| self.resolve_template(Some(&tpl_id), Some(&Duty::Lead), "", 1));
        self.take_pictures(id, &words)?;
        self.spawn_template_bot_session(project, tpl, id, Some(String::new()), setup)?;
        self.say(id, words, false)
    }

    /// Handles `ProjectCommand::Say { project, words }`: verifies trust, resolves optional leading
    /// `@<BotOrTemplate>` mentions (regardless of `words.wish`), and dispatches `words` — opening
    /// an isolated concurrent line if the target session already hosts an active mission or
    /// proposal.
    pub fn project_say(&mut self, project: ProjectId, words: Words) -> Result<(), Refused> {
        let known = self
            .ledger
            .workbench()
            .project(project)
            .ok_or(Refused::Gone)?;
        if !known.trusted {
            return Err(Obstacle::NotTrusted.into());
        }
        if words.is_empty() {
            return Err(Refused::Empty);
        }

        if let Some((target_session, target_space)) =
            self.match_existing_mention(project, &words.text)
        {
            let agent = &self.known(target_session)?.agent.agent;
            let target_session = match self.is_blocked(agent) {
                true => self.home(target_space)?,
                false => target_session,
            };
            if self.session_is_in_mission_or_proposal(target_session) {
                if self.ledger.workbench().is_paused(target_space) {
                    return Err(Refused::BotPaused);
                }
                let line = self.open_bot_home_session(new_id(), target_space, String::new())?;
                return self.say(line, words, false);
            }
            return self.say(target_session, words, false);
        }

        if let Some(tpl_id) = self.match_template_mention(&words.text) {
            let target_session = self.ensure_project_bot(project, &tpl_id)?;
            if self.session_is_in_mission_or_proposal(target_session)
                && let Some(target_space) = self.known(target_session).ok().and_then(Session::space)
            {
                if self.ledger.workbench().is_paused(target_space) {
                    return Err(Refused::BotPaused);
                }
                let line = self.open_bot_home_session(new_id(), target_space, String::new())?;
                return self.say(line, words, false);
            }
            return self.say(target_session, words, false);
        }

        if let Some(coordinator_home) = self.find_project_bot_home(project, "tech-lead")
            && self.session_is_in_mission_or_proposal(coordinator_home)
        {
            let tpl = self.template_by_id("tech-lead").unwrap_or_else(|| {
                self.resolve_template(Some("tech-lead"), Some(&Duty::Lead), "", 1)
            });
            let fresh =
                self.spawn_template_bot_session(project, tpl, new_id(), Some(String::new()), None)?;
            return self.say(fresh, words, false);
        }

        let coordinator_home = self.ensure_project_bot(project, "tech-lead")?;
        self.say(coordinator_home, words, false)
    }

    fn match_existing_mention(&self, project: ProjectId, text: &str) -> Option<(SessionId, Space)> {
        let after_at = text.trim_start().strip_prefix('@')?;
        if after_at.is_empty() {
            return None;
        }
        let workbench = self.ledger.workbench();
        let mut best: Option<(usize, SessionId, Space)> = None;
        let mut consider = |label: &str, session: SessionId, space: Space| {
            let label = label.trim();
            if !label.is_empty()
                && has_mention_prefix(after_at, label)
                && best.as_ref().is_none_or(|(len, ..)| label.len() > *len)
            {
                best = Some((label.len(), session, space));
            }
        };
        for session in workbench.project_sessions(project) {
            if let Some(space) = session.space() {
                consider(&session.title, session.id, space);
                if let Some(bot) = workbench.bot(space.bot) {
                    let target = workbench.home(space).map_or(session.id, |home| home.id);
                    consider(&bot.name, target, space);
                }
            }
        }
        best.map(|(_, session, space)| (session, space))
    }

    fn match_template_mention(&self, text: &str) -> Option<String> {
        let after_at = text.trim_start().strip_prefix('@')?;
        if after_at.is_empty() {
            return None;
        }
        let enabled = self.enabled_templates();
        let mut best_tpl: Option<(usize, String)> = None;
        for tpl in &enabled {
            for label in template_labels(tpl) {
                let label = label.trim();
                if !label.is_empty()
                    && has_mention_prefix(after_at, label)
                    && best_tpl.as_ref().is_none_or(|(len, _)| label.len() > *len)
                {
                    best_tpl = Some((label.len(), tpl.id.clone()));
                }
            }
        }
        best_tpl.map(|(_, id)| id)
    }

    /// Concise `<templates>` catalogue injected into Home and Mission Lead instructions so Leads
    /// know all enabled built-in and custom template IDs available for `start_worker` and
    /// `add_member`.
    pub fn describe_templates(&self) -> String {
        let MissionSettings { duties, .. } = self.setting(MissionSettings::NAME);
        let sanitize = |s: &str| s.replace(['{', '}'], "");
        let lines: Vec<String> = self
            .enabled_templates()
            .into_iter()
            .map(|tpl| {
                format!(
                    "- `{}` ({}, duty: {}): {}",
                    sanitize(tpl.id.trim()),
                    sanitize(tpl.position.trim()),
                    sanitize(tpl.duty.name(&duties)),
                    sanitize(tpl.job.trim()),
                )
            })
            .collect();
        format!(
            "Available bot templates for `start_worker` and `add_member` (`template` parameter; \
             Mia picks automatically if omitted):\n{}",
            lines.join("\n")
        )
    }
}

fn has_mention_prefix(after_at: &str, candidate: &str) -> bool {
    let lower_text = after_at.to_lowercase();
    let lower_cand = candidate.to_lowercase();
    let Some(rest) = lower_text.strip_prefix(&lower_cand) else {
        return false;
    };
    rest.chars().next().is_none_or(|ch| {
        ch.is_whitespace()
            || matches!(
                ch,
                ':' | '：' | ',' | '，' | '.' | '。' | '!' | '！' | '?' | '？'
            )
    })
}

fn template_labels(tpl: &BotTemplate) -> Vec<&str> {
    let mut labels = vec![tpl.id.as_str(), tpl.position.as_str()];
    if tpl.builtin {
        for lang in Language::all() {
            if let Some(pos) = lang.builtin_position(&tpl.id)
                && !labels.contains(&pos)
            {
                labels.push(pos);
            }
        }
    }
    labels
}

fn template_matches_label(tpl: &BotTemplate, query: &str) -> bool {
    template_labels(tpl)
        .into_iter()
        .any(|label| is_same_name(label, query))
}

/// What a job is about, for which its name and its first paragraph speak. What follows says much
/// besides, such as what to leave alone.
pub fn gist(name: &str, job: &str) -> String {
    let job = job.trim();
    let first = job.split_once("\n\n").map_or(job, |(first, _)| first);
    format!("{name} {first}")
}

fn affinity_score(tpl: &BotTemplate, hint: &str) -> u32 {
    let lower = hint.to_lowercase();
    if lower.trim().is_empty() {
        return 0;
    }
    let mut score = 0_u32;
    for keyword in builtin_keywords(&tpl.id) {
        if contains_term(&lower, keyword) {
            score += 3;
        }
    }
    let job_tokens = (!tpl.builtin)
        .then(|| extract_tokens(&tpl.job))
        .into_iter()
        .flatten();
    for token in extract_tokens(&tpl.id)
        .into_iter()
        .chain(extract_tokens(&tpl.position))
        .chain(job_tokens)
    {
        if contains_term(&lower, &token) {
            score += if tpl.builtin { 1 } else { 3 };
        }
    }
    score
}

fn contains_term(haystack: &str, term: &str) -> bool {
    if term.is_empty() {
        return false;
    }
    if !term.is_ascii() {
        return haystack.contains(term);
    }
    haystack.match_indices(term).any(|(start, matched)| {
        let before_ok = haystack[..start]
            .chars()
            .next_back()
            .is_none_or(|ch| !ch.is_ascii_alphanumeric());
        let after_ok = haystack[start + matched.len()..]
            .chars()
            .next()
            .is_none_or(|ch| !ch.is_ascii_alphanumeric());
        before_ok && after_ok
    })
}

fn extract_tokens(text: &str) -> Vec<String> {
    const STOP: &[&str] = &[
        "and", "the", "for", "with", "that", "this", "from", "into", "what", "before", "after",
        "every", "all", "are", "keeps", "builds", "makes",
    ];
    let mut tokens = Vec::new();
    let mut ascii = String::new();
    let mut cjk = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            if cjk.chars().count() >= 2 {
                tokens.push(std::mem::take(&mut cjk));
            } else {
                cjk.clear();
            }
            ascii.push(ch.to_ascii_lowercase());
        } else if is_cjk(ch) {
            if ascii.len() >= 3 && !STOP.contains(&ascii.as_str()) {
                tokens.push(std::mem::take(&mut ascii));
            } else {
                ascii.clear();
            }
            cjk.push(ch);
        } else {
            if ascii.len() >= 3 && !STOP.contains(&ascii.as_str()) {
                tokens.push(std::mem::take(&mut ascii));
            } else {
                ascii.clear();
            }
            if cjk.chars().count() >= 2 {
                tokens.push(std::mem::take(&mut cjk));
            } else {
                cjk.clear();
            }
        }
    }
    if ascii.len() >= 3 && !STOP.contains(&ascii.as_str()) {
        tokens.push(ascii);
    }
    if cjk.chars().count() >= 2 {
        tokens.push(cjk);
    }
    tokens
}

fn builtin_keywords(id: &str) -> &'static [&'static str] {
    match id {
        "architect" => &[
            "architect",
            "architecture",
            "boundary",
            "boundaries",
            "domain model",
            "schema",
            "架构",
            "模块边界",
            "数据模型",
        ],
        "researcher" => &[
            "research",
            "investigate",
            "explore",
            "protocol",
            "trace",
            "调研",
            "调查",
            "研究",
        ],
        "spec-analyst" => &[
            "spec",
            "specification",
            "prd",
            "requirement",
            "requirements",
            "acceptance criteria",
            "user story",
            "scope",
            "rfc",
            "需求",
            "规格",
            "验收标准",
            "范围",
            "产品",
        ],
        "issue-sorter" => &["issue", "triage", "duplicate", "label", "工单", "整理"],
        "frontend-engineer" => &[
            "frontend",
            "ui",
            "ux",
            "view",
            "layout",
            "style",
            "css",
            "html",
            "theme",
            "button",
            "dialog",
            "pane",
            "window",
            "component",
            "responsive",
            "react",
            "vue",
            "svelte",
            "mobile",
            "ios",
            "android",
            "flutter",
            "前端",
            "界面",
            "样式",
            "组件",
            "布局",
            "交互",
            "主题",
            "页面",
            "弹窗",
            "移动端",
        ],
        "backend-engineer" => &[
            "backend",
            "api",
            "rest",
            "graphql",
            "grpc",
            "rpc",
            "http",
            "endpoint",
            "route",
            "controller",
            "middleware",
            "sql",
            "migration",
            "postgres",
            "mysql",
            "orm",
            "crud",
            "webhook",
            "后端",
            "接口",
            "路由",
            "迁移",
            "服务端",
            "鉴权",
        ],
        "systems-engineer" => &[
            "system",
            "systems",
            "storage",
            "sqlite",
            "database",
            "concurrency",
            "concurrent",
            "socket",
            "daemon",
            "service",
            "lock",
            "runtime",
            "kernel",
            "系统",
            "并发",
            "存储",
            "数据库",
            "底层",
            "守护进程",
        ],
        "devops-engineer" => &[
            "devops",
            "ci",
            "cd",
            "pipeline",
            "github actions",
            "docker",
            "dockerfile",
            "container",
            "kubernetes",
            "k8s",
            "helm",
            "terraform",
            "deploy",
            "deployment",
            "nginx",
            "systemd",
            "packaging",
            "installer",
            "运维",
            "流水线",
            "容器",
            "部署",
            "镜像",
            "打包脚本",
            "环境",
        ],
        "builder" => &[
            "implement",
            "feature",
            "refactor",
            "fix",
            "patch",
            "hotfix",
            "实现",
            "开发",
            "修复",
            "重构",
        ],
        "design-critic" => &[
            "design",
            "contrast",
            "typography",
            "visual",
            "accessibility",
            "wording",
            "体验",
            "视觉",
            "排版",
            "对比度",
            "文案",
        ],
        "reviewer" => &["review", "diff", "审查", "审阅", "代码评审"],
        "bug-hunter" => &[
            "bug",
            "race",
            "fuzz",
            "counterexample",
            "crash",
            "竞态",
            "捉虫",
            "崩溃",
            "反例",
        ],
        "qa-engineer" => &[
            "qa",
            "e2e",
            "end to end",
            "regression",
            "user flow",
            "测试",
            "回归",
            "端到端",
        ],
        "acceptance-auditor" => &[
            "acceptance",
            "audit",
            "compliance",
            "checklist",
            "verify requirements",
            "requirement",
            "验收",
            "合规",
            "核对",
            "逐条",
            "需求核查",
        ],
        "security-auditor" => &[
            "security",
            "secret",
            "secrets",
            "token",
            "injection",
            "sandbox",
            "permission",
            "trust",
            "vulnerability",
            "auth",
            "安全",
            "审计",
            "漏洞",
            "密钥",
            "权限",
            "信任边界",
            "注入",
        ],
        "docs-keeper" => &[
            "doc",
            "docs",
            "readme",
            "glossary",
            "changelog",
            "manual",
            "guide",
            "documentation",
            "文档",
            "说明",
            "手册",
        ],
        "release-manager" => &[
            "release", "version", "package", "publish", "semver", "tag", "发布", "版本", "打包",
        ],
        _ => &[],
    }
}
