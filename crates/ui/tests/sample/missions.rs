//! Teams at work on one goal, in every formation.

use std::path::PathBuf;

use mia_domain::*;
use mia_ui::Language;

use super::{CELIA, Either as _, Script, Talk, agent, ago, call, id, item, session, workbench};

/// The goal, and the mission that is there to reach it.
pub const COUPONS: u128 = 40;

/// Where the bot is that has begun it.
pub fn in_shop() -> Space {
    Space::in_project(id(CELIA), id(1))
}

/// Who takes part, by the number of their session.
pub const FIELD: u128 = 401;
pub const PRICES: u128 = 402;
pub const JUDGE: u128 = 403;
pub const CHECKOUT: u128 = 404;
const FIRST_LEAD: u128 = 405;
pub const LEAD: u128 = 406;
/// Where she leads it.
pub const CELIAS_HOME: u128 = 410;

/// The shop gets coupons. Of the four members one waits until the others are done, and of the five
/// items two are.
pub fn mission(l: Language, formation: Formation) -> Workbench {
    let mut workbench = workbench(l);
    let limits = MissionLimits {
        members: Some(4),
        tokens: Some(2_000_000),
        ..MissionLimits::default()
    };
    let terms = Terms {
        goal: id(COUPONS),
        formation,
        limits,
        duties: Vec::new(),
        team: None,
        brief: None,
        script: None,
        args: Default::default(),
        permission: None,
    };
    let worktree = Worktree {
        repository: "/work/shop-web/.git".into(),
        path: "/data/worktrees/shop-web/coupons".into(),
        folder: "/data/worktrees/shop-web/coupons".into(),
        branch: "mia/coupons".into(),
        start: CommitId("0199abc".into()),
        target: Some("main".into()),
        left_out: 0,
    };
    let mut mission = Mission::new(
        id(COUPONS),
        in_shop(),
        id(CELIAS_HOME),
        terms,
        worktree,
        ago(38),
    );

    let mut goal = item(
        COUPONS,
        l.either("Coupons at the checkout", "结算页支持优惠券"),
        CELIA,
    );
    goal.owner = in_shop();
    goal.proceed(ago(38)).unwrap();
    workbench.items.push(goal);
    let part = |n: u128, title: &str, after: &[u128], owns: &str| {
        let mut part = Item::new(
            id(n),
            n as u32,
            title.into(),
            String::new(),
            in_shop(),
            ago(34),
        );
        let after = after.iter().map(|n| id(*n)).collect();
        let mut gate = mission.gate(Vec::new()).unwrap();
        match n {
            41 | 44 => hand_in(&mut gate, "good", Some(&[]), 20),
            42 => {
                hand_in(&mut gate, "bad", Some(&[wrong_sum(l)]), 6);
                hand_in(&mut gate, "better", None, 2);
            }
            _ => {}
        }
        part.part = Some(Part::new(mission.id, after, [PathBuf::from(owns)], gate).unwrap());
        part
    };
    let mut table = part(
        41,
        l.either("Table of the coupons", "券的数据表"),
        &[],
        "db/coupons",
    );
    table.finish(0, ago(25)).unwrap();
    let mut prices = part(
        42,
        l.either("Calculation of prices", "价格计算"),
        &[41],
        "src/price",
    );
    prices.proceed(ago(9)).unwrap();
    let field = l.either("Field at the checkout", "结算页的输入框");
    let mut field = part(43, field, &[41], "src/checkout");
    field.proceed(ago(6)).unwrap();
    let mut give_out = part(
        44,
        l.either("Give out coupons", "后台发券"),
        &[41],
        "src/admin",
    );
    give_out.finish(0, ago(14)).unwrap();
    let test = part(
        45,
        l.either("Test from end to end", "端到端测试"),
        &[42, 43],
        "tests",
    );
    workbench
        .items
        .extend([table, prices, field, give_out, test]);

    use SessionState::{Idle, Working};
    let reported = || Idle(Some(Outcome::Completed));
    let mut members = vec![
        (
            FIELD,
            l.either("Field", "页面"),
            Duty::Build,
            43,
            agent("codex", "gpt", "medium"),
            Working,
            1,
        ),
        (
            PRICES,
            l.either("Prices", "接口"),
            Duty::Build,
            42,
            agent("claude", "sonnet", "high"),
            Working,
            0,
        ),
        (
            JUDGE,
            l.either("Judge", "检验"),
            Duty::Review,
            42,
            agent("agy", "gemini neon", "high"),
            Working,
            2,
        ),
        (
            CHECKOUT,
            l.either("End to end", "端到端"),
            Duty::Build,
            45,
            agent("pi", "qwen-coder", "low"),
            Idle(None),
            6,
        ),
    ];
    let leads = formation.arrangement().lead;
    if leads == Leads::Member {
        let lead = |n, name, state, minutes| {
            let runs = agent("claude", "opus", "high");
            (n, name, Duty::Lead, COUPONS, runs, state, minutes)
        };
        let first = l.either("Lead 1", "领队1号");
        let second = l.either("Lead 2", "领队2号");
        members.push(lead(FIRST_LEAD, first, reported(), 20));
        members.push(lead(LEAD, second, reported(), 4));
    }
    for (n, name, duty, item, runs, state, minutes) in members {
        let role = Role::Worker {
            space: in_shop(),
            item: Some(id(item)),
            parent: None,
        };
        let mut session = session(n, role, name, state, minutes);
        session.agent = runs;
        workbench.sessions.push(session);
        let taken: Vec<_> = workbench.bots.iter().map(|bot| bot.portrait).collect();
        let others = mission.members.iter().map(|member| member.portrait);
        let taken: Vec<_> = taken.into_iter().chain(others).collect();
        mission.members.push(Member {
            session: id(n),
            duty,
            portrait: Portrait::for_new_bot(None, &taken),
            takes_over: (n == LEAD).then(|| id(FIRST_LEAD)),
            appointment: Appointment::default(),
        });
    }
    let home = session(CELIAS_HOME, Role::Home(in_shop()), "", reported(), 4);
    workbench.sessions.push(home);

    let mut used = vec![
        (FIELD, 180_000),
        (PRICES, 150_000),
        (JUDGE, 96_000),
        (CHECKOUT, 54_000),
    ];
    match leads {
        Leads::Bot => used.push((CELIAS_HOME, 160_000)),
        Leads::Member => used.extend([(FIRST_LEAD, 100_000), (LEAD, 60_000)]),
        Leads::Script => {}
    }
    for (n, tokens) in used {
        mission.begin_turn(ago(30));
        let usage = Usage {
            input: tokens,
            ..Usage::default()
        };
        mission.use_tokens(id(n), &usage);
    }
    workbench.missions.push(mission);
    workbench
}

