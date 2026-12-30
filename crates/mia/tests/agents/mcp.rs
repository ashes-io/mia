//! `mia mcp`, spoken to as the agents speak to it.

use std::{
    io::{BufRead as _, BufReader, Read as _, Write as _},
    process::{Child, ChildStdin},
    sync::mpsc::{self, Receiver},
    thread,
};

use crate::{Access, Mia, PATIENCE, bot, program, session, worker};
use mia_bridge::{
    Ask, Call, Fault, FormationName, Gone, InMission, ItemChange, ItemUpdate, NewAutomation,
    NewFinding, NewJudgement, NewMember, NewMission, NewPart, NewPost, NewRequirement, NewWake,
    PageCall, Reading, Report, Responder, SendKind, ToolResult, UserQuestion,
};
use mia_domain::{Answer, Decision, EventKind, MessageId, Role, Schedule, Space};
use serde_json::{Value, json};
use uuid::Uuid;

/// A running `mia mcp`, with what it writes to its standard output.
struct Server {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<Value>,
}

impl Server {
    fn start(access: &Access) -> Self {
        let mut child = program(access, &["mcp"]).spawn().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        let (sender, lines) = mpsc::channel();
        thread::spawn(move || {
            for line in stdout.lines().map_while(Result::ok) {
                let message = serde_json::from_str(&line).expect("only JSON may be written");
                let _ = sender.send(message);
            }
        });
        Self {
            stdin: child.stdin.take().unwrap(),
            child,
            lines,
        }
    }

