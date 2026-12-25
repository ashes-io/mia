//! What is said in the sessions of the sample.

use std::{sync::Arc, time::Duration};

use jiff::{SignedDuration, Timestamp};
use mia_domain::*;
use mia_terminal::{Palette, Size, Terminal};
use mia_ui::Language;

use super::{Either as _, Talk, ago, id, space};

/// Puts entries together, some seconds after each other.
pub struct Script {
    at: Timestamp,
    events: Vec<Event>,
}

impl Script {
    pub fn since(minutes: i64) -> Self {
        Self {
            at: ago(minutes),
            events: Vec::new(),
        }
    }

    pub fn after(mut self, seconds: i64, entry: Entry) -> Self {
        self.at += SignedDuration::from_secs(seconds);
        self.events.push(Event::new(self.at, entry));
        self
    }

    pub fn now(self, live: Live) -> Talk {
        Talk {
            events: self.events,
            live,
            terminal: None,
        }
    }

    pub fn over(self) -> Talk {
        self.now(Live::default())
    }
}

pub fn user(text: &str) -> Entry {
    Entry::User(text.into())
}

pub fn says(text: &str) -> Entry {
    Entry::Passage(Passage::Text(text.into()))
}

pub fn thinks(text: &str) -> Entry {
    Entry::Passage(Passage::Reasoning(text.into()))
}

pub fn call(id: &str, kind: ToolKind, title: &str, input: &str) -> ToolCall {
    ToolCall {
        id: id.into(),
        kind,
        title: title.into(),
        input: input.into(),
        changes: Vec::new(),
    }
}

pub fn tool(call: ToolCall, end: ToolEnd, output: &str) -> Entry {
    Entry::Tool {
        call,
        end,
        output: output.into(),
    }
}

pub fn done(input: u64, output: u64) -> Entry {
    Entry::Ended {
        outcome: Outcome::Completed,
        usage: Some(Usage {
            input,
            cached: 0,
            output,
        }),
    }
}

fn read(id: &str, path: &str) -> Entry {
    let call = call(id, ToolKind::Read, path, &format!("file_path: {path}"));
    tool(
        call,
        ToolEnd::Succeeded,
        "use std::io;\n\npub struct Decoder;\n",
    )
}

fn run(id: &str, command: &str, end: ToolEnd, output: &str) -> Entry {
    let input = format!("command: {command}\ndescription: Run the tests");
    tool(call(id, ToolKind::Run, command, &input), end, output)
}

/// A change to the decoder, as an agent makes it.
pub fn edit(id: &str) -> ToolCall {
    let same = |text: &str| Line::Same(text.into());
    let lines = vec![
        same("    fn feed(&mut self, chunk: &[u8]) -> String {"),
        Line::Removed("        String::from_utf8_lossy(chunk).into_owned()".into()),
        Line::Added("        self.tail.extend_from_slice(chunk);".into()),
        Line::Added("        let whole = whole_characters(&self.tail);".into()),
        Line::Added("        let text = self.tail.drain(..whole).collect();".into()),
        Line::Added("        String::from_utf8(text).unwrap_or_default()".into()),
        same("    }"),
    ];
    ToolCall {
        changes: vec![FileChange {
            path: "src/stream/decoder.rs".into(),
            kind: ChangeKind::Edited,
            hunks: vec![Hunk {
                start: Some((41, 41)),
                lines,
            }],
        }],
        ..call(id, ToolKind::Edit, "src/stream/decoder.rs", "")
    }
}

const FAILED_TEST: &str = "running 14 tests\n\
    test stream::ascii_arrives_whole ... ok\n\
    test stream::empty_chunks_are_skipped ... ok\n\
    test stream::split_characters_arrive_whole ... FAILED\n\
    \n\
    failures:\n\
    \n\
    ---- stream::split_characters_arrive_whole ----\n\
    assertion `left == right` failed\n\
    \x20 left: \"caf\u{fffd}\u{fffd}\"\n\
    \x20right: \"café\"\n\
    \n\
    test result: FAILED. 13 passed; 1 failed; finished in 0.04s\n";

