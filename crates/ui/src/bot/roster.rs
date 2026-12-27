//! Pure gender-matched bot and default-team drafting, plus one-click default team creation.

use std::sync::atomic::{AtomicU64, Ordering};

use gpui_kit::{App, Entity};
use mia_domain::{
    Bot, BotCommand, BotId, Duty, Gender, Manner, Portrait, ProjectId, Team, TeamId, TeamRow, Who,
};
use uuid::Uuid;

use super::{Setup, TEMPLATES};
use crate::{
    ActiveLanguage as _, Language,
    team::{change_teams, teams},
    window::desk::Desk,
};

pub type AfterDefaultTeam = Box<dyn FnOnce(TeamId, BotId, &mut App)>;

/// A gender-matched random bot choice for the new-bot page.
#[derive(Clone, Debug, PartialEq)]
pub struct DraftedBot {
    pub gender: Gender,
    pub name: String,
    pub portrait: Portrait,
    pub template: usize,
}

/// One member of a newly drafted six-duty default team.
#[derive(Clone, Debug, PartialEq)]
pub struct DraftedMember {
    pub duty: Duty,
    pub gender: Gender,
    pub template: usize,
    pub bot: Bot,
    pub identity: &'static str,
}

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

    fn shuffle<T>(&mut self, slice: &mut [T]) {
        for i in (1..slice.len()).rev() {
            let j = self.index(i + 1);
            slice.swap(i, j);
        }
    }
}

/// Fresh entropy mixed with a monotonic counter so rapid successive clicks never collide.
pub fn next_seed() -> u128 {
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let step = COUNTER.fetch_add(1, Ordering::Relaxed) as u128;
    Uuid::now_v7().as_u128() ^ step.wrapping_mul(0x9E37_79B9_7F4A_7C15_F39C_C060_5CED_C835)
}

fn pick_name(
    language: Language,
    gender: Gender,
    taken_lower: &[String],
    avoid: Option<&str>,
    rng: &mut Rng,
) -> String {
    let all: Vec<_> = language.given_names(gender).collect();
    let is_taken = |candidate: &str| {
        let lower = candidate.to_lowercase();
        taken_lower.contains(&lower)
    };
    let free: Vec<_> = all.iter().copied().filter(|it| !is_taken(it)).collect();
    if let Some(avoid) = avoid.map(str::trim).filter(|it| !it.is_empty()) {
        let avoid_lower = avoid.to_lowercase();
        let fresh: Vec<_> = free
            .iter()
            .copied()
            .filter(|it| it.to_lowercase() != avoid_lower)
            .collect();
        if !fresh.is_empty() {
            return fresh[rng.index(fresh.len())].to_owned();
        }
    }
    if !free.is_empty() {
        return free[rng.index(free.len())].to_owned();
    }
    let base = all[rng.index(all.len())];
    (2..)
        .map(|number| format!("{base} {number}"))
        .find(|candidate| !is_taken(candidate))
        .expect("numbered fallback always terminates")
}

/// Picks a random `(gender, name, Person portrait, template)` with `name` and `portrait` sharing
/// `gender` while `template` is chosen independently, avoiding collisions with `existing` bots.
pub fn draft_random_bot(
    language: Language,
    existing: &[Bot],
    avoid_name: Option<&str>,
    avoid_portrait: Option<Portrait>,
    seed: u128,
) -> DraftedBot {
    let mut rng = Rng::new(seed);
    let template = rng.index(TEMPLATES.len());
    let gender = Gender::ALL[rng.index(Gender::ALL.len())];
    let mut taken_portraits: Vec<_> = existing.iter().map(|bot| bot.portrait).collect();
    if let Some(avoid) = avoid_portrait {
        taken_portraits.push(avoid);
    }
    let portrait = Portrait::random_person(gender, rng.next_u64() as u128, &taken_portraits);
    let taken_names: Vec<_> = existing
        .iter()
        .map(|bot| bot.name.trim().to_lowercase())
        .collect();
    let name = pick_name(language, gender, &taken_names, avoid_name, &mut rng);
    DraftedBot {
        gender,
        name,
        portrait,
        template,
    }
}

