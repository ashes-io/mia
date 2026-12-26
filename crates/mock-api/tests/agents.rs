//! The real agent CLIs, each doing one job against the server.

use std::{
    fs,
    path::Path,
    process::{Command, Output},
    thread,
};

use mock_api::{Answer, Failure, Message, MockApi};
use serde_json::{Value, json};
use tempfile::TempDir;

/// One way to start a CLI. Pi runs once per protocol, and Codex once for each way it offers tools.
struct Cli {
    name: &'static str,
    /// Writes the configuration into this home folder and returns the command.
    launch: fn(url: &str, home: &Path) -> Command,
    arguments: &'static [&'static str],
    /// The call with which its model creates this file.
    write: fn(file: &str, content: &str) -> (&'static str, Value),
}

const CLIS: [Cli; 9] = [
    Cli {
        name: "claude",
        launch: claude,
        arguments: &[],
        write: claude_write,
    },
    Cli {
        name: "codex, code mode",
        launch: codex,
        arguments: &["-m", "gpt-6.1-sol"],
        write: codex_write,
    },
    Cli {
        name: "codex, direct tools",
        launch: codex,
        arguments: &["-m", "gpt-5.5"],
        write: codex_write,
    },
    Cli {
        name: "pi, Anthropic",
        launch: pi,
        arguments: &["--provider", "anthropic-messages"],
        write: pi_write,
    },
    Cli {
        name: "pi, Responses",
        launch: pi,
        arguments: &["--provider", "openai-responses"],
        write: pi_write,
    },
    Cli {
        name: "pi, Chat",
        launch: pi,
        arguments: &["--provider", "openai-completions"],
        write: pi_write,
    },
    Cli {
        name: "pi, Gemini",
        launch: pi,
        arguments: &["--provider", "google-generative-ai"],
        write: pi_write,
    },
    Cli {
        name: "agy",
        launch: agy,
        arguments: &[],
        write: agy_write,
    },
    Cli {
        name: "opencode",
        launch: opencode,
        arguments: &[],
        write: pi_write,
    },
];

/// A command that is stopped if it hangs.
fn command(program: &str) -> Command {
    let mut command = Command::new("timeout");
    command.args(["60", program]);
    command
}

fn write_config(file: &Path, content: impl AsRef<[u8]>) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, content).unwrap();
}

fn claude(url: &str, _: &Path) -> Command {
    let mut claude = command("claude");
    claude
        .args(["--permission-mode", "acceptEdits", "-p"])
        .env("ANTHROPIC_BASE_URL", url)
        .env("ANTHROPIC_API_KEY", "dummy")
        .env("CLAUDE_CODE_MAX_RETRIES", "1")
        .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
        .env("CLAUDE_CODE_DISABLE_OFFICIAL_MARKETPLACE_AUTOINSTALL", "1");
    claude
}

fn claude_write(file: &str, content: &str) -> (&'static str, Value) {
    ("Write", json!({"file_path": file, "content": content}))
}

fn codex(url: &str, home: &Path) -> Command {
    let config = format!(
        r#"
        model_provider = "mock"
        check_for_update_on_startup = false
        [model_providers.mock]
        name = "mock"
        base_url = "{url}/v1"
        env_key = "MOCK_API_KEY"
        wire_api = "responses"
        supports_websockets = false
        request_max_retries = 1
        stream_max_retries = 1
        [analytics]
        enabled = false
        [feedback]
        enabled = false
        [features]
        plugins = false
        "#
    );
    write_config(&home.join(".codex/config.toml"), config);
    let mut codex = command("codex");
    // The container is the sandbox; Codex's own does not work inside it.
    codex
        .args([
            "exec",
            "--skip-git-repo-check",
            "--dangerously-bypass-approvals-and-sandbox",
        ])
        .env("MOCK_API_KEY", "dummy");
    codex
}

fn codex_write(file: &str, content: &str) -> (&'static str, Value) {
    let patch = format!("*** Begin Patch\n*** Add File: {file}\n+{content}*** End Patch\n");
    ("apply_patch", json!(patch))
}

fn pi(url: &str, home: &Path) -> Command {
    let provider = |api: &str, path: &str| {
        json!({"baseUrl": format!("{url}{path}"), "api": api, "apiKey": "dummy",
               "models": [{"id": "mock-model", "reasoning": true}]})
    };
    let models = json!({"providers": {
        "anthropic-messages": provider("anthropic-messages", ""),
        "openai-responses": provider("openai-responses", "/v1"),
        "openai-completions": provider("openai-completions", "/v1"),
        "google-generative-ai": provider("google-generative-ai", "/v1beta"),
    }});
    write_config(&home.join(".pi/agent/models.json"), models.to_string());
    let settings = json!({"retry": {"maxRetries": 1, "baseDelayMs": 10}});
    write_config(&home.join(".pi/agent/settings.json"), settings.to_string());
    let mut pi = command("pi");
    pi.args(["--model", "mock-model", "-p"])
        .env("PI_OFFLINE", "1");
    pi
}

fn pi_write(file: &str, content: &str) -> (&'static str, Value) {
    ("write", json!({"path": file, "content": content}))
}

fn agy(url: &str, home: &Path) -> Command {
    let settings = json!({"modelProvider": "gemini"});
    write_config(
        &home.join(".gemini/antigravity-cli/settings.json"),
        settings.to_string(),
    );
    let mut agy = command("agy");
    agy.args(["--no-server", "--dangerously-skip-permissions", "-p"])
        .env("GEMINI_API_KEY", "dummy")
        .env("GOOGLE_GEMINI_BASE_URL", url)
        .env("AGY_CLI_DISABLE_AUTO_UPDATE", "true")
        .env("AGY_CLI_MODEL_API_MAX_RETRIES", "1");
    agy
}