const PASSED_TEST: &str = "running 14 tests\n\
    test result: ok. 14 passed; 0 failed; finished in 0.04s\n";

/// A piece of work from the first word to the answer.
pub fn decoder(l: Language) -> Talk {
    let answer = l.either(
        "The decoder now keeps the bytes of an unfinished character and joins them with the \
         next chunk.\n\n\
         ## What was wrong\n\n\
         Each chunk was decoded *by itself*. When the network cut a character in two, both halves \
         were replaced by `U+FFFD`:\n\n\
         | Chunk | Bytes | Before | Now |\n\
         | --- | --- | --- | --- |\n\
         | first | `63 61 66 c3` | `caf\u{fffd}` | `caf` |\n\
         | second | `a9` | `\u{fffd}` | `é` |\n\n\
         ## What I changed\n\n\
         1. `Decoder` has a `tail` for the bytes that are left over.\n\
         2. `feed` returns only whole characters.\n\
         3. `finish` reports a stream that ends in the middle of one.\n\n\
         ```rust\n\
         /// How many bytes at the start of `tail` are whole characters.\n\
         fn whole_characters(tail: &[u8]) -> usize {\n    \
             match std::str::from_utf8(tail) {\n        \
                 Ok(text) => text.len(),\n        \
                 Err(error) => error.valid_up_to(),\n    \
             }\n\
         }\n\
         ```\n\n\
         > Four-byte emoji are covered by the same code, but no test shows it yet.\n\n\
         The rules are in [RFC 3629](https://www.rfc-editor.org/rfc/rfc3629). \
         **All 14 tests pass.**",
        "解码器现在会留住没收完的字符，等下一个分片到了再拼起来。\n\n\
         ## 问题在哪里\n\n\
         原来每个分片都*单独*解码。网络把一个字符切成两半时，两半都变成了 `U+FFFD`：\n\n\
         | 分片 | 字节 | 之前 | 现在 |\n\
         | --- | --- | --- | --- |\n\
         | 第一个 | `63 61 66 c3` | `caf\u{fffd}` | `caf` |\n\
         | 第二个 | `a9` | `\u{fffd}` | `é` |\n\n\
         ## 改了什么\n\n\
         1. `Decoder` 多了一个 `tail`，存放剩下的字节。\n\
         2. `feed` 只返回完整的字符。\n\
         3. `finish` 会报告在字符中间结束的流。\n\n\
         ```rust\n\
         /// `tail` 开头有多少字节是完整的字符。\n\
         fn whole_characters(tail: &[u8]) -> usize {\n    \
             match std::str::from_utf8(tail) {\n        \
                 Ok(text) => text.len(),\n        \
                 Err(error) => error.valid_up_to(),\n    \
             }\n\
         }\n\
         ```\n\n\
         > 四字节的 emoji 走的是同一段代码，但还没有测试证明。\n\n\
         规则见 [RFC 3629](https://www.rfc-editor.org/rfc/rfc3629)。**14 个测试全部通过。**",
    );
    Script::since(20)
        .after(
            0,
            user(l.either(
                "Characters like é turn into question marks when a chunk ends in the middle of \
                 them. Please fix that in the stream decoder.",
                "分片正好切在字符中间时，é 这样的字会变成问号。请修一下流式解码器。",
            )),
        )
        .after(
            4,
            thinks(l.either(
                "**Looking for where chunks are decoded**\n\nProbably `from_utf8_lossy` on every \
                 chunk. I will read the decoder and its tests first.",
                "**先找分片是在哪里解码的**\n\n多半是对每个分片直接用了 `from_utf8_lossy`。\
                 先看解码器和它的测试。",
            )),
        )
        .after(2, read("1", "src/stream/decoder.rs"))
        .after(1, read("2", "src/stream/mod.rs"))
        .after(1, read("3", "tests/stream.rs"))
        .after(
            9,
            says(l.either(
                "Every chunk is decoded by itself, so a character that is cut in two is lost. I \
                 will add a test that shows it, and then keep the rest of a chunk for the next one.",
                "每个分片都是单独解码的，所以被切成两半的字符就丢了。我先加一个能重现问题的测试，\
                 再把分片剩下的字节留给下一个。",
            )),
        )
        .after(12, run("4", "cargo test stream", ToolEnd::Failed, FAILED_TEST))
        .after(20, tool(edit("5"), ToolEnd::Succeeded, ""))
        .after(14, run("6", "cargo test stream", ToolEnd::Succeeded, PASSED_TEST))
        .after(8, says(answer))
        .after(1, done(18_200, 2_940))
        .over()
}