    /// Starts a server and shakes hands with it, in the words of Claude Code 2.1.357.
    fn ready(access: &Access) -> Self {
        let mut server = Self::start(access);
        server.write(r#"{"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{"roots":{"listChanged":true},"elicitation":{"form":{},"url":{}}},"clientInfo":{"name":"claude-code","title":"Claude Code","version":"2.1.357"}},"jsonrpc":"2.0","id":0}"#);
        server.next();
        server.write(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
        server
    }

    fn write(&mut self, line: &str) {
        writeln!(self.stdin, "{line}").unwrap();
    }

    fn next(&self) -> Value {
        self.lines.recv_timeout(PATIENCE).expect("no answer")
    }

    fn request(&mut self, id: u32, method: &str, params: Value) {
        self.write(
            &json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string(),
        );
    }

    fn call(&mut self, id: u32, tool: &str, arguments: Value) {
        self.request(
            id,
            "tools/call",
            json!({"name": tool, "arguments": arguments}),
        );
    }

    fn tools(&mut self) -> Vec<Value> {
        self.request(90, "tools/list", json!({}));
        let Value::Array(tools) = self.next()["result"]["tools"].take() else {
            panic!("no list of tools");
        };
        tools
    }

    /// Waits for the program to end by itself. Returns whether it was content, and its complaint.
    fn end(mut self) -> (bool, String) {
        let status = self.child.wait().unwrap();
        let mut complaint = String::new();
        let mut stderr = self.child.stderr.take().unwrap();
        stderr.read_to_string(&mut complaint).unwrap();
        (status.success(), complaint)
    }
}

fn called(mia: &Mia) -> (Call, Responder<ToolResult>) {
    match mia.next().ask {
        Ask::Call(call, responder) => (call, responder),
        _ => panic!("not a call"),
    }
}

fn names(tools: &[Value]) -> Vec<&str> {
    tools
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect()
}

#[test]
fn the_recorded_openings_of_all_clients_are_answered() {
    // Claude Code and Antigravity CLI ask for a newer protocol first, and go on when they hear
    // that there is no such method. So does Codex, which then wants an older version.
    let mia = Mia::start();
    let access = mia.bridge.grant(session(1), worker());
    for (probe, version) in [
        (Some(json!("server-discover-probe-1")), "2025-11-25"),
        (Some(json!(0)), "2025-06-18"),
        (None, "2025-11-25"),
    ] {
        let mut server = Server::start(&access);
        if let Some(id) = probe {
            server.write(&json!({"jsonrpc": "2.0", "id": id, "method": "server/discover", "params": {"_meta": {"io.modelcontextprotocol/protocolVersion": "2026-07-28"}}}).to_string());
            let answer = server.next();
            assert_eq!(answer["id"], id);
            assert_eq!(answer["error"]["code"], -32601);
        }
        server.request(1, "initialize", json!({"protocolVersion": version, "capabilities": {}, "clientInfo": {"name": "x", "version": "1"}}));
        let answer = server.next();
        assert_eq!(
            (&answer["jsonrpc"], &answer["id"]),
            (&json!("2.0"), &json!(1))
        );
        assert_eq!(answer["result"]["protocolVersion"], version);
        assert_eq!(
            answer["result"]["capabilities"],
            json!({"tools": {"listChanged": true}})
        );
        assert_eq!(answer["result"]["serverInfo"]["name"], "mia");

        server.write(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
        // As Pi writes it, without parameters.
        server.write(r#"{"jsonrpc":"2.0","id":"list","method":"tools/list"}"#);
        let answer = server.next();
        assert_eq!(answer["id"], "list");
        assert_eq!(answer["result"]["tools"].as_array().unwrap().len(), 7);
        server.request(2, "ping", json!({}));
        assert_eq!(
            server.next(),
            json!({"jsonrpc": "2.0", "id": 2, "result": {}})
        );
    }
}

#[test]
fn every_role_sees_its_own_tools() {
    let mia = Mia::start();
    let roles: [(Role, &[&str]); 3] = [
        (
            bot(),
            &[
                "overview",
                "send_message",
                "reply",
                "read_sender",
                "hand_over",
                "start_worker",
                "read_worker",
                "stop_worker",
                "merge_worker",
                "discard_worker",
                "create_item",
                "update_item",
                "ask_user",
                "set_automation",
                "delete_automation",
                "read_memory",
                "search_memory",
                "remember",
                "promote_memory",
            ],
        ),
        (
            worker(),
            &[
                "report",
                "message_bot",
                "reply",
                "read_sender",
                "ask_user",
                "read_memory",
                "search_memory",
            ],
        ),
        (Role::Direct, &[]),
    ];
    for (role, expected) in roles {
        let mut server = Server::ready(&mia.bridge.grant(session(1), role));
        assert_eq!(names(&server.tools()), expected);
    }
}

#[test]
fn tools_are_described_in_plain_schemas() {
    let mia = Mia::start();
    let mut server = Server::ready(&mia.bridge.grant(session(1), bot()));
    let tools = server.tools();
    assert_eq!(
        tools[5],
        json!({
            "name": "start_worker",
            "description": "Give a job to a new worker, which does it in a git worktree of its own. This returns at once; the worker's report arrives later as a new message.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": {
                        "type": "string",
                        "description": "The name of the project, as in `overview`.",
                    },
                    "task": {
                        "type": "string",
                        "description": "The whole job: what to do, what must be true when it is done, and what to leave alone. The worker knows nothing else.",
                    },
                    "item": {
                        "type": "integer",
                        "description": "The number of the item the job belongs to.",
                    },
                    "template": {
                        "type": "string",
                        "description": "Optional template id (e.g. 'frontend-engineer', 'bug-hunter', 'security-auditor', or a custom template id from <templates>) to generate this bot from.",
                    },
                },
                "required": ["project", "task"],
                "additionalProperties": false,
            },
        })
    );
    for tool in &tools {
        assert_eq!(tool["inputSchema"]["type"], "object");
        assert!(!tool["description"].as_str().unwrap().is_empty());
    }
}

#[test]
fn a_call_reaches_the_engine_as_what_it_means() {
    let mia = Mia::start();
    let text = || "Is it <done>?".to_owned();
    let bot_calls = [
        ("overview", json!({}), Call::Overview {}),
        ("overview", Value::Null, Call::Overview {}),
        (
            "send_message",
            json!({"to": "Reviewer", "kind": "question", "text": text(), "item": 12}),
            Call::SendMessage {
                to: "Reviewer".into(),
                kind: SendKind::Question,
                text: text(),
                item: Some(12),
            },
        ),
        (
            "send_message",
            json!({"to": "../x", "kind": "note", "text": text()}),
            Call::SendMessage {
                to: "../x".into(),
                kind: SendKind::Note,
                text: text(),
                item: None,
            },
        ),
        (
            "reply",
            json!({"message": 42, "text": text()}),
            Call::Reply {
                message: MessageId(42),
                text: text(),
            },
        ),
        (
            "read_sender",
            json!({"message": 42}),
            Call::ReadSender {
                message: MessageId(42),
            },
        ),
        (
            "hand_over",
            json!({"item": 12, "to": "Reviewer", "text": text()}),
            Call::HandOver {
                item: 12,
                to: "Reviewer".into(),
                text: text(),
            },
        ),
        (
            "start_worker",
            json!({"project": "mia", "task": text()}),
            Call::StartWorker {
                project: "mia".into(),
                task: text(),
                item: None,
                template: None,
            },
        ),
        (
            "start_worker",
            json!({"project": "mia", "task": text(), "template": "frontend-engineer"}),
            Call::StartWorker {
                project: "mia".into(),
                task: text(),
                item: None,
                template: Some("frontend-engineer".into()),
            },
        ),
        (
            "read_worker",
            json!({"worker": "w1"}),
            Call::ReadWorker {
                worker: "w1".into(),
            },
        ),
        (
            "stop_worker",
            json!({"worker": "w1"}),
            Call::StopWorker {
                worker: "w1".into(),
            },
        ),
        (
            "merge_worker",
            json!({"worker": "w1", "message": "Merge parser fix"}),
            Call::MergeWorker {
                worker: "w1".into(),
                message: "Merge parser fix".into(),
            },
        ),
        (
            "discard_worker",
            json!({"worker": "w1"}),
            Call::DiscardWorker {
                worker: "w1".into(),
            },
        ),
        (
            "create_item",
            json!({"title": "Fix it", "done_means": "tests pass"}),
            Call::CreateItem {
                title: "Fix it".into(),
                done_means: "tests pass".into(),
            },
        ),
        (
            "update_item",
            json!({"item": 3, "state": "waiting", "waiting_on": "CI"}),
            Call::UpdateItem(ItemUpdate {
                item: 3,
                change: ItemChange::Wait { on: "CI".into() },
            }),
        ),
        (
            "update_item",
            json!({"item": 3, "state": "in_progress"}),
            Call::UpdateItem(ItemUpdate {
                item: 3,
                change: ItemChange::Proceed,
            }),
        ),
        (
            "update_item",
            json!({"item": 3, "state": "done"}),
            Call::UpdateItem(ItemUpdate {
                item: 3,
                change: ItemChange::Finish,
            }),
        ),
        (
            "update_item",
            json!({"item": 3, "state": "canceled"}),
            Call::UpdateItem(ItemUpdate {
                item: 3,
                change: ItemChange::Cancel,
            }),
        ),
        (
            "set_automation",
            json!({"name": "Morning", "instructions": "Look around", "cron": "0 9 * * 1-5"}),
            Call::SetAutomation(NewAutomation {
                name: "Morning".into(),
                instructions: "Look around".into(),
                wake: NewWake::At(Schedule::Cron("0 9 * * 1-5".parse().unwrap())),
            }),
        ),
        (
            "set_automation",
            json!({"name": "Once", "instructions": "x", "at": "2027-01-31T09:00:00+08:00"}),
            Call::SetAutomation(NewAutomation {
                name: "Once".into(),
                instructions: "x".into(),
                wake: NewWake::At(Schedule::Once("2027-01-31T01:00:00Z".parse().unwrap())),
            }),
        ),
        (
            "set_automation",
            json!({"name": "Review", "instructions": "x", "github": {
                "project": "decoder",
                "events": ["pull_request_reviewed", "checks_finished"],
                "number": 12,
            }}),
            Call::SetAutomation(NewAutomation {
                name: "Review".into(),
                instructions: "x".into(),
                wake: NewWake::On {
                    project: "decoder".into(),
                    events: [EventKind::PullRequestReviewed, EventKind::ChecksFinished].into(),
                    label: None,
                    number: Some(12),
                },
            }),
        ),
        (
            "delete_automation",
            json!({"name": "Once"}),
            Call::DeleteAutomation {
                name: "Once".into(),
            },
        ),
    ];
    let worker_calls = [
        (
            "report",
            json!({"succeeded": false, "text": text()}),
            Call::Report(Report {
                succeeded: false,
                text: text(),
                result: None,
            }),
        ),
        (
            "report",
            json!({"succeeded": true, "text": text(), "result": {"files": ["a"]}}),
            Call::Report(Report {
                succeeded: true,
                text: text(),
                result: Some(json!({"files": ["a"]})),
            }),
        ),
        (
            "message_bot",
            json!({"kind": "note", "text": text()}),
            Call::MessageBot {
                kind: SendKind::Note,
                text: text(),
            },
        ),
        (
            "ask_user",
            json!({
                "question": "Merge?",
                "answers": ["Yes", "No"],
                "recommended": "No",
                "changes_of": "Fix it",
            }),
            Call::AskUser(UserQuestion {
                decision: Decision {
                    question: "Merge?".into(),
                    answers: vec![
                        Answer {
                            text: "Yes".into(),
                            ..Answer::default()
                        },
                        Answer {
                            text: "No".into(),
                            recommended: true,
                            ..Answer::default()
                        },
                    ],
                    several: false,
                    changes_of: None,
                },
                item: None,
                changes_of: Some("Fix it".into()),
            }),
        ),
    ];
    for (role, calls) in [(bot(), &bot_calls[..]), (worker(), &worker_calls)] {
        let mut server = Server::ready(&mia.bridge.grant(session(5), role));
        for (tool, arguments, expected) in calls {
            server.call(1, tool, arguments.clone());
            let request = mia.next();
            assert_eq!(request.session, session(5));
            let Ask::Call(call, responder) = request.ask else {
                panic!("not a call");
            };
            assert_eq!(call, *expected);
            assert_eq!(responder.send(ToolResult::ok("Done.")), Ok(()));
            assert_eq!(server.next()["id"], 1);
        }
    }
}

#[test]
fn a_time_without_an_offset_is_the_users_local_time() {
    let mia = Mia::start();
    let mut server = Server::ready(&mia.bridge.grant(session(1), bot()));
    let arguments = json!({"name": "Once", "instructions": "x", "at": "2027-01-31T09:00"});
    server.call(1, "set_automation", arguments);
    let (Call::SetAutomation(automation), _) = called(&mia) else {
        panic!("not an automation");
    };
    let NewWake::At(Schedule::Once(at)) = automation.wake else {
        panic!("not a single time");
    };
    let local = at.to_zoned_datetime(jiff::tz::TimeZone::system());
    assert_eq!(local.strftime("%F %T").to_string(), "2027-01-31 09:00:00");
}

#[test]
fn the_engines_answer_is_what_the_model_reads() {
    let mia = Mia::start();
    let mut server = Server::ready(&mia.bridge.grant(session(1), bot()));
    let cases = [
        (
            Some(ToolResult::ok("Sent.\n\"声\"")),
            "Sent.\n\"声\"",
            false,
        ),
        (
            Some(ToolResult::error("There is no bot `X`.")),
            "There is no bot `X`.",
            true,
        ),
        (None, "Mia could not do this", true),
    ];
    for (answer, text, is_error) in cases {
        server.call(3, "overview", json!({}));
        let (_, responder) = called(&mia);
        match answer {
            Some(answer) => assert_eq!(responder.send(answer), Ok(())),
            None => drop(responder),
        }
        assert_eq!(
            server.next(),
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "result": {"content": [{"type": "text", "text": text}], "isError": is_error},
            })
        );
    }
}

