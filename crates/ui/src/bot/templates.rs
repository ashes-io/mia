use gpui_kit::{App, Entity};
use mia_domain::{BotTemplate, TemplateSettings, Workbench};
use serde::Deserialize as _;

use crate::{ActiveLanguage as _, Language, window::desk::Desk};

/// Built-in template identifiers in display order across the six core duties.
pub const BUILTIN_IDS: [&str; 14] = [
    "tech-lead",
    "architect",
    "researcher",
    "issue-sorter",
    "builder",
    "frontend-engineer",
    "systems-engineer",
    "reviewer",
    "design-critic",
    "qa-engineer",
    "bug-hunter",
    "security-auditor",
    "docs-keeper",
    "release-manager",
];

/// Localized position title of a built-in template, routed through the active UI catalogue so
/// every locale (including pseudo-localization in tests) stretches and translates cleanly.
pub fn builtin_position(id: &str, l: Language) -> Option<&'static str> {
    Some(match id {
        "builder" => l.builder(),
        "reviewer" => l.reviewer(),
        "docs-keeper" => l.docs_keeper(),
        "release-manager" => l.release_manager(),
        "issue-sorter" => l.issue_sorter(),
        "architect" => l.architect(),
        "tech-lead" => l.tech_lead(),
        "researcher" => l.researcher(),
        "frontend-engineer" => l.frontend_engineer(),
        "systems-engineer" => l.systems_engineer(),
        "design-critic" => l.design_critic(),
        "qa-engineer" => l.qa_engineer(),
        "bug-hunter" => l.bug_hunter(),
        "security-auditor" => l.security_auditor(),
        _ => return None,
    })
}

/// Localized one-sentence scenario description of a built-in template.
pub fn builtin_job(id: &str, l: Language) -> Option<&'static str> {
    Some(match id {
        "builder" => l.builder_job(),
        "reviewer" => l.reviewer_job(),
        "docs-keeper" => l.docs_keeper_job(),
        "release-manager" => l.release_manager_job(),
        "issue-sorter" => l.issue_sorter_job(),
        "architect" => l.architect_job(),
        "tech-lead" => l.tech_lead_job(),
        "researcher" => l.researcher_job(),
        "frontend-engineer" => l.frontend_engineer_job(),
        "systems-engineer" => l.systems_engineer_job(),
        "design-critic" => l.design_critic_job(),
        "qa-engineer" => l.qa_engineer_job(),
        "bug-hunter" => l.bug_hunter_job(),
        "security-auditor" => l.security_auditor_job(),
        _ => return None,
    })
}

pub fn template_settings(desk: &Entity<Desk>, cx: &App) -> TemplateSettings {
    desk.read(cx).part(TemplateSettings::NAME)
}

pub fn template_settings_in(workbench: &Workbench) -> TemplateSettings {
    workbench
        .settings
        .get(TemplateSettings::NAME)
        .and_then(|kept| TemplateSettings::deserialize(kept).ok())
        .unwrap_or_default()
}

/// All built-in and custom role templates with localized positions, jobs and effective agent
/// overrides applied.
pub fn effective_templates(settings: &TemplateSettings, l: Language) -> Vec<BotTemplate> {
    let mut all = settings.effective(l.tag());
    for template in &mut all {
        if template.builtin {
            if let Some(position) = builtin_position(&template.id, l) {
                template.position = position.to_owned();
            }
            if let Some(job) = builtin_job(&template.id, l) {
                template.job = job.to_owned();
            }
        }
    }
    all
}

pub fn change_templates(
    desk: &Entity<Desk>,
    change: impl FnOnce(&mut TemplateSettings),
    cx: &mut App,
) {
    let old = template_settings(desk, cx);
    let mut settings = old.clone();
    change(&mut settings);
    if settings.language.is_none() {
        settings.language = Some(cx.language().tag().into());
    }
    if settings != old {
        let value = serde_json::to_value(settings).expect("plain values");
        desk.update(cx, |desk, cx| desk.set(TemplateSettings::NAME, value, cx));
    }
}
