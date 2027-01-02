//! The states a picture is taken of, each reached the way a user reaches it.

use std::collections::BTreeMap;

use gpui_kit::{
    App, ClipboardItem, ElementId, Image, ImageFormat, InputEvent as _, MouseButton,
    MouseDownEvent, MouseUpEvent, PlatformInput, ScrollDelta, ScrollEvent, Window, point, px,
    test::{TestEventExt as _, TestWindowExt as _},
};
use jiff::{SignedDuration, Timestamp, civil, tz::TimeZone};
use mia_browser::{Fetched, NoBrowser};
use mia_domain::*;
use mia_models::{Draft, Helper};
use mia_ui::*;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    Shown,
    sample::{self, Backstage, CELIA, Either as _, ROWAN, Talk, id},
};

pub struct Scene {
    pub name: &'static str,
    pub state: fn(Language) -> State,
    /// What the window remembers.
    pub memory: fn() -> Value,
    /// What the user does, one thing after the other.
    pub acts: &'static [fn(&mut Window, &mut App)],
}

pub struct State {
    pub workbench: std::result::Result<Workbench, Trouble>,
    pub backstage: Backstage,
}

/// A session that is shown by itself.
const SHOWN: u128 = 13;

pub const SCENES: &[Scene] = &[
    Scene {
        name: "inbox",
        state: usual,
        memory: || opened(13),
        acts: &[],
    },
    Scene {
        name: "decision",
        state: usual,
        memory: || opened(12),
        acts: &[],
    },
    Scene {
        name: "decision-picture",
        state: usual,
        memory: || opened(12),
        acts: &[
            |window, cx| click("window", cx.language().in_your_own_words(), window, cx),
            |window, cx| paste_picture(sample::chart(2, 900, 600).content(), window, cx),
            |window, cx| {
                let words = "Neither, more like this";
                window.input(cx.language().either(words, "都不是，更像这样"), cx)
            },
        ],
    },
    Scene {
        name: "changes-asked",
        state: |l| landed(l, true),
        memory: || opened(13),
        acts: &[],
    },
    Scene {
        name: "changes-unasked",
        state: |l| landed(l, false),
        memory: || opened(12),
        acts: &[],
    },
    Scene {
        name: "changes",
        state: |l| landed(l, true),
        memory: reviewing,
        acts: &[],
    },
    Scene {
        name: "change",
        state: |l| landed(l, true),
        memory: reviewing,
        acts: &[
            |window, cx| window.press("f7", cx),
            |window, cx| window.press("f7", cx),
            |window, cx| window.press("f7", cx),
        ],
    },
    Scene {
        name: "changes-found",
        state: |l| landed(l, true),
        memory: reviewing,
        acts: &[
            |window, cx| window.click("files", cx),
            |window, cx| window.press("ctrl-f", cx),
            |window, cx| window.input("tail", cx),
        ],
    },
    Scene {
        name: "changes-wide",
        state: |l| landed(l, true),
        memory: reviewing,
        acts: &[|window, cx| window.click("widen-side", cx)],
    },
    Scene {
        name: "changes-commented",
        state: |l| landed(l, true),
        memory: reviewing,
        acts: &[
            |window, cx| open_row("files", "lib.rs", window, cx),
            |window, cx| window.press("enter", cx),
            |window, cx| window.press("f7", cx),
            |window, cx| window.press("c", cx),
            |window, cx| {
                let words = "Is `Tail` a good name for it?";
                window.input(cx.language().either(words, "`Tail` 这个名字合适吗？"), cx)
            },
            |window, cx| window.press("enter", cx),
            |window, cx| window.press("f7", cx),
            |window, cx| window.press("c", cx),
        ],
    },
    Scene {
        name: "changes-proposed",
        state: |l| landed(l, true),
        memory: reviewing,
        acts: &[
            |window, cx| window.click("propose", cx),
            |window, cx| window.click("draft", cx),
        ],
    },
    Scene {
        name: "changes-discarded",
        state: |l| landed(l, true),
        memory: reviewing,
        acts: &[
            |window, cx| window.click("more", cx),
            |window, cx| window.press("up", cx),
            |window, cx| window.press("enter", cx),
        ],
    },
    Scene {
        name: "pages-asked",
        state: |l| State {
            workbench: Ok(sample::browsing(l)),
            ..usual(l)
        },
        memory: || json!({ "page": "Inbox" }),
        acts: &[],
    },
    Scene {
        name: "missions-proposed",
        state: |l| State {
            workbench: Ok(sample::proposed(l)),
            ..usual(l)
        },
        memory: || at("Inbox"),
        acts: &[],
    },
    Scene {
        name: "missions-halted",
        state: |l| State {
            workbench: Ok(sample::halted(l)),
            ..usual(l)
        },
        memory: || at("Inbox"),
        acts: &[],
    },
    Scene {
        name: "stuck",
        state: |l| State {
            workbench: Ok(sample::stuck(l)),
            ..usual(l)
        },
        memory: || opened(13),
        acts: &[],
    },
    Scene {
        name: "bot",
        state: usual,
        memory: || opened(101),
        acts: &[],
    },
    Scene {
        name: "panes",
        state: usual,
        memory: || json!({ "panes": sample::panes(&[&[13], &[17], &[101, 12]]) }),
        acts: &[],
    },
    Scene {
        name: "drag",
        state: usual,
        memory: || json!({ "panes": sample::panes(&[&[13], &[17], &[101, 12]]) }),
        acts: &[hold_the_last_pane],
    },
    Scene {
        name: "search",
        state: usual,
        memory: || opened(13),
        acts: &[|window, cx| window.press("ctrl-k", cx)],
    },
    Scene {
        name: "found",
        state: usual,
        memory: || opened(13),
        acts: &[
            |window, cx| window.press("ctrl-k", cx),
            |window, cx| window.input(cx.language().either("dec", "解码"), cx),
        ],
    },
    Scene {
        name: "drawer",
        state: usual,
        memory: || opened(13),
        acts: &[|window, cx| window.press("ctrl-b", cx)],
    },
    Scene {
        name: "news",
        state: usual,
        memory: || opened(13),
        acts: &[|window, cx| window.click("bell", cx)],
    },
    Scene {
        name: "projects",
        state: |l| {
            let mut state = usual(l);
            let workbench = state.workbench.as_mut().unwrap();
            workbench.projects[0].leftovers = sample::leftovers();
            state
        },
        memory: || json!({ "page": "Projects" }),
        acts: &[],
    },
    Scene {
        name: "clearing",
        state: |l| {
            let mut state = usual(l);
            let workbench = state.workbench.as_mut().unwrap();
            workbench.projects[0].leftovers = sample::leftovers();
            state
        },
        memory: || json!({ "page": "Projects" }),
        acts: &[|window, cx| {
            let project = ElementId::Uuid(Uuid::from_u128(1));
            window
                .within("projects")
                .within(project)
                .within("mia/try-a-faster-search-07c2b9")
                .click("delete", cx);
        }],
    },
    Scene {
        name: "removal",
        state: with_bots_in_a_project,
        memory: || json!({ "page": "Projects" }),
        acts: &[|window, cx| {
            let project = ElementId::Uuid(Uuid::from_u128(1));
            window
                .within("projects")
                .within(project)
                .click("remove", cx);
        }],
    },
    Scene {
        name: "warning",
        state: usual,
        memory: || opened(17),
        acts: &[|_, cx| {
            let report = "/home/you/.mia/last-crash.txt".into();
            tell(cx, |window, cx| window.warn(Warning::Crashed(report), cx));
        }],
    },
    Scene {
        name: "service-gone",
        state: usual,
        memory: || opened(17),
        acts: &[|_, cx| {
            tell(cx, |window, cx| {
                window.miss_service(Some(Away::Returning), cx)
            });
        }],
    },
    Scene {
        name: "service-lost",
        state: usual,
        memory: || opened(17),
        acts: &[|_, cx| tell(cx, |window, cx| window.miss_service(Some(Away::Again), cx))],
    },
    Scene {
        name: "service-back",
        state: usual,
        memory: || opened(17),
        acts: &[|_, cx| tell(cx, |window, cx| window.warn(Warning::Returned, cx))],
    },
    Scene {
        name: "remote-connected",
        state: from_another_computer,
        memory: || opened(13),
        acts: &[],
    },
    Scene {
        name: "remote-reconnecting",
        state: |l| {
            let state = from_another_computer(l);
            state.backstage.waiting.set(2);
            state
        },
        memory: || opened(13),
        acts: &[|_, cx| {
            tell(cx, |window, cx| {
                window.miss_service(Some(Away::Returning), cx)
            })
        }],
    },
    Scene {
        name: "refusal",
        state: |l| {
            let state = usual(l);
            state.backstage.refuses.replace(Some(Refused::AtWork));
            state
        },
        memory: || opened(17),
        acts: &[|window, cx| click("conversation", cx.language().do_not_allow(), window, cx)],
    },
    Scene {
        name: "quitting",
        state: usual,
        memory: || opened(13),
        acts: &[|window, cx| window.press("ctrl-q", cx)],
    },
    // The start
    Scene {
        name: "start-without-project",
        state: nothing_yet,
        memory: || json!({}),
        acts: &[],
    },
    Scene {
        name: "start-connect",
        state: nothing_yet,
        memory: || json!({}),
        acts: &[
            |window, cx| {
                let tab = cx.language().connect_to_another_computer();
                click("start", tab, window, cx);
            },
            |window, cx| window.input("mia1-eyJhIjoiMTk4LjUxLjEwMC4xMjo3NDQzIn0", cx),
        ],
    },
    Scene {
        name: "start",
        state: nobody_yet,
        memory: || json!({}),
        acts: &[],
    },
    Scene {
        name: "start-wish",
        state: nobody_yet,
        memory: || json!({}),
        acts: &[
            |window, cx| {
                let wish = "Make the checkout two columns, and one on phones";
                window.input(
                    cx.language()
                        .either(wish, "将结算页改为两栏，手机端保持单栏"),
                    cx,
                )
            },
            |window, cx| window.within("start").click("wish", cx),
        ],
    },
    Scene {
        name: "project-room",
        state: |l| at_work_together(sample::swarm_with_board(l, 0), l),
        memory: || room_open(1),
        acts: &[],
    },
    Scene {
        name: "project-room-spectator",
        state: |l| at_work_together(sample::swarm_with_board(l, 0), l),
        memory: || room_open(1),
        acts: &[|window, cx| {
            click("project-room", cx.language().expand_spectator(), window, cx);
        }],
    },
    Scene {
        name: "start-blocked-agent",
        state: |l| without(&["agy"], with_all_agents(nobody_yet(l))),
        memory: || json!({}),
        acts: &[|window, cx| window.within("start").click("agent", cx)],
    },
    Scene {
        name: "start-blocked-agents",
        state: |l| without(&["claude", "codex", "pi"], nobody_yet(l)),
        memory: || json!({}),
        acts: &[],
    },
    Scene {
        name: "start-pictures",
        state: nobody_yet,
        memory: || json!({}),
        acts: &[
            |window, cx| paste_picture(sample::chart(1, 960, 600).content(), window, cx),
            |window, cx| paste_picture(sample::chart(4, 500, 700).content(), window, cx),
            |window, cx| {
                let wish = "Why do these two reports not agree?";
                window.input(cx.language().either(wish, "这两份报表为什么对不上？"), cx)
            },
        ],
    },
    // Everybody, and what waits
    Scene {
        name: "overview",
        state: busy,
        memory: || at("Overview"),
        acts: &[],
    },
    Scene {
        name: "overview-needs",
        state: busy,
        memory: || at("Overview"),
        acts: &[|window, cx| {
            let needs = cx.language().only_those_who_wait(2);
            click("window", &needs, window, cx)
        }],
    },
    Scene {
        name: "overview-mission",
        state: |l| at_work_together(sample::mission(l, Formation::Swarm), l),
        memory: || at("Overview"),
        acts: &[],
    },
    // Missions
    Scene {
        name: "mission",
        state: |l| at_work_together(sample::swarm_with_board(l, 0), l),
        memory: mission_open,
        acts: &[],
    },
    Scene {
        name: "mission-swarm-crowded",
        state: |l| {
            let mut workbench = sample::crowded_mission(l, Formation::Swarm);
            sample::fill_board(&mut workbench, l, 240);
            at_work_together(workbench, l)
        },
        memory: mission_open,
        acts: &[],
    },
    Scene {
        name: "mission-by-duty",
        state: |l| at_work_together(sample::crowded_mission(l, Formation::Orchestrator), l),
        memory: mission_open,
        acts: &[|window, cx| {
            let by_duty = cx.language().usage_by_duty();
            click("stage", by_duty, window, cx)
        }],
    },
    Scene {
        name: "mission-with-a-lead",
        state: |l| at_work_together(sample::teamwork_mission(l), l),
        memory: mission_open,
        acts: &[],
    },
    Scene {
        name: "mission-of-a-script",
        state: |l| at_work_together(sample::workflow_mission(l), l),
        memory: mission_open,
        acts: &[],
    },
    Scene {
        name: "mission-stopped",
        state: |l| {
            let mut workbench = sample::mission(l, Formation::Swarm);
            let mission = &mut workbench.missions[0];
            mission.terms.limits.tokens = Some(600_000);
            mission.begin_turn(sample::ago(2));
            for session in &mut workbench.sessions {
                if workbench.missions[0].member(session.id).is_some() {
                    session.state = SessionState::Idle(Some(Outcome::Completed));
                }
            }
            at_work_together(workbench, l)
        },
        memory: mission_open,
        acts: &[],
    },
    Scene {
        name: "mission-begun",
        state: |l| {
            let mut workbench = sample::mission(l, Formation::Orchestrator);
            let old = workbench.missions.remove(0);
            workbench.items.retain(|item| item.part.is_none());
            let members = |session: &Session| old.member(session.id).is_some();
            workbench.sessions.retain(|session| !members(session));
            let new = Mission::new(
                old.id,
                old.space,
                old.session.unwrap_or_else(|| id(sample::CELIAS_HOME)),
                old.terms,
                old.worktree,
                sample::ago(1),
            );
            workbench.missions.push(new);
            at_work_together(workbench, l)
        },
        memory: mission_open,
        acts: &[],
    },
    Scene {
        name: "mission-beside",
        state: |l| at_work_together(sample::mission(l, Formation::Swarm), l),
        memory: mission_open,
        acts: &[|window, cx| {
            let name = cx.language().either("Field", "页面");
            open_row("stage", name, window, cx)
        }],
    },
    Scene {
        name: "mission-landing-passed",
        state: |l| landed_missions_inbox(l),
        memory: || at("Inbox"),
        acts: &[],
    },
    Scene {
        name: "mission-failing",
        state: failing_members,
        memory: mission_open,
        acts: &[],
    },
    Scene {
        name: "member-failing",
        state: failing_members,
        memory: || opened(sample::FIELD),
        acts: &[],
    },
    Scene {
        name: "mission-landing-same-agent",
        state: |l| {
            landed_mission_scene(
                l,
                true,
                false,
                Standing::Clean {
                    target_has_moved: false,
                },
            )
        },
        memory: mission_changes_open,
        acts: &[],
    },
    Scene {
        name: "mission-landing-put-off",
        state: |l| {
            landed_mission_scene(
                l,
                false,
                true,
                Standing::Clean {
                    target_has_moved: false,
                },
            )
        },
        memory: mission_changes_open,
        acts: &[
            |window, cx| open_row("files", "lib.rs", window, cx),
            |window, cx| window.press("enter", cx),
            |window, cx| window.press("f7", cx),
            |window, cx| window.press("c", cx),
            |window, cx| {
                let words = "Keep the coupon code trimmed when a line splits.";
                window.input(
                    cx.language()
                        .either(words, "分片在字符中间断开时，优惠码首尾空格也要去掉。"),
                    cx,
                )
            },
            |window, cx| window.press("enter", cx),
        ],
    },
    Scene {
        name: "mission-landing-moved",
        state: |l| {
            landed_mission_scene(
                l,
                false,
                false,
                Standing::Clean {
                    target_has_moved: true,
                },
            )
        },
        memory: mission_changes_open,
        acts: &[|window, cx| window.click("merge", cx)],
    },
    Scene {
        name: "mission-landing-conflict",
        state: |l| {
            let files = vec!["README.md".into(), "crates/decoder/src/lib.rs".into()];
            landed_mission_scene(l, false, false, Standing::Conflicts(files))
        },
        memory: mission_changes_open,
        acts: &[],
    },
    Scene {
        name: "overview-crowded",
        state: |l| State {
            workbench: Ok(crowded(l)),
            ..busy(l)
        },
        memory: || at("Overview"),
        acts: &[],
    },
    Scene {
        name: "overview-nobody",
        state: nobody_yet,
        memory: || at("Overview"),
        acts: &[],
    },
    Scene {
        name: "waits",
        state: usual,
        memory: || at("Inbox"),
        acts: &[],
    },
    Scene {
        name: "waits-stuck",
        state: |l| State {
            workbench: Ok(sample::stuck(l)),
            ..usual(l)
        },
        memory: || at("Inbox"),
        acts: &[],
    },
    Scene {
        name: "waits-crowded",
        state: |l| State {
            workbench: Ok(crowded(l)),
            ..usual(l)
        },
        memory: || at("Inbox"),
        acts: &[],
    },
    Scene {
        name: "waits-nothing",
        state: nobody_yet,
        memory: || at("Inbox"),
        acts: &[],
    },
    Scene {
        name: "quiet",
        state: |l| {
            let mut workbench = sample::workbench(l);
            workbench.items.clear();
            workbench.sessions.clear();
            State {
                workbench: Ok(workbench),
                backstage: Backstage::default(),
            }
        },
        memory: || json!({}),
        acts: &[],
    },
    Scene {
        name: "crowded",
        state: |l| State {
            workbench: Ok(crowded(l)),
            ..usual(l)
        },
        memory: || opened(13),
        acts: &[],
    },
    // Settings
    Scene {
        name: "settings-look",
        state: usual,
        memory: || set_at(json!("Look")),
        acts: &[],
    },
    Scene {
        name: "settings-program",
        state: usual,
        memory: || set_at(json!("Program")),
        acts: &[],
    },
    Scene {
        name: "settings-agents",
        state: with_agents,
        memory: || set_at(json!("Agents")),
        acts: &[],
    },
    Scene {
        name: "settings-agent",
        state: with_agents,
        memory: || set_at(json!({ "Agent": "claude" })),
        acts: &[],
    },
    Scene {
        name: "settings-agent-variables",
        state: with_agents,
        memory: || set_at(json!({ "Agent": "claude" })),
        acts: &[|window, cx| go_on(2000., window, cx)],
    },
    Scene {
        name: "settings-own-agent",
        state: with_agents,
        memory: || set_at(json!({ "Agent": "house" })),
        acts: &[],
    },
    Scene {
        name: "settings-new-agent",
        state: usual,
        memory: || set_at(json!("NewAgent")),
        acts: &[],
    },
    Scene {
        name: "settings-missing-agent",
        state: usual,
        memory: || set_at(json!({ "Agent": "pi" })),
        acts: &[],
    },
    Scene {
        name: "settings-blocked-agents",
        state: |l| without(&["agy"], with_all_agents(usual(l))),
        memory: || set_at(json!("Agents")),
        acts: &[],
    },
    Scene {
        name: "settings-blocked-agent",
        state: |l| without(&["agy"], with_all_agents(usual(l))),
        memory: || set_at(json!({ "Agent": "agy" })),
        acts: &[],
    },
    Scene {
        name: "settings-devices",
        state: with_paired_devices,
        memory: || set_at(json!("Devices")),
        acts: &[],
    },
    Scene {
        name: "mission-proposed",
        state: |l| a_proposal(Formation::Swarm, l),
        memory: || opened(101),
        acts: &[],
    },
    Scene {
        name: "mission-first",
        state: a_first_proposal,
        memory: || opened(101),
        acts: &[],
    },
    Scene {
        name: "mission-brief",
        state: |l| a_proposal(Formation::Teamwork, l),
        memory: || opened(101),
        acts: &[],
    },
    Scene {
        name: "mission-brief-changed",
        state: |l| a_proposal(Formation::Teamwork, l),
        memory: || opened(101),
        acts: &[
            |window, cx| {
                let l = cx.language();
                click("proposal", l.change_the_goal(), window, cx);
            },
            |window, cx| {
                let l = cx.language();
                click("proposal", l.change_the_text(), window, cx);
            },
        ],
    },
    Scene {
        name: "mission-script",
        state: |l| a_proposal(Formation::Workflow, l),
        memory: || opened(101),
        acts: &[],
    },
    Scene {
        name: "mission-wish",
        state: usual,
        memory: || room_open(1),
        acts: &[|window, cx| {
            let l = cx.language();
            let name = l.how_it_works_is(l.work_mode_auto());
            click("project-room", &name, window, cx);
        }],
    },
    Scene {
        name: "settings-templates",
        state: |l| with_own_duty(with_all_agents(usual(l)), l),
        memory: || set_at(json!("Templates")),
        acts: &[],
    },
    Scene {
        name: "settings-new-template",
        state: |l| with_all_agents(usual(l)),
        memory: || set_at(json!("NewTemplate")),
        acts: &[],
    },
    Scene {
        name: "settings-team-own-duty",
        state: |l| with_own_duty(with_all_agents(usual(l)), l),
        memory: || set_at(json!({ "Duty": Uuid::from_u128(1) })),
        acts: &[],
    },
    Scene {
        name: "settings-limits",
        state: usual,
        memory: || set_at(json!("Limits")),
        acts: &[],
    },
    Scene {
        name: "settings-you",
        state: |l| {
            let mut state = usual(l);
            let user = json!({ "name": l.either("Lin", "林"), "picture": id::<Uuid>(1) });
            let workbench = state.workbench.as_mut().unwrap();
            workbench.settings.insert(UserSettings::NAME.into(), user);
            state.backstage.memories.borrow_mut().push(MemoryRecord {
                id: id(991),
                scope: MemoryScope::Global,
                tier: MemoryTier::LongTerm,
                kind: MemoryKind::Semantic,
                topic: String::new(),
                slot_key: None,
                content: l
                    .either(
                        "Keep pull requests small and run offline container checks before pushing.",
                        "保持 PR 精简，推送前先在离线容器里跑完检查。",
                    )
                    .into(),
                citations: Vec::new(),
                importance: 0.9,
                pinned: true,
                access_count: 5,
                distinct_sessions: 3,
                promotion_candidate: false,
                status: MemoryStatus::Active,
                supersedes_id: None,
                superseded_by: None,
                promoted_from_id: None,
                source: MemorySource::User,
                source_bot: None,
                source_session: None,
                trust: MemoryTrust::UserVerified,
                created_at: sample::ago(120),
                updated_at: sample::ago(40),
                last_accessed_at: sample::ago(10),
                expires_at: None,
            });
            state
        },
        memory: || set_at(json!("You")),
        acts: &[],
    },
    Scene {
        name: "settings-notices",
        state: usual,
        memory: || set_at(json!("Notices")),
        acts: &[],
    },
    Scene {
        name: "settings-keys",
        state: usual,
        memory: || {
            let mut memory = set_at(json!("Keys"));
            memory["keys"] = json!({ "Search": { "short": "ctrl-j", "anywhere": null } });
            memory
        },
        acts: &[|window, cx| {
            let l = cx.language();
            let quit = l.shortcut_keys("Ctrl Q", l.short_keys(), l.quit_mia());
            click("window", &quit, window, cx);
            window.press("ctrl-,", cx);
        }],
    },
    Scene {
        name: "settings-browser",
        state: |l| {
            let mut state = usual(l);
            state.workbench.as_mut().unwrap().projects[0].lasting_logins = true;
            let browser = &state.backstage.browser;
            browser.finds(Ok(sample::downloaded("159.0.8154.112")));
            browser.offers(Ok(Some("160.0.8201.44".into())));
            state
        },
        memory: || set_at(json!("Browser")),
        acts: &[|window, cx| {
            click("window", cx.language().look_for_one(), window, cx);
        }],
    },
    Scene {
        name: "settings-browser-none",
        state: without_browser,
        memory: || set_at(json!("Browser")),
        acts: &[],
    },
    Scene {
        name: "settings-browser-fetching",
        state: without_browser,
        memory: || set_at(json!("Browser")),
        acts: &[
            |window, cx| {
                let download = cx.language().download_chrome_for_testing();
                click("window", download, window, cx);
            },
            |_, cx| {
                let part = Fetched::Part {
                    bytes: 131_000_000,
                    total: 208_000_000,
                };
                cx.global::<Backstage>().browser.fetches(part);
            },
        ],
    },
    Scene {
        name: "settings-found",
        state: usual,
        memory: || set_at(json!("Look")),
        acts: &[|window, cx| {
            let words = cx.language().either("temp", "模");
            let field = cx.language().search_the_settings();
            click("window", field, window, cx);
            window.input(words, cx);
        }],
    },
    Scene {
        name: "messages",
        state: with_exchanges,
        memory: || json!({ "page": "Messages" }),
        acts: &[],
    },
    Scene {
        name: "messages-one",
        state: with_exchanges,
        memory: || json!({ "page": "Messages" }),
        acts: &[|window, cx| {
            let release = cx.language().either("Get 0.9 ready", "把 0.9");
            open_row("conversations", release, window, cx)
        }],
    },
    Scene {
        name: "messages-pictures",
        state: exchanges_with_a_picture,
        memory: || json!({ "page": "Messages" }),
        acts: &[
            |window, cx| {
                let release = cx.language().either("Get 0.9 ready", "把 0.9");
                open_row("conversations", release, window, cx)
            },
            |window, cx| {
                let l = cx.language();
                let field = l.tell_something(l.either("Iris", "小雨"));
                click("talk", &field, window, cx)
            },
            |window, cx| paste_picture(sample::chart(2, 900, 600).content(), window, cx),
            |window, cx| {
                let words = "And this one goes below it";
                window.input(cx.language().either(words, "这张放在它下面"), cx)
            },
        ],
    },
    Scene {
        name: "messages-limit",
        state: with_exchanges,
        memory: || json!({ "page": "Messages" }),
        acts: &[|window, cx| {
            let endless = cx.language().either("Agree on one name", "给这些错误");
            open_row("conversations", endless, window, cx)
        }],
    },
    Scene {
        name: "messages-lost",
        state: with_exchanges,
        memory: || json!({ "page": "Messages" }),
        acts: &[|window, cx| {
            let lost = cx
                .language()
                .either("Are the API docs right?", "接口文档对吗");
            open_row("conversations", lost, window, cx)
        }],
    },
    Scene {
        name: "messages-stopped",
        state: with_exchanges,
        memory: || json!({ "page": "Messages" }),
        acts: &[|window, cx| {
            let stopped = cx.language().either("Tidy up", "清理旧的");
            open_row("conversations", stopped, window, cx)
        }],
    },
    Scene {
        name: "messages-judged",
        state: |l| State {
            workbench: Ok(sample::judged(l)),
            ..usual(l)
        },
        memory: || json!({ "page": "Messages" }),
        acts: &[],
    },
    Scene {
        name: "no-messages",
        state: usual,
        memory: || json!({ "page": "Messages" }),
        acts: &[],
    },
    Scene {
        name: "trouble",
        state: |_| State {
            workbench: Err(Trouble {
                cause: DataError::Damaged("file is not a database".into()),
                folder: "/home/you/.mia".into(),
            }),
            backstage: Backstage::default(),
        },
        memory: || json!({}),
        acts: &[],
    },
    // Bots
    Scene {
        name: "profile",
        state: at_home,
        memory: || json!({ "page": { "Profile": Uuid::from_u128(CELIA) } }),
        acts: &[],
    },
    Scene {
        name: "profile-looks",
        state: at_home,
        memory: || json!({ "page": { "Profile": Uuid::from_u128(CELIA) } }),
        acts: &[|window, cx| window.within("profile").click("change-looks", cx)],
    },
    Scene {
        name: "profile-own-picture",
        state: |l| {
            let mut state = at_home(l);
            let workbench = state.workbench.as_mut().unwrap();
            workbench.bots[0].portrait = Portrait::Own {
                picture: id(1),
                tones: Character::Animal(Animal::Fox),
            };
            state
        },
        memory: || json!({ "page": { "Profile": Uuid::from_u128(CELIA) } }),
        acts: &[|window, cx| window.within("profile").click("change-looks", cx)],
    },
    Scene {
        name: "bot-projects",
        state: |l| working_in(2, l),
        memory: || json!({ "panes": sample::panes(&[&[1000 + 10 * CELIA + 2]]) }),
        acts: &[],
    },
    Scene {
        name: "projects-crowded",
        state: |l| {
            let mut state = working_in(5, l);
            let celia = &mut state.workbench.as_mut().unwrap().bots[0];
            (celia.name, celia.position) = long_name(l);
            state
        },
        memory: || {
            let homes = [1, 2, 5].map(|project| 1000 + 10 * CELIA + project);
            json!({ "panes": sample::panes(&[&homes[..1], &homes[1..]]) })
        },
        acts: &[],
    },
    Scene {
        name: "profile-automations",
        state: with_automations,
        memory: || json!({ "page": { "Profile": Uuid::from_u128(ROWAN) } }),
        acts: &[|window, cx| {
            let new = cx.language().new_automation();
            reveal("details", new, window, cx)
        }],
    },
    Scene {
        name: "profile-files",
        state: at_home,
        memory: || json!({ "page": { "Profile": Uuid::from_u128(CELIA) } }),
        acts: &[
            |window, cx| {
                let topic = cx.language().either("releases", "发版");
                reveal("details", topic, window, cx)
            },
            |window, cx| {
                let topic = cx.language().either("releases", "发版");
                click("details", topic, window, cx)
            },
            |window, cx| {
                let down = ScrollDelta::Pixels(point(px(0.), px(-9000.)));
                window.scroll("details", down, cx);
            },
        ],
    },
    Scene {
        name: "profile-conflict",
        state: at_home,
        memory: || json!({ "page": { "Profile": Uuid::from_u128(CELIA) } }),
        acts: &[
            |window, cx| {
                let edit = of_memory(cx.language(), |l| l.change_this());
                reveal("details", &edit, window, cx)
            },
            |window, cx| {
                let edit = of_memory(cx.language(), |l| l.change_this());
                click("details", &edit, window, cx)
            },
            |window, cx| {
                let line = cx.language().either(
                    "- Tea, not coffee.\n- Questions before 17:00.\n",
                    "- 喝茶，不喝咖啡。\n- 问题在 17:00 前准备好。\n",
                );
                window.input(line, cx)
            },
            |_, cx| {
                let hers = cx.language().either(
                    "- The user reads diffs in the morning.\n",
                    "- 用户早上看改动。\n",
                );
                let files = cx.global::<Backstage>().files.clone();
                let mut files = files.borrow_mut();
                let files = files.get_mut(&sample::space(CELIA)).expect("she has files");
                files.insert(BotFile::Memory, hers.into());
            },
            |window, cx| {
                let save = of_memory(cx.language(), |l| l.save());
                click("profile", &save, window, cx)
            },
        ],
    },
    Scene {
        name: "profile-delete",
        state: at_home,
        memory: || json!({ "page": { "Profile": Uuid::from_u128(CELIA) } }),
        acts: &[|window, cx| {
            let delete = cx.language().delete_something();
            click("profile", delete, window, cx)
        }],
    },
    Scene {
        name: "profile-agent",
        state: at_home,
        memory: || json!({ "page": { "Profile": Uuid::from_u128(CELIA) } }),
        acts: &[|window, cx| click("profile", "Codex, 0.180.0", window, cx)],
    },
    Scene {
        name: "profile-blocked-agent",
        state: |l| without(&["claude"], at_home(l)),
        memory: || json!({ "page": { "Profile": Uuid::from_u128(CELIA) } }),
        acts: &[],
    },
    Scene {
        name: "files",
        state: at_home,
        memory: || {
            let mut memory = opened(13);
            memory["side_open"] = json!(true);
            memory["panel"] = json!("Files");
            memory
        },
        acts: &[],
    },
    // Items, and what bots and sessions are given to do
    Scene {
        name: "item",
        state: with_a_past,
        memory: || {
            let mut memory = opened(12);
            memory["side_open"] = json!(true);
            memory["panel"] = json!("Items");
            memory
        },
        acts: &[],
    },
    Scene {
        name: "items",
        state: with_a_past,
        memory: || {
            let mut memory = opened(101);
            memory["side_open"] = json!(true);
            memory["panel"] = json!("Items");
            memory
        },
        acts: &[],
    },
    Scene {
        name: "item-planned",
        state: usual,
        memory: || {
            let mut memory = opened(101);
            memory["side_open"] = json!(true);
            memory["panel"] = json!("Items");
            memory
        },
        acts: &[
            |window, cx| open_row("side", cx.language().items_planned(), window, cx),
            |window, cx| {
                let planned = cx.language();
                let planned = planned.either("Split up the settings page", "拆分设置页面");
                open_row("side", planned, window, cx)
            },
        ],
    },
    Scene {
        name: "item-dropped",
        state: usual,
        memory: || {
            let mut memory = opened(15);
            memory["side_open"] = json!(true);
            memory["panel"] = json!("Items");
            memory
        },
        acts: &[|window, cx| {
            let drop = cx.language().drop_it();
            click("side", drop, window, cx)
        }],
    },
    Scene {
        name: "new-item",
        state: usual,
        memory: || opened(13),
        acts: &[
            |window, cx| window.press("ctrl-k", cx),
            |window, cx| {
                let new = cx
                    .language()
                    .new_item_for(cx.language().either("Celia", "阿青"));
                window.input(&new, cx)
            },
            |window, cx| window.press("enter", cx),
            |window, cx| {
                let title = cx.language().either("Speed up the tests", "让测试跑得更快");
                window.input(title, cx)
            },
        ],
    },
    Scene {
        name: "new-session",
        state: usual,
        memory: || opened(13),
        acts: &[
            |window, cx| window.press("ctrl-k", cx),
            |window, cx| window.input(cx.language().new_session(), cx),
            |window, cx| window.press("enter", cx),
        ],
    },
    // What wakes the bots
    Scene {
        name: "automations",
        state: with_automations,
        memory: || json!({ "page": "Automations" }),
        acts: &[open_first],
    },
    Scene {
        name: "automation-history",
        state: with_automations,
        memory: || json!({ "page": "Automations" }),
        acts: &[open_morning, |window, cx| {
            let down = ScrollDelta::Pixels(point(px(0.), px(-9000.)));
            window.scroll("details", down, cx);
        }],
    },
    Scene {
        name: "automation-changed",
        state: with_automations,
        memory: || json!({ "page": "Automations" }),
        acts: &[
            open_morning,
            |window, cx| reveal("details", saturday(cx.language()), window, cx),
            |window, cx| {
                let saturday = saturday(cx.language());
                click("details", saturday, window, cx)
            },
        ],
    },
    Scene {
        name: "automation-new",
        state: with_automations,
        memory: || opened(13),
        acts: &[
            |window, cx| window.press("ctrl-k", cx),
            |window, cx| window.input(cx.language().new_automation(), cx),
            |window, cx| window.press("enter", cx),
        ],
    },
    Scene {
        name: "automation-github",
        state: with_automations,
        memory: || opened(13),
        acts: &[
            |window, cx| window.press("ctrl-k", cx),
            |window, cx| window.input(cx.language().new_automation(), cx),
            |window, cx| window.press("enter", cx),
            |window, cx| {
                let github = cx.language().on_github();
                reveal("details", github, window, cx)
            },
            |window, cx| {
                let github = cx.language().on_github();
                click("details", github, window, cx)
            },
            |window, cx| {
                let create = cx.language().create_it();
                reveal("details", create, window, cx)
            },
            |window, cx| {
                let create = cx.language().create_it();
                click("details", create, window, cx)
            },
        ],
    },
    Scene {
        name: "automation-delete",
        state: with_automations,
        memory: || json!({ "page": "Automations" }),
        acts: &[open_morning, |window, cx| {
            click("details", cx.language().delete_something(), window, cx)
        }],
    },
    Scene {
        name: "no-automations",
        state: usual,
        memory: || json!({ "page": "Automations" }),
        acts: &[],
    },
    Scene {
        name: "inbox-failing",
        state: with_automations,
        memory: || opened(13),
        acts: &[],
    },
    // One session
    Scene {
        name: "talk-over",
        state: |l| talking(l, SessionState::Idle(None), sample::decoder(l)),
        memory: || opened(SHOWN),
        acts: &[go_back],
    },
    Scene {
        name: "talk-steps",
        state: |l| talking(l, SessionState::Idle(None), sample::decoder(l)),
        memory: || opened(SHOWN),
        acts: &[
            go_back,
            |window, cx| window.click("turn", cx),
            go_back,
            |window, cx| window.within(("work", 1_usize)).click("summary", cx),
            |window, cx| window.within(("step", 1_usize)).click("line", cx),
        ],
    },
    Scene {
        name: "talk-changes",
        state: |l| talking(l, SessionState::Idle(None), sample::decoder(l)),
        memory: || opened(SHOWN),
        // What is found is opened.
        acts: &[
            |window, cx| window.press("ctrl-f", cx),
            |window, cx| window.input("tail.drain", cx),
            |window, cx| window.press("escape", cx),
        ],
    },
    Scene {
        name: "talk-output",
        state: |l| talking(l, SessionState::Idle(None), sample::decoder(l)),
        memory: || opened(SHOWN),
        acts: &[
            |window, cx| window.press("ctrl-f", cx),
            |window, cx| window.input("left == right", cx),
            |window, cx| window.press("escape", cx),
        ],
    },
    Scene {
        name: "talk-running",
        state: |l| talking(l, SessionState::Working, sample::emoji(l)),
        memory: || opened(SHOWN),
        acts: &[],
    },
    Scene {
        name: "talk-writing",
        state: |l| {
            let mut talk = sample::decoder(l);
            let answer = talk.events.split_off(9).swap_remove(0);
            let Entry::Passage(Passage::Text(text)) = answer.entry else {
                unreachable!("the answer comes after nine entries");
            };
            let middle = text
                .char_indices()
                .nth(700)
                .map_or(text.len(), |(at, _)| at);
            talk.live.writing = Some(Passage::Text(text[..middle].into()));
            talking(l, SessionState::Working, talk)
        },
        memory: || opened(SHOWN),
        acts: &[],
    },
    // What the user says, and how the agent works
    Scene {
        name: "say-steer",
        state: |l| talking(l, SessionState::Working, sample::emoji(l)),
        memory: || opened(SHOWN),
        acts: &[|window, cx| {
            let words = cx.language().either(
                "Skin tones too, please: 👍🏽 is one person, not two.\nAnd flags.",
                "肤色也要算上：👍🏽 是一个人，不是两个。\n还有国旗。",
            );
            window.input(words, cx);
        }],
    },
    Scene {
        name: "say-queue",
        state: |l| {
            changed(
                talking(l, SessionState::Working, sample::emoji(l)),
                |session| session.queue = queue(l),
            )
        },
        memory: || opened(SHOWN),
        acts: &[],
    },
    Scene {
        name: "say-held",
        state: |l| {
            let failed = Outcome::Failed {
                reason: "API error: 500 Internal server error".into(),
                retry_at: None,
            };
            let mut talk = sample::emoji(l);
            talk.live = Live::default();
            changed(
                talking(l, SessionState::Idle(Some(failed.clone())), talk),
                |session| {
                    session.queue = queue(l);
                    session.queue.turn_ended(&failed);
                },
            )
        },
        memory: || opened(SHOWN),
        acts: &[],
    },
    Scene {
        name: "say-free",
        state: |l| {
            let mut talk = sample::emoji(l);
            talk.live.context = Some(Context {
                model: "claude-opus-5-6".into(),
                used: 172_000,
                window: Some(200_000),
            });
            changed(talking(l, SessionState::Working, talk), |session| {
                session.permission = PermissionMode::FullAccess;
            })
        },
        memory: || opened(SHOWN),
        acts: &[],
    },
    Scene {
        name: "model",
        state: |l| talking(l, SessionState::Idle(None), sample::decoder(l)),
        memory: || opened(SHOWN),
        acts: &[|window, cx| window.click("agent", cx)],
    },
    Scene {
        name: "permission",
        state: |l| talking(l, SessionState::Idle(None), sample::decoder(l)),
        memory: || opened(SHOWN),
        acts: &[|window, cx| window.click("permission", cx)],
    },
    // The agent's own interface
    Scene {
        name: "terminal",
        state: |l| {
            let talk = Talk {
                terminal: Some(sample::interface(INTERFACE)),
                ..Talk::default()
            };
            changed(talking(l, SessionState::Idle(None), talk), |session| {
                session.mode = Mode::Terminal;
            })
        },
        memory: || opened(SHOWN),
        acts: &[],
    },
    Scene {
        name: "terminal-silent",
        state: |l| {
            let talk = Talk {
                terminal: Some(sample::interface(QUESTION)),
                ..Talk::default()
            };
            changed(talking(l, SessionState::Unresponsive, talk), |session| {
                session.mode = Mode::Terminal;
            })
        },
        memory: || opened(SHOWN),
        acts: &[],
    },
    Scene {
        name: "terminal-ended",
        state: |l| {
            let ended = SessionState::Stopped { interrupted: false };
            changed(talking(l, ended, Talk::default()), |session| {
                session.mode = Mode::Terminal;
            })
        },
        memory: || opened(SHOWN),
        acts: &[],
    },
    Scene {
        name: "terminal-crashed",
        state: |l| {
            let obstacle = Obstacle::Crashed(crash());
            let state = SessionState::CannotStart(obstacle);
            changed(talking(l, state, Talk::default()), |session| {
                session.mode = Mode::Terminal;
            })
        },
        memory: || opened(SHOWN),
        acts: &[],
    },
    Scene {
        name: "talk-approval",
        state: usual,
        memory: || opened(17),
        acts: &[],
    },
    Scene {
        name: "talk-questions",
        state: |l| {
            let mut talk = sample::decoder(l);
            talk.events.truncate(6);
            talk.live.inquiries = vec![sample::questions(l)];
            talking(l, SessionState::Asking(Dialog::Question), talk)
        },
        memory: || opened(SHOWN),
        acts: &[|window, cx| click("conversation", "0.9", window, cx)],
    },
    Scene {
        name: "talk-mentions",
        state: |l| {
            let asked = l.either(
                "Ask @Rowan after @Review pull request 214 lands.",
                "等@检查 PR 214 合入后，请@老白复查。",
            );
            let answered = l.either(
                "@Rowan checked the error names with @Celia:\n\n```text\ntest result: ok. 14 passed\n```",
                "@老白已经和@阿青核对过错误类型命名：\n\n```text\ntest result: ok. 14 passed\n```",
            );
            let mut talk = sample::Script::since(6)
                .after(0, sample::user(asked))
                .after(1, sample::says(answered))
                .over();
            talk.live.inquiries = vec![sample::questions(l)];
            talking(l, SessionState::Asking(Dialog::Question), talk)
        },
        memory: || opened(SHOWN),
        acts: &[
            |window, cx| {
                let l = cx.language();
                click("conversation", l.what_to_say(), window, cx);
                window.input(
                    l.either("Keep the unfinished bytes", "保留没读完的字节"),
                    cx,
                );
            },
            |window, cx| window.press("enter", cx),
            |window, cx| window.input("0.9", cx),
        ],
    },
    Scene {
        name: "talk-answered",
        state: |l| talking(l, SessionState::Idle(None), sample::notices(l)),
        memory: || opened(SHOWN),
        acts: &[],
    },
    Scene {
        name: "talk-retry",
        state: |l| {
            let mut talk = sample::emoji(l);
            talk.live.running.clear();
            talk.live.retrying = Some(sample::retry());
            talking(l, SessionState::Working, talk)
        },
        memory: || opened(SHOWN),
        acts: &[],
    },
    Scene {
        name: "talk-limit",
        state: |l| {
            let failed = Outcome::Failed {
                reason: "You've hit your session limit".into(),
                retry_at: Some(Timestamp::now() + SignedDuration::from_mins(39)),
            };
            let mut talk = sample::emoji(l);
            talk.live = Live::default();
            talk.events.push(Event::new(
                Timestamp::now(),
                Entry::Ended {
                    outcome: failed.clone(),
                    usage: None,
                },
            ));
            talking(l, SessionState::Idle(Some(failed)), talk)
        },
        memory: || opened(SHOWN),
        acts: &[],
    },
    Scene {
        name: "talk-failed",
        state: |l| {
            let failed = Outcome::Failed {
                reason: "API error: 500 Internal server error".into(),
                retry_at: None,
            };
            let mut talk = sample::emoji(l);
            talk.live = Live::default();
            talk.events.push(Event::new(
                Timestamp::now(),
                Entry::Ended {
                    outcome: failed.clone(),
                    usage: None,
                },
            ));
            talking(l, SessionState::Idle(Some(failed)), talk)
        },
        memory: || opened(SHOWN),
        acts: &[],
    },
    Scene {
        name: "talk-crash",
        state: |l| {
            let mut talk = sample::emoji(l);
            talk.live = Live::default();
            let crashed = Entry::Notice(Notice::Crashed(crash()));
            talk.events.push(Event::new(Timestamp::now(), crashed));
            talking(l, SessionState::Stopped { interrupted: true }, talk)
        },
        memory: || opened(SHOWN),
        acts: &[],
    },
    Scene {
        name: "talk-no-start",
        state: |l| {
            let mut talk = sample::emoji(l);
            talk.live = Live::default();
            let state = SessionState::CannotStart(Obstacle::Crashed(crash()));
            talking(l, state, talk)
        },
        memory: || opened(SHOWN),
        acts: &[],
    },
    Scene {
        name: "talk-blocked",
        state: |l| {
            let mut talk = sample::emoji(l);
            talk.live = Live::default();
            let state = SessionState::CannotStart(Obstacle::Blocked);
            without(&["claude"], talking(l, state, talk))
        },
        memory: || opened(SHOWN),
        acts: &[],
    },
    Scene {
        name: "pictures",
        state: with_pictures,
        memory: || opened(SHOWN),
        acts: &[
            |window, cx| paste_picture(sample::chart(2, 900, 600).content(), window, cx),
            |window, cx| paste_picture(sample::chart(3, 500, 900).content(), window, cx),
            |window, cx| {
                let words = "And these two, are they any better?";
                window.input(cx.language().either(words, "这两张呢，好一点没有？"), cx)
            },
        ],
    },
    Scene {
        name: "picture-whole",
        state: with_pictures,
        memory: || opened(SHOWN),
        acts: &[|window, cx| {
            let first = cx.language().picture_number(1);
            click("conversation", &first, window, cx)
        }],
    },
    Scene {
        name: "picture-refused",
        state: with_pictures,
        memory: || opened(SHOWN),
        acts: &[|window, cx| paste_picture(b"no picture at all", window, cx)],
    },
    Scene {
        name: "talk-find",
        state: |l| talking(l, SessionState::Idle(None), sample::decoder(l)),
        memory: || opened(SHOWN),
        acts: &[
            |window, cx| window.press("ctrl-f", cx),
            |window, cx| window.input(cx.language().either("character", "字符"), cx),
            |window, cx| window.press("enter", cx),
        ],
    },
    Scene {
        name: "multi-line-bots",
        state: multi_line_bots_state,
        memory: || {
            json!({
                "panes": sample::panes(&[&[901], &[902]]),
                "side_open": true,
                "panel": "Files",
                "side_width": 340.,
            })
        },
        acts: &[
            |window, cx| {
                let label = cx.language().short_term_and_working(1);
                reveal("side", &label, window, cx);
            },
            |window, cx| {
                let label = cx.language().short_term_and_working(1);
                click("side", &label, window, cx);
            },
        ],
    },
    Scene {
        name: "room-threads",
        state: room_threads_state,
        memory: || room_open(1),
        acts: &[],
    },
];

