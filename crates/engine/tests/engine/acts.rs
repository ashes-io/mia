//! What agents do with mia's own tools, as their transcripts keep it.

use mia_domain::*;
use serde_json::json;

use crate::bench::*;

fn acts(entries: &[Entry]) -> Vec<Act> {
    let act = |entry: &Entry| match entry {
        Entry::Act(act) => Some(act.clone()),
        _ => None,
    };
    entries.iter().filter_map(act).collect()
}

#[test]
fn the_transcript_of_a_bot_names_what_it_did_in_the_workbench() {
    let bench = Bench::new();
    bench.repository("decoder");
    let (bot, home) = bench.busy_bot("Ada");
    let other = bench.bot("Grace");
    home.calls("overview", json!({})).unwrap();
    let item = json!({"title": "Parser", "done_means": "It parses."});
    home.calls("create_item", item).unwrap();
    let job = json!({"project": "decoder", "task": "Fix the parser", "item": 1});
    home.calls("start_worker", job).unwrap();
    let worker = json!({"worker": "Fix the parser"});
    home.calls("read_worker", worker.clone()).unwrap();
    home.calls("stop_worker", worker).unwrap();
    let question = json!({"question": "Which grammar?", "item": 1});
    home.calls("ask_user", question).unwrap();
    let note = json!({"to": "Grace", "kind": "note", "text": "The parser waits."});
    home.calls("send_message", note).unwrap();

    let home = bench.home(bot);
    let done = acts(&bench.reads(home, |entries| acts(entries).len() == 7));
    let workbench = bench.now();
    let item = workbench.items[0].id;
    let worker = bench.worker("Fix the parser");
    let message = |to: Party| {
        let mut messages = workbench.messages.iter();
        messages.find(|it| it.to == to).unwrap().id
    };
    let decision = Decision {
        question: "Which grammar?".into(),
        ..Decision::default()
    };
    let expected = [
        Act::LookedAround,
        Act::Created(item),
        Act::Sent(message(Party::Worker(worker))),
        Act::Read(Party::Worker(worker)),
        Act::Stopped(worker),
        Act::Moved(item, ItemState::NeedsYou(decision)),
        Act::Sent(message(Party::Bot(space(other)))),
    ];
    assert_eq!(done, expected);
}

#[test]
fn what_a_worker_did_with_mias_tools_can_be_read_by_its_bot() {
    let bench = Bench::new();
    bench.repository("decoder");
    let (_, home) = bench.busy_bot("Ada");
    let job = json!({"project": "decoder", "task": "Fix the parser"});
    home.calls("start_worker", job).unwrap();
    let worker = bench.stage.enter();
    worker.begins();
    let note = json!({"kind": "note", "text": "The grammar is odd."});
    worker.calls("message_bot", note).unwrap();

    let told = home.calls("read_worker", json!({"worker": "Fix the parser"}));
    let told = told.unwrap();
    assert!(
        told.contains("It wrote to `Ada`: The grammar is odd."),
        "{told}"
    );
}

#[test]
fn a_plan_that_is_given_up_keeps_its_name() {
    let bench = Bench::new();
    let (bot, home) = bench.busy_bot("Ada");
    let plan = json!({"name": "Morning", "cron": "0 9 * * *", "instructions": "Look."});
    home.calls("set_automation", plan).unwrap();
    let automation = bench.now().automations[0].id;
    home.calls("delete_automation", json!({"name": "morning"}))
        .unwrap();

    let done = bench.reads(bench.home(bot), |entries| acts(entries).len() == 2);
    let expected = [Act::Planned(automation), Act::Unplanned("Morning".into())];
    assert_eq!(acts(&done), expected);
}

#[test]
fn what_mia_refuses_was_not_done() {
    let bench = Bench::new();
    let (bot, home) = bench.busy_bot("Ada");
    let nobody = json!({"to": "Grace", "kind": "note", "text": "Hello"});
    home.calls("send_message", nobody).unwrap_err();
    home.calls("overview", json!({})).unwrap();

    let done = bench.reads(bench.home(bot), |entries| !acts(entries).is_empty());
    assert_eq!(acts(&done), [Act::LookedAround]);
}

