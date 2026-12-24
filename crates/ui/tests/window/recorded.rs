//! What the four agents said in recorded sessions, as their adapters pass it on.

use mia_domain::*;

use crate::sample::{Script, call, done, says, thinks, tool, user};

const TOUCH: &str = "touch /work/approved.txt";

/// Claude Code asks for a permission it does not get, and then for a colour.
pub fn claude() -> Vec<Event> {
    let input = format!("command: {TOUCH}\ndescription: Create a marker file");
    let touch = call("toolu_mock_c919b06ad0f2", ToolKind::Run, TOUCH, &input);
    let approval = |id: &str, effect| Approval {
        id: id.into(),
        effect,
        scope: None,
    };
    let refused = Entry::Answered {
        inquiry: Inquiry {
            id: InquiryId("63de49a7-053f-48b7-b21d-329d9ede04ca".into()),
            subject: Subject::Tool {
                call: touch.clone(),
                reason: Some("Create a marker file".into()),
                approvals: vec![
                    approval("allow", Effect::AllowOnce),
                    approval("deny", Effect::Deny),
                ],
            },
        },
        response: Response::Approval("deny".into()),
    };
    let answer = |text: &str, detail: &str| Answer {
        text: text.into(),
        detail: Some(detail.into()),
        recommended: false,
    };
    let asked = Entry::Answered {
        inquiry: Inquiry {
            id: InquiryId("e6090fba-0f4d-42ef-adce-b5d0c3e543a3".into()),
            subject: Subject::Decisions(vec![Decision {
                question: "Which colour?".into(),
                answers: vec![answer("Red", "Warm"), answer("Blue", "Cool")],
                several: false,
                changes_of: None,
            }]),
        },
        response: Response::Answers(vec![vec!["Blue".into()]]),
    };
    let talk = Script::since(9)
        .after(0, user("Mark this as approved"))
        .after(1, refused)
        .after(0, tool(touch, ToolEnd::Denied, "The user said no."))
        .after(1, says("Tool result received."))
        .after(0, done(200, 2))
        .after(30, user("Ask me something"))
        .after(4, asked)
        .after(1, says("Your colour is blue."))
        .after(0, done(200, 2));
    talk.over().events
}

/// Codex writes a file, and then cannot reach its model any more.
pub fn codex() -> Vec<Event> {
    let mut write = call(
        "exec-397da4c9-c29e-43dc-ab93-45a0a9a98643",
        ToolKind::Edit,
        "/work/hello.txt",
        "",
    );
    write.changes.push(FileChange {
        path: "/work/hello.txt".into(),
        kind: ChangeKind::Created,
        hunks: vec![Hunk {
            start: None,
            lines: vec![Line::Added("written by the agent".into())],
        }],
    });
    let failed = Entry::Ended {
        outcome: Outcome::Failed {
            reason: "We’re currently experiencing high demand, which may cause temporary errors."
                .into(),
            retry_at: None,
        },
        usage: None,
    };
    let talk = Script::since(9)
        .after(0, user("Write a greeting"))
        .after(2, tool(write, ToolEnd::Succeeded, ""))
        .after(1, says("Tool result received."))
        .after(0, done(100, 25))
        .after(30, user("Say something."))
        .after(25, failed);
    talk.over().events
}

/// Pi thinks, and removes what it was allowed to.
pub fn pi() -> Vec<Event> {
    let command = "rm -rf /workspace/victim && echo removed";
    let remove = call(
        "call_mock1",
        ToolKind::Run,
        command,
        &format!("command: {command}"),
    );
    let talk = Script::since(9)
        .after(0, user("Tidy up"))
        .after(1, thinks("I should use a tool."))
        .after(1, tool(remove, ToolEnd::Succeeded, "removed\n"))
        .after(0, says("Tool result was: removed\n"))
        .after(0, done(200, 50));
    talk.over().events
}

/// Antigravity is stopped in the middle, and its program crashes later on.
pub fn antigravity() -> Vec<Event> {
    let command = "sleep 60";
    let sleep = call(
        "9beb4095-ce16-4166-a9a0-50ab6eb95432",
        ToolKind::Run,
        command,
        "CommandLine: sleep 60\nWaitMsBeforeAsync: 5000\ntoolSummary: Wait",
    );
    let interrupted = Entry::Ended {
        outcome: Outcome::Interrupted,
        usage: None,
    };
    let crashed = Entry::Notice(Notice::Crashed(Crash {
        code: Some(7),
        words: "panic: runtime error: index out of range\n".into(),
    }));
    let talk = Script::since(9)
        .after(0, user("Wait a minute"))
        .after(1, tool(sleep, ToolEnd::Canceled, ""))
        .after(0, interrupted)
        .after(30, user("Go on"))
        .after(2, crashed);
    talk.over().events
}