/// An agent in the middle of its work.
pub fn emoji(l: Language) -> Talk {
    let steps = [
        (StepState::Done, "Read the decoder", "读懂解码器"),
        (StepState::Done, "Look for a test", "找现有的测试"),
        (StepState::Now, "Cut at every place", "在每个位置切开"),
        (StepState::Ahead, "Mend what drops", "修好丢掉的字"),
        (StepState::Ahead, "Report", "报告"),
    ];
    let steps = steps.map(|(state, english, chinese)| Step {
        text: l.either(english, chinese).into(),
        state,
    });
    let live = Live {
        steps: steps.into(),
        writing: None,
        running: vec![Running {
            call: call(
                "9",
                ToolKind::Run,
                "cargo test --test emoji",
                "command: cargo test --test emoji\ndescription: Run the new test",
            ),
            output: "   Compiling stream-kit v0.9.0\n    Finished in 3.1s\nrunning 3 tests\n"
                .into(),
        }],
        ..Live::default()
    };
    Script::since(5)
        .after(0, Entry::Messages(vec![MessageId(2)]))
        .after(3, read("1", "src/stream/decoder.rs"))
        .after(1, read("2", "tests/stream.rs"))
        .after(2, run("3", "rg -n emoji tests", ToolEnd::Succeeded, ""))
        .after(
            6,
            says(l.either(
                "There is no test with characters of four bytes yet. I will cut 👩‍🚀 at every \
                 possible place, and expect the same text each time.",
                "还没有四字节字符的测试。我会在每个可能的位置把 👩‍🚀 切开，每次都应该得到同样的文字。",
            )),
        )
        .after(
            9,
            thinks(l.either(
                "The astronaut is three characters joined together, eleven bytes in all.",
                "宇航员这个 emoji 由三个字符拼成，一共十一个字节。",
            )),
        )
        .now(live)
}

/// An agent that wants to do something it may not do by itself.
pub fn publish(l: Language) -> Talk {
    let command = "npm publish --access public ./docs/api";
    let approval = |id: &str, effect, scope: Option<&str>| Approval {
        id: id.into(),
        effect,
        scope: scope.map(Into::into),
    };
    let inquiry = Inquiry {
        id: InquiryId("publish".into()),
        subject: Subject::Tool {
            call: call("7", ToolKind::Run, command, &format!("command: {command}")),
            reason: Some(
                l.either(
                    "Publishes the new pages, so that the links in the release notes work.",
                    "发布新的页面，这样发版说明里的链接才能打开。",
                )
                .into(),
            ),
            approvals: vec![
                approval("once", Effect::AllowOnce, None),
                approval("session", Effect::AllowForSession, Some("npm publish *")),
                approval("deny", Effect::Deny, None),
            ],
        },
    };
    Script::since(8)
        .after(
            0,
            user(l.either(
                "Bring the API docs up to date with 0.9.",
                "把接口文档更新到 0.9。",
            )),
        )
        .after(5, read("1", "docs/api/stream.md"))
        .after(2, read("2", "docs/api/errors.md"))
        .after(9, tool(edit("3"), ToolEnd::Succeeded, ""))
        .after(
            3,
            run("4", "npm run build", ToolEnd::Succeeded, "42 pages built\n"),
        )
        .after(
            4,
            says(l.either(
                "The pages for `Decoder` and the new errors are written and build without \
                 warnings. They still have to be published.",
                "`Decoder` 和新错误类型的页面写好了，构建没有警告。还需要发布出去。",
            )),
        )
        .now(Live {
            inquiries: vec![inquiry],
            ..Live::default()
        })
}