#[test]
fn an_agent_over_plain_acp_does_not_leave_its_acts_twice() {
    let bench = Bench::new();
    let script = bench.folder.path().join("plain_acp.py");
    std::fs::write(
        &script,
        r#"import json, socket, sys

env = {}
def say(msg):
    sys.stdout.write(json.dumps(msg) + "\n")
    sys.stdout.flush()

def call_mia(name, arguments):
    s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    s.connect(env["MIA_SOCKET"])
    f = s.makefile("rw")
    f.write(json.dumps({"token": env["MIA_TOKEN"], "purpose": "Mcp"}) + "\n")
    f.write(json.dumps({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": arguments}}) + "\n")
    f.flush()
    f.readline()
    res = json.loads(f.readline())["result"]
    s.close()
    return res["content"][0]["text"], res["isError"]

def update(u):
    say({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1", "update": u}})

while line := sys.stdin.readline():
    req = json.loads(line)
    method = req.get("method")
    if method == "initialize":
        say({"jsonrpc": "2.0", "id": req["id"], "result": {"protocolVersion": 1, "agentCapabilities": {}}})
    elif method == "session/new":
        for item in req["params"]["mcpServers"][0]["env"]:
            env[item["name"]] = item["value"]
        say({"jsonrpc": "2.0", "id": req["id"], "result": {"sessionId": "s1"}})
    elif method == "session/prompt":
        args = {"title": "Parser", "done_means": "It parses."}
        update({"sessionUpdate": "tool_call", "toolCallId": "t1", "title": "create_item", "status": "in_progress", "rawInput": args})
        text, _ = call_mia("create_item", args)
        update({"sessionUpdate": "tool_call", "toolCallId": "t0", "title": "silent_tool", "status": "completed"})
        update({"sessionUpdate": "tool_call_update", "toolCallId": "t1", "status": "completed", "content": [{"type": "content", "content": {"type": "text", "text": text}}]})

        bad = {"to": "Grace", "kind": "note", "text": "Hello"}
        update({"sessionUpdate": "tool_call", "toolCallId": "t2", "title": "send_message", "status": "in_progress", "rawInput": bad})
        err, _ = call_mia("send_message", bad)
        update({"sessionUpdate": "tool_call_update", "toolCallId": "t2", "status": "failed", "content": [{"type": "content", "content": {"type": "text", "text": err}}]})

        update({"sessionUpdate": "tool_call", "toolCallId": "t3", "title": "other_tool", "status": "completed", "content": [{"type": "content", "content": {"type": "text", "text": "From elsewhere."}}]})
        say({"jsonrpc": "2.0", "id": req["id"], "result": {"stopReason": "end_turn"}})
"#,
    )
    .unwrap();

    let id = AgentId(uuid::Uuid::new_v4().to_string());
    let settings = AgentSettings {
        custom: vec![CustomAgent {
            id: id.clone(),
            name: "Plain".into(),
            program: "python3".into(),
            arguments: vec![script.to_string_lossy().into_owned()],
            mode: Mode::Chat,
        }],
        ..AgentSettings::default()
    };
    bench.does(Command::Set {
        name: AgentSettings::NAME.into(),
        value: json!(settings),
    });
    let mut bot = new_bot("Ada");
    let bot_id = bot.id;
    bot.agent = AgentChoice {
        agent: id,
        selection: Selection::default(),
    };
    bench.does(BotCommand::Create {
        bot,
        identity: String::new(),
    });
    bench.tell(bot_id, "Track it");
    let home = bench.home(bot_id);

    let entries = bench.reads(home, |entries| {
        entries
            .iter()
            .any(|entry| matches!(entry, Entry::Ended { .. }))
    });
    let item = bench.now().items[0].id;
    assert_eq!(acts(&entries), [Act::Created(item)]);
    let tools: Vec<_> = entries
        .iter()
        .filter_map(|entry| match entry {
            Entry::Tool { call, end, .. } => Some((&*call.title, *end)),
            _ => None,
        })
        .collect();
    assert_eq!(
        tools,
        [
            ("silent_tool", ToolEnd::Succeeded),
            ("send_message", ToolEnd::Failed),
            ("other_tool", ToolEnd::Succeeded),
        ]
    );
}