#[test]
fn an_answer_can_be_a_picture() {
    let mia = Mia::start();
    let mut server = Server::ready(&mia.bridge.grant(session(1), bot()));
    server.call(3, "overview", json!({}));
    let (_, responder) = called(&mia);
    let picture = ToolResult::picture(b"\x89PNG");
    assert_eq!(responder.send(picture), Ok(()));
    let content = json!([{"type": "image", "data": "iVBORw==", "mimeType": "image/png"}]);
    assert_eq!(server.next()["result"]["content"], content);
}

#[test]
fn wrong_arguments_are_explained_and_change_nothing() {
    let mia = Mia::start();
    let mut server = Server::ready(&mia.bridge.grant(session(1), bot()));
    let cases = [
        ("reply", json!({"message": 1}), "missing field `text`"),
        ("reply", json!({"message": "#1", "text": "x"}), "\"#1\""),
        (
            "reply",
            json!({"message": 1, "text": " \n"}),
            "`text` is empty",
        ),
        (
            "reply",
            json!({"message": 1, "text": "x", "to": "y"}),
            "unknown field `to`",
        ),
        ("reply", json!("x"), "\"x\""),
        (
            "send_message",
            json!({"to": "x", "kind": "handoff", "text": "x"}),
            "expected `question` or `note`",
        ),
        (
            "update_item",
            json!({"item": 1, "state": "waiting"}),
            "the state `waiting` needs `waiting_on`",
        ),
        (
            "update_item",
            json!({"item": 1, "state": "done", "waiting_on": "CI"}),
            "`waiting_on` goes only with the state `waiting`",
        ),
        (
            "ask_user",
            json!({"question": "x", "answers": ["a"], "recommended": "b"}),
            "`recommended` has to be one of `answers`",
        ),
        (
            "set_automation",
            json!({"name": "x", "instructions": "x", "cron": "0 9 * *"}),
            "a cron expression has five fields, not 4",
        ),
        (
            "set_automation",
            json!({"name": "x", "instructions": "x", "at": "tomorrow"}),
            "`2027-01-31T09:00`",
        ),
        (
            "set_automation",
            json!({"name": "x", "instructions": "x"}),
            "give exactly one of `cron`, `at` and `github`",
        ),
        (
            "set_automation",
            json!({"name": "x", "instructions": "x", "cron": "0 9 * * *", "at": "2027-01-31T09:00"}),
            "give exactly one of `cron`, `at` and `github`",
        ),
    ];
    for (tool, arguments, problem) in cases {
        server.call(1, tool, arguments);
        let result = &server.next()["result"];
        assert_eq!(result["isError"], true);
        let advice = result["content"][0]["text"].as_str().unwrap();
        assert!(advice.contains(problem), "{advice}");
        assert!(advice.contains("\"required\":["), "{advice}");
    }
    assert!(mia.requests.try_recv().is_err());
}

