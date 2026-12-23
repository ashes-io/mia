# Driving Claude Code and Codex as structured sessions

Researched and tested on 2026-12-23 with **Claude Code 2.1.357** and **Codex 0.180.0**, the newest
releases that day. Both speak newline-delimited JSON over stdio, both work against a mock API with a
dummy key and no login, and both were tested on a network without internet.

How to read the evidence:

- **[ran: name]** means the real CLI did this in a container; `name` is a transcript in
  [`claude-codex/transcripts/`](claude-codex/transcripts/): `name.jsonl` (every line between driver
  and CLI), `name.mock.jsonl` (what the API server received), `name.mcp.jsonl` (what the MCP server saw).
- **[read: source]** means documentation or source code says so and it was not tested.
- Codex source links point at commit `cc8ab2ea` (tag `rust-v0.180.0`).

## Answer

| | Claude Code | Codex |
| --- | --- | --- |
| Interface | `claude -p` with stream-json in and out, plus control requests | `codex app-server` (JSON-RPC over stdio) |
| Process model | one process per session | one process can hold many threads (one thread per process was tested) |
| API the mock must speak | Anthropic Messages: `POST /v1/messages`, SSE **and** plain JSON | OpenAI Responses: `POST /v1/responses`, SSE |
| Custom endpoint | environment variables | `config.toml` provider entry |
| Login needed in tests | no | no |
| Message from another bot | user message with `isSynthetic` + `client_composed` | `turn/start` with `toolOutput`, kind `delegation` |
| Blocking MCP tool | about 28 h limit, but 30 min without progress | 300 s by default; raise per server |

## Claude Code

### Launch

```sh
cd <workspace>   # the working directory is the session's cwd
claude -p --input-format stream-json --output-format stream-json --verbose \
  --include-partial-messages --permission-prompt-tool stdio \
  [--session-id <uuid> | --resume <id>] [--model <m>] [--effort <level>] [--permission-mode <mode>] \
  [--mcp-config '<json>' --strict-mcp-config] [--allowedTools <rules>]
```

Test environment:

```sh
ANTHROPIC_BASE_URL=http://mock:8080
ANTHROPIC_API_KEY=dummy
CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1
CLAUDE_CODE_DISABLE_OFFICIAL_MARKETPLACE_AUTOINSTALL=1
```

No onboarding file, trust flag or login is needed: `-p` always uses `ANTHROPIC_API_KEY` when it is set
([env-vars][cc-env]), and an empty home directory worked [ran: claude-text]. `CLAUDE_CONFIG_DIR` moves the
state directory [read: [env-vars][cc-env]].

This is the interface the official Agent SDK uses: `@anthropic-ai/claude-agent-sdk` 0.3.357 starts the same
binary with the same stream-json flags and `--permission-prompt-tool stdio` [read: `sdk.mjs` in the npm
package]. Two consequences:

- The message types are documented and typed in the [SDK reference][cc-sdk].
- The value `stdio` and the control-request envelope are **not** in the [CLI reference][cc-cli], which only
  describes an MCP tool there. Pin the CLI version and keep the transcripts as contract tests.

### Messages

One JSON object per line. `→` is mia to Claude, `←` is Claude to mia. All of these were run.

