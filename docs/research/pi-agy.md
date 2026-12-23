# How another program drives Pi and Antigravity CLI

Research for "How are Pi and Antigravity CLI driven by another program?" (issue 6). Checked on 2026-12-23 against Pi 1.11.0 and Antigravity CLI (`agy`) 1.6.3. This file reports facts and what follows from them; it does not decide mia's design.

## Short answer

- **Pi: use RPC mode** (`pi --mode rpc`), JSON lines over plain pipes. It covers streaming, steering, interrupting, resuming, models and thinking levels.
- **Pi never asks for approval by itself.** mia has to load a small extension with `-e`. Its questions reach mia over the same pipes, so no extra socket is needed. Tested, allowed and denied.
- **agy: use its ACP server** (`agy acp`), JSON-RPC over plain pipes, following the [Agent Client Protocol](https://agentclientprotocol.com). It has real approval requests, steering, cancelling, resuming, model and mode pickers, and MCP servers per session. No terminal is needed.
- **Both run fully offline against a mock.** Pi takes a base URL in `models.json`; agy takes `GOOGLE_GEMINI_BASE_URL` with a dummy `GEMINI_API_KEY`. No DNS tricks or test certificates are needed.
- **The mock needs one protocol for both:** Gemini's `streamGenerateContent`. Pi can also speak Anthropic Messages, OpenAI Responses and OpenAI Chat Completions, so it can share whatever mock Claude Code and Codex use.
- **Google's current terms allow this use of agy.** They name "wrapping it with a third-party user interface (e.g., via agent client protocol)" as permitted. That wording is about three weeks old, and older forum answers say the opposite.
- **Biggest trap: over ACP, agy reports API failures as a normal reply.** After an HTTP 500 the turn ends with `stopReason: "end_turn"` and the error is ordinary message text. A `Stop` hook does say it: `terminationReason: "ERROR"`.
- **Messages between bots work on both.** A labelled message can wake an idle session or join a running turn, where the model sees it at its next call.
- **An agent can wait a long time on a mia tool, with limits.** Pi's MCP limit is 60 seconds by default and a Pi extension tool has none. agy's is 3 minutes, and a server passed over ACP can't raise it.

## Sources, and what was run

| Key | Source |
| --- | --- |
| **P:`path`** | [earendil-works/pi](https://github.com/earendil-works/pi/tree/968e93846beaa5c881d32ed95dd8b7be072e323f) at tag v1.11.0, commit `968e938`; paths are under `packages/coding-agent/` unless they start with `ai/` |
| **A:`page`** | `https://antigravity.google/docs/<page>.md`, Google's official docs |
| **AC** | [agy's changelog](https://github.com/google-antigravity/antigravity-cli/blob/bd19bb8ddc09cb755b6f1c9e311b501013d4200d/CHANGELOG.md) at commit `bd19bb8`, cited by version. agy's source is not published |
| **T:`name`** | A transcript recorded for this ticket, [`pi-agy/transcripts/<name>.jsonl`](pi-agy/transcripts) |

A **T** source means I ran it: the real CLI, in a container, against the mock. Everything else is read, not run. In transcripts, `>` is what the driver sent, `<` what the CLI answered, `!` its stderr, `#` a note by the driver. Long strings and lists are shortened and say by how much.

The Pi project moved: the npm package is now `@earendil-works/pi-coding-agent`, and `@mariozechner/pi-coding-agent` is deprecated in its favour ([npm](https://www.npmjs.com/package/@mariozechner/pi-coding-agent)).

## Pi

### Launch

```sh
pi --mode rpc --provider <provider> --model <id> -e <mia extension>      # new session, in the process's working directory
pi --mode rpc --session <session id or file> -e <mia extension>          # resume an old one
```

- The working directory is the process's own; there is no flag for it. Sessions are grouped by directory (P:`docs/cli.md`).
- Useful flags: `--thinking <level>`, `--session-dir`, `--no-session`, `--append-system-prompt`, `--agent-dir`.
- Pi can't show its project-trust question in RPC mode. It skips a project's own `.pi` settings, extensions and MCP servers unless the user trusted that folder before, or mia passes `--approve` (P:`docs/security.md`).
- Split records on `\n` only. Pi warns that readers which also split on U+2028 break the stream (P:`docs/rpc.md`). Rust's `read_until(b'\n')` is right.

### Messages

| Step | Message | Transcript |
| --- | --- | --- |
| Session id | send `{"id":"s0","type":"get_state"}`, read `data.sessionId` | `pi-plain` |
| Prompt | send `{"id":"p","type":"prompt","message":"…"}`; answered at once with `disposition: "started"` | `pi-plain` |
| Text and reasoning | `message_update` with `assistantMessageEvent.type` of `text_delta` or `thinking_delta`, plus `contentIndex` and `delta` | `pi-plain` |
| Tool call | `tool_execution_start` (`toolCallId`, `toolName`, `args`), `…_update`, `…_end` (`result`, `isError`) | `pi-tool-write` |
| Steer | send `{"type":"steer","message":"…"}`; or `follow_up` to wait until the agent would stop | `pi-steer` |
| Interrupt | send `{"type":"abort"}`; the turn ends with `stopReason: "aborted"`, then `agent_settled` with `aborted: true` | `pi-interrupt` |
| Turn end and usage | `message_end` and `turn_end` carry `usage` and `stopReason`. **`agent_settled` is the real end**, because `agent_end` may be followed by a retry or a queued message | `pi-plain` |
| Error | `turn_end` with `stopReason: "error"` and `errorMessage`, then `auto_retry_start`; `auto_retry_end` with `success: false` when Pi gives up | `pi-error-500` |
| Resume | new process with `--session <id>`; `get_messages` returns the history to redraw | `pi-resume-2` |
| Model, thinking | `set_model`, `set_thinking_level`, or the launch flags | `pi-midturn-level` |

### Approvals

Pi "does not ask for approval before every tool call" (P:`docs/security.md`). There is no permission mode either. The supported way is an extension that handles `tool_call` and may return `{ block: true, reason }`; Pi ships an example (P:`examples/extensions/permission-gate.ts`). If the handler throws, the tool is blocked (P:`docs/extensions.md`).

In RPC mode the extension's dialogs become messages. This is a real exchange (T:`pi-approval-deny`; the title is shortened):

```json
< {"type":"extension_ui_request","id":"…","method":"select","title":"{\"mia\":\"approval\",\"toolCallId\":\"call_mock1\",\"tool\":\"bash\",…}","options":["allow","allow_always","deny"]}
> {"type":"extension_ui_response","id":"…","value":"deny"}
< {"type":"tool_execution_end","toolCallId":"call_mock1","toolName":"bash","result":{"content":[{"type":"text","text":"Denied by the user"}]},"isError":true}
```

The dialog has no field for structured data, so the test extension puts JSON in `title`. After a denial the model gets the reason as the tool result and carries on. The extension used here is [`drive/mia_gate.ts`](pi-agy/drive/mia_gate.ts), about 40 lines.

### MCP servers

Pi has MCP built in and reads `mcp.json` in its agent directory. There is no flag for adding a server to one session, but an extension can call `pi.registerMcpServer(name, config)`, which isn't saved (P:`docs/extensions.md`). That worked, including through the approval gate (T:`pi-mcp`). Set `exposure: "direct"`: by default the model only reaches MCP tools through scripts (P:`docs/mcp.md`).

### Offline endpoint

`models.json` in the agent directory (`PI_CODING_AGENT_DIR`, default `~/.pi/agent`):

```json
{"providers":{"mock":{"baseUrl":"http://mock:8080/v1","api":"openai-completions","apiKey":"$MOCK_KEY",
  "models":[{"id":"mock-model","reasoning":true}]}}}
```

Setting only `baseUrl` and `apiKey` on a built-in provider keeps Pi's whole catalog and sends it to the mock, so tests can use real model names. All four protocols were exercised this way, although the mock doesn't implement OpenAI Responses and answered it with 404; only the request was checked.

With an API key present, Pi asked `pi.dev` for a newer model catalog at startup. `PI_OFFLINE=1` stopped it, and nothing else was contacted.

## Antigravity CLI

### Which interface

| | `agy acp` | `agy --input-format stream-json --output-format stream-json` | Terminal UI |
| --- | --- | --- | --- |
| Several turns in one process | yes | yes | yes |
| Reasoning text | yes | no | on screen only |
| Approvals | asks, waits for the answer | **no channel**: needs rules written beforehand, otherwise denied | on screen only |
| Steer a running turn | yes | documented as one prompt at a time | yes |
| Interrupt | `session/cancel`, session stays usable | `SIGINT`, the process exits with 1 | Esc |
| Model, mode, MCP per session | yes | launch flags and settings files | commands |

(A:`ide/extensions/acp`, A:`cli/headless`; T:`agy-acp-*`, T:`agy-headless-*`.) In headless mode a denied tool still ended as `SUCCESS` with an empty response, and only `denied_actions` in the result gave it away (T:`agy-headless-approval`).

ACP is official and documented for "any ACP client", and has been listed in `agy --help` since 1.5.0 (AC). The reports that `-p` prints nothing without a terminal ([76](https://github.com/google-antigravity/antigravity-cli/issues/76), [318](https://github.com/google-antigravity/antigravity-cli/issues/318)) are closed, though users reported it again up to 1.4.10. On 1.6.3 it worked on plain pipes (T:`agy-print-notty`). A pseudo-terminal isn't needed.

### Launch

```sh
agy acp                       # signed in as the user already is; the client passes the working directory
agy acp --disable-telemetry   # tests, with the environment below
```

`--process-per-session` isolates each session in its own worker, and is what editors installed from the ACP Registry use (A:`ide/extensions/acp`). `--dangerously-skip-permissions` turns approvals off.

### Messages

| Step | Message | Transcript |
| --- | --- | --- |
| Start | `initialize` with `protocolVersion: 1`, then `session/new` with `cwd` and `mcpServers`; the answer has `sessionId`, `modes` and `configOptions` | `agy-acp-plain` |
| Not signed in | `session/new` fails with code `-32000`; `initialize` lists `authMethods` | `agy-acp-authenticate` |
| Prompt | `session/prompt` with `prompt: [{"type":"text","text":"…"}]`; its answer is the turn's end | `agy-acp-plain` |
| Text and reasoning | `session/update` with `agent_message_chunk` or `agent_thought_chunk` | `agy-acp-plain` |
| Tool call | `tool_call`, then `tool_call_update`: `in_progress`, `pending`, `completed` or `failed`, with `rawInput`, `rawOutput`, and a `diff` for edits | `agy-acp-tool-write` |
| Steer | a second `session/prompt` while the first runs | `agy-acp-steer` |
| Interrupt | `session/cancel` notification; the prompt answers `stopReason: "cancelled"` | `agy-acp-interrupt` |
| Turn end and usage | `{"stopReason":"end_turn","usage":{"inputTokens":…,"outputTokens":…,"thoughtTokens":…}}` | `agy-acp-plain` |
| Resume | `session/load` replays the history as updates; `session/resume` doesn't | `agy-acp-resume-2-load`, `-3-resume` |
| Model, thinking, mode | `session/set_config_option` with `configId` of `model`, `thought_level` or `mode`; or `session/set_mode` | `agy-acp-config` |
| Attach MCP | `mcpServers: [{"name","command","args","env"}]` in `session/new` or `session/load` | `agy-acp-mcp` |

An approval, shortened (T:`agy-acp-approval-allow`). The only options offered were allow once and deny once, so "always allow" would have to be mia's own:

```json
< {"jsonrpc":"2.0","id":"1","method":"session/request_permission","params":{"sessionId":"…","toolCall":{"toolCallId":"…","name":"run_command","kind":"execute","rawInput":{"CommandLine":"rm -rf …"}},
   "options":[{"optionId":"allow","name":"Allow","kind":"allow_once"},{"optionId":"deny","name":"Deny","kind":"reject_once"}]}}
> {"jsonrpc":"2.0","id":"1","result":{"outcome":{"outcome":"selected","optionId":"allow"}}}
```

Modes are `default` (asks), `accept-edits`, `plan`, and `auto` where the account and the operating system's sandbox allow it (A:`cli/modes`). `auto` was not offered in the container.

### Offline endpoint

```sh
GEMINI_API_KEY=dummy-key GOOGLE_GEMINI_BASE_URL=http://mock:8080 AGY_CLI_DISABLE_AUTO_UPDATE=true agy acp --disable-telemetry
```

- The base URL variable is documented (A:`install`) and arrived in 1.1.13 (AC).
- Either put `{"modelProvider":"gemini"}` in `~/.gemini/antigravity-cli/settings.json`, or call `authenticate` with `methodId: "gemini-api-key"`. The second needs no file (T:`agy-acp-authenticate`).
- The only model endpoint it used was `POST /v1beta/models/<model>:streamGenerateContent?alt=sse`. It sends a side request to `gemini-3.1-flash-lite` for the session title, which a mock must tell apart from the real turn: it has no tools.
- `--gemini-dir <dir>` keeps all state in another directory (T:`agy-acp-custom-model`).
- The model list is built in with an API key, and came back with no network.

At startup it contacted only `play.googleapis.com/log` (telemetry). `agy acp --disable-telemetry` stopped that; for `agy -p` I found no working switch (`ANTIGRAVITY_DISABLE_TELEMETRY`, a name found in the binary, had no effect). Failing to reach it did no harm. I saw no update check in these runs.

## Errors

| Case | Pi | agy over ACP |
| --- | --- | --- |
| 429 | 3 retries over 14 s, each announced | 8 retries over about 2 minutes, **silent** |
| 500 | the same as 429 | **no retry**, ends at once |
| 503 | not run | retried |
| Stream cut off | the same as 429; the partial text arrives again with each try | 8 retries; the partial text is **sent again each time**, as more of the same reply |
| Final failure | `stopReason: "error"` with a message | `stopReason: "end_turn"` and the error as message text; the `Stop` hook gets `terminationReason: "ERROR"` and `error` |

(T:`pi-error-*`, T:`agy-acp-error-*`, T:`agy-acp-stop-hook`, the last one recorded later with the kit for issue 19.)

**For agy, take the failure from the `Stop` hook, not from the text.** `agy acp` runs hooks too, and `terminationReason` and `error` are documented (A:`hooks`). mia can load the hook for one session with `agy acp --add-dir <folder>`, where the folder is mia's own and holds `.agents/hooks.json`. In every failed turn the hook had finished before `session/prompt` was answered, and its `conversationId` is the ACP `sessionId`. ACP itself showed no field that tells a failure apart. Missing `usage` doesn't: a turn that fails after some text has it, and a prompt that was steered over ends without it. `Stop` doesn't run for a cancelled turn or after a denied tool, but mia caused those itself.

`AGY_CLI_MODEL_API_MAX_RETRIES=1` cut the retries to one and keeps tests short; I found it in the binary, not the docs. Pi's retries are set by `retry.maxRetries` or `set_auto_retry`.

## Messages between bots

### Reaching a session

| The receiver is | Pi | agy |
| --- | --- | --- |
| Idle | `prompt` starts a turn | `session/prompt` starts a turn |
| Mid-turn | `steer`: queued, **seen in the same run at the next model call**, after the running tools finish | a second `session/prompt`: the same |
| Mid-turn, should wait | `follow_up` (read, not run) | hold it in mia until the prompt is answered |
| Not running | start with `--session <id>`, then prompt | start, `session/load` or `session/resume`, then prompt |

(T:`pi-steer`, T:`pi-bot-message`, T:`agy-acp-steer`, T:`agy-acp-bot-message`.) Neither CLI cuts off a reply or a tool to read the message. To be heard at once, interrupt first and then prompt.

**agy's steering changes which request ends the turn.** The first `session/prompt` is answered early with `end_turn` while the agent is still working. The second is answered when the work is really done. mia must count open prompts rather than trust the first `end_turn`.

### Tools that wait for another bot

| | Pi, extension tool | Pi, MCP tool | agy, MCP tool |
| --- | --- | --- | --- |
| Default limit per call | none; waited 70 s | 60 s | 180 s |
| Raise it | not needed | `timeout` in seconds, in the server's config | `timeoutSeconds` in `mcp_config.json`; `-1` turns it off (A:`mcp`) |
| Progress messages extend it | – | yes | no |
| Turn cancelled | the dialog is dropped, the tool fails | server gets `notifications/cancelled` | server gets `notifications/cancelled` |

(T:`pi-ask-bot-*`, T:`pi-mcp-*`, T:`agy-acp-mcp-*`.)

- **agy ignores a timeout on a server passed over ACP.** `timeoutSeconds` on the entry and in `_meta` had no effect. Only the user's `~/.gemini/config/mcp_config.json` or the project's `.agents/mcp_config.json` can raise it. A 200-second call worked that way (T:`agy-acp-mcp-file-raised`).
- **A waiting agent hears nothing.** A steering message is held until the tool returns. If two bots wait on each other, both hang until a limit is hit.
- So a tool that returns at once, with the answer delivered later as a message, fits both CLIs better than one that blocks.
- agy tells the MCP server which session is calling: `_meta["antigravity.google/conversation_id"]` equals the ACP `sessionId` (T:`agy-acp-mcp-cancel.server`). Pi's MCP call carries no session id, but the server is registered per session, so mia can put one in its environment.

### Labelling the sender

Both CLIs hand a plain prompt to the model as a user message. agy also wraps it in `<USER_REQUEST>`. What worked on both was a tag in the text plus one line in the system prompt saying what the tag means:

- **Tag:** `<bot_message from="reviewer">…</bot_message>`
- **Pi:** `--append-system-prompt`, and an extension command that calls `pi.sendMessage` with a `customType`. The session then records the message as mia's own kind with its sender, not as the user's. mia sends it as an RPC prompt, `/mia_inbox {"from":"reviewer","text":"…"}`, and it works idle and mid-turn (T:`pi-bot-message`).
- **agy:** `session/new` with `_meta: {"antigravity":{"systemPrompt":{"append":"…"}}}` (T:`agy-acp-meta-nested`). `initialize` advertises this, but I found it in no document.
- **agy, stronger:** a `PreInvocation` hook can inject a `systemMessage`. The model sees it marked as "not actually sent by the user" (T:`agy-acp-hook-inject`). It needs a `hooks.json` in the project or the user's config, and it can't wake an idle session.

The model reads the label as text. A tag inside a file or web page looks the same, so it is not proof of the sender.

## Options per model

### What each CLI offers

| | Pi | agy |
| --- | --- | --- |
| Option | thinking level: `off`, `minimal`, `low`, `medium`, `high`, `xhigh`, `max` | `thought_level`: `low`, `medium`, `high`, `xhigh`; the docs add `max` for some models |
| List models at run time | `get_available_models`: full entries, including the level map | `configOptions` in the `session/new` answer, or `agy models` |
| Levels of a model | `get_available_thinking_levels`, for the current model | sent back when the model changes |
| Level not supported | moved to the nearest level it has | error `-32602` |
| Change mid-session | yes | yes |
| Change mid-turn | used by the next model call | used from the next prompt |

(P:`docs/rpc-commands.md`, P:`ai/src/models.ts`, A:`cli/commands/effort`; T:`pi-midturn-level`, T:`agy-acp-midturn-level`.) agy offers no token budget, temperature or similar. Pi's token budgets are a global setting, `thinkingBudgets`, for four levels.

### What the server receives

Every level of the models below was sent and recorded in [`options-sent.jsonl`](pi-agy/transcripts/options-sent.jsonl).

| Model | Levels | Field in the request |
| --- | --- | --- |
| Gemini 4 Neon, by Pi or agy | low to xhigh | `generationConfig.thinkingConfig.thinkingLevel: "XHIGH"` |
| Gemini 4 Carbon and Argon, 3.6 to 3.8 Flash, by agy | low to high | the same field |
| Gemini 3.1 Pro, by agy | low, high | `thinkingBudget: 1024`, or `-1` |
| Gemini 2.5 Flash, by Pi | off to high | `thinkingBudget`: 0, 128, …, 24576 |
| Claude Haiku 4.5, by Pi | off to high | `thinking: {"type":"enabled","budget_tokens":8192}` |
| Claude Opus 5.6, by Pi | low to max, no off | `thinking: {"type":"adaptive"}`, with the level in a system message: `output_config: {"effort":"max"}` |
| GPT-6.2 Sol, by Pi | low to max, no off | an input item: `{"type":"configuration_update","reasoning":{"effort":"max"}}` |

For the last two, the top-level `effort` stays fixed and does **not** show the chosen level. Pi does this to keep the prompt cache when the level changes. A test that checks the level has to look in the messages.

### How Pi describes a model it has never heard of

`models.json` has two levels, provider and model, and needs no new release (P:`docs/models.md`, P:`docs/models-configuration.md`):

- **Provider:** `baseUrl`, `api` (which protocol), `apiKey` (a literal, `$NAME`, or `!command`), `headers`, `compat`, `models`, `modelOverrides`.
- **Model:** `id`, `name`, `reasoning`, `input`, `contextWindow`, `maxTokens`, `cost`, and its own `api`, `baseUrl` or `headers` when they differ.
- **`thinkingLevelMap`** is the key idea. The interface has one fixed list of levels, and the map says what each is called on the wire. `null` hides a level; `xhigh` and `max` appear only when mapped.
- **`samplingParams`** is a free-form object merged into the request, and `samplingParamsByThinkingLevel` overrides it per level.
- **`compat`** holds a long list of named differences between endpoints, such as `thinkingFormat`.

This custom model was run at every level (`house/tuned`):

```json
{"id":"tuned","reasoning":true,
 "thinkingLevelMap":{"off":"none","minimal":null,"xhigh":"extra","max":"ultra"},
 "samplingParams":{"temperature":1.0},
 "samplingParamsByThinkingLevel":{"off":{"temperature":0.2},"high":{"top_k":20}}}
```

At `max` it sent `reasoning_effort: "ultra"`, and at `high` it added `top_k: 20`.

Two limits matter for mia, which wants options it has never heard of. Pi's level names are fixed, so a model with a ninth level can't show it. The free-form parameters work only for the OpenAI-style protocols, and the user can't change them during a session.

agy's own custom models (`customModelsConfig`, API key only) are thinner: a URL, a label, a context size and some on/off capabilities (A:`settings`). In my tests neither `agy models` nor ACP listed them.

## Google's terms

mia would run the user's own unmodified `agy`, under the user's own sign-in, and never touch the credentials. Section 6 of the [Antigravity terms](https://antigravity.google/terms), read on 2026-12-23, says:

> However, running the unmodified Antigravity harness through its supported interfaces—such as wrapping it with a third-party user interface (e.g., via agent client protocol), calling it as a tool or subagent from another harness, using the Antigravity CLI in headless mode, or configuring it through supported customization and extension mechanisms […] is permitted.

The same section forbids, under threat of suspending Antigravity access:

- using its sign-in tokens in other software;
- "modifying or bypassing the Antigravity runtime, or repurposing the Antigravity harness to act as a raw model proxy for an external agent loop or inference backend";
- sharing or pooling one account among several users.

The [FAQ](https://antigravity.google/docs/faq) says the same, and names ACP and headless mode.

**This is new.** Archived copies show the old text ("Using third party software, tools, or services to access the Service […] is a breach") on [26 November](https://web.archive.org/web/20261126133621/https://antigravity.google/terms), and the permission by [2 December](https://web.archive.org/web/20261202230559/https://antigravity.google/terms). The forum threads are older:

| Thread | Answer | By |
| --- | --- | --- |
| [179013](https://discuss.ai.google.dev/t/179013) | never answered | – |
| [183051](https://discuss.ai.google.dev/t/183051) | supported (September) | a user, not marked as staff |
| [183429](https://discuss.ai.google.dev/t/183429) | allowed (September) | not marked as staff |
| [187241](https://discuss.ai.google.dev/t/187241) | not supported on consumer plans when another coding agent drives it (October) | marked as staff |
| [200921](https://discuss.ai.google.dev/t/200921) | the same, naming Orca (November) | not marked as staff |

What is left to watch: mia should send agy tasks, not use it as a bare model for mia's own agent loop. This is a reading of public text, not legal advice, and the terms changed once within a month.

## Surprises for an adapter

- **Pi:** `prompt` is answered before any work happens. Wait for `agent_settled`.
- **Pi:** `abort` leaves queued messages in place, and they then run. Send `clear_queue` first to stop everything (P:`docs/rpc-commands.md`).
- **agy:** denying a tool **ends the turn**. The model isn't called again, and the prompt answers `end_turn` (T:`agy-acp-approval-deny`). Pi carries on.
- **agy:** a tool call shows `in_progress` before it asks for permission, then `pending`. That first `in_progress` doesn't mean it is running.
- **agy:** arguments are checked strictly. A mock that adds an unknown field gets the call refused.
- **agy:** a turn stays open while background tasks it started still run (AC 1.5.15).
- **agy:** it had five releases between 16 and 23 December, and updates itself unless `AGY_CLI_DISABLE_AUTO_UPDATE` is set (A:`cli/troubleshooting`).

## Running it offline

The harness is throwaway: [`Dockerfile`](pi-agy/Dockerfile), [`mock/mock.py`](pi-agy/mock/mock.py), [`mock/mcp_echo.py`](pi-agy/mock/mcp_echo.py), the drivers in [`drive/`](pi-agy/drive), and [`run.sh`](pi-agy/run.sh). `all.sh` runs every scenario in about five minutes.

```sh
docker build -t mia-spike-pa-agents:pi1.11.0-agy1.6.3 .
sh run.sh up && sh all.sh; sh run.sh down
```

| Pinned | Version |
| --- | --- |
| Pi | `@earendil-works/pi-coding-agent` 1.11.0 |
| agy | 1.6.3, checked against the release's SHA-256 |
| Base | `node:24-bookworm-slim`; agy needs glibc, so Alpine won't do |

From inside the agent container there was no default route. `example.com`, `pi.dev` and `generativelanguage.googleapis.com` did not resolve, and a direct connection to a public address failed. Only the mock answered.

The mock picks its scenario from a marker in the prompt, such as `mock:slow`, which lets one server play every case without configuration.

**Not covered:**

- **agy signed in with a Google account.** That path uses another backend (`agy acp --help` names `cloudcode-pa.googleapis.com`), a model list fetched at run time, and `auto` mode. Tests with an API key run the same ACP server but not that traffic. A manual check with a real account is the only substitute I see.
- **Real models.** The mock calls whatever tool the scenario says, so nothing here shows how well a model obeys a label.
- **Images, forks, subagents, compaction, and agy's question forms.**
