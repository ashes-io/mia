use mia_domain::*;
use mia_ui::Language;

use super::{CELIA, DOCS, IRIS, ROWAN, ago, id, space, workbench};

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

fn bot(n: u128) -> Party {
    Party::Bot(space(n))
}

/// A chain in which the user has said this.
fn chain(n: u128, words: &[(u128, &str, i64)]) -> Chain {
    let mut chain = Chain::new(id(n));
    for (to, text, minutes) in words {
        chain.user_spoke(Word {
            to: bot(*to),
            text: text.to_string(),
            at: ago(*minutes),
        });
    }
    chain
}

/// A workbench with one conversation of every kind.
pub fn exchanges(l: Language) -> Workbench {
    let release = l.pick(
        "Get 0.9 ready to go out. The decoder fix has to be in it.",
        "把 0.9 准备好发布，解码器的修复一定要进去。",
    );
    let changelog = l.pick(
        "Please leave the pull requests of the bots out of the changelog.",
        "变更日志里不要写 bot 提的 PR。",
    );
    let tidy = l.pick("Tidy up the old parser", "清理旧的解析器");
    let mut endless = chain(
        ENDLESS,
        &[(
            ROWAN,
            l.pick(
                "Agree on one name for the errors",
                "给这些错误定一个统一的名字",
            ),
            70,
        )],
    );
    let limits = Limits {
        turns: 0,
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
                l.pick("Are the API docs right?", "接口文档对吗？"),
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

    let text = l.pick(
        "Pull request 214 has a review that asks for changes. Read it and hand it to \
         whoever wrote the code.",
        "PR 214 有一条要求修改的审查意见。看一下，交给写这段代码的人。",
    );
    say(WOKEN, bot(ROWAN), bot(CELIA), Handoff, 300, Delivered, text);
    let text = l.pick(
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

    let text = l.pick("Drop everything that nobody calls.", "没人调用的都删掉。");
    say(STOPPED, bot(CELIA), worker, Job, 199, Delivered, text);
    let text = l.pick("Is `parse_v1` still in use?", "`parse_v1` 还有人用吗？");
    say(STOPPED, worker, bot(CELIA), Question, 190, Canceled, text);

    let text = l.pick(
        "Does `Decoder::finish` return an error for an empty stream?",
        "空的流，`Decoder::finish` 会返回错误吗？",
    );
    say(LOST, bot(DOCS), bot(CELIA), Question, 95, Unconfirmed, text);

    let text = l.pick("How about `ReadError`?", "叫 `ReadError` 怎么样？");
    let question = say(
        ENDLESS,
        bot(ROWAN),
        bot(CELIA),
        Question,
        40,
        Delivered,
        text,
    );
    let text = l.pick(
        "I would rather say `StreamError`, because writers use it too.",
        "我更想叫 `StreamError`，因为写入端也在用。",
    );
    let answer = reply(question);
    say(ENDLESS, bot(CELIA), bot(ROWAN), answer, 35, Delivered, text);
    let text = l.pick("Are you sure?", "你确定吗？");
    say(ENDLESS, bot(ROWAN), bot(CELIA), Question, 25, Waiting, text);

    let text = l.pick(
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
    let text = l.pick(
        "Only `fix/decoder`. It is reviewed, and its tests pass. The settings page can wait.",
        "只有 `fix/decoder`。已经审过，测试也过了。设置页面可以下次再说。",
    );
    let answer = reply(question);
    say(RELEASE, bot(CELIA), bot(IRIS), answer, 38, Delivered, text);
    let text = l.pick(
        "Merge `fix/decoder` into `main`, run all tests on it and tell me what they say.",
        "把 `fix/decoder` 合并到 `main`，在上面跑一遍所有测试，告诉我结果。",
    );
    say(RELEASE, bot(CELIA), worker, Job, 30, Delivered, text);
    let text = l.pick(
        "Merged, and all tests pass:\n\n- 214 in the workspace, 14 of them for the decoder\n- \
         The slowest takes **0.8 s**\n\n```\ntest result: ok. 214 passed; 0 failed\n```",
        "合并好了，测试全部通过：\n\n- 工作区共 214 个，其中解码器 14 个\n- 最慢的一个用了 \
         **0.8 秒**\n\n```\ntest result: ok. 214 passed; 0 failed\n```",
    );
    let done = Report(Verdict::Succeeded);
    say(RELEASE, worker, bot(CELIA), done, 14, Delivered, text);
    let text = l.pick(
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