#[test]
fn a_role_cannot_call_a_tool_it_does_not_have() {
    let mia = Mia::start();
    let mut server = Server::ready(&mia.bridge.grant(session(1), worker()));
    let arguments = json!({"project": "mia", "task": "x"});
    server.call(1, "start_worker", arguments);
    assert_eq!(
        server.next()["error"],
        json!({
            "code": -32602,
            "message": "unknown tool: start_worker. There are these tools: report, message_bot, reply, read_sender, ask_user, read_memory, search_memory",
        })
    );
    assert!(mia.requests.try_recv().is_err());
}

#[test]
fn an_agent_hears_when_its_role_changes() {
    let mia = Mia::start();
    let mut server = Server::ready(&mia.bridge.grant(session(1), Role::Direct));
    assert_eq!(server.tools(), [] as [Value; 0]);
    mia.bridge.change_role(session(1), worker());
    assert_eq!(
        server.next(),
        json!({"jsonrpc": "2.0", "method": "notifications/tools/list_changed"})
    );
    assert_eq!(server.tools().len(), 7);
    let arguments = json!({"succeeded": true, "text": "x"});
    server.call(1, "report", arguments);
    called(&mia);
}

#[test]
fn a_bot_can_begin_a_mission_in_a_project_and_has_the_tools_for_it_while_it_leads_one() {
    let mia = Mia::start();
    let one = Uuid::from_u128(1);
    let home = Role::Home(Space::in_project(one.into(), one.into()));
    let mut server = Server::ready(&mia.bridge.grant(session(1), bot()));
    let elsewhere = server.tools().len();
    let mut server = Server::ready(&mia.bridge.grant(session(1), home));
    assert_eq!(
        names(&server.tools())[elsewhere..],
        ["begin_mission", "read_about_workflows"]
    );
    let mission = json!({"item": 3, "formation": "teamwork", "off_limits": ["The API"],
        "requirements": [{"text": "It is fast.", "check": "`bench` says 10 ms."}]});
    server.call(1, "begin_mission", mission);
    let (call, _) = called(&mia);
    let mission = NewMission {
        item: 3,
        formation: Some(FormationName::Teamwork),
        requirements: vec![NewRequirement {
            text: "It is fast.".into(),
            check: "`bench` says 10 ms.".into(),
        }],
        off_limits: vec!["The API".into()],
        script: None,
        kept_script: None,
        args: Default::default(),
    };
    assert_eq!(call, Call::BeginMission(mission));

    mia.bridge.offer_mission(session(1), InMission::Leads);
    server.next();
    server.next();
    let tools = ["add_part", "add_member", "replace_member", "end_mission"];
    assert_eq!(names(&server.tools())[elsewhere..], tools);
    let part = json!({
        "title": "Codec",
        "done_means": "x",
        "owns": ["src/a.rs"],
        "after": [3],
        "judges": ["review"],
    });
    let member = json!({"name": "Reader", "duty": "explore", "task": "Look", "who": 2, "template": "researcher"});
    let again = json!({"member": "Reader", "task": "Look again"});
    let calls = [
        Call::AddPart(NewPart {
            title: "Codec".into(),
            done_means: "x".into(),
            owns: vec!["src/a.rs".into()],
            after: vec![3],
            judges: vec!["review".into()],
        }),
        Call::AddMember(NewMember {
            name: "Reader".into(),
            duty: "explore".into(),
            task: "Look".into(),
            item: None,
            who: Some(2),
            template: Some("researcher".into()),
        }),
        Call::ReplaceMember {
            member: "Reader".into(),
            who: None,
            task: "Look again".into(),
        },
        Call::EndMission { reached: true },
    ];
    let arguments = [part, member, again, json!({"reached": true})];
    for ((tool, arguments), expected) in tools.into_iter().zip(arguments).zip(calls) {
        server.call(2, tool, arguments);
        let (call, _) = called(&mia);
        assert_eq!(call, expected);
    }
}

