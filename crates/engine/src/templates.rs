//! Template-driven specialist resolution, gender-matched name and portrait generation, automatic
//! project coordinator creation, and `@`-mention routing for `ProjectCommand::Say`.

use std::sync::atomic::{AtomicU64, Ordering};

use mia_domain::{
    AgentChoice, AgentId, AgentSettings, BUILTIN_TEMPLATES, Bot, BotFile, BotTemplate, Duty,
    Gender, MissionSettings, Mode, Obstacle, PermissionMode, Portrait, ProjectId, Refused, Role,
    Selection, Session, SessionId, Space, TemplateSettings, Words,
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
    /// Naming script `(Language, tag)` for auto-generated bot names and localized built-in
    /// positions: `"zh-Hans"` / `"zh-Hant"` use 2–3 character Chinese names; all other locales
    /// (including `"en"` and `"ja"`) use 3–8 letter ASCII English names.
    pub fn naming_language(&self) -> (Language, &'static str) {
        let settings: TemplateSettings = self.setting(TemplateSettings::NAME);
        let chosen = settings
            .language
            .as_deref()
            .map(str::trim)
            .filter(|it| !it.is_empty());
        let tag = chosen.unwrap_or_else(|| Language::of_user(self.ledger.workbench()).tag());
        let lower = tag.to_ascii_lowercase();
        if lower.starts_with("zh-hant") || lower == "zh-tw" || lower == "zh-hk" || lower == "zh-mo"
        {
            (Language::ZH_HANT, "zh-Hant")
        } else if lower.starts_with("zh") {
            (Language::ZH_HANS, "zh-Hans")
        } else {
            (Language::EN, "en")
        }
    }

    /// Effective templates (`BUILTIN_TEMPLATES` with user `agents` overrides + `custom` templates).
    pub fn effective_templates(&self) -> Vec<BotTemplate> {
        let (_, tag) = self.naming_language();
        let settings: TemplateSettings = self.setting(TemplateSettings::NAME);
        settings.effective(tag)
    }

    pub fn template_by_id(&self, id: &str) -> Option<BotTemplate> {
        let wanted = id.trim();
        self.effective_templates()
            .into_iter()
            .find(|tpl| is_same_name(&tpl.id, wanted))
    }

    /// Whether `space` is driven by template auto-generation (`Home` session was generated from or
    /// attached to a template via `ProjectCommand::Say`).
    pub fn is_template_space(&self, space: Space) -> bool {
        self.ledger
            .workbench()
            .home(space)
            .and_then(|home| home.template.as_ref())
            .is_some()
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
                let matching: Vec<_> = effective.iter().filter(|tpl| tpl.duty == *wanted).collect();
                if !matching.is_empty() {
                    matching
                } else {
                    let MissionSettings { duties, .. } = self.setting(MissionSettings::NAME);
                    let manner = wanted.manner(&duties);
                    effective
                        .iter()
                        .filter(|tpl| tpl.duty.manner(&duties) == manner && tpl.id != "tech-lead")
                        .collect()
                }
            }
            None => effective
                .iter()
                .filter(|tpl| tpl.id != "tech-lead")
                .collect(),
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
        let (language, _) = self.naming_language();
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
            if project.is_none() || session.project == project {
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
        let settings: AgentSettings = self.setting(AgentSettings::NAME);
        if let Some(default_id) = &settings.default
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
        let able = known
            .iter()
            .map(|a| a.profile().id)
            .find(|id| self.is_agent_able(id));
        let fallback = able.or_else(|| known.first().map(|a| a.profile().id));
        let agent = fallback.ok_or_else(|| Obstacle::UnknownAgent("agent".into()))?;
        self.setup_for_agent(AgentChoice {
            agent,
            selection: Selection::default(),
        })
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

        let existing_home = {
            let workbench = self.ledger.workbench();
            let by_template = workbench
                .spaces_in(project)
                .filter_map(|space| workbench.home(space))
                .find(|home| {
                    !home.archived
                        && home
                            .template
                            .as_deref()
                            .is_some_and(|id| is_same_name(id, &tpl.id))
                })
                .map(|home| home.id);
            by_template.or_else(|| {
                (tpl.id == "tech-lead")
                    .then(|| {
                        workbench
                            .spaces_in(project)
                            .find_map(|space| workbench.home(space))
                            .map(|home| home.id)
                    })
                    .flatten()
            })
        };

        if let Some(home_id) = existing_home {
            let bot_info = self
                .known(home_id)
                .ok()
                .and_then(Session::bot)
                .and_then(|id| self.ledger.workbench().bot(id))
                .map(|bot| (bot.portrait, bot.position.clone()));
            if let Ok(home) = self.existing(home_id) {
                if let Some((portrait, pos)) = bot_info {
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
            return Ok(home_id);
        }

        let (agent, mode, permission) = self.default_setup_for_template(&tpl)?;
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
        };
        let space = Space::in_project(bot_id, project);
        self.write_bot_file(space, &BotFile::Identity, None, &tpl.identity)?;
        self.ledger.add(bot);
        let session = Session {
            title: name,
            mode,
            permission,
            portrait: Some(portrait),
            position: (!tpl.position.trim().is_empty()).then(|| tpl.position.clone()),
            template: Some(tpl.id),
            ..Session::new(new_id(), Role::Home(space), agent, self.now())
        };
        let home_id = session.id;
        self.ledger.add(session);
        Ok(home_id)
    }

    /// Handles `ProjectCommand::Say { project, words }`: verifies trust, auto-creates the project
    /// coordinator Lead bot if absent, resolves optional leading `@<BotOrTemplate>` mentions, and
    /// dispatches or queues `words`.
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

        let coordinator_home = self.ensure_project_bot(project, "tech-lead")?;
        if words.wish.is_none()
            && let Some(target_session) = self.resolve_project_mention(project, &words.text)?
        {
            return self.say(target_session, words, false);
        }
        self.say(coordinator_home, words, false)
    }

    fn resolve_project_mention(
        &mut self,
        project: ProjectId,
        text: &str,
    ) -> Result<Option<SessionId>, Refused> {
        let Some(after_at) = text.trim_start().strip_prefix('@') else {
            return Ok(None);
        };
        if after_at.is_empty() {
            return Ok(None);
        }

        // 1. Longest prefix match against existing active/resumable sessions in this project.
        let session_match = {
            let workbench = self.ledger.workbench();
            workbench
                .sessions
                .iter()
                .filter(|s| !s.archived && s.project == Some(project) && !s.title.trim().is_empty())
                .filter(|s| has_mention_prefix(after_at, s.title.trim()))
                .max_by_key(|s| s.title.trim().len())
                .map(|s| s.id)
        };
        if let Some(session_id) = session_match {
            return Ok(Some(session_id));
        }

        // 2. Longest prefix match against effective templates (by ID or localized/English position).
        let effective = self.effective_templates();
        let mut best_tpl: Option<(usize, String)> = None;
        for tpl in &effective {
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
        if let Some((_, tpl_id)) = best_tpl {
            let home_id = self.ensure_project_bot(project, &tpl_id)?;
            return Ok(Some(home_id));
        }
        Ok(None)
    }

    /// Concise `<templates>` catalogue injected into Home and Mission Lead instructions so Leads
    /// know all built-in and custom template IDs available for `start_worker` and `add_member`.
    pub fn describe_templates(&self) -> String {
        let MissionSettings { duties, .. } = self.setting(MissionSettings::NAME);
        let sanitize = |s: &str| s.replace(['{', '}'], "");
        let lines: Vec<String> = self
            .effective_templates()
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
    if let Some(builtin) = BUILTIN_TEMPLATES.iter().find(|b| b.id == tpl.id) {
        labels.push(builtin.position);
        labels.push(builtin.position_zh_hans);
        labels.push(builtin.position_zh_hant);
    }
    labels
}

fn template_matches_label(tpl: &BotTemplate, query: &str) -> bool {
    template_labels(tpl)
        .into_iter()
        .any(|label| is_same_name(label, query))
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
        "issue-sorter" => &["issue", "triage", "duplicate", "label", "工单", "整理"],
        "frontend-engineer" => &[
            "frontend",
            "ui",
            "ux",
            "view",
            "layout",
            "style",
            "theme",
            "button",
            "dialog",
            "pane",
            "window",
            "gpui",
            "component",
            "responsive",
            "前端",
            "界面",
            "样式",
            "组件",
            "布局",
            "交互",
            "主题",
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
            "worktree",
            "系统",
            "并发",
            "存储",
            "数据库",
            "底层",
        ],
        "builder" => &["implement", "feature", "refactor", "实现", "开发", "修复"],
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
            "文档",
            "说明",
            "手册",
        ],
        "release-manager" => &[
            "release", "version", "package", "publish", "semver", "发布", "版本", "打包",
        ],
        _ => &[],
    }
}
