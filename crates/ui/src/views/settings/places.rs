//! Everything in the settings that goes by a name, so that it can be found by it.

use gpui_kit::*;
use mia_domain::{CustomDuty, Duty, Profile, TemplateSettings};

use super::{Part, limits::Bound, notices::Call};
use crate::{
    Language,
    bot::effective_templates,
    window::{desk::Spot, keys::Shortcut, search::fit, words::joined},
};

/// Something the user can set.
pub struct Setting {
    pub spot: Spot,
    pub name: SharedString,
    /// Where it is.
    pub about: SharedString,
    /// Words that lead to it without being shown.
    pub also: &'static str,
}

/// All settings, from the first part to the last.
pub fn all(
    agents: &[Profile],
    templates: &TemplateSettings,
    own_duties: &[CustomDuty],
    l: Language,
) -> Vec<Setting> {
    let settings = l.settings();
    let mut all = Vec::new();
    for part in Part::GROUPS.iter().copied().flatten().copied() {
        let within = SharedString::from(joined([settings, l.part(part)]));
        let setting = |spot, name: &str, about, also| Setting {
            spot,
            name: name.to_owned().into(),
            about,
            also,
        };
        all.push(setting(
            part.spot(),
            l.part(part),
            settings.into(),
            part.also(l),
        ));
        match part {
            Part::Look => {
                for (name, also) in [
                    (l.theme(), l.to_find_the_theme()),
                    (l.language(), l.to_find_the_language()),
                    (l.size_of_mia(), l.to_find_the_size()),
                    (l.terminal_letters(), l.to_find_terminal_letters()),
                ] {
                    all.push(setting(Spot::Look, name, within.clone(), also));
                }
            }
            Part::You => {
                for (name, also) in [
                    (l.your_name(), l.to_find_your_name()),
                    (l.your_picture(), l.to_find_your_picture()),
                    (l.your_data(), l.to_find_your_data()),
                    (l.global_memory(), l.to_find_global_memory()),
                ] {
                    all.push(setting(Spot::You, name, within.clone(), also));
                }
            }
            Part::Program => {
                for (name, also) in [
                    (l.when_you_log_in(), l.to_find_starting_at_login()),
                    (l.version(), l.to_find_the_version()),
                    (l.made_with(), l.to_find_licences()),
                ] {
                    all.push(setting(Spot::Program, name, within.clone(), also));
                }
            }
            Part::Notices => all.extend(Call::ALL.map(|call| {
                let also = l.to_find_a_notice();
                setting(Spot::Notices, l.call(call).0, within.clone(), also)
            })),
            Part::Keys => {
                let also = l.to_find_a_shortcut();
                let names = Shortcut::ALL.map(|shortcut| l.shortcut(shortcut));
                all.extend(
                    names
                        .into_iter()
                        .chain([l.short_keys_in_terminal()])
                        .map(|name| setting(Spot::Keys, name, within.clone(), also)),
                );
            }
            Part::Devices => {
                for (name, also) in [
                    (l.environments(), l.to_find_environments()),
                    (
                        l.connect_to_another_computer(),
                        l.to_find_connecting_environment(),
                    ),
                    (l.allow_paired_devices(), l.to_find_allowing_devices()),
                    (l.pair_a_device(), l.to_find_pairing()),
                    (l.encryption_on_the_line(), l.to_find_encryption()),
                    (l.paired_devices(), l.to_find_paired_devices()),
                ] {
                    all.push(setting(Spot::Devices, name, within.clone(), also));
                }
            }
            Part::Agents => {
                for (name, also) in [
                    (l.default_agent(), l.to_find_the_default_agent()),
                    (l.chat_or_terminal(), l.to_find_how_sessions_are_shown()),
                ] {
                    all.push(setting(Spot::Agents, name, within.clone(), also));
                }
                all.push(setting(
                    Spot::NewAgent,
                    l.add_an_agent(),
                    within.clone(),
                    l.to_find_adding_an_agent(),
                ));
                all.extend(agents.iter().map(|agent| {
                    setting(
                        Spot::Agent(agent.id.clone()),
                        &agent.name,
                        within.clone(),
                        l.to_find_an_agent(),
                    )
                }));
            }
            Part::Templates => {
                let also = l.to_find_bot_templates();
                all.push(setting(
                    Spot::NewTemplate,
                    l.new_template(),
                    within.clone(),
                    l.to_find_adding_a_template(),
                ));
                for template in effective_templates(templates, l) {
                    let spot = match template.builtin {
                        true => Spot::Templates,
                        false => Spot::Template(template.id.clone()),
                    };
                    all.push(setting(spot, &template.position, within.clone(), also));
                }
                for duty in Duty::OWN {
                    let name = l.duty(&duty, own_duties);
                    all.push(setting(Spot::Templates, &name, within.clone(), also));
                }
                for duty in own_duties {
                    all.push(setting(
                        Spot::Duty(duty.id),
                        &duty.name,
                        within.clone(),
                        also,
                    ));
                }
                all.push(setting(
                    Spot::NewDuty,
                    l.add_a_duty(),
                    within.clone(),
                    l.to_find_adding_a_template(),
                ));
            }
            Part::Browser => {
                for (name, also) in [
                    (l.browser_in_use(), l.to_find_the_browser_in_use()),
                    (l.browser_mirror(), l.to_find_the_mirror()),
                    (l.lasting_logins(), l.to_find_lasting_logins()),
                ] {
                    all.push(setting(Spot::Browser, name, within.clone(), also));
                }
            }
            Part::Limits => {
                let also = l.to_find_a_limit();
                let bounds = Bound::ALL.into_iter();
                let bounds = bounds.filter(|bound| *bound != Bound::PairMinutes);
                let names = bounds.map(|bound| l.bound(bound).0);
                all.extend(
                    names
                        .chain([l.tokens_per_day()])
                        .chain(l.mission_bounds())
                        .map(|name| setting(Spot::Limits, name, within.clone(), also)),
                );
            }
        }
    }
    all
}

/// The settings that fit what the user has typed, best first.
pub fn search(query: &str, all: Vec<Setting>) -> Vec<Setting> {
    let rank = |setting: Setting| {
        let about = format!("{} {}", setting.about, setting.also);
        Some((fit(query, &setting.name, &about)?, setting))
    };
    let mut found: Vec<_> = all.into_iter().filter_map(rank).collect();
    found.sort_by_key(|(fit, _)| std::cmp::Reverse(*fit));
    found.into_iter().map(|(_, setting)| setting).collect()
}

impl Part {
    fn also(self, l: Language) -> &'static str {
        match self {
            Self::You => l.to_find_you(),
            Self::Look => l.to_find_the_look(),
            Self::Notices => l.to_find_notices(),
            Self::Keys => l.to_find_the_keys(),
            Self::Devices => l.to_find_devices(),
            Self::Program => l.to_find_the_program(),
            Self::Agents => l.to_find_agents(),
            Self::Templates => l.to_find_bot_templates(),
            Self::Browser => l.to_find_the_browser(),
            Self::Limits => l.to_find_limits(),
        }
    }
}
