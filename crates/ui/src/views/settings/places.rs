//! Everything in the settings that goes by a name, so that it can be found by it.

use gpui_kit::*;
use mia_domain::{CustomDuty, Duty, Profile, TeamSettings};
use mia_models::{Helper, Settings};

use super::{Part, limits::Bound, notices::Call};
use crate::{
    Language,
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
    models: &Settings,
    agents: &[Profile],
    teams: &TeamSettings,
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
            Part::Teams => {
                let also = l.to_find_a_team();
                let names = teams.teams.iter().map(|team| team.name.clone().into());
                let duties = Duty::OWN.iter().map(|duty| l.duty(duty, &[]));
                // Their table is not there without a team.
                let duties = duties.filter(|_| !teams.teams.is_empty());
                let all_of_them = names.chain(duties).map(|name| (Spot::Teams, name));
                let own = own_duties.iter();
                let own = own.map(|duty| (Spot::Duty(duty.id), duty.name.clone().into()));
                let new = (Spot::NewDuty, l.add_a_duty().into());
                let places = all_of_them.chain(own).chain([new]);
                all.extend(places.map(|(spot, name): (Spot, SharedString)| {
                    setting(spot, &name, within.clone(), also)
                }));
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
            Part::Providers => {
                all.push(setting(
                    Spot::NewProvider,
                    l.add_a_provider(),
                    within.clone(),
                    l.to_find_adding_a_provider(),
                ));
                all.extend(models.providers.iter().map(|provider| {
                    let about = joined([&*within, &provider.base_url]).into();
                    let spot = Spot::Provider(provider.id);
                    setting(spot, &provider.name, about, l.to_find_a_provider())
                }));
            }
            Part::Models => {
                for provider in &models.providers {
                    let within = joined([&*within, &provider.name]);
                    all.extend(provider.models.iter().enumerate().map(|(nth, model)| {
                        let about = joined([&*within, &model.id]).into();
                        setting(
                            Spot::Model(provider.id, nth),
                            &model.name,
                            about,
                            l.to_find_a_model(),
                        )
                    }));
                }
            }
            Part::Helpers => all.extend(Helper::ALL.map(|helper| {
                setting(
                    Spot::Helpers,
                    l.helper(helper).0,
                    within.clone(),
                    match helper {
                        Helper::Title => l.to_find_writing_titles(),
                        Helper::CommitMessage => l.to_find_writing_commit_messages(),
                        Helper::PullRequest => l.to_find_writing_pull_requests(),
                        Helper::RunSummary => l.to_find_writing_summaries(),
                    },
                )
            })),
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
    // Those that fit equally well stay in order.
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
            Self::Teams => l.to_find_the_teams(),
            Self::Browser => l.to_find_the_browser(),
            Self::Providers => l.to_find_providers(),
            Self::Models => l.to_find_models(),
            Self::Helpers => l.to_find_helpers(),
            Self::Limits => l.to_find_limits(),
        }
    }
}