/// Work is handed in and everybody who judges it finds the same, or is still looking.
fn hand_in(gate: &mut Gate, tree: &str, faults: Option<&[Fault]>, minutes: i64) {
    if gate.duties().is_empty() {
        return;
    }
    gate.hand_in(id(PRICES), format!("{tree} is done"), ago(minutes));
    gate.identify(HandedIn {
        commit: CommitId(tree.into()),
        tree: tree.into(),
    });
    let duties = gate.duties().to_vec();
    for (nth, duty) in duties.into_iter().enumerate() {
        let judge = match (&duty, nth) {
            (Duty::Lead, _) => id(CELIAS_HOME),
            (_, 0) => id(JUDGE),
            (_, nth) => id(430 + nth as u128),
        };
        gate.ask(judge, duty).unwrap();
        if let Some(faults) = faults {
            let judgement = Judgement {
                checked: "`npm test`, two coupons in one cart".into(),
                faults: faults.to_vec(),
                requirements: Vec::new(),
                at: ago(minutes),
            };
            gate.judge(judge, judgement).unwrap();
        }
    }
}

fn wrong_sum(l: Language) -> Fault {
    let text = l.either(
        "With two coupons the discount comes off before the fixed amount.",
        "两张券同时使用时先折扣后满减，与要求相反。",
    );
    let place = FaultPlace {
        file: "src/price/sum.ts".into(),
        line: Some(48),
    };
    Fault {
        text: text.into(),
        place: Some(place),
    }
}

/// What the members are at, as their agents say it.
pub fn at_it(l: Language) -> Vec<(SessionId, Talk)> {
    let runs = |n: u128, kind, title: &str| {
        let running = Running {
            call: call("1", kind, title, ""),
            output: String::new(),
        };
        let live = Live {
            running: vec![running],
            ..Live::default()
        };
        (id(n), Script::since(3).now(live))
    };
    let writing = Live {
        writing: Some(Passage::Text(l.either("The sum", "总价").into())),
        ..Live::default()
    };
    vec![
        runs(FIELD, ToolKind::Edit, "CouponField.tsx"),
        (id(PRICES), Script::since(3).now(writing)),
        runs(JUDGE, ToolKind::Run, "npm test"),
    ]
}