#[test]
fn a_member_that_leads_has_the_tools_for_it_beside_those_of_a_worker() {
    let mia = Mia::start();
    let mut server = Server::ready(&mia.bridge.grant(session(1), worker()));
    let own = server.tools().len();
    mia.bridge.offer_mission(session(1), InMission::Leads);
    server.next();
    let tools = server.tools();
    let tools = &names(&tools)[own..];
    assert!(
        tools.starts_with(&["overview", "send_message"]),
        "{tools:?}"
    );
    assert!(tools.contains(&"add_part") && !tools.contains(&"end_mission"));
    let milestone = json!({"title": "Table", "done_means": "It is there."});
    let calls = [
        Call::AddMilestone {
            title: "Table".into(),
            done_means: "It is there.".into(),
        },
        Call::HandOverLead {
            text: "Mind the endianness.".into(),
        },
    ];
    let arguments = [milestone, json!({"text": "Mind the endianness."})];
    let named = ["add_milestone", "hand_over_lead"];
    for ((tool, arguments), expected) in named.into_iter().zip(arguments).zip(calls) {
        assert!(tools.contains(&tool), "{tools:?}");
        server.call(1, tool, arguments);
        let (call, responder) = called(&mia);
        assert_eq!(call, expected);
        responder.send(ToolResult::ok("done")).unwrap();
        server.next();
    }
}

