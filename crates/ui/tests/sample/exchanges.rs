use mia_domain::*;
use mia_ui::Language;

use super::{CELIA, DOCS, Either as _, IRIS, ROWAN, ago, id, session, space, workbench};

/// Four take part, and one message is not read yet.
pub const RELEASE: u128 = 301;
/// Two bots have come to a limit.
pub const ENDLESS: u128 = 302;
/// Nobody knows whether a message has arrived.
pub const LOST: u128 = 303;
/// The user has stopped it.
pub const STOPPED: u128 = 304;
/// An automation began it, and a question in it is still open.
pub const WOKEN: u128 = 305;
/// In a mission, others judge the work of a member.
pub const JUDGED: u128 = 306;

fn bot(n: u128) -> Party {
    Party::Bot(space(n))
}

/// A chain in which the user has said this.
fn chain(n: u128, words: &[(u128, &str, i64)]) -> Chain {
    let mut chain = Chain::new(id(n));
    for (to, text, minutes) in words {
        chain.user_spoke(Word {
            to: bot(*to),
            words: (*text).into(),
            at: ago(*minutes),
        });
    }
    chain
}

/// A workbench with one conversation of every kind.
pub fn exchanges(l: Language) -> Workbench {
    let release = l.either(
        "Get 0.9 ready to go out. The decoder fix has to be in it.",
        "把 0.9 准备好发布，解码器的修复一定要进去。",
    );
    let changelog = l.either(
        "Please leave the pull requests of the bots out of the changelog.",
        "变更日志里不要写 bot 提的 PR。",
    );
    let tidy = l.either("Tidy up the old parser", "清理旧的解析器");
    let mut endless = chain(
        ENDLESS,
        &[(
            ROWAN,
            l.either(
                "Agree on one name for the errors",
                "给这些错误定一个统一的名字",
            ),
            70,
        )],
    );
    let limits = Limits {
        turns: Some(0),
        ..Limits::default()
    };
    endless.begin_turn(0, &limits, ago(25));
    let mut stopped = chain(STOPPED, &[(CELIA, tidy, 200)]);
    stopped.stop();
    let chains = vec![
        chain(RELEASE, &[(IRIS, release, 42), (IRIS, changelog, 9)]),
        endless,
        chain(
            LOST,
            &[(
                DOCS,
                l.either("Are the API docs right?", "接口文档对吗？"),
                100,
            )],
        ),
        stopped,
        chain(WOKEN, &[]),
    ];

    let mut messages = Vec::new();
    let mut say = |chain: u128, from, to, kind, minutes, delivery, text: &str| {
        let message = MessageId(300 + messages.len() as u64);
        messages.push(Message {
            id: message,
            chain: id(chain),
            hop: 1,
            from,
            to,
            kind,
            text: text.into(),
            item: None,
            sent_at: ago(minutes),
            delivery,
        });
        message
    };
    use Delivery::{Canceled, Delivered, Unconfirmed, Waiting};
    use Kind::{Handoff, Job, Note, Question, Report};
    let reply = |to| Kind::Reply {
        to,
        automatic: false,
    };
    let worker = Party::Worker(id(12));

    let text = l.either(
        "Pull request 214 has a review that asks for changes. Read it and hand it to \
         whoever wrote the code.",
        "PR 214 有一条要求修改的审查意见。看一下，交给写这段代码的人。",
    );
    say(WOKEN, bot(ROWAN), bot(CELIA), Handoff, 300, Delivered, text);
    let text = l.either(
        "Which of the two error types do you want to keep?",
        "这两个错误类型，你想留下哪一个？",
    );
    say(
        WOKEN,
        bot(CELIA),
        bot(ROWAN),
        Question,
        290,
        Delivered,
        text,
    );

    let text = l.either("Drop everything that nobody calls.", "没人调用的都删掉。");
    say(STOPPED, bot(CELIA), worker, Job, 199, Delivered, text);
    let text = l.either("Is `parse_v1` still in use?", "`parse_v1` 还有人用吗？");
    say(STOPPED, worker, bot(CELIA), Question, 190, Canceled, text);

    let text = l.either(
        "Does `Decoder::finish` return an error for an empty stream?",
        "空的流，`Decoder::finish` 会返回错误吗？",
    );
    say(LOST, bot(DOCS), bot(CELIA), Question, 95, Unconfirmed, text);

    let text = l.either("How about `ReadError`?", "叫 `ReadError` 怎么样？");
    let question = say(
        ENDLESS,
        bot(ROWAN),
        bot(CELIA),
        Question,
        40,
        Delivered,
        text,
    );
    let text = l.either(
        "I would rather say `StreamError`, because writers use it too.",
        "我更想叫 `StreamError`，因为写入端也在用。",
    );
    let answer = reply(question);
    say(ENDLESS, bot(CELIA), bot(ROWAN), answer, 35, Delivered, text);
    let text = l.either("Are you sure?", "你确定吗？");
    say(ENDLESS, bot(ROWAN), bot(CELIA), Question, 25, Waiting, text);

    let text = l.either(
        "Which of your branches should go into 0.9?",
        "你的哪些分支要进 0.9？",
    );
    let question = say(
        RELEASE,
        bot(IRIS),
        bot(CELIA),
        Question,
        40,
        Delivered,
        text,
    );
    let text = l.either(
        "Only `fix/decoder`. It is reviewed, and its tests pass. The settings page can wait.",
        "只有 `fix/decoder`。已经审过，测试也过了。设置页面可以下次再说。",
    );
    let answer = reply(question);
    say(RELEASE, bot(CELIA), bot(IRIS), answer, 38, Delivered, text);
    let text = l.either(
        "Merge `fix/decoder` into `main`, run all tests on it and tell me what they say.",
        "把 `fix/decoder` 合并到 `main`，在上面跑一遍所有测试，告诉我结果。",
    );
    say(RELEASE, bot(CELIA), worker, Job, 30, Delivered, text);
    let text = l.either(
        "Merged, and all tests pass:\n\n- 214 in the workspace, 14 of them for the decoder\n- \
         The slowest takes **0.8 s**\n\n```\ntest result: ok. 214 passed; 0 failed\n```",
        "合并好了，测试全部通过：\n\n- 工作区共 214 个，其中解码器 14 个\n- 最慢的一个用了 \
         **0.8 秒**\n\n```\ntest result: ok. 214 passed; 0 failed\n```",
    );
    let done = Report(Verdict::Succeeded);
    say(RELEASE, worker, bot(CELIA), done, 14, Delivered, text);
    let text = l.either(
        "The docs of 0.9 can go online on Thursday.",
        "0.9 的文档可以在周四上线。",
    );
    say(RELEASE, bot(IRIS), bot(DOCS), Note, 5, Waiting, text);

    let mut workbench = workbench(l);
    // Its job is over once it has reported.
    let reported = workbench.sessions.iter_mut().find(|it| it.id == id(12));
    reported.expect("the worker is there").verdict = Some(Verdict::Succeeded);
    Workbench {
        chains: chains.into(),
        messages: messages.into(),
        ..workbench
    }
}