/// Drafts a six-bot squad covering every built-in `Duty` with a shuffled 3-male / 3-female mix,
/// pairing judging duties with `secondary` installed tool-capable setups when available.
pub fn draft_default_team(
    language: Language,
    existing: &[Bot],
    primary: &Setup,
    secondary: &[Setup],
    seed: u128,
) -> Vec<DraftedMember> {
    let mut rng = Rng::new(seed);
    let mut genders = [
        Gender::Male,
        Gender::Male,
        Gender::Male,
        Gender::Female,
        Gender::Female,
        Gender::Female,
    ];
    rng.shuffle(&mut genders);

    let mut taken_portraits: Vec<_> = existing.iter().map(|bot| bot.portrait).collect();
    let mut taken_names: Vec<_> = existing
        .iter()
        .map(|bot| bot.name.trim().to_lowercase())
        .collect();
    let mut judge_turn = 0_usize;
    let mut squad = Vec::with_capacity(Duty::OWN.len());

    for (duty, gender) in Duty::OWN.into_iter().zip(genders) {
        let matching: Vec<_> = (0..TEMPLATES.len())
            .filter(|&nth| TEMPLATES[nth].duty() == duty)
            .collect();
        let template = matching[rng.index(matching.len())];
        let portrait = Portrait::random_person(gender, rng.next_u64() as u128, &taken_portraits);
        taken_portraits.push(portrait);
        let name = pick_name(language, gender, &taken_names, None, &mut rng);
        taken_names.push(name.to_lowercase());

        let chosen = if duty.manner(&[]) == Manner::Judges && !secondary.is_empty() {
            let next = &secondary[judge_turn % secondary.len()];
            judge_turn += 1;
            next
        } else {
            primary
        };
        let bot = Bot {
            id: Uuid::now_v7().into(),
            name,
            position: TEMPLATES[template].name(language).into(),
            job: TEMPLATES[template].job(language).into(),
            portrait,
            agent: chosen.agent.clone(),
            mode: chosen.mode,
            permission: chosen.permission,
            paused: false,
            paused_in: Default::default(),
            browser: true,
        };
        squad.push(DraftedMember {
            duty,
            gender,
            template,
            bot,
            identity: TEMPLATES[template].identity(),
        });
    }
    squad
}