/// An agent with several questions at once.
pub fn questions(l: Language) -> Inquiry {
    let answer = |text: &str, detail: &str, recommended| Answer {
        text: text.into(),
        detail: (!detail.is_empty()).then(|| detail.into()),
        recommended,
    };
    let decisions = vec![
        Decision {
            question: l
                .either(
                    "How should the reader report a stream that ends too early?",
                    "流提前结束时，读取端应该怎么报告？",
                )
                .into(),
            answers: vec![
                answer(
                    l.either("An error of its own", "单独的错误类型"),
                    l.either(
                        "Callers can tell it apart, but have to handle one more case",
                        "调用方能区分，但要多处理一种情况",
                    ),
                    true,
                ),
                answer(
                    l.either("The replacement character", "替换字符"),
                    l.either(
                        "Nothing breaks, and nobody notices",
                        "什么都不会坏，也没人会发现",
                    ),
                    false,
                ),
            ],
            several: false,
            changes_of: None,
        },
        Decision {
            question: l
                .either("Where should this be released?", "要发布到哪些版本？")
                .into(),
            answers: vec![
                answer("0.9", "", false),
                answer("0.8", "", false),
                answer("0.7", "", false),
            ],
            several: true,
            changes_of: None,
        },
    ];
    Inquiry {
        id: InquiryId("questions".into()),
        subject: Subject::Decisions(decisions),
    }
}

/// What the user has answered, what the agent was not allowed to do, and what else there is to
/// know of a session.
pub fn notices(l: Language) -> Talk {
    let words = l.either(
        "This is what the log says, once a day since we moved the servers:",
        "日志里是这样写的，搬了服务器以后每天一次：",
    );
    let log: String = (1..=30)
        .map(|n| format!("2026-08-{n:02} 04:00:12 WARN reader: stream ended early\n"))
        .collect();
    let answers = vec![
        vec![l.either("An error of its own", "单独的错误类型").into()],
        vec!["0.9".into(), "0.8".into()],
    ];
    let printer = Permit::Host {
        host: "printer.local".into(),
    };
    let news = vec![PageNews::Refused(printer), PageNews::Back(PageId(3))];
    Script::since(50)
        .after(0, user(&format!("{words}\n\n{log}")))
        .after(8, Entry::Notice(Notice::Compacted))
        .after(
            4,
            Entry::Answered {
                inquiry: questions(l),
                response: Response::Answers(answers),
            },
        )
        .after(3, read("1", "src/reader.rs"))
        .after(
            2,
            run("2", "ssh backup tail -n 50 reader.log", ToolEnd::Denied, ""),
        )
        .after(5, run("3", "cargo test --workspace", ToolEnd::Canceled, ""))
        .after(
            2,
            Entry::Ended {
                outcome: Outcome::Interrupted,
                usage: None,
            },
        )
        .after(30, Entry::Notice(Notice::OnTerminal))
        .after(10, Entry::Notice(Notice::Nudged(Nudge::ReportMissing)))
        .after(4, Entry::Notice(Notice::Nudged(Nudge::Pages(news))))
        .after(
            6,
            Entry::Notice(Notice::Remark(
                "MCP server \"browser\" did not start: connection refused".into(),
            )),
        )
        .after(
            9,
            says(l.either(
                "The streams end early at 04:00 because the backup restarts the server. I would \
                 let the reader try again once.",
                "流在 04:00 提前结束，是因为备份会重启服务器。我建议读取端再试一次。",
            )),
        )
        .after(1, done(640, 120))
        .over()
}

/// The home of a bot, where other bots report.
pub fn home(l: Language) -> Talk {
    Script::since(60)
        .after(
            0,
            user(l.either("What came of the review?", "检查的结果怎么样？")),
        )
        .after(
            6,
            says(l.either(
                "Rowan is still at it. I asked for a short report on the error types and will \
                 tell you when it is there.",
                "老白还在看。我请它简单报告一下错误类型的情况，收到后告诉你。",
            )),
        )
        .after(1, done(3_100, 180))
        .after(60 * 24, Entry::Messages(vec![MessageId(3)]))
        .after(5, Entry::Act(Act::Created(id(15))))
        .after(1, Entry::Act(Act::Read(Party::Worker(id(14)))))
        .after(
            1,
            says(l.either(
                "Two findings, both small. I have made an item for the second one.",
                "两处问题，都不大。第二处我已经建了事项。",
            )),
        )
        .after(1, done(4_800, 260))
        .after(60 * 24, woken(l))
        .after(
            9,
            says(l.either(
                "The review asks for a test with an empty stream. I have handed it to Hazel.",
                "审查意见要求补一个空流的测试，我已经交给小榛了。",
            )),
        )
        .after(1, done(3_900, 150))
        .over()
}