/// mia tells the window something about itself.
fn tell(cx: &mut App, act: impl FnOnce(&mut MainWindow, &mut gpui_kit::Context<MainWindow>)) {
    let window = cx.global::<Shown>().0.clone();
    window.update(cx, act);
}

pub fn usual(l: Language) -> State {
    let mut workbench = sample::workbench(l);
    let now = Timestamp::now().to_zoned_datetime(TimeZone::system());
    for (session, thousands) in workbench.sessions.iter_mut().zip([310, 96, 188, 42, 74]) {
        let usage = Usage {
            input: thousands * 900,
            output: thousands * 100,
            ..Usage::default()
        };
        session.spent.add(now.date(), &usage);
    }
    State {
        workbench: Ok(workbench),
        backstage: Backstage::with(sample::talks(l)),
    }
}

/// Everybody has said something by now.
fn busy(l: Language) -> State {
    let said = [
        (
            14,
            l.either(
                "The timeout is written down in **three places**, and they differ: 30 s, 45 s and \
                 none at all in `client.rs`. I look at who calls it before I say what to change.",
                "超时时间写在**三个地方**，还不一样：30 秒、45 秒，`client.rs` 里干脆没有。\
                 我先看看谁在调用它，再说该怎么改。",
            ),
        ),
        (
            15,
            l.either(
                "`ReadError` now names what went wrong instead of where: `Truncated`, `TooLarge` \
                 and `NotText`. Next come the places that match on it.",
                "`ReadError` 现在说的是出了什么错，不再是错在哪里：`Truncated`、`TooLarge` 和 \
                 `NotText`。接下来改匹配它的地方。",
            ),
        ),
        (
            151,
            l.either(
                "I begin with `flush`, because every other error of the writer comes from there.",
                "我先从 `flush` 开始，写入端的其他错误都是从那里来的。",
            ),
        ),
        (
            100 + sample::IRIS,
            l.either(
                "The tag is set and the packages are built. As soon as CI is through, I ask you \
                 whether 0.9 may go out.",
                "标签打好了，安装包也构建完了。等 CI 跑完，我就来问你 0.9 能不能发。",
            ),
        ),
    ];
    let said = said.map(|(session, words)| {
        let talk = sample::Script::since(2).after(0, sample::says(words));
        (id(session), talk.over())
    });
    State {
        backstage: Backstage::with(sample::talks(l).into_iter().chain(said)),
        ..usual(l)
    }
}