/// Creates six gender-matched bots (one per built-in `Duty`), joins them to every trusted project,
/// registers a staffed default team in `TeamSettings`, and either runs `after` or opens the Lead
/// bot's Home session.
pub fn create_default_team(desk: &Entity<Desk>, after: Option<AfterDefaultTeam>, cx: &mut App) {
    if desk.read(cx).is_creating_default_team() {
        return;
    }
    let Some(primary) = Setup::usual(desk, cx) else {
        return;
    };
    desk.update(cx, |desk, cx| desk.set_creating_default_team(true, cx));

    let desk = desk.clone();
    cx.spawn(async move |cx| {
        let (host, agents, settings, profiles) = desk.read_with(cx, |desk, cx| {
            let agents = desk.agents().clone();
            let profiles = agents.read(cx).profiles().to_vec();
            (desk.host().clone(), agents, desk.agent_settings(), profiles)
        });

        let mut secondary = Vec::new();
        for profile in profiles {
            if profile.id == primary.agent.agent {
                continue;
            }
            let has_tools = [&profile.chat, &profile.terminal]
                .into_iter()
                .flatten()
                .any(|cap| cap.has_tools);
            if !has_tools {
                continue;
            }
            let cached = cx.update(|cx| {
                agents.update(cx, |agents, cx| {
                    agents.installation(&profile.id, cx).cloned()
                })
            });
            let is_installed = match cached {
                Some(Ok(_)) => true,
                Some(Err(_)) => false,
                None => cx.update(|cx| host.find(&profile.id, cx)).await.is_ok(),
            };
            if is_installed {
                secondary.push(primary.with_agent(&profile, &settings));
            }
        }

        let (language, existing, trusted_projects) = cx.update(|cx| {
            let l = cx.language();
            let wb = desk.read(cx).workbench();
            let projects: Vec<ProjectId> = wb
                .projects
                .iter()
                .filter(|project| project.trusted)
                .map(|project| project.id)
                .collect();
            (l, wb.bots.clone(), projects)
        });

        let squad = draft_default_team(language, &existing, &primary, &secondary, next_seed());
        for member in &squad {
            let create = BotCommand::Create {
                bot: member.bot.clone(),
                identity: member.identity.to_owned(),
            };
            if let Err(refused) = cx.update(|cx| host.send(create.into(), cx)).await {
                cx.update(|cx| {
                    desk.update(cx, |desk, cx| {
                        desk.set_creating_default_team(false, cx);
                        desk.refuse(refused, cx);
                    });
                });
                return;
            }
            for &project in &trusted_projects {
                let join = BotCommand::Join {
                    bot: member.bot.id,
                    project,
                };
                if let Err(refused) = cx.update(|cx| host.send(join.into(), cx)).await {
                    cx.update(|cx| {
                        desk.update(cx, |desk, cx| {
                            desk.set_creating_default_team(false, cx);
                            desk.refuse(refused, cx);
                        });
                    });
                    return;
                }
            }
        }

        let lead_bot_id = squad[0].bot.id;
        let first_project = trusted_projects.first().copied();
        let rows: Vec<TeamRow> = squad
            .iter()
            .map(|member| TeamRow {
                duty: member.duty.clone(),
                entries: vec![Who::Bot(member.bot.id).into(), Who::AsTheBot.into()],
                elsewhere: true,
            })
            .collect();

        cx.update(|cx| {
            let l = cx.language();
            let known = teams(&desk, cx).teams;
            let mut candidates = std::iter::once(l.default_team_name().to_owned())
                .chain((2..).map(|number: usize| l.default_team_numbered(number)));
            let name = candidates
                .find(|candidate| known.iter().all(|team| team.name != *candidate))
                .expect("numbered team names always have a free one");
            let team_id: TeamId = Uuid::now_v7().into();
            change_teams(
                &desk,
                |teams| {
                    teams.add(Team {
                        id: team_id,
                        name,
                        rows,
                    });
                },
                cx,
            );
            desk.update(cx, |desk, cx| desk.set_creating_default_team(false, cx));
            match after {
                Some(after) => after(team_id, lead_bot_id, cx),
                None => desk.update(cx, |desk, cx| {
                    desk.open_or_await_home(lead_bot_id, first_project, cx);
                }),
            }
        });
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use mia_domain::{
        AgentChoice, AgentId, Animal, Bot, Character, Duty, Gender, Manner, Mode, PermissionMode,
        Person, Portrait, Selection,
    };
    use uuid::Uuid;

    use super::{draft_default_team, draft_random_bot};
    use crate::{
        Language,
        bot::{Setup, TEMPLATES},
    };

    fn setup(agent: &str) -> Setup {
        Setup {
            agent: AgentChoice {
                agent: AgentId(agent.into()),
                selection: Selection::default(),
            },
            mode: Some(Mode::Chat),
            permission: PermissionMode::Ask,
        }
    }

    fn bot_with(n: u128, name: &str, portrait: Portrait) -> Bot {
        Bot {
            id: Uuid::from_u128(n).into(),
            name: name.into(),
            position: String::new(),
            job: String::new(),
            portrait,
            agent: setup("claude").agent,
            mode: None,
            permission: PermissionMode::Ask,
            paused: false,
            paused_in: Default::default(),
            browser: true,
        }
    }

    #[test]
    fn default_team_covers_all_six_duties_with_balanced_gender_matched_names_and_portraits() {
        let primary = setup("claude");
        for language in [Language::EN, Language::ZH_HANS, Language::ZH_HANT] {
            let taken_male_name = language.given_names(Gender::Male).next().unwrap();
            let taken_female_name = language.given_names(Gender::Female).next().unwrap();
            let existing = vec![
                bot_with(
                    1,
                    taken_male_name,
                    Portrait::Drawn(Character::Person(Person::Star)),
                ),
                bot_with(
                    2,
                    taken_female_name,
                    Portrait::Drawn(Character::Person(Person::Headphones)),
                ),
                bot_with(3, "Fox", Portrait::Drawn(Character::Animal(Animal::Fox))),
            ];
            let male_pool: HashSet<_> = language.given_names(Gender::Male).collect();
            let female_pool: HashSet<_> = language.given_names(Gender::Female).collect();

            for seed in 0..32_u128 {
                let squad = draft_default_team(language, &existing, &primary, &[], seed);
                assert_eq!(squad.len(), 6);
                let duties: Vec<_> = squad.iter().map(|m| m.duty.clone()).collect();
                assert_eq!(duties, Duty::OWN);

                let males = squad.iter().filter(|m| m.gender == Gender::Male).count();
                let females = squad.iter().filter(|m| m.gender == Gender::Female).count();
                assert_eq!((males, females), (3, 3));

                let mut seen_names = HashSet::from([taken_male_name, taken_female_name]);
                let mut seen_portraits = HashSet::from([
                    Portrait::Drawn(Character::Person(Person::Star)),
                    Portrait::Drawn(Character::Person(Person::Headphones)),
                ]);
                for member in &squad {
                    let Portrait::Drawn(Character::Person(person)) = member.bot.portrait else {
                        panic!("expected a person portrait, got {:?}", member.bot.portrait);
                    };
                    assert_eq!(person.gender(), member.gender);
                    match member.gender {
                        Gender::Male => assert!(male_pool.contains(member.bot.name.as_str())),
                        Gender::Female => assert!(female_pool.contains(member.bot.name.as_str())),
                    }
                    assert!(
                        seen_names.insert(member.bot.name.as_str()),
                        "duplicate name {}",
                        member.bot.name
                    );
                    assert!(
                        seen_portraits.insert(member.bot.portrait),
                        "duplicate portrait {:?}",
                        member.bot.portrait
                    );
                    assert_eq!(TEMPLATES[member.template].duty(), member.duty);
                    assert_eq!(
                        member.bot.position,
                        TEMPLATES[member.template].name(language)
                    );
                    assert_eq!(member.bot.job, TEMPLATES[member.template].job(language));
                    assert!(member.identity.is_ascii() && !member.identity.trim().is_empty());
                }
            }
        }
    }

    #[test]
    fn positions_and_duties_are_independent_of_gender_across_seeds() {
        let primary = setup("claude");
        let mut duty_genders: [HashSet<Gender>; 6] = Default::default();
        for seed in 0..64_u128 {
            let squad = draft_default_team(Language::ZH_HANS, &[], &primary, &[], seed);
            for (idx, member) in squad.iter().enumerate() {
                duty_genders[idx].insert(member.gender);
            }
        }
        for (idx, seen) in duty_genders.iter().enumerate() {
            assert_eq!(
                seen.len(),
                2,
                "duty {:?} should appear with both genders",
                Duty::OWN[idx]
            );
        }

        let mut template_genders: Vec<HashSet<Gender>> = vec![HashSet::new(); TEMPLATES.len()];
        let male_pool: HashSet<_> = Language::EN.given_names(Gender::Male).collect();
        let female_pool: HashSet<_> = Language::EN.given_names(Gender::Female).collect();
        for seed in 0..256_u128 {
            let drafted = draft_random_bot(Language::EN, &[], None, None, seed);
            let Portrait::Drawn(Character::Person(person)) = drafted.portrait else {
                panic!("expected person portrait");
            };
            assert_eq!(person.gender(), drafted.gender);
            match drafted.gender {
                Gender::Male => assert!(male_pool.contains(drafted.name.as_str())),
                Gender::Female => assert!(female_pool.contains(drafted.name.as_str())),
            }
            template_genders[drafted.template].insert(drafted.gender);
        }
        for (nth, seen) in template_genders.iter().enumerate() {
            assert_eq!(
                seen.len(),
                2,
                "template {} ({}) should appear with both genders",
                nth,
                TEMPLATES[nth].name(Language::EN)
            );
        }
    }

    #[test]
    fn secondary_installed_agents_are_assigned_to_judging_duties_when_available() {
        let claude = setup("claude");
        let codex = setup("codex");
        let squad = draft_default_team(Language::EN, &[], &claude, &[codex], 7);
        for member in &squad {
            let expected = match member.duty.manner(&[]) {
                Manner::Judges => "codex",
                Manner::Changes | Manner::Looks => "claude",
            };
            assert_eq!(member.bot.agent.agent.0, expected, "duty {:?}", member.duty);
        }
    }

    #[test]
    fn exhausted_name_and_portrait_pools_still_produce_unique_gender_matched_squad() {
        let primary = setup("claude");
        let mut existing = Vec::new();
        let mut n = 1_u128;
        for gender in Gender::ALL {
            let portraits: Vec<_> = Person::of_gender(gender)
                .map(|p| Portrait::Drawn(Character::Person(p)))
                .collect();
            for (idx, name) in Language::EN.given_names(gender).enumerate() {
                existing.push(bot_with(n, name, portraits[idx % portraits.len()]));
                n += 1;
            }
        }
        let existing_names: HashSet<_> = existing.iter().map(|b| b.name.clone()).collect();
        let squad = draft_default_team(Language::EN, &existing, &primary, &[], 42);
        assert_eq!(squad.len(), 6);
        let mut batch_names = HashSet::new();
        for member in &squad {
            assert!(!existing_names.contains(&member.bot.name));
            assert!(batch_names.insert(member.bot.name.clone()));
            let Portrait::Drawn(Character::Person(person)) = member.bot.portrait else {
                panic!("expected person portrait");
            };
            assert_eq!(person.gender(), member.gender);
        }
    }
}