/// The same with twice as many members, and with far more to do.
pub fn crowded_mission(l: Language, formation: Formation) -> Workbench {
    let mut workbench = mission(l, formation);
    for n in 0..24 {
        let title = format!("{} {}", l.either("Translate page", "翻译页面"), n + 1);
        let mut part = item(50 + n, &title, CELIA);
        part.owner = in_shop();
        if n < 14 {
            part.finish(0, ago(20 - n as i64)).unwrap();
        } else if n < 17 {
            part.proceed(ago(4)).unwrap();
        }
        let owns = [PathBuf::from(format!("pages/{n}"))];
        let mut gate = workbench.missions.last().unwrap().gate(Vec::new()).unwrap();
        if n < 14 {
            hand_in(&mut gate, "good", Some(&[]), 10);
        }
        part.part = Some(Part::new(id(COUPONS), Vec::new(), owns, gate).unwrap());
        workbench.items.push(part);
    }
    let mission = workbench.missions.last_mut().unwrap();
    for (n, worked_on) in [64, 65, 65, 66].into_iter().enumerate() {
        let name = l.either(
            ["Translator", "Second translator", "Proofreader", "Glossary"][n],
            ["译者", "第二译者", "校对", "术语"][n],
        );
        let role = Role::Worker {
            space: in_shop(),
            item: Some(id(worked_on)),
            parent: None,
        };
        let mut session = session(420 + n as u128, role, name, SessionState::Working, 3);
        session.agent = agent("claude", "haiku", "low");
        workbench.sessions.push(session);
        let taken = mission.members.iter().map(|member| member.portrait);
        let taken = taken.chain(workbench.bots.iter().map(|bot| bot.portrait));
        let taken: Vec<_> = taken.collect();
        mission.members.push(Member {
            session: id(420 + n as u128),
            duty: if n == 2 { Duty::Audit } else { Duty::Build },
            portrait: Portrait::for_new_bot(None, &taken),
            takes_over: None,
            appointment: Appointment::default(),
        });
    }
    workbench
}