/// The first worker has left changes that can be looked through, and its bot may have asked about
/// the item.
fn landed(l: Language, has_asked: bool) -> State {
    let mut state = usual(l);
    let workbench = state.workbench.as_mut().unwrap();
    let mut workers = workbench.sessions.iter_mut();
    let worker = workers.find(|it| it.id == id(12)).unwrap();
    let (review, lines) = sample::changes::review(l);
    sample::changes::leave(worker, review.changes.extent());
    let mut items = workbench.items.iter_mut();
    let item = items.find(|it| it.number == 12).unwrap();
    item.proceed(sample::ago(4)).unwrap();
    if has_asked {
        let question = l.either(
            "All tests pass, and I have read the changes. Merge them now?",
            "测试都过了，改动我也看过了。现在合并吗？",
        );
        let question = Decision {
            question: question.into(),
            answers: Vec::new(),
            several: false,
            changes_of: Some(id(12)),
        };
        item.ask(question, sample::ago(3)).unwrap();
    }
    let compare = move |file: &ChangedFile| Ok(lines[&file.path].clone());
    state.backstage.compares(compare);
    state.backstage.has_changed(id(12), Ok(review));
    let draft = Draft {
        text: l
            .either(
                "Decode characters that are split between chunks\n\nThe decoder keeps the first \
                 bytes of a character until the rest arrives. `finish` reports a stream that ends \
                 within one.",
                "正确解码被切在两个分片里的字符\n\n解码器先留住字符开头的几个字节，等后半截到了再拼。\
                 流在字符中间结束时，`finish` 会报告。",
            )
            .into(),
        fallback: None,
    };
    let drafts = &state.backstage.drafts;
    drafts.borrow_mut().insert(Helper::PullRequest, draft);
    let commit = Commit {
        id: CommitId("2".into()),
        subject: "Keep the tail".into(),
    };
    state.backstage.loss.replace(Loss {
        files: vec!["README.md".into()],
        commits: vec![commit.clone(), commit],
        ..Loss::default()
    });
    state
}