/// A workbench in which the work of a member was sent back once before it was joined.
pub fn judged(l: Language) -> Workbench {
    let goal = l.either("Make the decoder twice as fast", "让解码器快一倍");
    let role = Role::Worker {
        space: space(CELIA),
        item: None,
        parent: None,
    };
    let review = session(40, role, "review", SessionState::Idle(None), 20);
    let (lead, builder, judge) = (bot(CELIA), Party::Worker(id(12)), Party::Worker(review.id));
    let fault = l.either(
        "I ran the tests and a stream of 3 GB.\n\nThis is wrong:\n\n- `src/table.rs:41`: the last \
         block is lost if it is shorter than the table.",
        "跑了全部测试，并解码了一个3GB的流。\n\n有误：\n\n- `src/table.rs:41`：最后一块短于表长时会丢失。",
    );
    let said = [
        (
            lead,
            builder,
            Kind::Job,
            l.either(
                "Look the lengths up in a table in place of counting bits.",
                "用查表代替逐位计算长度。",
            ),
        ),
        (
            builder,
            lead,
            Kind::HandedIn,
            l.either(
                "The table is in, and all tests pass.",
                "查表已完成，测试全部通过。",
            ),
        ),
        (judge, lead, Kind::Judgement { passed: false }, fault),
        (
            lead,
            builder,
            Kind::SentBack,
            l.either(
                "- `src/table.rs:41`: the last block is lost if it is shorter than the table.",
                "- `src/table.rs:41`：最后一块短于表长时会丢失。",
            ),
        ),
        (
            builder,
            lead,
            Kind::HandedIn,
            l.either(
                "Short blocks are padded now. A test covers it.",
                "短块现已补齐，并新增一个测试。",
            ),
        ),
        (
            judge,
            lead,
            Kind::Judgement { passed: true },
            l.either(
                "The stream comes out whole, and twice as fast as before.",
                "流完整解出，速度为原先的两倍。",
            ),
        ),
        (
            builder,
            lead,
            Kind::Joined,
            l.either(
                "#12 is done, and its work is on the branch of the mission.",
                "#12已完成，成果已在任务分支上。",
            ),
        ),
    ];
    let messages = (0..).zip(said).map(|(n, (from, to, kind, text))| Message {
        id: MessageId(400 + n),
        chain: id(JUDGED),
        hop: 1,
        from,
        to,
        kind,
        text: text.into(),
        item: Some(id(12)),
        sent_at: ago(90 - 12 * n as i64),
        delivery: Delivery::Delivered,
    });
    let mut workbench = workbench(l);
    workbench.sessions.push(review);
    let worktree = Worktree {
        repository: "/work/shop-web/.git".into(),
        path: "/data/worktrees/shop-web/decoder".into(),
        folder: "/data/worktrees/shop-web/decoder".into(),
        branch: "mia/decoder".into(),
        start: CommitId("0199abc".into()),
        target: Some("main".into()),
        left_out: 0,
    };
    let terms = Terms {
        goal: id(12),
        formation: Formation::Swarm,
        limits: MissionLimits::default(),
        duties: Vec::new(),
        team: None,
        brief: None,
        script: None,
        args: Default::default(),
        permission: None,
    };
    let mut mission = Mission::new(
        id(90),
        space(CELIA),
        id(100 + CELIA),
        terms,
        worktree,
        ago(95),
    );
    let mut taken: Vec<_> = workbench.bots.iter().map(|bot| bot.portrait).collect();
    for (session, duty) in [(id(12), Duty::Build), (id(40), Duty::Review)] {
        let portrait = Portrait::for_new_bot(None, &taken);
        taken.push(portrait);
        mission.members.push(Member {
            session,
            duty,
            portrait,
            takes_over: None,
            appointment: Appointment::default(),
        });
    }
    workbench.missions.push(mission);
    Workbench {
        chains: vec![chain(JUDGED, &[(CELIA, goal, 95)])].into(),
        messages: messages.collect::<Vec<_>>().into(),
        ..workbench
    }
}