/// A Teamwork mission at its second milestone, with an approved brief, requirement findings from
/// the first milestone's audit, a lead handover note, and a fallback appointment.
pub fn teamwork_mission(l: Language) -> Workbench {
    use jiff::{SignedDuration, Timestamp};

    let mut workbench = workbench(l);
    let requirements = vec![
        Requirement {
            text: l
                .either(
                    "Every route responds identically to the old server",
                    "所有路由的响应与旧版一致",
                )
                .into(),
            check: l
                .either("Contract test suite passes", "契约测试全部通过")
                .into(),
        },
        Requirement {
            text: l
                .either(
                    "Refund and retry paths keep their exact behaviour",
                    "退款与重试行为保持一致",
                )
                .into(),
            check: l
                .either("Challenge finds no counterexample", "测试未发现反例")
                .into(),
        },
        Requirement {
            text: l
                .either("Throughput improves by at least 30%", "吞吐提升 30% 以上")
                .into(),
            check: l
                .either("bench/run.sh against baseline", "bench/run.sh 对比基准")
                .into(),
        },
        Requirement {
            text: l
                .either("Strict TypeScript types throughout", "类型检查完整无误")
                .into(),
            check: "tsc --strict".into(),
        },
    ];
    let off_limits = vec![
        l.either("Relax or skip existing tests", "放宽或跳过已有的测试")
            .into(),
        l.either("Change the database schema", "改动数据库结构")
            .into(),
        l.either("Publish a release", "自行发布版本").into(),
    ];
    let limits = MissionLimits {
        members: Some(6),
        tokens: Some(8_000_000),
        time: Some(SignedDuration::from_hours(12)),
        ..MissionLimits::default()
    };
    let terms = Terms {
        goal: id(COUPONS),
        formation: Formation::Teamwork,
        limits,
        duties: Vec::new(),
        team: None,
        brief: Some(Brief {
            requirements,
            off_limits,
        }),
        script: None,
        args: Default::default(),
        permission: None,
    };
    let worktree = Worktree {
        repository: "/work/shop-web/.git".into(),
        path: "/data/worktrees/shop-web/fastify".into(),
        folder: "/data/worktrees/shop-web/fastify".into(),
        branch: "mia/fastify".into(),
        start: CommitId("0199abc".into()),
        target: Some("main".into()),
        left_out: 0,
    };
    let mut mission = Mission::new(
        id(COUPONS),
        in_shop(),
        id(CELIAS_HOME),
        terms,
        worktree,
        ago(192),
    );
    mission.change_lead(
        l.either(
            "The refund path lacks a contract test; Challenge checks it next.",
            "退款路径缺少契约测试，已安排测试优先验证。",
        )
        .into(),
    );

    let whole_duties = || Formation::Teamwork.arrangement().goal_gate.iter().cloned();
    let mut goal = item(
        COUPONS,
        l.either(
            "Migrate REST service to Fastify",
            "将 REST 服务迁移到 Fastify",
        ),
        CELIA,
    );
    goal.owner = in_shop();
    goal.proceed(ago(192)).unwrap();
    goal.part = Some(Part::whole(
        mission.id,
        Scope::Goal,
        Vec::new(),
        Gate::new(whole_duties()),
    ));
    workbench.items.push(goal);

    let milestone = |n: u128, title: &str, after: &[u128], duties: Vec<Duty>| {
        let mut item = Item::new(
            id(n),
            n as u32,
            title.into(),
            String::new(),
            in_shop(),
            ago(180),
        );
        let after = after.iter().map(|n| id(*n)).collect();
        item.part = Some(Part::whole(
            mission.id,
            Scope::Milestone,
            after,
            Gate::new(duties),
        ));
        item
    };

    let mut m1 = milestone(
        81,
        l.either("Map existing routes", "梳理现状"),
        &[],
        vec![Duty::Review, Duty::Audit],
    );
    {
        let gate = &mut m1.part.as_mut().unwrap().gate;
        gate.hand_in(id(FIRST_LEAD), "Routes catalogued".into(), ago(155));
        gate.identify(HandedIn {
            commit: CommitId("m1".into()),
            tree: "m1".into(),
        });
        gate.ask(id(JUDGE), Duty::Review).unwrap();
        gate.judge(
            id(JUDGE),
            Judgement {
                checked: l
                    .either("Checked all 28 route signatures", "核对全部 28 条路由签名")
                    .into(),
                faults: Vec::new(),
                requirements: Vec::new(),
                at: ago(152),
            },
        )
        .unwrap();
        gate.ask(id(431), Duty::Audit).unwrap();
        gate.judge(
            id(431),
            Judgement {
                checked: "tsc --strict, contract snapshot".into(),
                faults: Vec::new(),
                requirements: vec![
                    Finding {
                        is_met: true,
                        how: l
                            .either(
                                "Contract test suite audited independently",
                                "契约测试已由审计独立复核",
                            )
                            .into(),
                    },
                    Finding {
                        is_met: false,
                        how: l
                            .either(
                                "Challenge still checking refund retries",
                                "测试正在验证退款重试边界",
                            )
                            .into(),
                    },
                ],
                at: ago(150),
            },
        )
        .unwrap();
    }
    m1.finish(0, ago(148)).unwrap();

    let mut m2 = milestone(
        82,
        l.either("Run new and old routes side by side", "新接口和旧接口并行"),
        &[81],
        whole_duties().collect(),
    );
    m2.proceed(ago(145)).unwrap();

    let m3 = milestone(
        83,
        l.either("Switch traffic", "切换流量"),
        &[82],
        whole_duties().collect(),
    );
    let m4 = milestone(
        84,
        l.either("Remove old routes", "拆掉旧接口"),
        &[83],
        whole_duties().collect(),
    );
    workbench.items.extend([m1, m2, m3, m4]);

    let work_in = |n: u128, milestone: u128, title: &str, owns: &str, more: Vec<Duty>| {
        let mut item = Item::new(
            id(n),
            n as u32,
            title.into(),
            String::new(),
            in_shop(),
            ago(140),
        );
        let gate = mission.gate(more).unwrap();
        let mut part = Part::new(mission.id, Vec::new(), [PathBuf::from(owns)], gate).unwrap();
        part.scope = Scope::Work {
            milestone: Some(id(milestone)),
        };
        item.part = Some(part);
        item
    };
    let mut w1 = work_in(
        85,
        82,
        l.either("Contract tests for every route", "给每条路由补上契约测试"),
        "tests/contracts",
        Vec::new(),
    );
    hand_in(&mut w1.part.as_mut().unwrap().gate, "w1", Some(&[]), 90);
    w1.finish(0, ago(88)).unwrap();

    let mut w2 = work_in(
        86,
        82,
        l.either("User and login routes", "用户和登录的路由"),
        "src/routes/auth",
        Vec::new(),
    );
    hand_in(&mut w2.part.as_mut().unwrap().gate, "w2", Some(&[]), 60);
    w2.finish(0, ago(58)).unwrap();

    let mut w3 = work_in(
        87,
        82,
        l.either("Orders and payment routes", "订单和支付的路由"),
        "src/routes/orders",
        vec![Duty::Challenge],
    );
    w3.proceed(ago(35)).unwrap();
    {
        let gate = &mut w3.part.as_mut().unwrap().gate;
        gate.hand_in(id(FIELD), "Orders ready".into(), ago(8));
        gate.identify(HandedIn {
            commit: CommitId("w3".into()),
            tree: "w3".into(),
        });
        gate.ask(id(JUDGE), Duty::Review).unwrap();
        gate.judge(
            id(JUDGE),
            Judgement {
                checked: "npm test -- orders".into(),
                faults: Vec::new(),
                requirements: Vec::new(),
                at: ago(5),
            },
        )
        .unwrap();
        gate.ask(id(432), Duty::Challenge).unwrap();
    }

    let mut w4 = work_in(
        88,
        82,
        l.either("Uploads and downloads", "上传和下载"),
        "src/routes/files",
        Vec::new(),
    );
    w4.proceed(ago(20)).unwrap();

    let w5 = work_in(
        89,
        83,
        l.either("Feature flag switch", "流量开关"),
        "src/proxy",
        Vec::new(),
    );
    let w6 = work_in(
        90,
        83,
        l.either("Shadow metrics", "双写指标对比"),
        "src/metrics",
        Vec::new(),
    );
    let w7 = work_in(
        91,
        84,
        l.either("Drop Express adapter", "移除 Express 适配层"),
        "src/legacy",
        Vec::new(),
    );
    workbench.items.extend([w1, w2, w3, w4, w5, w6, w7]);

    use SessionState::{Idle, Working};
    let reported = || Idle(Some(Outcome::Completed));
    let until = Timestamp::now() + SignedDuration::from_mins(35);
    let fallback = Appointment {
        bot: None,
        instead_of: vec![(
            Who::Agent(agent("codex", "gpt", "medium")),
            WhyNot::Limited(until),
        )],
        shares: None,
    };
    let members = [
        (
            FIRST_LEAD,
            l.either("Lead 1", "领队1号"),
            Duty::Lead,
            COUPONS,
            agent("claude", "opus", "high"),
            reported(),
            148,
            Appointment::default(),
        ),
        (
            LEAD,
            l.either("Lead 2", "领队2号"),
            Duty::Lead,
            COUPONS,
            agent("claude", "opus", "high"),
            Working,
            12,
            Appointment::default(),
        ),
        (
            FIELD,
            l.either("Orders", "订单接口"),
            Duty::Build,
            87,
            agent("claude", "sonnet", "high"),
            Working,
            8,
            fallback,
        ),
        (
            PRICES,
            l.either("Files", "文件接口"),
            Duty::Build,
            88,
            agent("claude", "sonnet", "high"),
            Working,
            3,
            Appointment::default(),
        ),
        (
            JUDGE,
            l.either("Reviewer", "审查员"),
            Duty::Review,
            87,
            agent("agy", "gemini neon", "high"),
            reported(),
            5,
            Appointment::default(),
        ),
        (
            432,
            l.either("Challenger", "测试员"),
            Duty::Challenge,
            87,
            agent("claude", "opus", "high"),
            Working,
            4,
            Appointment::default(),
        ),
        (
            431,
            l.either("Auditor", "审计员"),
            Duty::Audit,
            81,
            agent("codex", "gpt", "high"),
            reported(),
            150,
            Appointment::default(),
        ),
    ];
    for (n, name, duty, item, runs, state, minutes, appointment) in members {
        let role = Role::Worker {
            space: in_shop(),
            item: Some(id(item)),
            parent: None,
        };
        let mut session = session(n, role, name, state, minutes);
        session.agent = runs;
        workbench.sessions.push(session);
        let taken: Vec<_> = workbench
            .bots
            .iter()
            .map(|bot| bot.portrait)
            .chain(mission.members.iter().map(|member| member.portrait))
            .collect();
        mission.members.push(Member {
            session: id(n),
            duty,
            portrait: Portrait::for_new_bot(None, &taken),
            takes_over: (n == LEAD).then(|| id(FIRST_LEAD)),
            appointment,
        });
    }
    let home = session(CELIAS_HOME, Role::Home(in_shop()), "", reported(), 10);
    workbench.sessions.push(home);
    for (n, tokens) in [
        (FIRST_LEAD, 620_000),
        (LEAD, 480_000),
        (FIELD, 740_000),
        (PRICES, 510_000),
        (JUDGE, 390_000),
        (432, 210_000),
        (431, 150_000),
    ] {
        mission.begin_turn(ago(60));
        mission.use_tokens(
            id(n),
            &Usage {
                input: tokens,
                ..Usage::default()
            },
        );
    }
    workbench.missions.push(mission);
    workbench
}