/// A window with the changes of that worker beside its session.
fn reviewing() -> Value {
    let mut memory = opened(12);
    memory["side_open"] = json!(true);
    memory["panel"] = json!("Changes");
    memory
}

/// Two bots have come to the first project, where one of them has something open and planned.
fn with_bots_in_a_project(l: Language) -> State {
    let mut state = with_automations(l);
    let workbench = state.workbench.as_mut().unwrap();
    let in_project = |bot| Space::in_project(id(bot), id(1));
    for (n, bot) in [(301, CELIA), (302, ROWAN)] {
        let home = Role::Home(in_project(bot));
        let home = sample::session(n, home, "", SessionState::Idle(None), 5);
        workbench.sessions.push(home);
    }
    workbench.automations[0].space = in_project(CELIA);
    for item in &mut workbench.items {
        if item.owner == Space::without_project(id(CELIA)) {
            item.owner = in_project(CELIA);
        }
    }
    state
}

/// The first bot works in so many projects. It waits for the user in the first and goes on in the
/// others, but for the last one, where the user has paused it.
fn working_in(projects: u128, l: Language) -> State {
    let mut state = at_home(l);
    let workbench = state.workbench.as_mut().unwrap();
    let names = [
        "parser",
        "docs-site",
        "a-project-with-a-very-long-folder-name",
    ];
    for (n, name) in (3..).zip(names) {
        workbench.projects.push(Project {
            id: id(n),
            name: name.into(),
            path: format!("/work/{name}").into(),
            ..workbench.projects[0].clone()
        });
    }
    for n in 1..=projects {
        let stands = match n {
            1 => SessionState::Asking(Dialog::Approval),
            _ => SessionState::Working,
        };
        sample::joins(workbench, CELIA, n, stands);
    }
    if projects > 2 {
        let last = id(projects);
        workbench.bots[0].paused_in.insert(Some(last));
    }
    state
}

