use gpui_kit::{App, Entity};
use mia_domain::{BotTemplate, TemplateSettings, Workbench};
use serde::Deserialize as _;

use crate::{Language, window::desk::Desk};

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
    l.effective_templates(settings)
}

/// All enabled built-in and custom role templates localized for `l`.
pub fn effective_enabled_templates(settings: &TemplateSettings, l: Language) -> Vec<BotTemplate> {
    l.effective_enabled_templates(settings)
}

pub fn change_templates(
    desk: &Entity<Desk>,
    change: impl FnOnce(&mut TemplateSettings),
    cx: &mut App,
) {
    let old = template_settings(desk, cx);
    let mut settings = old.clone();
    change(&mut settings);
    settings.language = None;
    if settings != old {
        let value = serde_json::to_value(settings).expect("plain values");
        desk.update(cx, |desk, cx| desk.set(TemplateSettings::NAME, value, cx));
    }
}