| Step | Message | Transcript |
| --- | --- | --- |
| Start | → `{"type":"control_request","request_id":"1","request":{"subtype":"initialize"}}`<br>← `control_response` with `commands`, `agents`, `models`, `account`, `current_permission_mode` | claude-text |
| Prompt | → `{"type":"user","message":{"role":"user","content":"…"},"parent_tool_use_id":null,"uuid":"…"}`<br>← `command_lifecycle` for that uuid (`queued`, `started`, `completed`), then `system`/`init` with the session id, model, tools and MCP servers | claude-text |
| Streamed text, reasoning | ← `stream_event` wrapping the raw API event: `text_delta`, `thinking_delta`, `input_json_delta`; then one `assistant` message per finished block | claude-text |
| Tool call and result | ← `assistant` with a `tool_use` block, then `user` with a `tool_result` block and a structured `tool_use_result` | claude-write |
| Approval | ← `control_request`, subtype `can_use_tool`, with `tool_name`, `input`, `tool_use_id`, `permission_suggestions`<br>→ `{"type":"control_response","response":{"subtype":"success","request_id":"…","response":{"behavior":"allow","updatedInput":{…}}}}`<br>or `{"behavior":"deny","message":"…"}` | claude-allow, claude-deny |
| User question | ← the same `can_use_tool` with `tool_name: "AskUserQuestion"`<br>→ allow, with `updatedInput: {questions, answers: {"<question>": "<label>"}}` | claude-ask |
| Steer or queue | → another `user` message with `priority` `next` (default), `later` or `now` (see [Bot messages](#bot-to-bot-messages)) | claude-steer, claude-queue, claude-later, claude-now |
| Interrupt | → `control_request`, subtype `interrupt`<br>← `{"still_queued":[]}`, then `result` with `subtype: "error_during_execution"`, `terminal_reason: "aborted_streaming"` or `"aborted_tools"`. The session stays usable. | claude-interrupt |
| Turn end | ← `result` with `usage` (this turn), `modelUsage` and `total_cost_usd` (whole session), `permission_denials`, `terminal_reason` | claude-text |
| Error | ← `system`/`api_retry` per retry; finally `result` with `is_error: true` and `api_error_status` | claude-e429, claude-e500 |
| Resume | new process with `--resume <session id>` in the same cwd; the old turns are in the request it sends | claude-resume |
| Model, mode | flags at start; → `set_model`, `set_permission_mode` control requests later | claude-options |
| MCP server | `--mcp-config '{"mcpServers":{"mia":{"type":"stdio","command":"…","args":[]}}}' --strict-mcp-config`; tools are named `mcp__mia__<tool>` | claude-mcp |

"Always allow" is `updatedPermissions` in the allow answer, filled from `permission_suggestions` [read:
[user input][cc-input]].

### Traps

- **A failed turn has `subtype: "success"`.** After exhausted retries the result is `subtype: "success"`,
  `is_error: true`. Test `is_error`, never `subtype` [ran: claude-e429, claude-e500, claude-nologin]. The
  process then exits with code 1 once stdin closes.
- **A cut stream is retried, then repeated without streaming.** Text from the cut attempt has already reached
  the UI and must be dropped. After the last retry Claude sends the same request with `"stream": false`, so the
  mock must answer that too [ran: claude-trunc]. `CLAUDE_CODE_DISABLE_NONSTREAMING_FALLBACK=1` turns it off, and the
  turn then ends with `is_error` [ran: claude-trunc_strict].
- Retries: 10 by default; `CLAUDE_CODE_MAX_RETRIES` sets it [ran with 2; default read: [env-vars][cc-env]].
- **`-p` shows no trust dialog.** It runs hooks and `.mcp.json` servers of the repository it is started in, even
  in a folder never trusted. `--bare` skips them, but it also skips CLAUDE.md, skills and the subscription login
  [read: [headless][cc-headless]]. mia needs its own trust question before the first start in a folder.
- Claude puts the machine's OS and kernel version in the first message [ran; removed from the transcripts].

### What it contacts

| Setup | Hosts looked up | Transcript |
| --- | --- | --- |
| The four variables above | only the mock | claude-text |
| Only base URL and key | the mock (also `HEAD /api/hello`) and `api.anthropic.com` | claude-noisy |

The turn completed in both cases with nothing else reachable. In real use it may also contact
`platform.claude.com`, `downloads.claude.ai`, `storage.googleapis.com`, `raw.githubusercontent.com` and Datadog
[read: [network-config][cc-net]]. The WebFetch tool asks `api.anthropic.com` about each domain unless the setting
`skipWebFetchPreflight` is true [read: [network-config][cc-net]].

### Alternatives not chosen

| Alternative | Why not |
| --- | --- |
| Agent SDK (TypeScript, Python) | A wrapper that starts the same binary. In Rust it would add a Node or Python runtime for the same messages. Its type file is the best protocol reference. |
| ACP adapter (`@agentclientprotocol/claude-agent-acp` 0.119.2) | A Node process on top of the Agent SDK [read: npm dependencies]. One more layer and version to pin. Not run. |
| Hooks | They react to events in a session (allow, block, add context). They are not a way to send prompts, stream text or interrupt [judged from: [hooks][cc-hooks]]. Not run. |

## Codex

### Launch

```sh
codex app-server     # stdio; one JSON object per line, JSON-RPC 2.0 without the "jsonrpc" field
```

Test configuration in `$CODEX_HOME/config.toml` (default `~/.codex`), with `MOCK_API_KEY=dummy` in the environment:

```toml
model = "gpt-6.1-sol"
model_provider = "mock"
check_for_update_on_startup = false

[model_providers.mock]
name = "mock"
base_url = "http://mock:8080/v1"
env_key = "MOCK_API_KEY"
wire_api = "responses"
supports_websockets = false

[analytics]
enabled = false

[feedback]
enabled = false

[features]
plugins = false      # without it: github.com, api.github.com, chatgpt.com at every start
```

A custom provider needs no login, because `requires_openai_auth` is false unless set
[ran: codex-text; read: [`model-provider-info/src/lib.rs`][cx-provider]].

The two official pages disagree about stability. The [app-server page][cx-app] calls it the interface for rich clients
such as the VS Code extension. The [MCP server page][cx-mcpserver] calls it "experimental" and not "supported for
production workloads". There is no better option. Pin the version, and generate the schema for exactly that version with
`codex app-server generate-json-schema --out DIR` (or `generate-ts`) [read: [app-server][cx-app]].

### Messages

All of these were run.

| Step | Message | Transcript |
| --- | --- | --- |
| Start | → `initialize {clientInfo, capabilities:{experimentalApi:true}}`, then → notification `initialized`<br>→ `thread/start {cwd, model, approvalPolicy, sandbox, config}` ← `result.thread.id` | codex-text |
| Prompt | → `turn/start {threadId, input:[{"type":"text","text":"…","text_elements":[]}]}` ← `turn/started` | codex-text |
| Streamed text, reasoning | ← `item/started`, `item/agentMessage/delta`, `item/reasoning/summaryTextDelta`, `item/completed` | codex-text |
| Tool call and result | ← `item/started` and `item/completed` with an item of type `commandExecution`, `fileChange` or `mcpToolCall` | codex-write, codex-mcp |
| Approval | ← **request** `item/commandExecution/requestApproval` or `item/fileChange/requestApproval` (it has an `id`)<br>→ `{"id":…,"result":{"decision":"accept"}}`, or `acceptForSession`, `decline`, `cancel` | codex-allow, codex-deny, codex-direct |
| User question | ← request `item/tool/requestUserInput`<br>→ `{"id":…,"result":{"answers":{"<question id>":{"answers":["Blue"]}}}}` | codex-ask |
| Steer | → `turn/steer {threadId, expectedTurnId, input}`: same turn | codex-steer |
| Interrupt | → `turn/interrupt {threadId, turnId}` ← `turn/completed` with status `interrupted` | codex-interrupt |
| Turn end | ← `turn/completed {turn:{status, error}}`; usage comes separately in `thread/tokenUsage/updated` | codex-text |
| Error | ← `error` with `willRetry: true` per retry; finally status `failed` with `error.codexErrorInfo` | codex-e429, codex-e500 |
| Resume | new process → `thread/resume {threadId, cwd, …}`, then `turn/start` | codex-resume |
| Model, mode, cwd | in `thread/start`; or in `turn/start` (`model`, `effort`, `approvalPolicy`, `sandboxPolicy`, `cwd`) for that turn and later ones | codex-options |
| MCP server | `thread/start` with `config: {"mcp_servers.mia": {command, args, env, default_tools_approval_mode, tool_timeout_sec}}` | codex-mcp |

Permission modes: `approvalPolicy` is `untrusted`, `on-request`, `granular` or `never`; `sandbox` is `read-only`,
`workspace-write` or `danger-full-access`.

### Traps

- **Most models run in "code mode".** All 11 other listed models get one tool, `exec`, and must send JavaScript such as
  `text(await tools.exec_command({cmd: "ls"}))`. The tools arrive inside `input` as an `additional_tools` item, not in
  `tools`. Only `gpt-5.5` gets direct tools. The mock must do both [ran: codex-write, codex-direct; read:
  [`models.json`][cx-models]]. The app-server items look the same to mia.
- **User questions are off by default.** `item/tool/requestUserInput` needs
  `config: {"features.default_mode_request_user_input": true}`, which Codex reports as under development [ran: codex-ask].
- **Cut streams leave orphans.** Each retry starts a new `agentMessage` item and the old one never completes. The same
  happens to the message being streamed at an interrupt [ran: codex-trunc, codex-interrupt]. mia must close them itself.
- **Retries multiply.** 500: 30 requests in 25 s. 429 and cut streams: 6 requests [ran: codex-e500, codex-e429,
  codex-trunc]. `request_max_retries` (4) and `stream_max_retries` (5) in the provider entry set this.
- **Switching models can compact the conversation.** The previous model is first asked for a summary, so one switch costs
  an extra request [ran: codex-effort]. It happens when the two models differ in compaction format, or the new window is
  too small [read: [`session/turn.rs`][cx-turn]].
- **The sandbox does not work in a default Docker container.** Commands fail with "bwrap: No permissions to create a new
  namespace" [ran: codex-sandbox]. It works with `--security-opt seccomp=unconfined --security-opt apparmor=unconfined`
  [ran: codex-sandbox-userns]. The other tests use `danger-full-access`, with the container as the sandbox.
- `wire_api = "chat"` was removed; only the Responses API works [read: [`model-provider-info/src/lib.rs`][cx-provider]].

### What it contacts

| Setup | Hosts looked up | Transcript |
| --- | --- | --- |
| Config above | only the mock | codex-quiet |
| The same without `plugins = false` | the mock, `github.com`, `api.github.com`, `chatgpt.com` | codex-text |
| Built-in `openai` provider with `openai_base_url` and a dummy key | those, plus `ab.chatgpt.com` | codex-builtin-ws |

The turn completed in every case with nothing else reachable.

The built-in provider uses a **WebSocket** on `/v1/responses` with `response.create` frames. It first sends one with
`generate: false` to warm up [ran: codex-builtin-ws]. If the server answers the upgrade with HTTP 426, Codex falls back to SSE
[ran: codex-builtin-sse]. So the mock needs WebSocket support only to test that path.

### Alternatives not chosen

| Alternative | Why not |
| --- | --- |
| `codex exec --json` | One prompt per process, with no channel for approvals, steering or interrupts [ran: codex-exec]. |
| `codex mcp-server` | Removed from Codex [read: [notice][cx-mcpserver]]. |
| ACP adapter (`@agentclientprotocol/codex-acp` 2.17.0; the Zed package is deprecated) | A Node process that itself starts `codex app-server`, currently built for 0.179 [read: npm package]. Not run. |

## Bot-to-bot messages

### Reaching a session

| Session is | Claude Code | Codex |
| --- | --- | --- |
| Idle | a `user` message on stdin starts a turn [ran: claude-origins] | `turn/start` starts a turn [ran: codex-origins] |
| Running a tool | default priority: same turn, when the running tool calls finish [ran: claude-relay_mid]. `later`: a new turn afterwards [ran: claude-later]. | `turn/steer` or `turn/start` with `toolOutput`: same turn, after the tool with direct tools [ran: codex-peer_mid, codex-block_steer_direct]; at once in code mode [ran: codex-block_steer] |
| Streaming text | default: the next turn [ran: claude-queue]. `now`: stops the turn, message is read next [ran: claude-now]. | not tested |
| Not running | start with `--resume`, then send [ran: claude-resume] | `thread/resume`, then `turn/start` [ran: codex-resume] |

### Labelling the sender

**Claude Code.** Send:

```json
{"type":"user","message":{"role":"user","content":"From: reviewer bot\n…"},"parent_tool_use_id":null,"uuid":"…","isSynthetic":true,"client_composed":true}
```

The model then sees `[MESSAGE FROM NON-USER SOURCE - NOT USER INPUT]` above the text, idle and mid-turn
[ran: claude-origins, claude-relay_mid]. This is the [documented way][cc-sdk]. `client_composed` also keeps a text that starts
with `/` from running as a command. The marker does not say which bot, so mia must put the name in the text.

Do **not** use `origin: {"kind":"peer"}` for this. The field is accepted, but when idle the model sees plain user text, and
mid-turn it is told that the *user* sent the message [ran: claude-origins, claude-peer_mid].

**Codex.** Send:

```json
{"method":"turn/start","id":7,"params":{"threadId":"…","input":[],"toolOutput":{"name":"bot_message","namespace":"mia","kind":"delegation","output":"From: reviewer bot (not the user)\n…"}}}
```

The model gets a `function_call_output` item named `mia`/`bot_message`, not a user message. The UI gets a
`functionCallOutput` item, with `isSteer: true` when it arrived mid-turn [ran: codex-origins, codex-peer_mid]. The
`delegation` kind exists for prompts from another agent [read: [app-server README][cx-readme]].

Other ways that also ran in codex-origins: `thread/inject_items` with an `agent_message` item adds history without starting a turn;
`additionalContext` with kind `untrusted` attaches text to a user prompt (experimental).

No real model was used, so these tests show what the model is told, not whether it obeys.

### An MCP tool that waits for another agent

| | Claude Code | Codex |
| --- | --- | --- |
| Default limit | 100,000,000 ms, about 28 h; but a stdio call is aborted after 30 min without a response or progress notification [read: [env-vars][cc-env], [mcp][cc-mcp]] | 300 s [ran: codex-block_default; read: [`rmcp_client.rs`][cx-rmcp]]. The [config reference][cx-config] says 60 s, which is wrong for this version. |
| Raise it | `MCP_TOOL_TIMEOUT`, `CLAUDE_CODE_MCP_TOOL_IDLE_TIMEOUT`, or per-server `timeout` in ms; or send progress notifications | `tool_timeout_sec` per server; 330 s passed with 3600 [ran: codex-block_raised] |
| Longest call tested | 150 s, with a `tool_progress` heartbeat every 30 s [ran: claude-block] | 330 s |
| On timeout | the model gets an error result and the turn goes on [ran: claude-block_timeout] | same, and the server gets `notifications/cancelled` [ran: codex-block_timeout] |
| Turn interrupted | the server gets `notifications/cancelled`; the session stays usable [ran: claude-block_cancel] | same [ran: codex-block_cancel, codex-block_cancel_direct] |
| New message during the call | waits for the call to end [ran: claude-block_peer]. `now` cancels the call [ran: claude-block_now], **except** with `origin: {"kind":"human"}`: then the call moves to the background, the message is read at once and the result arrives later [ran: claude-block_now_human]. | direct tools: waits. Code mode: read at once while the call goes on [ran: codex-block_steer]. |

In Codex code mode a script yields after 30 s ("Script running with cell ID 1") and the model must poll with the `wait`
tool, so a long block costs extra model requests [ran: codex-block; read: [`config/mod.rs`][cx-cfgmod]].

**Recommendation.** Blocking works, but a blocked bot cannot read other bots' messages, and an interrupt loses the wait. Let
mia's tool send the message and return at once, and deliver the answer as a labelled message. Offer a blocking variant only for
short waits, with `tool_timeout_sec` set explicitly for Codex, and handle `notifications/cancelled` in the server.

### Built-in channels

Claude Code can message its own sessions (`SendMessage`) [read: [cross-session messaging][cc-cross]], but only other
Claude sessions. Its MCP "channels" are a research preview. In `-p` with a dummy key the MCP server sent the event but the model never
received it [ran: claude-channel]; the cause was not found. Neither fits a channel between different CLIs.

## Per-model options

### Discovery

Both CLIs report models and options at run time, so mia needs no hard-coded table:

- **Claude Code**: `models` in the `initialize` answer, or the control request `list_models`. Fields include `value`,
  `resolvedModel`, `supportsEffort`, `supportedEffortLevels`, `supportsAdaptiveThinking`, `supportsFastMode`,
  `supportsThinkingOff` [ran: claude-effort].
- **Codex**: `model/list`. Fields include `supportedReasoningEfforts`, `defaultReasoningEffort`, `serviceTiers`,
  `inputModalities`, `isDefault`, `hidden` [ran: codex-options]. Verbosity is not in the list.

Both answered offline, so these are lists built into this version. A logged-in account may see others. The Claude list has only
the current models; older ones still work by full name but are not listed, so their options cannot be discovered.

### Values that day

From the lists above, except the Opus 4.6 and Sonnet 4.6 row [read: [model-config][cc-model]].

| Claude model | Effort | Other |
| --- | --- | --- |
| Opus 5.6 (default), Sonnet 5.6, Haiku 5.5 | low, medium, high, xhigh, max | thinking cannot be turned off |
| Fable 5.2 | same | same; the only listed model with fast mode |
| Opus 4.6, Sonnet 4.6 | low, medium, high, max | thinking can be turned off (ran on Opus 4.6) |

| Codex model | Effort (default) |
| --- | --- |
| gpt-6.3-astra | low to max, ultra, persistent (low) |
| gpt-6.2-sol, gpt-6.2-astra, gpt-6.1-sol, gpt-6.1-terra, gpt-6-astra, gpt-5.6-sol | low to max, ultra (low) |
| gpt-6-sol, gpt-5.6-terra | low to max, ultra (medium) |
| gpt-6-luna, gpt-5.6-luna | low to max (medium) |
| gpt-5.5 | low to xhigh (medium) |

All Codex models list the service tier `priority` ("Fast") and accept verbosity low, medium or high.

### Setting them, and what the API receives

| Option | At start | Mid-session | In the request |
| --- | --- | --- | --- |
| Claude effort | `--effort` | `apply_flag_settings {settings:{effortLevel}}` | `output_config: {effort}` [ran: claude-effort] |
| Claude thinking budget | `--max-thinking-tokens` | `set_max_thinking_tokens` | Haiku 4.5: `thinking: {type:"enabled", budget_tokens:2048}` [ran: claude-oldmodel]. Current models always send `thinking: {type:"adaptive"}`; setting 0 changed nothing on Opus 5.6 [ran: claude-effort]. |
| Claude fast mode | `--settings '{"fastMode":true}'` | not tested | `speed: "fast"` [ran on Opus 5.5: claude-fast] |
| Claude model | `--model` | `set_model` | `model` [ran: claude-options] |
| Codex effort | `turn/start` `effort` | the same, on any turn | `reasoning: {effort}` [ran: codex-effort] |
| Codex reasoning summary | `turn/start` `summary` | the same | `reasoning: {summary}` [ran: codex-effort] |
| Codex service tier | `turn/start` `serviceTier` | the same; `null` clears it | `service_tier: "priority"` [ran: codex-effort] |
| Codex verbosity | `config: {"model_verbosity":"high"}` | not in `turn/start` | `text: {verbosity}` [ran: codex-verbosity] |

No Claude option for service tier or verbosity was found.

What mia shows and what is sent can differ:

- Claude lowers an unsupported level to the nearest supported one: `xhigh` on Opus 4.6 was sent as `high` [ran: claude-effort;
  read: [model-config][cc-model]].
- Codex sends an unsupported level unchanged: `max` on `gpt-5.5` was sent as `max`, which a real server may reject. mia must
  check the list first [ran: codex-effort].
- Codex translates two levels: `ultra` becomes a level chosen per model (`xhigh` on `gpt-6.1-sol`), and `persistent` becomes
  `disabled` [ran: codex-effort; read: [`reasoning_effort.rs`][cx-effort]].
- Switching Claude to Opus 4.6 first sent a one-token test request, which the mock must answer [ran: claude-effort].

## Test results

The required scenarios, each with the real CLI in a fresh container:

| Scenario | Claude Code | Codex |
| --- | --- | --- |
| Plain streamed reply | pass: claude-text | pass: codex-text |
| Tool call that writes a file | pass, file exists: claude-write | pass, file exists: codex-write |
| Approval allowed | pass, command ran: claude-allow | pass, command ran: codex-allow |
| Approval denied | pass, command did not run: claude-deny | pass, item `declined`: codex-deny |
| User question | pass: claude-ask | pass with the feature flag: codex-ask |
| Interrupt mid-stream | pass, next turn works: claude-interrupt | pass, next turn works: codex-interrupt |
| Resume in a new process | pass: claude-resume | pass: codex-resume |
| HTTP 429 | once: recovers after 1 retry; always: fails after 2 retries (limit set to 2) | once: recovers; always: fails after 6 requests |
| HTTP 500 | once: recovers; always: fails after 2 retries | once: recovers; always: fails after 30 requests |
| Truncated stream | once: recovers; always: succeeds without streaming, or fails with the fallback off | once: recovers; always: fails after 6 requests |
| MCP tool call | pass: claude-mcp | pass: codex-mcp |

Files each run left in its working directory: [`workdir-files.txt`](claude-codex/transcripts/workdir-files.txt).

**No internet.** From inside an agent container there was no default route, a connection to a public address failed, and public names
did not resolve, while the mock answered: [`egress.txt`](claude-codex/transcripts/egress.txt). In the scenario runs the mock is
also the DNS server and logs every name asked for, which is how the host lists above were made.

## Reproduce

[`Dockerfile`](claude-codex/Dockerfile) has both CLIs at pinned versions. [`kit/`](claude-codex/kit/) has the mock (`mock.mjs`, Node
standard library only), the drivers and the scripts.

```sh
docker build -t mia-spike-cc-agents:cc2.1.357-codex0.180.0 - < Dockerfile
docker network create --internal --subnet <a free /24> mia-spike-cc-net
kit/all.sh                          # everything, about ten minutes, into out/
kit/run.sh 1 codex interrupt        # one scenario
```

The mock picks its behaviour from the last `MOCK:<name>` in the conversation, so parallel sessions can share it.
The published transcripts went through `kit/scrub.mjs`, which removes host details and long command lists.

## Not covered

- No real API, login or subscription was used. Rate-limit messages of real accounts and the terms for using a subscription
  login from another app still need checking.
- The ACP adapters were read about, not run.
- Only Linux x86-64 in containers. The Codex sandbox on macOS and Windows works differently.
- Several Codex threads in one `app-server` process, and Codex steering while text is streaming.

[cc-env]: https://code.claude.com/docs/en/env-vars
[cc-sdk]: https://code.claude.com/docs/en/agent-sdk/typescript#sdkmessageorigin
[cc-cli]: https://code.claude.com/docs/en/cli-reference
[cc-input]: https://code.claude.com/docs/en/agent-sdk/user-input
[cc-headless]: https://code.claude.com/docs/en/headless
[cc-model]: https://code.claude.com/docs/en/model-config
[cc-net]: https://code.claude.com/docs/en/network-config
[cc-hooks]: https://code.claude.com/docs/en/hooks
[cc-mcp]: https://code.claude.com/docs/en/mcp
[cc-cross]: https://code.claude.com/docs/en/cross-session-messaging
[cx-app]: https://learn.chatgpt.com/docs/app-server
[cx-mcpserver]: https://learn.chatgpt.com/docs/mcp-server
[cx-config]: https://learn.chatgpt.com/docs/config-file/config-reference
[cx-provider]: https://github.com/openai/codex/blob/cc8ab2ea5654c15673ca3095fee461c88429a0c3/codex-rs/model-provider-info/src/lib.rs
[cx-models]: https://github.com/openai/codex/blob/cc8ab2ea5654c15673ca3095fee461c88429a0c3/codex-rs/models-manager/models.json
[cx-turn]: https://github.com/openai/codex/blob/cc8ab2ea5654c15673ca3095fee461c88429a0c3/codex-rs/core/src/session/turn.rs#L1784
[cx-readme]: https://github.com/openai/codex/blob/cc8ab2ea5654c15673ca3095fee461c88429a0c3/codex-rs/app-server/README.md
[cx-rmcp]: https://github.com/openai/codex/blob/cc8ab2ea5654c15673ca3095fee461c88429a0c3/codex-rs/codex-mcp/src/rmcp_client.rs#L128
[cx-cfgmod]: https://github.com/openai/codex/blob/cc8ab2ea5654c15673ca3095fee461c88429a0c3/codex-rs/core/src/config/mod.rs#L1317
[cx-effort]: https://github.com/openai/codex/blob/cc8ab2ea5654c15673ca3095fee461c88429a0c3/codex-rs/protocol/src/openai_models/reasoning_effort.rs