/// The longest name and position that anybody would think of.
fn long_name(l: Language) -> (String, String) {
    let name = l.either(
        "Celia of the Overlong Family Name",
        "名字特别特别长的阿青同学",
    );
    let position = l.either(
        "Engineer for everything about streams",
        "负责全部流式处理模块的工程师",
    );
    (name.into(), position.into())
}

/// Something wakes the bots, and one of those fails.
fn with_automations(l: Language) -> State {
    let mut state = usual(l);
    let (automations, runs) = sample::automations(l);
    if let Ok(workbench) = &mut state.workbench {
        workbench.automations = automations;
    }
    state.backstage.runs.replace(runs);
    state
}

/// Opens the automation at the top of the list, where only the list is on screen.
fn open_first(window: &mut Window, cx: &mut App) {
    let failing = cx
        .language()
        .either("Watch the release branch", "关注发布分支");
    open_row("automations", failing, window, cx);
}

fn open_morning(window: &mut Window, cx: &mut App) {
    let morning = cx.language().either("Morning look", "晨间检查");
    open_row("automations", morning, window, cx);
}

/// Opens the entry of a list whose name begins like this.
fn open_row(list: &'static str, name: &str, window: &mut Window, cx: &mut App) {
    let list_of_rows = window.within(list);
    let rows = [gpui_kit::Role::Button, gpui_kit::Role::TreeItem];
    let rows = rows.map(|role| list_of_rows.find_all_by_role(role));
    let mut rows = rows.iter().flatten().filter_map(|row| row.label());
    let row = rows.find(|row| row.starts_with(name));
    let row = row.expect("it is in the list").to_owned();
    click(list, &row, window, cx);
}

/// The name of this button of the file in which a bot keeps its memory.
fn of_memory(l: Language, button: fn(Language) -> &'static str) -> String {
    l.button_of_file(button(l), l.memory())
}

fn saturday(l: Language) -> &'static str {
    let mut week = l.week().iter();
    let day = week.find(|day| day.weekday == civil::Weekday::Saturday);
    &day.expect("every week has one").full
}

/// The bots have written to each other.
fn with_exchanges(l: Language) -> State {
    State {
        workbench: Ok(sample::exchanges(l)),
        ..usual(l)
    }
}

/// The user has shown a bot something in one of them.
fn exchanges_with_a_picture(l: Language) -> State {
    let mut state = with_exchanges(l);
    let words = l.either(
        "Put this chart into the release notes",
        "把这张图放进发布说明",
    );
    let pictures = vec![id(901)];
    if let Ok(workbench) = &mut state.workbench {
        let release = workbench.chains.edit(|it| it.id == id(sample::RELEASE));
        release.expect("it is there").user_spoke(Word {
            to: Party::Bot(sample::space(sample::IRIS)),
            words: Words {
                text: words.into(),
                pictures,
                ..Words::default()
            },
            at: sample::ago(2),
        });
    }
    let chart = (id(901), sample::chart(1, 960, 600));
    state.backstage.pictures.replace(vec![chart]);
    state
}

/// The bots have been at work for a while, and have written down what they learned.
fn at_home(l: Language) -> State {
    let mut state = usual(l);
    let sessions = state.workbench.iter_mut().flat_map(|it| &mut it.sessions);
    for home in sessions.filter(|session| matches!(session.role, Role::Home(_))) {
        home.native_id = Some("1".into());
    }
    let files = [(sample::space(CELIA), papers(l))];
    state.backstage.files.borrow_mut().extend(files);
    state
}

/// What a bot that has been at work for a while knows about itself.
fn papers(l: Language) -> BTreeMap<BotFile, String> {
    let identity = l.either(
        "You turn a wish into finished code: understood, built, tested and ready to look at.\n\n\
         ## How you work\n\n\
         - **Understand before you build.** Read the code around the change and the rules in \
         `AGENTS.md`. If a wish can be read in two ways, ask.\n\
         - **Small parts that stand on their own.** Each can be read in ten minutes.\n\n\
         ## What you never do\n\n\
         - Weaken a test so that it passes.\n\
         - Push to `main` without being told to.\n",
        "你负责将需求变成完成的代码：理解需求、实现、测试，再交付查看。\n\n\
         ## 工作方式\n\n\
         - **先理解，再动手。** 阅读相关代码与 `AGENTS.md`。需求有两种理解时，先询问。\n\
         - **拆成可独立合并的小块。** 每块能在十分钟内读完。\n\n\
         ## 禁止事项\n\n\
         - 为了通过测试而放宽测试。\n\
         - 未经要求就推送到 `main`。\n",
    );
    let memory = l.either(
        "- The user reads diffs in the evening; have questions ready by 18:00.\n\
         - `shop-web` needs `pnpm install` in a fresh worktree.\n\
         - Emoji in the stream tests: see topic *stream decoder*.\n",
        "- 用户在晚上查看改动，问题应在 18:00 前准备好。\n\
         - `shop-web` 的新 worktree 需要先运行 `pnpm install`。\n\
         - 流式测试中的表情符号：见专题“流式解码”。\n",
    );
    let decoder = l.either(
        "The decoder keeps up to three bytes between two chunks. `flush` must be called at the \
         end, or the last character is lost.\n",
        "解码器在两个分片之间最多保留三个字节。结束时必须调用 `flush`，否则会丢失最后一个字符。\n",
    );
    let release = l.either(
        "Versions are tagged `v0.9.0`, and the changelog is written by hand.\n",
        "版本 tag 的格式为 `v0.9.0`，更新日志手工编写。\n",
    );
    let topic = |l: Language, en, zh| BotFile::Topic(l.either(en, zh).into());
    [
        (BotFile::Identity, identity),
        (BotFile::Memory, memory),
        (topic(l, "stream decoder", "流式解码"), decoder),
        (topic(l, "releases", "发版"), release),
    ]
    .map(|(file, text)| (file, text.to_owned()))
    .into()
}

/// An item that has seen some things, and workers that have reported.
fn with_a_past(l: Language) -> State {
    let mut state = usual(l);
    let Ok(workbench) = &mut state.workbench else {
        unreachable!("the usual workbench can be used");
    };
    let title = l.either("Fix the stream decoder", "修复流式解码器");
    let mut item = sample::item(12, title, CELIA);
    let now = workbench.item(id(12)).expect("it is there").clone();
    item.done_means.clone_from(&now.done_means);
    item.asker = now.asker;
    item.proceed(sample::ago(2700)).unwrap();
    let question = l.either(
        "Keep the old reader for one more release?",
        "旧的读取端要不要再留一个版本？",
    );
    let keep = l.either("Yes, until 1.0", "留到 1.0");
    let old = sample::decision(question, &[keep]);
    item.ask(old, sample::ago(1500)).unwrap();
    item.decide(keep, sample::ago(1440)).unwrap();
    item.wait(l.either("CI", "CI 完成").into(), sample::ago(40))
        .unwrap();
    let ItemState::NeedsYou(open) = now.state() else {
        unreachable!("it waits for the user");
    };
    item.ask(open.clone(), sample::ago(12)).unwrap();
    for known in &mut workbench.items {
        if known.id == item.id {
            *known = item.clone();
        }
    }
    for session in &mut workbench.sessions {
        if session.id == id(12) {
            session.verdict = Some(Verdict::Succeeded);
        }
    }
    let mut first = sample::session(
        121,
        sample::worker(CELIA, 12),
        l.either("Find out where the bytes go", "查清楚字节丢在哪里"),
        SessionState::Stopped { interrupted: false },
        1600,
    );
    first.verdict = Some(Verdict::Failed);
    workbench.sessions.push(first);
    state
}

fn nothing_yet(_: Language) -> State {
    State {
        workbench: Ok(Workbench::default()),
        backstage: Backstage::default(),
    }
}

/// There are projects, and nothing has happened in them.
fn nobody_yet(l: Language) -> State {
    State {
        workbench: Ok(Workbench {
            projects: sample::workbench(l).projects,
            ..Workbench::default()
        }),
        backstage: Backstage::default(),
    }
}

/// The usual workbench, but nothing except this goes on in the session that is shown.
fn talking(l: Language, state: SessionState, talk: Talk) -> State {
    let mut workbench = sample::workbench(l);
    workbench.items.retain(|item| item.id != id(SHOWN));
    let mut sessions = workbench.sessions.iter_mut();
    let session = sessions.find(|it| it.id == id(SHOWN)).expect("it is there");
    session.state = state;
    session.native_id = Some("1".into());
    let talks = sample::talks(l).into_iter().chain([(id(SHOWN), talk)]);
    State {
        workbench: Ok(workbench),
        backstage: Backstage::with(talks),
    }
}

/// The user has shown the agent pictures, one of which is gone by now, and more of them wait.
fn with_pictures(l: Language) -> State {
    let words = |text: &str, pictures: &[u128]| Words {
        text: text.into(),
        pictures: pictures.iter().copied().map(id).collect(),
        ..Words::default()
    };
    let slow = l.either(
        "The report looks like this since yesterday. What is wrong with it?",
        "从昨天起报表就是这样，哪里不对？",
    );
    let answer = l.either(
        "The bars begin at different heights: the axis is cut off at 15, so small differences look large.",
        "柱子的起点不一样：坐标轴从 15 开始，所以很小的差别看起来很大。",
    );
    let before = l.either("Before, and with your change:", "改之前，和你改了之后：");
    let talk = sample::Script::since(12)
        .after(0, Entry::User(words(slow, &[901])))
        .after(20, sample::says(answer))
        .after(0, sample::done(9_000, 300))
        .after(200, Entry::User(words(before, &[902, 903, 904])))
        .now(Live::default());
    let state = talking(l, SessionState::Working, talk);
    let charts = [(901, 1, 960), (902, 2, 1000), (903, 4, 700)];
    let charts = charts.map(|(n, number, width)| (id(n), sample::chart(number, width, 600)));
    state.backstage.pictures.replace(charts.into());
    changed(state, |session| {
        let then = l.either("Then make it look like this", "然后改成这个样子");
        session.queue.add(id(1), words(then, &[901]), None);
        session.queue.add(id(2), words("", &[902, 903]), None);
    })
}

