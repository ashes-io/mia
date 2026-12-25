//! Teams at work on one goal, in every formation.

use std::path::PathBuf;

use mia_domain::*;
use mia_ui::Language;

use super::{CELIA, Script, Talk, agent, ago, call, id, item, session, workbench};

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
    let mut mission = Mission::new(id(COUPONS), in_shop(), terms, worktree, ago(38));

    let mut goal = item(
        COUPONS,
        l.pick("Coupons at the checkout", "结算页支持优惠券"),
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
        let gate = mission.gate(Vec::new()).unwrap();
        part.part = Some(Part::new(mission.id, after, [PathBuf::from(owns)], gate).unwrap());
        part
    };
    let mut table = part(
        41,
        l.pick("Table of the coupons", "券的数据表"),
        &[],
        "db/coupons",
    );
    table.finish(0, ago(25)).unwrap();
    let mut prices = part(
        42,
        l.pick("Calculation of prices", "价格计算"),
        &[41],
        "src/price",
    );
    prices.proceed(ago(9)).unwrap();
    let field = l.pick("Field at the checkout", "结算页的输入框");
    let mut field = part(43, field, &[41], "src/checkout");
    field.proceed(ago(6)).unwrap();
    let mut give_out = part(
        44,
        l.pick("Give out coupons", "后台发券"),
        &[41],
        "src/admin",
    );
    give_out.finish(0, ago(14)).unwrap();
    let test = part(
        45,
        l.pick("Test from end to end", "端到端测试"),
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
            l.pick("Field", "页面"),
            Duty::Build,
            43,
            agent("codex", "gpt", "medium"),
            Working,
            1,
        ),
        (
            PRICES,
            l.pick("Prices", "接口"),
            Duty::Build,
            42,
            agent("claude", "sonnet", "high"),
            Working,
            0,
        ),
        (
            JUDGE,
            l.pick("Judge", "检验"),
            Duty::Review,
            42,
            agent("agy", "gemini neon", "high"),
            Working,
            2,
        ),
        (
            CHECKOUT,
            l.pick("End to end", "端到端"),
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
        let first = l.pick("Lead 1", "领队1号");
        let second = l.pick("Lead 2", "领队2号");
        members.push(lead(FIRST_LEAD, first, reported(), 20));
        members.push(lead(LEAD, second, reported(), 4));
    }
    for (n, name, duty, item, runs, state, minutes) in members {
        let role = Role::Worker {
            space: in_shop(),
            item: Some(id(item)),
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
        writing: Some(Passage::Text(l.pick("The sum", "总价").into())),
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
        let title = format!("{} {}", l.pick("Translate page", "翻译页面"), n + 1);
        let mut part = item(50 + n, &title, CELIA);
        part.owner = in_shop();
        if n < 14 {
            part.finish(0, ago(20 - n as i64)).unwrap();
        } else if n < 18 {
            part.proceed(ago(4)).unwrap();
        }
        let owns = [PathBuf::from(format!("pages/{n}"))];
        let gate = workbench.missions.last().unwrap().gate(Vec::new()).unwrap();
        part.part = Some(Part::new(id(COUPONS), Vec::new(), owns, gate).unwrap());
        workbench.items.push(part);
    }
    let mission = workbench.missions.last_mut().unwrap();
    for n in 0..4 {
        let name = l.pick(
            ["Translator", "Second translator", "Proofreader", "Glossary"][n as usize],
            ["译者", "第二译者", "校对", "术语"][n as usize],
        );
        let role = Role::Worker {
            space: in_shop(),
            item: Some(id(64 + n)),
        };
        let mut session = session(420 + n, role, name, SessionState::Working, 3);
        session.agent = agent("claude", "haiku", "low");
        workbench.sessions.push(session);
        let taken = mission.members.iter().map(|member| member.portrait);
        let taken = taken.chain(workbench.bots.iter().map(|bot| bot.portrait));
        let taken: Vec<_> = taken.collect();
        mission.members.push(Member {
            session: id(420 + n),
            duty: if n == 2 { Duty::Audit } else { Duty::Build },
            portrait: Portrait::for_new_bot(None, &taken),
            takes_over: None,
            appointment: Appointment::default(),
        });
    }
    workbench
}