#[test]
fn a_member_that_judges_the_work_of_others_says_what_is_wrong_and_where() {
    let mia = Mia::start();
    let access = mia.bridge.grant(session(1), worker());
    mia.bridge.offer_mission(session(1), InMission::Judges);
    let mut server = Server::ready(&access);
    assert!(names(&server.tools()).ends_with(&["judge"]));
    let fault = json!({"text": "It loses a byte.", "file": "src/a.rs", "line": 7});
    let judgement = json!({
        "item": 2,
        "passed": false,
        "checked": "I ran the tests.",
        "faults": [fault, {"text": "The manual is missing."}],
        "requirements": [{"number": 1, "met": false, "how": "`bench` says 20 ms."}],
    });
    server.call(1, "judge", judgement);
    let (call, _) = called(&mia);
    let expected = NewJudgement {
        item: 2,
        passed: false,
        checked: "I ran the tests.".into(),
        faults: vec![
            Fault {
                text: "It loses a byte.".into(),
                file: Some("src/a.rs".into()),
                line: Some(7),
            },
            Fault {
                text: "The manual is missing.".into(),
                file: None,
                line: None,
            },
        ],
        requirements: vec![NewFinding {
            number: 1,
            met: false,
            how: "`bench` says 20 ms.".into(),
        }],
    };
    assert_eq!(call, Call::Judge(expected));
}