fn paste_picture(content: &[u8], window: &mut Window, cx: &mut App) {
    let picture = Image::from_bytes(ImageFormat::Png, content.into());
    cx.write_to_clipboard(ClipboardItem::new_image(&picture));
    window.press("ctrl-v", cx);
}

/// The same, with another session on the stage.
fn changed(mut state: State, change: impl FnOnce(&mut Session)) -> State {
    if let Ok(workbench) = &mut state.workbench {
        let mut sessions = workbench.sessions.iter_mut();
        change(sessions.find(|it| it.id == id(SHOWN)).expect("it is there"));
    }
    state
}

fn queue(l: Language) -> Queue {
    let mut queue = Queue::default();
    for (n, text) in (1..).zip([
        l.either(
            "Then run the whole test suite, also the slow part",
            "然后把整套测试跑一遍，慢的那部分也要跑",
        ),
        l.either(
            "Write down in CHANGELOG.md what is different for somebody who counts characters today",
            "在 CHANGELOG.md 里写清楚：对现在就在数字符的人来说有什么不同",
        ),
        l.either("Commit it", "提交"),
    ]) {
        queue.add(id(n), text.into(), None);
    }
    queue
}

/// Looks like the interface of an agent.
const INTERFACE: &str = r#"printf '\033[1mAgent\033[0m 2.1 \033[2m· /work/emoji\033[0m\r\n\r\n'
printf '\033[2m>\033[0m Count an emoji as one character\r\n\r\n'
printf '\033[32m●\033[0m \033[1mRead\033[0m src/width.rs\r\n'
printf '\033[32m●\033[0m \033[1mRun\033[0m cargo test width\r\n'
printf '  \033[2m12 passed\033[0m\r\n\r\n'
printf '\033[32m●\033[0m An emoji is one character now, 数字和标点也一样.\r\n\r\n'
printf '\033[2m──────────────────────────────────────────────\033[0m\r\n> '"#;

/// The same, before it is ready.
const QUESTION: &str = r#"printf '\033[1mSign in\033[0m\r\n\r\n'
printf '\033[36m❯ With your account\033[0m\r\n  With an API key\r\n\r\n'
printf '\033[2menter to choose\033[0m'"#;

fn crash() -> Crash {
    Crash {
        code: Some(134),
        words: "FATAL ERROR: Reached heap limit Allocation failed\n\
                 - JavaScript heap out of memory"
            .into(),
    }
}

/// A window with the mission in its only pane.
fn mission_open() -> Value {
    json!({ "panes": sample::mission_pane(sample::COUPONS) })
}

/// A window with the mission in its pane and its changes open beside it.
fn mission_changes_open() -> Value {
    json!({
        "panes": sample::mission_pane(sample::COUPONS),
        "side_open": true,
        "panel": "Changes",
        "side_width": 476.,
    })
}

const COUPONS_LANDING: u128 = 490;
const RECEIPTS_MISSION: u128 = 500;
const RECEIPTS_LANDING: u128 = 590;

fn finished_gate(
    by: u128,
    judge: u128,
    duty: Duty,
    checked: &str,
    requirements: Vec<Finding>,
) -> Gate {
    let mut gate = Gate::new([duty.clone()]);
    gate.hand_in(id(by), "Ready.".into(), sample::ago(6));
    gate.identify(HandedIn {
        commit: CommitId("c1".into()),
        tree: "t1".into(),
    });
    gate.ask(id(judge), duty).unwrap();
    gate.judge(
        id(judge),
        Judgement {
            checked: checked.into(),
            faults: Vec::new(),
            requirements,
            at: sample::ago(5),
        },
    )
    .unwrap();
    gate
}

/// Finishes the coupons Teamwork mission so its branch waits to be landed.
fn landed_mission_scene(
    l: Language,
    with_same_agent: bool,
    with_put_off: bool,
    standing: Standing,
) -> State {
    let mut workbench = sample::mission(l, Formation::Teamwork);
    for item in &mut workbench.items {
        if matches!(item.state(), ItemState::NeedsYou(_)) {
            let _ = item.proceed(sample::ago(10));
        }
    }
    for session in &mut workbench.sessions {
        if session.id == id(17) {
            session.state = SessionState::Idle(None);
        }
        if workbench.missions[0].member(session.id).is_some() {
            session.state = SessionState::Idle(Some(Outcome::Completed));
            session.verdict = Some(Verdict::Succeeded);
            session.worktree = None;
        }
        if with_same_agent && session.id == id(sample::JUDGE) {
            // Shares `codex` with `FIELD` (401), with a distinct model.
            session.agent = sample::agent("codex", "o4-mini", "high");
        }
    }

    let space = sample::in_shop();
    let auditor_id = 407;
    let mut auditor = sample::session(
        auditor_id,
        Role::Worker {
            space,
            item: Some(id(sample::COUPONS)),
            parent: None,
        },
        l.either("Auditor", "审计"),
        SessionState::Idle(Some(Outcome::Completed)),
        2,
    );
    auditor.agent = sample::agent("agy", "gemini neon", "high");
    auditor.verdict = Some(Verdict::Succeeded);
    workbench.sessions.push(auditor);

    let findings = vec![
        Finding {
            is_met: true,
            how: l
                .either(
                    "`npm run bench` measured 84 ms at p95.",
                    "`npm run bench` 测得 p95 为 84 ms。",
                )
                .into(),
        },
        Finding {
            is_met: true,
            how: l
                .either(
                    "182 order snapshots matched without diffs.",
                    "182 份订单快照全部一致。",
                )
                .into(),
        },
    ];
    let goal_gate = finished_gate(
        sample::LEAD,
        auditor_id,
        Duty::Audit,
        l.either(
            "Ran checkout benchmark and snapshot suite.",
            "运行结算基准与快照测试。",
        ),
        findings,
    );
    if let Some(goal) = workbench
        .items
        .iter_mut()
        .find(|it| it.id == id(sample::COUPONS))
    {
        goal.part = Some(Part::whole(
            id(sample::COUPONS),
            Scope::Goal,
            Vec::new(),
            goal_gate,
        ));
    }

    let parts_spec = [
        (
            41,
            sample::PRICES,
            "db/coupons.sql",
            l.either("Checked schema and rollback.", "核对数据表结构与回滚。"),
        ),
        (
            42,
            sample::PRICES,
            "crates/decoder/src/lib.rs",
            l.either("Ran 14 price tests.", "运行 14 项价格测试，全部通过。"),
        ),
        (
            43,
            sample::FIELD,
            "README.md",
            l.either(
                "Checked keyboard focus and validation.",
                "检查键盘焦点与输入校验。",
            ),
        ),
    ];
    for (num, builder, path, checked) in parts_spec {
        let mut gate = finished_gate(builder, sample::JUDGE, Duty::Review, checked, Vec::new());
        gate.begin_anew();
        if let Some(item) = workbench.items.iter_mut().find(|it| it.id == id(num)) {
            if let Some(part) = &mut item.part {
                part.gate = gate;
                part.note_joined(id(builder), vec![path.into()]);
            }
            let _ = item.finish(0, sample::ago(4));
        }
    }

    if with_put_off {
        if let Some(item_44) = workbench.items.iter_mut().find(|it| it.id == id(44)) {
            item_44.reopen(sample::ago(12));
            item_44.cancel(0, sample::ago(10)).unwrap();
        }
        if let Some(item_45) = workbench.items.iter_mut().find(|it| it.id == id(45)) {
            if let Some(part) = &mut item_45.part {
                part.left_open = true;
            }
            item_45.cancel(0, sample::ago(2)).unwrap();
        }
    } else {
        for (num, builder, checked) in [
            (
                44,
                sample::PRICES,
                l.either("Checked admin permissions.", "核对后台发券权限。"),
            ),
            (
                45,
                sample::CHECKOUT,
                l.either("Ran end-to-end checkout flow.", "运行结算端到端测试。"),
            ),
        ] {
            let mut gate = finished_gate(builder, sample::JUDGE, Duty::Review, checked, Vec::new());
            gate.begin_anew();
            if let Some(item) = workbench.items.iter_mut().find(|it| it.id == id(num)) {
                if let Some(part) = &mut item.part {
                    part.gate = gate;
                    part.note_joined(id(builder), vec!["crates/decoder/tests/stream.rs".into()]);
                }
                let _ = item.finish(0, sample::ago(3));
            }
        }
    }

    let (base_review, lines) = sample::changes::review(l);
    let review = Review {
        changes: base_review.changes,
        standing,
    };
    let mut worktree = workbench.missions[0].worktree.clone();
    worktree.left_out = 0;
    let mut landing_worker = sample::session(
        COUPONS_LANDING,
        Role::Worker {
            space,
            item: Some(id(sample::COUPONS)),
            parent: None,
        },
        l.either("Coupons at the checkout", "结算页支持优惠券"),
        SessionState::Stopped { interrupted: false },
        2,
    );
    landing_worker.project = space.project;
    sample::changes::leave(&mut landing_worker, review.changes.extent());
    landing_worker.worktree = Some(worktree);
    workbench.sessions.push(landing_worker);

    let taken: Vec<_> = workbench
        .bots
        .iter()
        .map(|b| b.portrait)
        .chain(workbench.missions[0].members.iter().map(|m| m.portrait))
        .collect();
    let mission = &mut workbench.missions[0];
    mission.terms.brief = Some(Brief {
        requirements: vec![
            Requirement {
                text: l
                    .either("Checkout stays under 120 ms", "结算响应保持在 120 ms 以内")
                    .into(),
                check: "`npm run bench`".into(),
            },
            Requirement {
                text: l
                    .either("Existing orders keep their totals", "已有订单金额分毫不差")
                    .into(),
                check: "`npm test snapshots`".into(),
            },
        ],
        off_limits: Vec::new(),
    });
    mission.members.push(Member {
        session: id(auditor_id),
        duty: Duty::Audit,
        portrait: Portrait::for_new_bot(None, &taken),
        takes_over: None,
        appointment: Appointment::default(),
    });
    let ending = match with_put_off {
        true => Ending::GivenUp,
        false => Ending::Reached,
    };
    mission.end(ending, sample::ago(2));
    mission.landing = Some(id(COUPONS_LANDING));

    let state = at_work_together(workbench, l);
    state
        .backstage
        .compares(move |file: &ChangedFile| Ok(lines[&file.path].clone()));
    state.backstage.has_changed(id(COUPONS_LANDING), Ok(review));
    state
}

/// Two landed missions side by side in Waits for you: one where everything passed, and one with a
/// same-agent judgement and a part put off.
/// An agent has made way for others because it kept failing, and nobody goes on for another one.
fn failing_members(l: Language) -> State {
    let mut workbench = sample::mission(l, Formation::Swarm);
    for session in &mut workbench.sessions {
        if session.id == id(sample::JUDGE) {
            session.agent = sample::agent("codex", "gpt", "high");
            session.state = SessionState::Stopped { interrupted: false };
            session.verdict = Some(Verdict::Missing(NoReport::KeepsFailing));
            session.finished = Some(sample::ago(2));
        }
        if session.id == id(sample::FIELD) {
            session.state = SessionState::Idle(Some(Outcome::Failed {
                reason: "503 Service Unavailable".into(),
                retry_at: None,
            }));
        }
    }
    at_work_together(workbench, l)
}

