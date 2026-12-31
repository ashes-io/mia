//! A workbench in full swing, for tests and pictures.

mod automations;
mod backstage;
#[allow(dead_code, reason = "each test program uses a part of this")]
mod browser;
mod cast;
pub mod changes;
mod exchanges;
mod missions;
mod pictures;
mod talks;
mod words;

use std::{path::PathBuf, sync::Arc};

use jiff::{SignedDuration, Timestamp};
use mia_domain::*;
use mia_ui::Language;
use serde_json::{Value, json};
use uuid::Uuid;

pub use self::{
    automations::*, backstage::*, browser::*, cast::*, exchanges::*, missions::*, pictures::*,
    talks::*, words::Either,
};

pub fn id<T: From<Uuid>>(n: u128) -> T {
    Uuid::from_u128(n).into()
}

/// Where a bot is as long as nobody has given it a project.
pub fn space(bot: u128) -> Space {
    Space::without_project(id(bot))
}

pub fn ago(minutes: i64) -> Timestamp {
    Timestamp::now() - SignedDuration::from_mins(minutes)
}

/// Panes beside each other, in each of which these sessions lie below each other, as the window
/// remembers them. The first session is where the user is.
pub fn panes(columns: &[&[u128]]) -> Value {
    let split = |axis: &str, parts: Vec<Value>| match &parts[..] {
        [part] => part.clone(),
        _ => {
            let share = 1. / parts.len() as f32;
            let parts = parts
                .iter()
                .map(|node| json!({ "share": share, "node": node }));
            json!({ "Split": { "axis": axis, "parts": parts.collect::<Vec<_>>() } })
        }
    };
    let mut count = 0;
    let mut pane = |session: &u128| {
        count += 1;
        json!({ "Pane": { "id": count - 1, "shows": Uuid::from_u128(*session) } })
    };
    let mut column = |sessions: &&[u128]| {
        let panes = sessions.iter().map(&mut pane).collect();
        split("Vertical", panes)
    };
    let columns = columns.iter().map(&mut column).collect();
    let root = split("Horizontal", columns);
    json!({ "root": root, "recent": (0..count).collect::<Vec<_>>() })
}

/// One pane with a mission in it.
pub fn mission_pane(mission: u128) -> Value {
    let shows = json!({ "mission": Uuid::from_u128(mission) });
    json!({ "root": { "Pane": { "id": 0, "shows": shows } }, "recent": [0] })
}

pub const CELIA: u128 = 1;
pub const ROWAN: u128 = 2;
pub const IRIS: u128 = 3;
pub const DOCS: u128 = 4;
pub const OTTO: u128 = 5;

pub fn agent(agent: &str, model: &str, effort: &str) -> AgentChoice {
    AgentChoice {
        agent: AgentId(agent.into()),
        selection: Selection {
            model: Some(model.into()),
            options: [("effort".into(), OptionValue::Text(effort.into()))].into(),
        },
    }
}

pub fn session(n: u128, role: Role, title: &str, state: SessionState, minutes: i64) -> Session {
    let agent = agent("claude", "opus", "high");
    Session {
        title: title.into(),
        project: Some(id(1)),
        state,
        ..Session::new(id(n), role, agent, ago(minutes))
    }
}

/// Takes a bot into a project, where its Home has been in this state for some minutes.
pub fn joins(workbench: &mut Workbench, bot: u128, project: u128, state: SessionState) {
    let role = Role::Home(Space::in_project(id(bot), id(project)));
    let home = session(1000 + 10 * bot + project, role, "", state, 3);
    workbench.sessions.push(Session {
        project: Some(id(project)),
        ..home
    });
}

pub fn worker(bot: u128, item: u128) -> Role {
    Role::Worker {
        space: space(bot),
        item: Some(id(item)),
        parent: None,
    }
}

pub fn item(n: u128, title: &str, owner: u128) -> Item {
    Item::new(
        id(n),
        n as u32,
        title.into(),
        String::new(),
        space(owner),
        ago(3000),
    )
}