/// A Workflow mission led by a Starlark script, mid-way through its second phase while later
/// phases still lie flat.
pub fn workflow_mission(l: Language) -> Workbench {
    let mut workbench = workbench(l);
    let script = format!(
        "phase(\"{find}\")\n\
         files = agent(\n\
           \"{list_prompt}\",\n\
           duty=\"explore\")\n\n\
         phase(\"{review}\")\n\
         found = parallel(files, lambda f:\n\
           agent(\"{check_prefix}\" + f, name=f,\n\
             duty=\"review\"))\n\n\
         phase(\"{fix}\")\n\
         for round in range(3):\n\
           todo = [it for it in found if it != \"ok\"]\n\
           if not todo:\n\
             break\n\
           parallel(todo, lambda it: agent(it, duty=\"build\"))\n\n\
         phase(\"{recheck}\")\n\
         parallel(files, lambda f: agent(\"{recheck_prefix}\" + f, name=f, duty=\"review\"))\n",
        find = l.either("Find files", "找出文件"),
        list_prompt = l.either(
            "List files changed against main",
            "列出相对 main 改过的文件"
        ),
        review = l.either("Review each file", "逐个审查"),
        check_prefix = l.either("Review ", "审查 "),
        fix = l.either("Fix issues", "逐个修复"),
        recheck = l.either("Recheck", "复审"),
        recheck_prefix = l.either("Recheck ", "复审 "),
    );
    let limits = MissionLimits {
        members: Some(3),
        tokens: Some(1_000_000),
        ..MissionLimits::default()
    };
    let terms = Terms {
        goal: id(COUPONS),
        formation: Formation::Workflow,
        limits,
        duties: Vec::new(),
        team: None,
        brief: None,
        script: Some(script),
        args: Default::default(),
        permission: None,
    };
    let worktree = Worktree {
        repository: "/work/shop-web/.git".into(),
        path: "/data/worktrees/shop-web/review-files".into(),
        folder: "/data/worktrees/shop-web/review-files".into(),
        branch: "mia/review-files".into(),
        start: CommitId("0199abc".into()),
        target: Some("main".into()),
        left_out: 0,
    };
    let mut mission = Mission::new(
        id(COUPONS),
        in_shop(),
        id(CELIAS_HOME),
        terms,
        worktree,
        ago(6),
    );
    let mut goal = item(
        COUPONS,
        l.either("Review changed files one by one", "逐文件审查"),
        CELIA,
    );
    goal.owner = in_shop();
    goal.proceed(ago(6)).unwrap();
    workbench.items.push(goal);

    use SessionState::{Idle, Working};
    let reported = || Idle(Some(Outcome::Completed));
    let members = [
        (
            441,
            l.either("Scout", "探索"),
            Duty::Explore,
            agent("pi", "qwen-coder", "low"),
            reported(),
            5,
            24_000,
        ),
        (
            FIELD,
            "Checkout.tsx",
            Duty::Review,
            agent("agy", "gemini neon", "high"),
            Working,
            1,
            72_000,
        ),
        (
            JUDGE,
            "migrate.ts",
            Duty::Review,
            agent("claude", "sonnet", "high"),
            Working,
            1,
            68_000,
        ),
        (
            PRICES,
            "orders.ts",
            Duty::Review,
            agent("codex", "gpt", "medium"),
            reported(),
            2,
            46_000,
        ),
    ];
    for (n, name, duty, runs, state, minutes, tokens) in members {
        let role = Role::Worker {
            space: in_shop(),
            item: None,
            parent: None,
        };
        let mut session = session(n, role, name, state, minutes);
        session.agent = runs;
        workbench.sessions.push(session);
        let taken: Vec<_> = workbench
            .bots
            .iter()
            .map(|bot| bot.portrait)
            .chain(mission.members.iter().map(|member| member.portrait))
            .collect();
        mission.members.push(Member {
            session: id(n),
            duty,
            portrait: Portrait::for_new_bot(None, &taken),
            takes_over: None,
            appointment: Appointment::default(),
        });
        mission.begin_turn(ago(5));
        mission.use_tokens(
            id(n),
            &Usage {
                input: tokens,
                ..Usage::default()
            },
        );
    }
    let home = session(CELIAS_HOME, Role::Home(in_shop()), "", reported(), 6);
    workbench.sessions.push(home);

    let find_phase = l.either("Find files", "找出文件").to_owned();
    let review_phase = l.either("Review each file", "逐个审查").to_owned();
    let call = |place: &str,
                line: usize,
                phase: &str,
                duty: &str,
                prompt: &str,
                member: Option<u128>,
                state: CallState| {
        // A script that looks at many files names each call after its file.
        let file = prompt.rsplit_once('/').map(|(_, file)| file);
        let asked = l.either(
            "Look for mistakes that users would notice in this file: {file}",
            "找出用户会遇到的问题，文件：{file}",
        );
        let job = ScriptJob {
            prompt: file.map_or(prompt.into(), |_| asked.replace("{file}", prompt)),
            duty: duty.into(),
            schema: Default::default(),
            name: file.map(Into::into),
            entry: None,
        };
        let mut call = ScriptCall::new(place.into(), Some(phase.into()), job)
            .at(Some(ScriptPosition { line, column: 3 }));
        call.member = member.map(id);
        call.state = state;
        call
    };
    let ok = |words: &str| CallState::Over(Ok(serde_json::Value::String(words.into())));
    let clean = l.either("No issues found", "没有问题");
    let calls = vec![
        call(
            "1",
            2,
            &find_phase,
            "explore",
            "git diff main",
            Some(441),
            ok(l.either("8 files", "8 个文件")),
        ),
        call(
            "2.1.1",
            8,
            &review_phase,
            "review",
            "src/cart/price.ts",
            Some(FIELD),
            ok(clean),
        ),
        call(
            "2.2.1",
            8,
            &review_phase,
            "review",
            "src/cart/coupon.ts",
            Some(JUDGE),
            ok(l.either("2 issues: expired coupon unhandled", "2 处问题：未处理过期")),
        ),
        call(
            "2.3.1",
            8,
            &review_phase,
            "review",
            "src/api/orders.ts",
            Some(PRICES),
            ok(l.either("1 issue: error swallowed", "1 处问题：错误被吞掉")),
        ),
        call(
            "2.4.1",
            8,
            &review_phase,
            "review",
            "src/api/refund.ts",
            Some(PRICES),
            ok(clean),
        ),
        call(
            "2.5.1",
            8,
            &review_phase,
            "review",
            "src/ui/Coupon.tsx",
            Some(FIELD),
            ok(clean),
        ),
        call(
            "2.6.1",
            8,
            &review_phase,
            "review",
            "src/ui/Checkout.tsx",
            Some(FIELD),
            CallState::Open,
        ),
        call(
            "2.7.1",
            8,
            &review_phase,
            "review",
            "src/db/migrate.ts",
            Some(JUDGE),
            CallState::Open,
        ),
        call(
            "2.8.1",
            8,
            &review_phase,
            "review",
            "src/db/coupons.ts",
            None,
            CallState::Open,
        ),
    ];
    let workflow = mission.workflow.as_mut().unwrap();
    workflow.phases = vec![find_phase.clone(), review_phase.clone()];
    workflow.calls = calls;
    workflow.log = vec![
        ScriptLine {
            phase: Some(find_phase),
            text: l.either("8 files to review", "8 个文件待审").into(),
        },
        ScriptLine {
            phase: Some(review_phase.clone()),
            text: l
                .either(
                    "coupon.ts: expired coupon unhandled",
                    "coupon.ts：未处理过期",
                )
                .into(),
        },
        ScriptLine {
            phase: Some(review_phase),
            text: l
                .either("orders.ts: error swallowed", "orders.ts：错误被吞掉")
                .into(),
        },
    ];
    workflow.has_run(6);
    workbench.missions.push(mission);
    workbench
}