fn landed_missions_inbox(l: Language) -> State {
    let mut state = landed_mission_scene(
        l,
        false,
        false,
        Standing::Clean {
            target_has_moved: false,
        },
    );
    let Ok(workbench) = &mut state.workbench else {
        return state;
    };
    let rowan_space = Space::in_project(id(ROWAN), id(2));
    sample::joins(
        workbench,
        ROWAN,
        2,
        SessionState::Idle(Some(Outcome::Completed)),
    );
    let mut goal = Item::new(
        id(RECEIPTS_MISSION),
        50,
        l.either("Export receipts as PDF", "订单收据导出为 PDF")
            .into(),
        String::new(),
        rowan_space,
        sample::ago(26),
    );
    goal.proceed(sample::ago(25)).unwrap();
    workbench.items.push(goal);

    let builder_id = 501;
    let reviewer_id = 502;
    for (sid, name, model) in [
        (builder_id, l.either("Layout", "排版"), "gpt"),
        (reviewer_id, l.either("Checker", "复核"), "o4-mini"),
    ] {
        let mut s = sample::session(
            sid,
            Role::Worker {
                space: rowan_space,
                item: Some(id(51)),
                parent: None,
            },
            name,
            SessionState::Idle(Some(Outcome::Completed)),
            4,
        );
        s.project = Some(id(2));
        s.agent = sample::agent("codex", model, "high");
        s.verdict = Some(Verdict::Succeeded);
        workbench.sessions.push(s);
    }

    let mut gate_51 = finished_gate(
        builder_id,
        reviewer_id,
        Duty::Review,
        l.either(
            "Checked A4 and Letter margins.",
            "检查 A4 与 Letter 页边距。",
        ),
        Vec::new(),
    );
    gate_51.begin_anew();
    let mut item_51 = Item::new(
        id(51),
        51,
        l.either("Layout of the receipt", "收据版式").into(),
        String::new(),
        rowan_space,
        sample::ago(22),
    );
    let mut part_51 = Part::new(id(RECEIPTS_MISSION), Vec::new(), Vec::new(), gate_51).unwrap();
    part_51.note_joined(id(builder_id), vec!["src/receipt.rs".into()]);
    item_51.part = Some(part_51);
    item_51.finish(0, sample::ago(6)).unwrap();

    let mut item_52 = Item::new(
        id(52),
        52,
        l.either("Batch archive download", "批量归档下载").into(),
        String::new(),
        rowan_space,
        sample::ago(20),
    );
    item_52.part = Some(
        Part::new(
            id(RECEIPTS_MISSION),
            Vec::new(),
            Vec::new(),
            Gate::default(),
        )
        .unwrap(),
    );
    item_52.cancel(0, sample::ago(8)).unwrap();

    let mut item_53 = Item::new(
        id(53),
        53,
        l.either("Send receipt by email", "邮件发送收据").into(),
        String::new(),
        rowan_space,
        sample::ago(18),
    );
    let mut part_53 = Part::new(
        id(RECEIPTS_MISSION),
        Vec::new(),
        Vec::new(),
        Gate::default(),
    )
    .unwrap();
    part_53.left_open = true;
    item_53.part = Some(part_53);
    item_53.cancel(0, sample::ago(1)).unwrap();
    workbench.items.extend([item_51, item_52, item_53]);

    let worktree = Worktree {
        repository: "/work/docs-site/.git".into(),
        path: "/data/worktrees/docs-site/receipts".into(),
        folder: "/data/worktrees/docs-site/receipts".into(),
        branch: "mia/receipts".into(),
        start: CommitId("1".into()),
        target: Some("main".into()),
        left_out: 0,
    };
    let mut landing = sample::session(
        RECEIPTS_LANDING,
        Role::Worker {
            space: rowan_space,
            item: Some(id(RECEIPTS_MISSION)),
            parent: None,
        },
        l.either("Export receipts as PDF", "订单收据导出为 PDF"),
        SessionState::Stopped { interrupted: false },
        1,
    );
    landing.project = Some(id(2));
    sample::changes::leave(
        &mut landing,
        Extent {
            files: 3,
            added: 64,
            removed: 5,
            snapshot: Snapshot {
                head: Some(CommitId("5".into())),
                tree: "6".into(),
            },
        },
    );
    landing.worktree = Some(worktree.clone());
    workbench.sessions.push(landing);

    let terms = Terms {
        goal: id(RECEIPTS_MISSION),
        formation: Formation::Swarm,
        limits: MissionLimits::default(),
        duties: Vec::new(),
        team: None,
        brief: None,
        script: None,
        args: Default::default(),
        permission: None,
    };
    let mut second = Mission::new(
        id(RECEIPTS_MISSION),
        rowan_space,
        id(1000 + 10 * ROWAN + 2),
        terms,
        worktree,
        sample::ago(26),
    );
    second.members = vec![
        Member {
            session: id(builder_id),
            duty: Duty::Build,
            portrait: Portrait::for_new_bot(None, &[]),
            takes_over: None,
            appointment: Appointment::default(),
        },
        Member {
            session: id(reviewer_id),
            duty: Duty::Review,
            portrait: Portrait::for_new_bot(None, &[]),
            takes_over: None,
            appointment: Appointment {
                shares: Some(InCommon::Agent),
                ..Appointment::default()
            },
        },
    ];
    second.end(Ending::GivenUp, sample::ago(1));
    second.landing = Some(id(RECEIPTS_LANDING));
    workbench.missions.push(second);
    state
}

/// Members on four agents, each of whom says what it is at.
fn at_work_together(workbench: Workbench, l: Language) -> State {
    let mut state = with_all_agents(usual(l));
    state.workbench = Ok(workbench);
    let talks = sample::talks(l).into_iter().chain(sample::at_it(l));
    let agents = state.backstage.agents.clone();
    state.backstage = Backstage::with(talks);
    state.backstage.agents = agents;
    state
}

/// A window with this session open.
fn opened(session: u128) -> Value {
    json!({ "panes": sample::panes(&[&[session]]) })
}

/// A window with this project's unified Room open.
fn room_open(project: u128) -> Value {
    let shows = json!({ "project": Uuid::from_u128(project) });
    json!({ "panes": { "root": { "Pane": { "id": 0, "shows": shows } }, "recent": [0] } })
}

/// A window with this page open.
fn at(page: &str) -> Value {
    json!({ "page": page })
}

/// A window with this page of the settings open.
fn set_at(spot: Value) -> Value {
    json!({ "page": "Settings", "settings": spot })
}

/// There is no browser on this machine.
pub fn without_browser(l: Language) -> State {
    let state = usual(l);
    let looked_for = [
        "google-chrome-stable",
        "google-chrome",
        "chromium",
        "chromium-browser",
        "microsoft-edge-stable",
        "brave-browser",
        "vivaldi-stable",
    ];
    let looked_for = looked_for.map(Into::into).into();
    let browser = &state.backstage.browser;
    browser.finds(Err(NoBrowser::NotFound { looked_for }));
    state
}

/// With an agent that is run in a way of its own.
fn with_agents(l: Language) -> State {
    let mut state = usual(l);
    let settings = json!({
        "default": "claude",
        "agents": { "claude": {
            "mode": "Terminal",
            "selection": { "model": "opus", "options": { "effort": "high" } },
            "environment": {
                "API_TOKEN": "Secret",
                "HTTPS_PROXY": { "Text": "http://localhost:3128" },
            },
        } },
        "custom": [{
            "id": "house",
            "name": l.either("House agent", "自家 agent"),
            "program": "house",
            "arguments": ["acp", "--model=small"],
            "mode": "Chat",
        }],
    });
    if let Ok(workbench) = &mut state.workbench {
        workbench
            .settings
            .insert(AgentSettings::NAME.into(), settings);
    }
    state
}

/// The user has blocked these agents.
fn without(agents: &[&str], mut state: State) -> State {
    let blocked = agents
        .iter()
        .map(|id| ((*id).into(), json!({ "blocked": true })));
    let blocked: serde_json::Map<String, Value> = blocked.collect();
    if let Ok(workbench) = &mut state.workbench {
        workbench
            .settings
            .insert(AgentSettings::NAME.into(), json!({ "agents": blocked }));
    }
    state
}

/// Five agents, each with a model that can think harder or less hard.
fn with_all_agents(state: State) -> State {
    let mut agents = sample::cast();
    let version = Version(1, 11, 0);
    let levels = |levels: &[&str], model: &mut ModelSpec| {
        let choice = |it: &&str| Choice {
            value: (*it).into(),
            label: (*it).into(),
        };
        let effort = &mut model.options.as_mut().unwrap()[0];
        effort.kind = OptionKind::Choice(levels.iter().map(choice).collect());
    };
    let mut others = [
        (
            "pi",
            "Pi",
            TileColor::Violet,
            'π',
            "qwen-coder",
            &["low", "medium", "high"][..],
        ),
        (
            "agy",
            "Antigravity",
            TileColor::Sky,
            'A',
            "Gemini Neon",
            &["low", "high"],
        ),
        (
            "opencode",
            "OpenCode",
            TileColor::Teal,
            'O',
            "Sonnet",
            &["off", "low", "medium", "high", "max"],
        ),
    ]
    .map(|(id, name, color, letter, model, all)| {
        let mut other = agents[1].clone();
        other.profile.id = AgentId(id.into());
        other.profile.name = name.into();
        other.profile.program = id.into();
        other.profile.tile = AgentTile { letter, color };
        other.found = Ok(Installation {
            program: format!("/usr/bin/{id}").into(),
            version: Some(version),
        });
        let models = other.models.as_mut().unwrap();
        models[0].id = model.to_lowercase();
        models[0].name = model.into();
        levels(all, &mut models[0]);
        other
    });
    agents.truncate(2);
    let codex = agents[1].models.as_mut().unwrap();
    levels(&["low", "medium", "high", "xhigh"], &mut codex[0]);
    others.reverse();
    agents.extend(others);
    state.backstage.agents.replace(agents);
    state
}

/// With a duty that the user has added.
fn with_own_duty(mut state: State, l: Language) -> State {
    let duty = CustomDuty {
        id: id(1),
        name: l.either("Translate", "翻译").into(),
        text: l
            .either(
                "Translate every new text into the languages that the product speaks.",
                "把新增的文案翻译成产品支持的所有语言。",
            )
            .into(),
        manner: Manner::Changes,
    };
    let settings = MissionSettings {
        duties: vec![duty],
        ..MissionSettings::default()
    };
    if let Ok(workbench) = &mut state.workbench {
        let settings = serde_json::to_value(settings).unwrap();
        (workbench.settings).insert(MissionSettings::NAME.into(), settings);
    }
    state
}

/// A bot has proposed a mission while one agent is at its limit.
fn a_proposal(formation: Formation, l: Language) -> State {
    let mut state = with_all_agents(usual(l));
    if let Ok(workbench) = &mut state.workbench {
        workbench.sessions.push(at_its_limit(l));
    }
    proposed(formation, state, l)
}

/// The first one, with a single agent and before the user has set up anything.
fn a_first_proposal(l: Language) -> State {
    let state = usual(l);
    let mut agents = sample::cast();
    agents.truncate(1);
    state.backstage.agents.replace(agents);
    let mut state = proposed(Formation::Orchestrator, state, l);
    if let Ok(workbench) = &mut state.workbench {
        workbench.projects[0].trusted = false;
    }
    state
}

/// The same, but a bot has proposed a mission in its Home.
fn proposed(formation: Formation, mut state: State, l: Language) -> State {
    let words = l.either(
        "This falls into five parts that do not wait for each other. Here is what I propose.",
        "可以拆成五个互不依赖的事项，方案如下。",
    );
    let about_it = l.either(
        "The five parts:\n\n\
         - **Reader** and **writer** name their errors in `src/error.rs`.\n\
         - **Index** and **settings** use the same names.\n\
         - **Pages** say what went wrong in words.\n\n\
         `tests/__init__.py` stays as it is. Tell me if anything should be different.",
        "五个事项：\n\n\
         - **读取端**和**写入端**在`src/error.rs`里给错误命名。\n\
         - **索引**和**设置**使用同样的名字。\n\
         - **页面**用文字说明哪里出错。\n\n\
         `tests/__init__.py`保持不变。如需调整请告诉我。",
    );
    let Ok(workbench) = &mut state.workbench else {
        return state;
    };
    let mut proposal = sample::proposed(l).proposals.remove(0);
    let project = workbench.projects[0].id;
    proposal.space = Space::in_project(proposal.space.bot, project);
    proposal.hurdle = None;
    let terms = &mut proposal.terms;
    terms.formation = formation;
    terms.team = None;
    match formation.arrangement().needs_approval {
        Some(NeedsApproval::Brief) => terms.brief = Some(brief(l)),
        Some(NeedsApproval::Script) => terms.script = Some(SCRIPT.into()),
        None => {}
    }
    let talk = sample::Script::since(4)
        .after(0, sample::says(words))
        .after(1, Entry::Act(Act::Proposed(proposal.id, terms.goal)))
        .after(1, sample::says(about_it))
        .over();
    for session in &mut workbench.sessions {
        if session.id == proposal.session {
            session.role = Role::Home(proposal.space);
        }
    }
    let said = [(proposal.session, talk)];
    let talks = sample::talks(l).into_iter().chain(said);
    let agents = state.backstage.agents.clone();
    state.backstage = Backstage::with(talks);
    state.backstage.agents = agents;
    workbench.proposals = vec![proposal];
    state
}

fn brief(l: Language) -> Brief {
    let requirement = |text: [&'static str; 2], check: [&'static str; 2]| Requirement {
        text: l.either(text[0], text[1]).into(),
        check: l.either(check[0], check[1]).into(),
    };
    Brief {
        requirements: vec![
            requirement(
                [
                    "Every crate returns the one error type",
                    "所有crate返回同一种错误类型",
                ],
                [
                    "cargo check, and no other type is left",
                    "cargo check通过，且不再有其他错误类型",
                ],
            ),
            requirement(
                [
                    "The words that users see stay the same",
                    "用户看到的文字保持不变",
                ],
                ["The pictures of all pages are equal", "所有页面的截图一致"],
            ),
            requirement(
                ["The old types are gone", "移除旧的错误类型"],
                ["A search for their names finds nothing", "搜索其名称无结果"],
            ),
        ],
        off_limits: vec![
            l.either("The public interface of client", "client的公开接口")
                .into(),
            l.either("New dependencies", "新增依赖").into(),
        ],
    }
}