pub fn decision(question: &str, answers: &[&str]) -> Decision {
    let answer = |(nth, text): (usize, &&str)| Answer {
        text: text.to_string(),
        recommended: nth == 0,
        ..Answer::default()
    };
    Decision {
        question: question.into(),
        answers: answers.iter().enumerate().map(answer).collect(),
        ..Decision::default()
    }
}

pub fn workbench(l: Language) -> Workbench {
    let mut bots = Vec::<Bot>::new();
    for (n, name, position, job) in [
        (
            CELIA,
            l.either("Celia", "阿青"),
            l.either("Engineer", "工程师"),
            l.either("Builds features and fixes bugs", "实现功能、修复问题"),
        ),
        (
            ROWAN,
            l.either("Rowan", "老白"),
            l.either("Reviewer", "审查员"),
            l.either("Reviews every pull request", "审查全部 pull request"),
        ),
        (
            IRIS,
            l.either("Iris", "小雨"),
            l.either("Release manager", "发布经理"),
            l.either("Prepares releases", "准备版本发布"),
        ),
        (
            DOCS,
            l.either("Docs", "文档员"),
            "",
            l.either("Keeps the documentation right", "保持文档准确"),
        ),
        (
            OTTO,
            l.either("Otto", "阿木"),
            l.either("Engineer", "工程师"),
            l.either("Tidies up old code", "清理旧代码"),
        ),
    ] {
        let portraits: Vec<_> = bots.iter().map(|bot| bot.portrait).collect();
        bots.push(Bot {
            id: id(n),
            name: name.into(),
            position: position.into(),
            job: job.into(),
            portrait: Portrait::for_new_bot(None, &portraits),
            agent: agent("claude", "opus", "high"),
            mode: None,
            permission: PermissionMode::Ask,
            paused: n == OTTO,
            paused_in: Default::default(),
            browser: true,
            template: None,
        });
    }

    let mut merge = item(
        12,
        l.either("Fix the stream decoder", "修复流式解码器"),
        CELIA,
    );
    merge.done_means = l
        .either(
            "Characters split between two chunks arrive whole, and a test shows it.",
            "被切在两个分片里的字符能完整到达，并且有测试证明。",
        )
        .into();
    let question = l.either(
        "All tests pass. Merge into main now?",
        "测试都过了，现在合并到 main 吗？",
    );
    let answers = [
        l.either("Merge", "合并"),
        l.either("Show diff", "先看改动"),
        l.either("Not yet", "再等等"),
    ];
    merge.ask(decision(question, &answers), ago(12)).unwrap();
    let working = |n, title, owner, minutes| {
        let mut item = item(n, title, owner);
        item.proceed(ago(minutes)).unwrap();
        item
    };
    let waiting = |n, title, owner, on: &str, minutes| {
        let mut item = item(n, title, owner);
        item.wait(on.into(), ago(minutes)).unwrap();
        item
    };
    let done = |n, title, owner, minutes| {
        let mut item = item(n, title, owner);
        item.finish(0, ago(minutes)).unwrap();
        item
    };
    let emoji = l.either("Test four-byte emoji", "补四字节表情的测试");
    let review = l.either("Review pull request 214", "检查 PR 214");
    let errors = l.either("Sort out the error types", "整理错误类型");
    let items = vec![
        done(9, l.either("Speed up the start", "让启动更快"), CELIA, 95),
        done(10, l.either("Release 0.8", "发版 0.8"), IRIS, 60 * 26),
        done(
            11,
            l.either("Explain the new options", "说明新的选项"),
            DOCS,
            60 * 50,
        ),
        merge,
        working(13, emoji, CELIA, 4),
        working(14, review, ROWAN, 6),
        working(15, errors, CELIA, 21),
        waiting(
            16,
            l.either("Release 0.9", "发版 0.9"),
            IRIS,
            l.either("CI", "CI 完成"),
            60,
        ),
        waiting(
            17,
            l.either("Update the API docs", "更新接口文档"),
            DOCS,
            l.either("the usage limit, until 9:50", "用量在 9:50 恢复"),
            20,
        ),
        item(
            18,
            l.either("Split up the settings page", "拆分设置页面"),
            CELIA,
        ),
    ];

    use SessionState::*;
    let turn_done = || Idle(Some(Outcome::Completed));
    let mut sessions: Vec<_> = [CELIA, ROWAN, IRIS, DOCS, OTTO]
        .into_iter()
        .map(|bot| session(100 + bot, Role::Home(space(bot)), "", turn_done(), 30))
        .collect();
    sessions.extend([
        session(12, worker(CELIA, 12), merge_title(l), turn_done(), 12),
        session(13, worker(CELIA, 13), emoji, Working, 4),
        session(14, worker(ROWAN, 14), review, Working, 6),
        session(
            15,
            worker(CELIA, 15),
            l.either("Name the errors of the reader", "给读取端的错误命名"),
            Working,
            9,
        ),
        session(
            151,
            worker(CELIA, 15),
            l.either("Name the errors of the writer", "给写入端的错误命名"),
            Unknown,
            2,
        ),
        session(
            17,
            worker(DOCS, 17),
            l.either("Update the API docs", "更新接口文档"),
            Asking(Dialog::Approval),
            3,
        ),
        session(
            20,
            Role::Direct,
            l.either("Try out the new parser", "试试新的解析器"),
            turn_done(),
            200,
        ),
    ]);
    sessions.last_mut().unwrap().mode = Mode::Terminal;

    let mail = Message {
        id: MessageId(1),
        chain: id(1),
        hop: 1,
        from: Party::Bot(space(CELIA)),
        to: Party::Worker(id(13)),
        kind: Kind::Note,
        text: "The decoder keeps the tail now.".into(),
        item: Some(id(13)),
        sent_at: ago(1),
        delivery: Delivery::Waiting,
    };
    Workbench {
        projects: vec![
            Project {
                id: id(1),
                name: "shop-web".into(),
                path: "/work/shop-web".into(),
                trusted: true,
                lasting_logins: false,
                leftovers: Default::default(),
            },
            Project {
                id: id(2),
                name: "stream-kit".into(),
                path: "/work/stream-kit".into(),
                trusted: false,
                lasting_logins: false,
                leftovers: Default::default(),
            },
        ],
        bots,
        sessions,
        items,
        messages: [vec![mail], messages(l)].concat().into(),
        ..Default::default()
    }
}