/// A Swarm mission with posts, questions, a failed first-round judgement, a remark from the user,
/// and `extra_posts` earlier board entries before the latest exchange.
pub fn swarm_with_board(l: Language, extra_posts: usize) -> Workbench {
    let mut workbench = mission(l, Formation::Swarm);
    fill_board(&mut workbench, l, extra_posts);
    workbench
}

pub fn fill_board(workbench: &mut Workbench, l: Language, extra_posts: usize) {
    let lead = Party::Bot(in_shop());
    let field = Party::Worker(id(FIELD));
    let prices = Party::Worker(id(PRICES));
    let judge = Party::Worker(id(JUDGE));
    let checkout = Party::Worker(id(CHECKOUT));
    let chain: ChainId = id(310);
    workbench.chains.push(Chain::new(chain));

    let next_id = std::cell::Cell::new(1u64);
    let mut messages = Vec::new();
    let mut posts = Vec::new();

    let mut say = |from, to, kind, text: &str, item: Option<u128>, minutes: i64| {
        let id_num = MessageId(next_id.get());
        next_id.set(id_num.0 + 1);
        messages.push(Message {
            id: id_num,
            chain,
            hop: 0,
            from,
            to,
            kind,
            text: text.into(),
            item: item.map(id),
            sent_at: ago(minutes),
            delivery: Delivery::Delivered,
        });
        id_num
    };

    let mut post = |from, wakes: Vec<Party>, text: &str, answers, minutes: i64| {
        let id_num = MessageId(next_id.get());
        next_id.set(id_num.0 + 1);
        posts.push(Post {
            id: id_num,
            mission: id(COUPONS),
            from,
            words: text.into(),
            wakes,
            item: None,
            answers,
            at: ago(minutes),
            hop: 0,
        });
        id_num
    };

    say(
        lead,
        prices,
        Kind::Job,
        l.either(
            "@everybody Goal: coupons at the checkout. @Prices takes the table and price calculation, @Field takes the field and admin page, and @End to end tests after #42 and #43. Every change goes through @Judge.",
            "@全体 目标：结算页支持优惠券。@接口 负责数据表与价格计算，@页面 负责输入框与后台，@端到端 在 #42、#43 之后做端到端测试。每项改动都由 @检验 审查后合入。",
        ),
        Some(42),
        36,
    );

    for nth in 0..extra_posts {
        let speaker = Speaker::Party([prices, field, judge][nth % 3]);
        let note = match l.tag().starts_with("zh") {
            false => format!("Note {} on coupon edge cases.", nth + 1),
            true => format!("关于优惠券边界情况的第 {} 条记录。", nth + 1),
        };
        post(speaker, Vec::new(), &note, None, 20);
    }

    let question = say(
        prices,
        field,
        Kind::Question,
        l.either(
            "@Field Let `price(cart, coupon?)` return `Expired` instead of throwing when a coupon is past its date. Does that fit the field?",
            "@页面 价格接口定为 `price(cart, coupon?)`，过期的券返回 `Expired`，不抛异常。这样可以吗？",
        ),
        Some(42),
        9,
    );
    post(
        Speaker::Party(field),
        vec![prices],
        l.either(
            "@Prices Yes — I will show “Expired” right below the input.",
            "@接口 可以。“已过期”会显示在输入框下方。",
        ),
        Some(question),
        7,
    );
    say(
        judge,
        prices,
        Kind::Judgement { passed: false },
        l.either(
            "With two coupons the discount comes off before the fixed amount.",
            "两张券同时使用时先折扣后满减，与要求相反。",
        ),
        Some(42),
        Some(42).map(|_| 6).unwrap(),
    );
    post(
        Speaker::User,
        vec![lead, field, prices, judge, checkout],
        l.either(
            "Percentage coupons are once per customer a day.",
            "折扣券每人每天限用一次。",
        ),
        None,
        4,
    );
    say(
        prices,
        lead,
        Kind::HandedIn,
        l.either(
            "@Judge Order fixed and the daily limit is covered; ready for another look.",
            "@检验 顺序已改正，每日限用一次也已加上，请复审。",
        ),
        Some(42),
        2,
    );

    for message in messages {
        workbench.messages.push(message);
    }
    for entry in posts {
        workbench.posts.push(entry);
    }
}
