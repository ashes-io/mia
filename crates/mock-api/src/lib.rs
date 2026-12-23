//! A stand-in for the model providers' APIs, so that agent CLIs and mia's own model client can be
//! tested without a network or a key.
//!
//! It speaks Anthropic Messages, OpenAI Responses, OpenAI Chat Completions and Gemini on the
//! loopback address. The test says what the model replies, in words common to all of them, and looks
//! at the requests afterwards:
//!
//! ```no_run
//! use mock_api::{Answer, Failure, MockApi};
//! use serde_json::json;
//!
//! let mock = MockApi::start();
//! mock.agent.push(Failure::new(429, "Slow down").header("retry-after", "1"));
//! mock.agent.push(Answer::new().think("A file.").call("Write", json!({"file_path": "/tmp/a", "content": "a"})));
//! mock.agent.push(Answer::new().text("Almost ").hold("checked").text("done."));
//!
//! let agent = std::process::Command::new("claude")
//!     .args(["-p", "Write a file"])
//!     .env("ANTHROPIC_BASE_URL", mock.url())
//!     .env("ANTHROPIC_API_KEY", "dummy")
//!     .spawn();
//! let requests = mock.agent.wait_for(3);
//! assert_eq!(requests[0].options["output_config"]["effort"], "medium");
//! mock.release("checked");
//! ```
//!
//! # Which request gets which reply
//!
//! The server never reads what a prompt says. Requests that offer tools take the replies of
//! [`MockApi::agent`] in order, and requests that offer none take those of [`MockApi::plain`]. So the
//! title a CLI asks for on the side does not use up a reply meant for the agent.
//!
//! A CLI that tries again takes the next reply, also when it gives up on streaming and asks for the
//! whole answer at once, as Claude Code does after its last retry. Use [`Script::always`] when every
//! try is to end the same way.
//!
//! When a conversation is compacted, Claude Code and Codex ask for the summary with their tools on
//! offer, so it takes a reply from [`MockApi::agent`]. Pi asks without tools.
//!
//! # Lists of models
//!
//! [`MockApi::offer`] says which models there are. Until then a request for the list gets status 404,
//! as from a server that has none.
//!
//! # Codex
//!
//! Most Codex models are offered a single tool, `exec`, that runs a script. A test still names the
//! tool it means, such as `exec_command`, and the server writes the script around it.
//!
//! The server refuses WebSockets with status 426. Codex then falls back to plain HTTP by itself; with
//! `supports_websockets = false` in its configuration it does not try.
//!
//! # From a shell script
//!
//! The program `mock-api [--port <number>]` reads its script from standard input and writes the
//! requests to standard output, both as lines of JSON. The first line it writes holds its address. It
//! goes on when its input ends, and stops when it is killed.
//!
//! ```sh
//! coproc MOCK { mock-api; }
//! read -r line <&"${MOCK[0]}"
//! echo '{"agent": {"steps": [{"text": "Almost "}, {"hold": "checked"}, {"text": "done."}]}}' >&"${MOCK[1]}"
//! ANTHROPIC_BASE_URL=$(jq -r .url <<< "$line") ANTHROPIC_API_KEY=dummy claude -p "Say hello" &
//! read -r request <&"${MOCK[0]}"
//! jq .agent.options.output_config.effort <<< "$request"
//! echo '{"release": "checked"}' >&"${MOCK[1]}"
//! ```
//!
//! | Line of input | Same as |
//! | --- | --- |
//! | `{"agent": <reply>}`, `{"plain": <reply>}` | [`Script::push`] |
//! | `{"agent_always": <reply>}`, `{"plain_always": <reply>}` | [`Script::always`] |
//! | `{"release": "<name>"}` | [`MockApi::release`] |
//! | `{"models": [{"id": "…", "name": "…", "context": 200000, "output": 64000, "images": true, "efforts": ["low"]}]}` | [`MockApi::offer`], where only the ids are required |
//!
//! A reply is a failure, `{"status": 429, "message": "Slow down", "headers": {"retry-after": "1"}}`,
//! which can have a `"kind"` too, or an answer,
//! `{"steps": […], "usage": {"input": 100}, "cut": true}`, where only the steps are required. The
//! steps are `{"think": "…"}`, `{"text": "…"}`,
//! `{"call": {"name": "…", "arguments": {…}}}`, `{"pause_ms": 50}`, `{"hold": "<name>"}` and
//! `"malformed"`.
//!
//! Every further line of output is a [`Received`]: `{"agent": <request>}`, `{"plain": <request>}` or
//! `{"other": <request>}`.

mod http;
mod model;
mod protocol;
mod reply;
mod request;
mod server;

pub use model::Model;
pub use reply::{Answer, Failure, Reply, Usage};
pub use request::{HttpRequest, Message, Received, Request};
pub use server::{MockApi, Script};