/// The same, but two bots have come to a limit, one of their messages may not have arrived, and
/// mia has ended while two workers were at work.
pub fn stuck(l: Language) -> Workbench {
    let mut workbench = workbench(l);
    let message = |n: u64, chain, from, to, text: &str, delivery| Message {
        id: MessageId(n),
        chain: id(chain),
        hop: n as u32,
        from: Party::Bot(space(from)),
        to: Party::Bot(space(to)),
        kind: Kind::Question,
        text: text.into(),
        item: None,
        sent_at: ago(30 - n as i64),
        delivery,
    };
    let release = l.either(
        "Which of the three open branches goes into the release?",
        "三个还没合并的分支，哪一个进这次发布？",
    );
    let again = l.either("Are you sure?", "你确定吗？");
    for message in [
        message(11, 3, CELIA, ROWAN, release, Delivery::Unconfirmed),
        message(12, 2, IRIS, CELIA, again, Delivery::Waiting),
    ] {
        workbench.messages.push(message);
    }
    let mut chain = Chain::new(id(2));
    let limits = Limits {
        turns: Some(0),
        ..Limits::default()
    };
    chain.begin_turn(0, &limits, ago(9));
    workbench.chains = vec![chain].into();
    for session in &mut workbench.sessions {
        if [id(13), id(14)].contains(&session.id) {
            session.state = SessionState::Stopped { interrupted: true };
        }
    }
    workbench
}