const SCRIPT: &str = r#"files = agent("List every file that returns an error.", form = {"files": ["text"]})

phase("Change")
changed = pipeline(files["files"], [
    lambda file: agent("Use the one error type in " + file, duty = "build"),
    lambda file, change: agent("Review the change of " + file, duty = "review"),
])

phase("Check")
agent("Run all tests and report what fails.", duty = "audit")
"#;

/// Another session of Codex, which has to wait.
fn at_its_limit(l: Language) -> Session {
    let title = l.either("Export as CSV", "导出为CSV");
    let mut limited = sample::session(90, Role::Direct, title, SessionState::Working, 5);
    limited.agent.agent = AgentId("codex".into());
    let outcome = Outcome::Failed {
        reason: "Usage limit reached".into(),
        retry_at: Some(sample::ago(-95)),
    };
    limited.hear(Signal::Ended(outcome), sample::ago(1));
    limited
}

/// Long names and two hundred items.
fn crowded(l: Language) -> Workbench {
    let mut workbench = sample::workbench(l);
    let long = l.either(
        "Find out why the import of very large files from the shared drive stops halfway \
         through without an error",
        "查清楚从共享盘导入特别大的文件时为什么会在中途停下来而且没有任何错误提示",
    );
    let celia = &mut workbench.bots[0];
    (celia.name, celia.position) = long_name(l);
    workbench.sessions[6].title = long.into();
    workbench.projects[0].name = "shop-web-with-a-very-long-folder-name".into();
    for n in 0..200 {
        let mut item = sample::item(1000 + n, long, 1 + n % 5);
        match n % 4 {
            0 => {
                let question = sample::decision(long, &[long, l.either("No", "不")]);
                item.ask(question, sample::ago(n as i64)).unwrap();
            }
            1 => item.finish(0, sample::ago(n as i64)).unwrap(),
            _ => item.proceed(sample::ago(n as i64)).unwrap(),
        }
        workbench.items.push(item);
    }
    workbench
}

/// Turns the wheel far back. What is further up gets its height only when it comes near, so once
/// is not enough to get to the beginning.
fn go_back(window: &mut Window, cx: &mut App) {
    let up = ScrollDelta::Pixels(point(px(0.), px(9000.)));
    window.scroll("conversation", up, cx);
}

/// Turns the wheel towards the end of the page in the middle of the window.
fn go_on(by: f32, window: &mut Window, cx: &mut App) {
    let turn = ScrollEvent {
        position: window.viewport_size().center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(-by))),
        ..Default::default()
    };
    window.dispatch_event(turn.to_platform_input(), cx);
}

/// Turns the wheel in a part of the window until the control of this name is in the middle.
fn reveal(part: &'static str, name: &str, window: &mut Window, cx: &mut App) {
    let found = window.within(part).find_all_by_label(name);
    let control = found.last().expect("it is in this part").bounds().center();
    let way = window.viewport_size().height / 2. - control.y;
    window.scroll(part, ScrollDelta::Pixels(point(px(0.), way)), cx);
}

/// Presses the control of this name in a part of the window.
/// Takes hold of the pane at the lower right by its header, and holds it over the one above.
fn from_another_computer(l: Language) -> State {
    let state = usual(l);
    state.backstage.remote_line.replace(Some(RemoteLine {
        device_id: Uuid::from_u128(901).into(),
        service_name: "studio.example".into(),
        address: "198.51.100.12:7443".into(),
    }));
    state
}

fn with_paired_devices(l: Language) -> State {
    let state = usual(l);
    let now = Timestamp::now();
    *state.backstage.remote.borrow_mut() = RemoteStatus {
        enabled: true,
        service_name: "studio.example".into(),
        tls: RemoteTls::Own,
        port: 7443,
        public_address: None,
        addresses: vec!["192.0.2.20:7443".into()],
        fingerprint: "9f2a7c4e18b0d365a1c4f82e7b9031d4c6e8f0123456789abcdef0123456789a".into(),
        pairing: Some(PairingOffer {
            code: "mia1-eyJhIjoiMTkyLjAuMi4yMDo3NDQzIiwiZiI6IjlmMmE3YzRlMThiMGQzNjVhMWM0ZjgyZTdiOTAzMWQ0YzZlOGYwMTIzNDU2Nzg5YWJjZGVmMDEyMzQ1Njc4OWEiLCJzIjoiNWQwYzQxZjJhOTdlNGIzODg2ZDFlMGI3YzJmNWE5MTMifQ".into(),
            expires_at: now + SignedDuration::from_secs(540),
        }),
        devices: vec![
            PairedDevice {
                id: Uuid::from_u128(901).into(),
                name: l.either("Laptop", "笔记本").into(),
                paired_at: now - SignedDuration::from_hours(48),
                last_seen: Some(now - SignedDuration::from_mins(2)),
                connected: true,
            },
            PairedDevice {
                id: Uuid::from_u128(902).into(),
                name: l.either("Office desk", "办公室台式机").into(),
                paired_at: now - SignedDuration::from_hours(120),
                last_seen: Some(now - SignedDuration::from_hours(3)),
                connected: false,
            },
        ],
    };
    state
}

fn hold_the_last_pane(window: &mut Window, cx: &mut App) {
    let stage = window.find("stage").bounds();
    let at = |x: f32, y: f32| stage.origin + point(stage.size.width * x, stage.size.height * y);
    let grip = at(0.9, 0.5) + point(px(0.), px(24.));
    window.pointer_move(grip, None, cx);
    window.pointer_down(grip, MouseButton::Left, cx);
    for place in [at(0.85, 0.5), at(0.7, 0.45), at(0.7, 0.44)] {
        window.pointer_move(place, Some(MouseButton::Left), cx);
    }
}

fn click(part: &'static str, name: &str, window: &mut Window, cx: &mut App) {
    let found = window.within(part).find_all_by_label(name);
    // A control comes after the group that has its name.
    let control = found.last().expect("it is on screen");
    let place = control.bounds().center();
    let button = MouseButton::Left;
    let down = MouseDownEvent {
        position: place,
        button,
        click_count: 1,
        ..Default::default()
    };
    let up = MouseUpEvent {
        position: place,
        button,
        click_count: 1,
        ..Default::default()
    };
    window.dispatch_event(PlatformInput::MouseDown(down), cx);
    window.dispatch_event(PlatformInput::MouseUp(up), cx);
}

fn multi_line_bots_state(l: Language) -> State {
    let mut state = usual(l);
    let space = Space::in_project(id(CELIA), id(1));
    let workbench = state.workbench.as_mut().unwrap();
    if let Some(bot) = workbench.bots.iter_mut().find(|b| b.id == space.bot) {
        bot.template = Some("builder".into());
    }
    let mut line_a = sample::session(
        901,
        Role::Home(space),
        l.either("Fix checkout totals", "修复结算页汇总"),
        SessionState::Idle(Some(Outcome::Completed)),
        12,
    );
    line_a.project = Some(id(1));
    line_a.template = Some("builder".into());
    let mut line_b = sample::session(
        902,
        Role::Home(space),
        l.either("Audit webhook retries", "排查 Webhook 重试"),
        SessionState::Idle(None),
        3,
    );
    line_b.project = Some(id(1));
    line_b.template = Some("builder".into());
    workbench.sessions = vec![line_a.clone(), line_b.clone()];
    workbench.items.clear();

    let wished = Words {
        text: l
            .either(
                "Fix tax rounding across coupon discounts and verify edge cases.",
                "修复叠加优惠券时的税费舍入误差，并补齐边界测试。",
            )
            .into(),
        wish: Some(WishedMission {
            formation: Formation::Swarm,
            team: None,
        }),
        ..Words::default()
    };
    let talk_a = sample::Script::since(11)
        .after(0, Entry::User(wished))
        .after(
            2,
            sample::says(l.either(
                "Updated `money::round_half_even` and verified 3-decimal currencies.",
                "已更新 `money::round_half_even`，并验证三位小数币种用例。",
            )),
        )
        .over();
    let talk_b = sample::Script::since(3)
        .after(
            0,
            sample::user(l.either(
                "Check whether duplicate webhook deliveries respect idempotency keys.",
                "检查重复推送 Webhook 时幂等键是否生效。",
            )),
        )
        .after(
            1,
            sample::says(l.either(
                "Auditing `src/webhooks/retry.rs` in an isolated session without touching checkout.",
                "正在独立会话中排查 `src/webhooks/retry.rs`，与结算页改动互不干扰。",
            )),
        )
        .over();
    let backstage = Backstage::with([(line_a.id, talk_a), (line_b.id, talk_b)]);
    backstage.files.borrow_mut().insert(
        space,
        [
            (
                BotFile::Identity,
                l.either(
                    "You engineer shop-web with small, verified diffs.\n",
                    "负责 shop-web 工程实现，保持改动小而可验证。\n",
                )
                .into(),
            ),
            (
                BotFile::Memory,
                l.either(
                    "- Always run `cargo test money` after pricing edits.\n",
                    "- 修改计价逻辑后先跑 `cargo test money`。\n",
                )
                .into(),
            ),
        ]
        .into(),
    );
    backstage.project_files.borrow_mut().insert(
        id(1),
        [(
            BotFile::ProjectMemory,
            l.either(
                "- Store monetary amounts in integer minor units.\n",
                "- 金额统一使用整数最小货币单位存储。\n",
            )
            .into(),
        )]
        .into(),
    );
    let mk =
        |n: u128, scope: MemoryScope, tier: MemoryTier, text: &str, candidate: bool| MemoryRecord {
            id: id(n),
            scope,
            tier,
            kind: MemoryKind::Procedural,
            topic: String::new(),
            slot_key: None,
            content: text.into(),
            citations: Vec::new(),
            importance: 0.85,
            pinned: false,
            access_count: 4,
            distinct_sessions: 2,
            promotion_candidate: candidate,
            status: MemoryStatus::Active,
            supersedes_id: None,
            superseded_by: None,
            promoted_from_id: None,
            source: MemorySource::Bot,
            source_bot: Some(space.bot),
            source_session: Some(line_b.id),
            trust: MemoryTrust::AgentVerified,
            created_at: sample::ago(25),
            updated_at: sample::ago(5),
            last_accessed_at: sample::ago(1),
            expires_at: None,
        };
    backstage.memories.borrow_mut().extend([
        mk(
            931,
            MemoryScope::Role {
                template_id: "builder".into(),
                project: None,
            },
            MemoryTier::LongTerm,
            l.either(
                "Verify lock acquisition order before refactoring shared pools.",
                "重构共享连接池前先核对加锁顺序。",
            ),
            false,
        ),
        mk(
            932,
            MemoryScope::Session(line_a.id),
            MemoryTier::ShortTerm,
            l.either(
                "Retry backoff must cap at 30 s with full jitter.",
                "重试退避需设 30 秒上限并使用全抖动。",
            ),
            true,
        ),
    ]);
    State {
        workbench: state.workbench,
        backstage,
    }
}

fn room_threads_state(l: Language) -> State {
    let mut state = multi_line_bots_state(l);
    let space = Space::in_project(id(CELIA), id(1));
    let workbench = state.workbench.as_mut().unwrap();
    let goal_a = sample::item(941, l.either("Checkout totals", "结算页汇总"), CELIA);
    let goal_b = sample::item(942, l.either("Webhook retries", "Webhook 重试"), CELIA);
    let wt = |branch: &str| Worktree {
        repository: "/work/shop-web/.git".into(),
        path: format!("/data/worktrees/shop-web/{branch}").into(),
        folder: format!("/data/worktrees/shop-web/{branch}").into(),
        branch: format!("mia/{branch}"),
        start: CommitId("0123abc".into()),
        target: Some("main".into()),
        left_out: 0,
    };
    let m_a = Mission::new(
        id(951),
        space,
        id(901),
        Terms {
            goal: goal_a.id,
            formation: Formation::Swarm,
            limits: MissionLimits::default(),
            duties: Vec::new(),
            team: None,
            brief: None,
            script: None,
            args: Default::default(),
            permission: None,
        },
        wt("checkout"),
        sample::ago(12),
    );
    let m_b = Mission::new(
        id(952),
        space,
        id(902),
        Terms {
            goal: goal_b.id,
            formation: Formation::Orchestrator,
            limits: MissionLimits::default(),
            duties: Vec::new(),
            team: None,
            brief: None,
            script: None,
            args: Default::default(),
            permission: None,
        },
        wt("webhooks"),
        sample::ago(3),
    );
    workbench.items = vec![goal_a, goal_b];
    workbench.missions = vec![m_a, m_b];
    state
}