#[test]
fn the_browser_is_offered_and_taken_away_beside_the_tools_of_the_role() {
    let mia = Mia::start();
    let mut server = Server::ready(&mia.bridge.grant(session(1), worker()));
    let own = server.tools().len();
    mia.bridge.offer_browser(session(1), true);
    assert_eq!(server.next()["method"], "notifications/tools/list_changed");
    let tools = server.tools();
    let (_, pages) = tools.split_at(own);
    assert_eq!(pages.len(), 17);
    let is_page_tool = |name: &&str| name.starts_with("browser_");
    assert!(names(pages).iter().all(is_page_tool), "{pages:?}");
    server.call(1, "browser_tabs", json!({}));
    let (call, responder) = called(&mia);
    assert_eq!(call, Call::Page(PageCall::BrowserTabs {}));
    responder.send(ToolResult::ok("none")).unwrap();
    server.next();

    mia.bridge.offer_browser(session(1), false);
    server.next();
    assert_eq!(server.tools().len(), own);
}

#[test]
fn the_board_is_offered_beside_the_tools_of_the_role() {
    let mia = Mia::start();
    let mut server = Server::ready(&mia.bridge.grant(session(1), worker()));
    let own = server.tools().len();
    mia.bridge.offer_board(session(1));
    assert_eq!(server.next()["method"], "notifications/tools/list_changed");
    assert_eq!(names(&server.tools())[own..], ["post", "read_board"]);

    let post = json!({"text": "Use u64.", "wakes": ["Kim"], "item": 2, "answers": 5});
    let expected_post = Call::Post(NewPost {
        text: "Use u64.".into(),
        wakes: vec!["Kim".into()],
        item: Some(2),
        answers: Some(MessageId(5)),
    });
    for (tool, arguments, expected) in [
        ("post", post, expected_post),
        ("read_board", json!({}), Call::ReadBoard(Reading::New)),
        (
            "read_board",
            json!({"by": "Kim"}),
            Call::ReadBoard(Reading::By("Kim".into())),
        ),
        (
            "read_board",
            json!({"around": 5}),
            Call::ReadBoard(Reading::Around(MessageId(5))),
        ),
    ] {
        server.call(1, tool, arguments);
        let (call, responder) = called(&mia);
        assert_eq!(call, expected);
        responder.send(ToolResult::ok("Done.")).unwrap();
        server.next();
    }

    server.call(1, "read_board", json!({"by": "Kim", "around": 5}));
    let result = &server.next()["result"];
    assert_eq!(result["isError"], true);
    let advice = result["content"][0]["text"].as_str().unwrap();
    assert!(
        advice.contains("give only one of `by` and `around`"),
        "{advice}"
    );
}