/// An automation that has noticed something on GitHub.
fn woken(l: Language) -> Entry {
    let event = |kind, detail, by: Option<&str>| GitHubEvent {
        id: format!("{kind:?}"),
        at: ago(10),
        kind,
        number: 214,
        title: l
            .either("Keep unfinished characters", "留住没收完的字符")
            .into(),
        url: "https://github.com/ashes/stream-kit/pull/214".into(),
        labels: Vec::new(),
        by: by.map(Into::into),
        standing: None,
        by_user: false,
        detail: Some(detail),
        text: String::new(),
    };
    Entry::Woken {
        automation: l.either("Reviews", "审查").into(),
        instructions: l
            .either(
                "Read what the reviewers want, and hand it to whoever wrote the code.",
                "看看审查者要什么，交给写这段代码的人。",
            )
            .into(),
        events: vec![
            event(
                EventKind::PullRequestReviewed,
                Detail::ChangesRequested,
                Some("linus"),
            ),
            event(
                EventKind::ChecksFinished,
                Detail::ChecksFailed(vec!["test".into(), "lint".into()]),
                None,
            ),
        ],
    }
}

pub fn messages(l: Language) -> Vec<Message> {
    let message = |n: u64, from, to, kind, text: &str| Message {
        id: MessageId(n),
        chain: id(n as u128),
        hop: 1,
        from,
        to,
        kind,
        text: text.into(),
        item: None,
        sent_at: ago(10),
        delivery: Delivery::Delivered,
    };
    let bot = |n: u128| Party::Bot(space(n));
    vec![
        message(
            2,
            bot(super::CELIA),
            Party::Worker(id(13)),
            Kind::Handoff,
            l.either(
                "The decoder keeps unfinished characters since #12. Write a test with emoji of \
                 four bytes, cut at **every** place.",
                "从 #12 开始，解码器会留住没收完的字符。请用四字节的 emoji 写一个测试，\
                 在**每个**位置都切一次。",
            ),
        ),
        message(
            3,
            Party::Worker(id(14)),
            bot(super::CELIA),
            Kind::Report(Verdict::Succeeded),
            l.either(
                "Reviewed pull request 214:\n\n- `ReadError` and `WriteError` share a name for \
                 the same cause.\n- The timeout is written down in three places.",
                "PR 214 检查完了：\n\n- `ReadError` 和 `WriteError` 对同一个原因用了相同的名字。\n\
                 - 超时时间写在了三个地方。",
            ),
        ),
    ]
}

/// What goes on in the sessions of the workbench.
pub fn talks(l: Language) -> Vec<(SessionId, Talk)> {
    vec![
        (id(12), decoder(l)),
        (id(13), emoji(l)),
        (id(17), publish(l)),
        (id(101), home(l)),
    ]
}

/// The model cannot be reached at the moment.
pub fn retry() -> Retry {
    Retry {
        reason: "Overloaded".into(),
        attempt: 3,
        last: Some(10),
        delay: Some(Duration::from_millis(7_500)),
    }
}

/// The interface of an agent, played by a script. It shows what is typed.
pub fn interface(script: &str) -> Arc<Terminal> {
    let command = mia_terminal::Command::new("bash").args(["-c", &format!("{script}; exec cat")]);
    let terminal = Terminal::spawn(&command, Size::default(), Palette::dark());
    let terminal = terminal.expect("bash starts");
    while terminal.screen().cells.is_empty() {
        std::thread::sleep(Duration::from_millis(5));
    }
    Arc::new(terminal)
}