/// The same, but one mission has used up its turns, in another one nobody goes on, and in the last
/// one git does not know in whose name to commit.
pub fn halted(l: Language) -> Workbench {
    let mut workbench = workbench(l);
    let mission = |bot, item, minutes| {
        let worktree = Worktree {
            repository: "/work/shop-web/.git".into(),
            path: "/data/worktrees/shop-web/mission".into(),
            folder: "/data/worktrees/shop-web/mission".into(),
            branch: "mia/mission".into(),
            start: CommitId("0199abc".into()),
            target: Some("main".into()),
            left_out: 0,
        };
        let terms = Terms {
            goal: id(item),
            formation: Formation::Orchestrator,
            limits: MissionLimits::default(),
            duties: Vec::new(),
            team: None,
            brief: None,
            script: None,
            args: Default::default(),
            permission: None,
        };
        Mission::new(
            id(item),
            space(bot),
            id(100 + bot),
            terms,
            worktree,
            ago(minutes),
        )
    };
    let mut errors = mission(CELIA, 15, 90);
    errors.terms.limits.turns = Some(0);
    errors.begin_turn(ago(8));
    let mut release = mission(IRIS, 16, 60);
    for _ in 0..2 {
        release.fall_silent(ago(5));
    }
    let mut review = mission(ROWAN, 14, 40);
    review.meet(Hurdle::NoAuthor, ago(3));
    workbench.missions = vec![errors, release, review];
    workbench
}

/// The same, but a bot has proposed a mission.
pub fn proposed(l: Language) -> Workbench {
    let mut workbench = halted(l);
    let Mission {
        id, space, terms, ..
    } = workbench.missions.swap_remove(0);
    workbench.missions.clear();
    workbench.proposals.push(Proposal {
        id,
        space,
        session: workbench.home(space).expect("the bot has a home").id,
        terms,
        hurdle: Some(Hurdle::NoAuthor),
        since: ago(3),
    });
    workbench
}

/// The same, but the agents need the user for three things in the browser.
pub fn browsing(l: Language) -> Workbench {
    let mut workbench = workbench(l);
    let printer = Permit::Host {
        host: "printer.local".into(),
    };
    let photo = Permit::Upload {
        files: vec!["/home/you/shop-web/shots/cart.png".into()],
        to: "forms.example.com".into(),
    };
    let sign_in = l.either(
        "Please sign in to the shop's test account.",
        "请登录一下商店的测试账号。",
    );
    let login = Wish::Page {
        page: PageId(3),
        reason: Some(sign_in.into()),
    };
    for (session, wish, minutes) in [
        (13, login, 2),
        (14, Wish::Permit(printer), 6),
        (14, Wish::Permit(photo), 5),
    ] {
        let mut sessions = workbench.sessions.iter_mut();
        let session = sessions.find(|it| it.id == id(session)).unwrap();
        session.page_requests.ask(wish, ago(minutes));
    }
    workbench
}

/// What two deleted workers have left in a project.
pub fn leftovers() -> Vec<Arc<Leftover>> {
    let commit = |subject: &str| Commit {
        id: CommitId("4e1d".repeat(10)),
        subject: subject.into(),
    };
    let cart = Loss {
        files: vec!["src/cart.ts".into(), "src/cart.test.ts".into()],
        ..Loss::default()
    };
    let search = Loss {
        files: vec!["README.md".into()],
        commits: vec![
            commit("Keep the index in memory"),
            commit("Index all names"),
        ],
        repositories: vec!["vendor/search".into()],
        ..Loss::default()
    };
    let left = [
        ("fix-the-cart-00a1f3", cart),
        ("try-a-faster-search-07c2b9", search),
    ];
    let left = left.map(|(name, loss)| {
        let path = PathBuf::from("/data/worktrees/shop-web").join(name);
        let worktree = Worktree {
            repository: "/work/shop-web/.git".into(),
            folder: path.clone(),
            path,
            branch: format!("mia/{name}"),
            start: CommitId("0c21".repeat(10)),
            target: None,
            left_out: 0,
        };
        Arc::new(Leftover { worktree, loss })
    });
    left.into()
}

fn merge_title(l: Language) -> &'static str {
    l.either("Fix the stream decoder", "修复流式解码器")
}