fn agy_write(file: &str, content: &str) -> (&'static str, Value) {
    (
        "write_file",
        json!({"Path": file, "Content": content, "Overwrite": true}),
    )
}

fn opencode(url: &str, home: &Path) -> Command {
    let config = json!({
        "model": "anthropic/claude-sonnet-4-6",
        "update": "disable",
        "share": "disabled",
        "automations": false,
        "warming": false,
        "lsp": false,
        "formatter": false,
        "provider": {
            "anthropic": {
                "options": {
                    "apiKey": "dummy",
                    "baseURL": format!("{url}/v1"),
                },
            },
        },
    });
    write_config(
        &home.join(".config/opencode/opencode.json"),
        config.to_string(),
    );
    let retry = r#"export default {
        id: "test.retry",
        setup(ctx) {
            ctx.session.hook("retry", (event) => {
                event.decision = event.attempt > 2 ? { retry: false } : { retry: true, delay: 10 };
            });
        },
    };"#;
    write_config(
        &home.join(".config/opencode/plugins/retry/server.js"),
        retry,
    );
    let mut opencode = command("opencode");
    opencode
        .arg("run")
        .env("OPENCODE_DISABLE_MODELS_FETCH", "1");
    opencode
}

/// Runs a test with every CLI side by side, each with its own server and an empty home folder.
fn with_every_cli(test: impl Fn(&Cli, &MockApi, &Path) + Sync) {
    thread::scope(|threads| {
        for cli in &CLIS {
            let test = &test;
            threads.spawn(move || {
                test(
                    cli,
                    &MockApi::start(),
                    TempDir::new().expect("a temporary folder").path(),
                );
            });
        }
    });
}

impl Cli {
    /// Runs the CLI in this folder until it has done what it is asked.
    fn run(&self, mock: &MockApi, folder: &Path) -> Output {
        let mut command = (self.launch)(&mock.url(), folder);
        // The flag that takes the prompt comes last, so other arguments go after the prompt.
        command.arg("Say hello").args(self.arguments);
        command
            .env("HOME", folder)
            .current_dir(folder)
            .output()
            .expect("timeout runs")
    }
}

/// What the CLI printed as its answer, after making sure it succeeded.
fn answer(cli: &Cli, output: &Output) -> String {
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "{}: {}\n{error}",
        cli.name,
        output.status
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

#[test]
fn every_cli_prints_a_streamed_answer() {
    with_every_cli(|cli, mock, folder| {
        mock.agent.push(
            Answer::new()
                .think("Let me see.")
                .text("Hello ")
                .text("there."),
        );

        let output = cli.run(mock, folder);

        assert_eq!(answer(cli, &output), "Hello there.", "{}", cli.name);
        let requests = mock.agent.requests();
        assert_eq!(requests.len(), 1, "{}", cli.name);
        assert!(requests[0].stream, "{}", cli.name);
        let asks = |message: &Message| matches!(message, Message::User(text) if text.contains("Say hello"));
        assert!(
            requests[0].messages.iter().any(asks),
            "{}: {:?}",
            cli.name,
            requests[0].messages
        );
    });
}

#[test]
fn every_cli_runs_the_tool_it_is_told_to_call() {
    with_every_cli(|cli, mock, folder| {
        let file = folder.join("hello.txt");
        let (tool, arguments) = (cli.write)(file.to_str().unwrap(), "written by the agent\n");
        mock.agent
            .push(Answer::new().think("A tool will do.").call(tool, arguments));
        mock.agent.push(Answer::new().text("Written."));

        let output = cli.run(mock, folder);

        assert_eq!(answer(cli, &output), "Written.", "{}", cli.name);
        let written = fs::read_to_string(&file).unwrap_or_default();
        let requests = mock.agent.requests();
        let last = requests.last().and_then(|request| request.messages.last());
        assert_eq!(written, "written by the agent\n", "{}: {last:?}", cli.name);
        assert_eq!(requests.len(), 2, "{}", cli.name);
        assert!(
            requests[1]
                .messages
                .iter()
                .any(|message| matches!(message, Message::Result(_)))
        );
    });
}

#[test]
fn every_cli_fails_when_the_server_does() {
    with_every_cli(|cli, mock, folder| {
        mock.agent.always(Failure::new(500, "Out of order"));

        let output = cli.run(mock, folder);

        assert!(!output.status.success(), "{}", cli.name);
        assert_ne!(output.status.code(), Some(124), "{} hangs", cli.name);
        assert!(
            !mock.agent.requests().is_empty(),
            "{} never asked",
            cli.name
        );
    });
}

#[test]
fn every_cli_asks_again_when_the_stream_is_cut() {
    with_every_cli(|cli, mock, folder| {
        mock.agent.push(Answer::new().text("Half a sen").cut());
        mock.agent.push(Answer::new().text("The whole sentence."));

        let output = cli.run(mock, folder);

        // agy keeps the half sentence if it got to read it before the connection broke.
        let answer = answer(cli, &output);
        assert!(
            answer.ends_with("The whole sentence."),
            "{}: {answer}",
            cli.name
        );
        assert_eq!(mock.agent.requests().len(), 2, "{}", cli.name);
    });
}