#[test]
fn a_change_of_role_does_not_disturb_a_waiting_hook() {
    let mia = Mia::start();
    let access = mia.bridge.grant(session(1), Role::Direct);
    let mut hook = program(&access, &["hook", "--wait", "Stop"])
        .spawn()
        .unwrap();
    drop(hook.stdin.take());
    let Ask::WaitingHook(_, responder) = mia.next().ask else {
        panic!("not waiting");
    };
    mia.bridge.change_role(session(1), worker());
    let mail = mia_bridge::HookOutput {
        stdout: "mail".into(),
        ..Default::default()
    };
    assert_eq!(responder.send(mail), Ok(()));
    assert_eq!(hook.wait_with_output().unwrap().stdout, b"mail");
}

#[test]
fn a_canceled_call_gets_no_answer_and_holds_nothing_up() {
    let mia = Mia::start();
    let mut server = Server::ready(&mia.bridge.grant(session(1), bot()));
    server.call(2, "overview", json!({}));
    let (_, canceled) = called(&mia);
    server.call(3, "overview", json!({}));
    let (_, other) = called(&mia);
    // As Codex 0.180.0 writes it.
    server.write(r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":2,"reason":"MCP request cancelled by caller"}}"#);
    server.request(4, "ping", json!({}));
    assert_eq!(server.next()["id"], 4);

    assert_eq!(canceled.send(ToolResult::ok("late")), Err(Gone));
    assert_eq!(other.send(ToolResult::ok("in time")), Ok(()));
    assert_eq!(server.next()["id"], 3);
}

#[test]
fn nonsense_is_refused_and_the_next_message_understood() {
    let mia = Mia::start();
    let mut server = Server::ready(&mia.bridge.grant(session(1), bot()));
    for (line, code) in [
        ("{\"jsonrpc\":\"2.0\",", -32700),
        ("", -32700),
        ("[]", -32600),
        ("{\"id\":1}", -32600),
        (
            r#"{"jsonrpc":"2.0","id":1,"method":"resources/list"}"#,
            -32601,
        ),
        (r#"{"jsonrpc":"2.0","id":1,"method":"tools/call"}"#, -32602),
        (
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":[1]}"#,
            -32602,
        ),
    ] {
        server.write(line);
        assert_eq!(server.next()["error"]["code"], code, "{line}");
    }
    // Notifications are never answered, whatever they are.
    server.write(r#"{"jsonrpc":"2.0","method":"notifications/roots/list_changed","params":{}}"#);
    server.write(r#"{"jsonrpc":"2.0","method":"tools/call","params":{"name":"overview"}}"#);
    server.request(5, "ping", json!({}));
    assert_eq!(server.next()["id"], 5);
    assert!(mia.requests.try_recv().is_err());
}

#[test]
fn the_server_ends_with_its_agent_its_session_and_mia() {
    let mia = Mia::start();
    let access = |n| mia.bridge.grant(session(n), bot());
    let left = Server::ready(&access(1));
    let revoked = Server::ready(&access(2));
    let abandoned = Server::ready(&access(3));

    let Server {
        mut child, stdin, ..
    } = left;
    drop(stdin);
    assert!(child.wait().unwrap().success());

    mia.bridge.revoke(session(2));
    assert!(revoked.end().0);

    drop(mia.bridge);
    assert!(abandoned.end().0);
}

#[test]
fn without_mia_or_a_current_token_the_server_says_why_it_does_not_start() {
    let mia = Mia::start();
    let revoked = mia.bridge.grant(session(1), bot());
    mia.bridge.revoke(session(1));
    let current = mia.bridge.grant(session(2), bot());
    let refused = |access| {
        let (content, complaint) = Server::start(access).end();
        assert!(!content);
        assert!(complaint.contains("Mia is not running"), "{complaint}");
    };
    refused(&revoked);
    drop(mia.bridge);
    refused(&current);
}
