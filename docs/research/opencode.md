# How another program drives OpenCode in Chat and on a terminal

Research for "How is OpenCode driven in Chat and on a terminal, offline against mock-api?" (issue 243). Checked on 2026-12-26 against OpenCode (`opencode`) 2.6.7 (`anomalyco/opencode`, MIT license). This file reports facts and what follows from them; it does not decide Mia's design.

## Short answer

- **Release binary:** OpenCode ships standalone native executables under the MIT license (`opencode-linux-x64.tar.gz`, version `2.6.7`, SHA-256 `528ca8f31e1260ac12e3a1898227637fec5254fd0286f0b56dbe740b8ba87217`). Because the binary runs under the process name `opencode` rather than `node`, host process schedulers that throttle background `node` disk I/O do not throttle it (O:`LICENSE`, O:`packages/opencode/package.json`; E:`binary`).
- **One HTTP + SSE server drives both Chat and Terminal:** `opencode serve --stdio --port 0` starts a loopback server in ~160 ms offline, writes `{"url":"http://127.0.0.1:<port>"}` to stdout when ready, and shuts down when stdin closes (O:`src/cli/cmd/serve.ts`, O:`src/cli/server-process.ts`; E:`serve-stdio`). On a pseudo-terminal, `opencode --server <url> --session <id>` attaches OpenCode's TUI directly to that server and session (O:`src/cli/cmd/tui/thread.ts`; E:`tui-attach`).
- **Why `opencode acp` falls short:** `opencode acp` spawns `opencode serve --stdio --port 0` internally (~690 ms startup), cannot share a live session process with the TUI, and maps ACP `mode` only to OpenCode's built-in `build` (`* -> allow`) and `plan` (`edit -> deny`) agents — giving no per-tool approval mode or accept-edits mode (O:`src/acp/agent.ts`, O:`src/agent/agent.ts`; E:`acp`).
- **Fully offline in `--network none` without touching user files:** `OPENCODE_DISABLE_MODELS_FETCH=1` disables `models.opencode.ai` catalog fetches and uses the bundled `models.dev` snapshot plus local config (O:`src/flag/flag.ts`, O:`src/provider/models.ts`; E:`offline`). `OPENCODE_CONFIG_CONTENT` injects per-process JSON config (`"update": "disable"`, `"share": "disabled"`, `"automations": false`, `"warming": false`, MCP servers, plugins) in memory without writing to `~/.config/opencode/` or the project folder (O:`src/config/config.ts`; E:`offline`).
- **Server auth does not leak to child tools:** `OPENCODE_PASSWORD` turns on HTTP Basic auth (`opencode:<password>`), and `opencode serve --stdio` deletes `OPENCODE_PASSWORD` from its own `process.env` immediately after reading it so child `shell` and MCP processes never inherit it (O:`src/cli/server-process.ts`; E:`auth-env`).
- **Models and reasoning variants:** `GET /api/model` returns every available `{ providerID, id, name, limit, variants, experimental.defaultVariant }`, and `GET /api/model/default` (plus `GET /api/config` `data.model` when a `#variant` suffix is configured) gives the active default without creating a session (O:`src/server/routes/model.ts`, O:`src/acp/catalog.ts`; E:`models`). OpenCode names disabled reasoning `"none"` in `variants` (`none`, `minimal`, `low`, `medium`, `high`, `xhigh`, `max`) (O:`src/provider/transform.ts`; E:`models`).
- **Explicit per-session permission rulesets are required:** OpenCode's default `build` agent has `[{ action: "*", resource: "*", effect: "allow" }]`. Passing a `permissions` ruleset on `POST /api/session` and `PATCH /api/session/:id` overrides it per session without writing project-wide rules to SQLite; replying `"session"` to `permission.asked` persists into project-wide `permission.saved`, whereas `PATCH /api/session/:id` + `"once"` keeps session-wide approvals scoped to that session alone (O:`src/agent/agent.ts`, O:`src/permission/service.ts`; E:`permissions`).
- **Structured tool, diff, exit-code and question signals:** `GET /api/event` streams `session.tool.called`, `session.tool.updated`, `session.tool.success`, and `session.tool.failed`. Failed shell commands emit `session.tool.success` with non-zero `metadata.exit` (O:`src/tool/bash.ts`; E:`shell-exit`). `question` emits `form.created` with `custom: true` on fields, accepting option labels, custom free-text strings, and `multiselect` arrays via `POST /api/session/:id/form/:formID/reply` (O:`src/tool/question.ts`, O:`src/form/index.ts`; E:`question`).
- **User steering vs non-user mail:** `POST /api/session/:id/prompt` (`delivery: "steer"`) submits user prompts (with optional `file://` image attachments in `files`) and leaves any half-typed TUI draft intact (O:`src/server/routes/session.ts`; E:`tui-draft`, E:`pictures`). `POST /api/session/:id/synthetic` inserts a synthetic user turn (`synthetic: true`), and `DELETE /api/session/:id/inbox/:inboxID` removes any undelivered inbox item if a turn is interrupted (O:`src/session/session.ts`, O:`src/server/routes/session.ts`; E:`synthetic`).
- **Terminal state and session changes:** OpenCode's TUI emits OSC 7501 (`idle`, `working`, `blocked`, `done`, `error`) when the terminal answers `ESC ] 7501 ; ? ST` (E:`tui-osc7501`). In the TUI, `/new` and `/clear` navigate the TUI router to `{ type: "home" }` until the user sends a prompt unless a small session-private TUI plugin (`plugins: ["<dir>/mia"]`) observes the route change, creates the fresh session immediately, navigates to it, and stamps `session.metadata` so the server announces the new `sessionID` over SSE (O:`src/cli/cmd/tui/routes/session/index.tsx`, O:`src/plugin/loader.ts`; E:`tui-plugin`).

## Sources, and what was run

| Key | Source |
| --- | --- |
| **O:`path`** | [`anomalyco/opencode`](https://github.com/anomalyco/opencode/tree/v2.6.7) at tag `v2.6.7`; paths without `packages/` are under `packages/opencode/` |
| **D:`page`** | `https://opencode.ai/docs/<page>`, official OpenCode documentation |
| **E:`name`** | Empirical container run of `opencode` `2.6.7` inside `--network none` against `crates/mock-api` |

An **E** citation was executed inside an isolated Linux container with `--network none` (loopback only) against Mia's local `mock-api` HTTP server using dummy credentials.

## Interfaces compared

| Capability | `opencode serve --stdio --port 0` (+ `opencode --server <url> --session <id>` on PTY) | `opencode acp` | Standalone TUI (`opencode` without `--server`) |
| --- | --- | --- | --- |
| Cold startup in `--network none` | ~160 ms (E:`serve-stdio`) | ~690 ms; spawns `serve --stdio` underneath (O:`src/cli/cmd/acp.ts`; E:`acp`) | ~350 ms; starts an internal server on a private socket |
| Shared across `Chat` and `Terminal` | **yes** — same HTTP/SSE API and session store | no — headless stdio JSON-RPC only | no external control socket unless `--port` is passed |
| Per-tool `Ask`, `AcceptEdits`, `FullAccess` | **yes** — arbitrary `Permission.Ruleset` on session create & patch (O:`src/server/routes/session.ts`; E:`permissions`) | **no** — `mode` switches only between `build` (`* -> allow`) and `plan` (`edit -> deny`) (O:`src/acp/agent.ts`; E:`acp`) | only via static config files |
| Live model & reasoning updates | `POST /api/session/:id/model` (E:`models`) | `session/set_model` and `session/set_config_option` (`thought_level`) | picker UI only |
| Structured `question` tool (`Inquiry`) | `form.created` SSE + `POST .../form/:formID/reply` with custom free text & multiselect (E:`question`) | blocked in ACP (`client: "acp"` permission rule denies `question`) (O:`src/agent/agent.ts`) | on screen only |
| Distinguishes user prompt from bot mail | `POST .../prompt` vs `POST .../synthetic` + `DELETE .../inbox/:inboxID` (E:`synthetic`) | `session/prompt` only (all turns are user prompts) | typing into PTY clobbers drafts and interacts with approval modals |
| Preserves TUI input draft during steering/mail | **yes** — HTTP prompt/synthetic leaves half-typed TUI input untouched (E:`tui-draft`) | N/A | N/A |
| Background shells (`metadata.status == "running"`) | `session.tool.success` carries `shellID`, followed by `shell.output` and `shell.exited` (E:`bg-shell`) | no `shell.exited` signal after turn end | on screen only |

## Server lifecycle, auth and offline flags

### Starting `opencode serve --stdio --port 0`

```sh
OPENCODE_DISABLE_MODELS_FETCH=1 \
OPENCODE_PASSWORD=<secret> \
OPENCODE_CONFIG_CONTENT='<json>' \
  opencode serve --stdio --port 0 --hostname 127.0.0.1
```

- `--stdio` binds to `127.0.0.1:0`, writes one JSON line `{"url":"http://127.0.0.1:<port>"}\n` to stdout once the HTTP listener is ready, and monitors stdin: when stdin reaches EOF, the server closes cleanly (O:`src/cli/cmd/serve.ts`, O:`src/cli/server-process.ts`; E:`serve-stdio`).
- When `OPENCODE_PASSWORD` is set in the server's environment, every `/api/*` request requires `Authorization: Basic <base64("opencode:" + password)>` (username defaults to `opencode` unless `OPENCODE_USERNAME` is set). In `--stdio` mode, `server-process.ts` saves the password in memory and runs `delete process.env.OPENCODE_PASSWORD` during startup; an empirical `shell` call running `env` confirmed `OPENCODE_PASSWORD` is absent from child tool environments (O:`src/cli/server-process.ts`; E:`auth-env`).
- Every location-scoped endpoint accepts either `?directory=<abs-path>` in the query string or `x-opencode-directory: <abs-path>` in the request headers (O:`src/server/instance.ts`).

### Running offline without touching user files

- `OPENCODE_DISABLE_MODELS_FETCH=1` skips network fetches to `https://models.opencode.ai` and initializes providers from OpenCode's embedded `models.dev` snapshot merged with `~/.config/opencode/opencode.json` and any project `opencode.json` (O:`src/flag/flag.ts`, O:`src/provider/models.ts`; E:`offline`).
- `OPENCODE_CONFIG_CONTENT` parses inline JSON at the highest in-memory config precedence without modifying any file on disk (O:`src/config/config.ts`; E:`offline`). Setting:
  ```json
  {
    "update": "disable",
    "share": "disabled",
    "automations": false,
    "warming": false
  }
  ```
  disables background self-update checks, session sharing, background automations, and provider connection warming (O:`src/config/schema.ts`).
- OpenCode stores its own sessions and SQLite database under `$XDG_DATA_HOME/opencode/` (`~/.local/share/opencode/opencode.db`), leaving `~/.config/opencode/` and the project working tree untouched unless a tool edits a project file (O:`src/global/index.ts`; E:`untouched-config`).

## Models and reasoning levels

### Listing models without creating a session

On the first request for a `directory`, OpenCode activates plugins and providers for that location asynchronously. Polling:

1. `GET /api/plugin?directory=<dir>` until `data` is non-empty, and
2. `GET /api/model?directory=<dir>` until `data` is non-empty, followed by
3. `GET /api/model/default?directory=<dir>` and `GET /api/config?directory=<dir>`

settled in 50–150 ms offline and created **zero** sessions in `GET /api/session` (O:`src/acp/catalog.ts`, O:`src/server/routes/model.ts`; E:`models`).

Each item in `GET /api/model` `data` has:

```json
{
  "providerID": "anthropic",
  "providerName": "Anthropic",
  "id": "claude-sonnet-4-6",
  "name": "Claude Sonnet 4.6",
  "limit": { "context": 200000, "output": 64000 },
  "variants": ["none", "low", "medium", "high", "max"],
  "experimental": { "defaultVariant": "none" },
  "capabilities": { "attachment": true, "reasoning": true, "toolcall": true }
}
```

- `GET /api/model/default` returns `{ "data": { "providerID": "anthropic", "modelID": "claude-sonnet-4-6" } }`.
- When the user configures `"model": "anthropic/claude-sonnet-4-6#low"` in `opencode.json`, `GET /api/config` returns `data.model` as `{ "providerID": "anthropic", "model": "claude-sonnet-4-6", "variant": "low" }` (O:`src/config/schema.ts`; E:`models`).
- OpenCode uses `"none"` for disabled thinking; for Anthropic models `"low"`, `"medium"`, `"high"`, `"max"` send thinking budgets / adaptive effort on `/v1/messages`, while `"none"` omits the `thinking` parameter. For OpenAI models, variants send `reasoning_effort` / `reasoning.effort` (O:`src/provider/transform.ts`; E:`models`).
- Changing model or variant on an existing session uses `POST /api/session/:id/model` with `{ "model": { "providerID": "...", "model": "...", "variant": "..." } }` (omitting `"variant"` when no override is selected) (O:`src/server/routes/session.ts`; E:`models`).

## Sessions, instructions, MCP servers and resume

### Creating and resuming sessions

- `POST /api/session?directory=<dir>` accepts `{ "agent": "build", "model": ..., "permissions": [...] }` and returns `{ "data": { "id": "ses_..." } }` (O:`src/server/routes/session.ts`; E:`session`).
- `GET /api/session/:id?directory=<dir>` returns `200` with session metadata if the session exists in OpenCode's SQLite store, or `404` (`SessionNotFoundError`) when the ID is unknown (O:`src/server/routes/session.ts`; E:`resume-missing`).
- Note on directory isolation: OpenCode's `GET /api/session` lists sessions filtered by project/directory; looking up a specific `GET /api/session/:id` fetches by ID from the SQLite store.

### Per-session instructions (`Setup.instructions`)

`PUT /api/experimental/session/:id/instructions/entries/mia?directory=<dir>` with `{ "value": "<instructions>" }` attaches a keyed system-instruction entry to the session (`DELETE` removes it). Updating the `"mia"` entry when resuming an existing session replaces Mia's instructions for subsequent turns without duplicating earlier ones or touching `AGENTS.md` on disk (O:`src/server/routes/experimental.ts`, O:`src/session/instruction.ts`; E:`instructions`).

### Per-session Mia MCP server (`Setup.mia`)

In `OPENCODE_CONFIG_CONTENT`:

```json
{
  "mcp": {
    "servers": {
      "mia": {
        "type": "local",
        "command": ["<mia-binary>", "mcp"],
        "environment": {
          "MIA_SOCKET": "<socket-path>",
          "MIA_TOKEN": "<token>"
        },
        "codemode": false,
        "protocol": "legacy"
      }
    }
  }
}
```

- Setting `"codemode": false` exposes each MCP tool directly to the model instead of wrapping tools behind a script runner (O:`src/mcp/service.ts`; E:`mcp`).
- OpenCode joins the server namespace and tool name with `_`, so Mia's `create_item` and `browser_open` tools appear on the model wire and in `session.tool.called` as `mia_create_item` and `mia_browser_open` (O:`src/mcp/tool.ts`; E:`mcp`).
- User-configured MCP servers in `~/.config/opencode/opencode.json` or project `opencode.json` merge alongside `"mia"` rather than being replaced (O:`src/config/config.ts`; E:`mcp`).

## Permissions (`Permission.Ruleset`)

OpenCode evaluates a flat list of `{ action, resource, effect }` rules (`"allow" | "deny" | "ask"`) in order, where **the last matching rule wins** (`findLast` over glob matches on `action` and `resource`) (O:`src/permission/evaluate.ts`).

Actions checked by built-in tools (O:`src/tool/*.ts`, O:`src/mcp/tool.ts`; E:`permissions`):

| Tool / operation | Permission `action` | `resource` |
| --- | --- | --- |
| `shell` | `"shell"` | parsed command patterns (or raw command) |
| `write`, `edit`, `patch` | `"edit"` (plus `"external_directory"` first if outside project) | relative file path (or external parent glob) |
| `read`, `glob`, `grep`, `list` | `"read"`, `"glob"`, `"grep"`, `"list"` (plus `"external_directory"` if outside project) | file path / pattern |
| `webfetch`, `websearch`, `codesearch` | `"webfetch"`, `"websearch"`, `"codesearch"` | URL or query |
| MCP tool `<server>_<tool>` | `"<server>_<tool>"` | `"*"` |
| `question`, `todowrite` | `"question"`, `"todowrite"` | `"*"` |

Empirical facts on `permission.asked` and `POST /api/session/:id/permission/:requestID/reply` (O:`src/permission/service.ts`; E:`permissions`):

- SSE emits `permission.asked` with `{ id: "per_...", sessionID, toolCallID, action, resources: [...], save: [...], metadata }`.
- Replying `{"decision": "once"}` allows that call only.
- Replying `{"decision": "reject"}` fails the tool call (`session.tool.failed` with `PermissionRejectedError`) and lets the model continue the turn cleanly.
- Replying `{"decision": "session"}` writes `save` into OpenCode's SQLite `permission_saved` table **keyed by `projectID`**, meaning subsequent fresh sessions in the same repository would silently inherit the approval! By contrast, appending `{ action, resource, effect: "allow" }` to the session's own rules via `PATCH /api/session/:id` (`{ "permissions": [...] }`) and replying `{"decision": "once"}` scopes `AllowForSession` strictly to that session (O:`src/permission/service.ts`; E:`permissions`).

## SSE event stream, tools, diffs, exit codes, questions and background shells

`GET /api/event` streams Server-Sent Events (`data: {"directory": "...", "payload": {"type": "...", "properties": {...}}}\n\n`) for all locations in the server process (O:`src/server/routes/event.ts`; E:`events`).

| SSE `payload.type` | Key `properties` | Notes |
| --- | --- | --- |
| `session.execution.started` | `sessionID` | Agent loop began for `sessionID` |
| `session.step.started` | `sessionID`, `turnID`, `stepID`, `model` | Model request started |
| `session.text.delta` / `ended` | `sessionID`, `stepID`, `partID`, `delta` / `text` | Assistant reply stream |
| `session.reasoning.delta` / `ended` | `sessionID`, `stepID`, `partID`, `delta` / `text` | Reasoning / thinking stream |
| `session.tool.called` | `sessionID`, `toolCallID`, `tool`, `title`, `input` | Tool invocation started (`input` holds full JSON args) |
| `session.tool.updated` | `sessionID`, `toolCallID`, `tool`, `title`, `metadata` | Streaming output (`metadata.output` on `shell`) |
| `session.tool.success` | `sessionID`, `toolCallID`, `tool`, `content`, `metadata` | Tool returned without throwing (check `metadata.exit` and `metadata.status`!) |
| `session.tool.failed` | `sessionID`, `toolCallID`, `tool`, `error` | Tool threw or was rejected |
| `session.step.ended` | `sessionID`, `reason`, `tokens`, `cost` | `tokens`: `{ total, input, output, reasoning, cache: { read, write } }` |
| `session.retry.scheduled` | `sessionID`, `attempt`, `delay`, `message` | Transient provider error scheduled for retry |
| `session.compaction.started` / `ended` | `sessionID` | Context compaction |
| `session.inbox.queued` / `delivered` | `sessionID`, `inboxID`, `kind`, `delivery`, `summary` | Queued or steered user/synthetic item created or taken into the conversation |
| `session.execution.succeeded` | `sessionID` | Agent loop finished normally |
| `session.execution.interrupted` | `sessionID` | Stopped via `POST .../interrupt` or TUI `Esc` |
| `session.execution.failed` | `sessionID`, `error` | Terminal turn failure (`error.message` / `error.data.message`) |
| `permission.asked` / `replied` | `id`, `sessionID`, `toolCallID`, `action`, `resources`, `save` | Permission prompt opened or resolved (from HTTP or TUI) |
| `form.created` / `replied` / `cancelled` | `form` (`id`, `sessionID`, `toolCallID`, `title`, `fields`) | Structured `question` prompt opened or resolved |
| `shell.output` / `shell.exited` | `sessionID`, `shellID`, `delta` / `exit` | Background shell progress and completion |

### Notable empirical details

1. **Non-zero `shell` exit codes arrive as `session.tool.success`:** `bash.ts` does not throw when a command exits non-zero; it emits `session.tool.success` with `metadata.exit = <code != 0>` and appends `"Exit code: <code>"` to `content` (O:`src/tool/bash.ts`; E:`shell-exit`). Adapters must inspect `metadata.exit` to classify non-zero exits as `ToolEnd::Failed`.
2. **File edits (`write`, `edit`, `patch`):**
   - `write` passes `{ "path": "...", "content": "..." }` in `input`.
   - `edit` passes `{ "path": "...", "oldString": "...", "newString": "..." }` in `input` and emits `metadata.files: [{ file, patch, status, additions, deletions }]` on `session.tool.success` (using 4 context lines in `patch`). Snapshotting the target file before execution (on `session.tool.called` / `permission.asked`) and diffing the file on disk on `session.tool.success` produces exact 3-context-line hunks for both `write` and `edit`/`patch` (E:`file-diffs`).
3. **`question` tool and custom free-text answers:**
   - When the model calls `question({ questions: [{ header, question, options: [{ label, description }], multiple }] })`, `question.ts` creates a form (`form.created`) where every field has `key: "0"`, `title: header`, `description: question`, `type: "select"` (or `"multiselect"` when `multiple: true`), `options: [{ value: label, label, description }]`, and `custom: true` (unless expressly disabled) (O:`src/tool/question.ts`; E:`question`).
   - Posting `{ "answer": { "0": "Green" } }` (or `{ "answer": { "0": ["S", "L"] } }` for `multiselect`) to `POST /api/session/:id/form/:formID/reply` succeeds even when `"Green"` is not in `options`, emits `form.replied`, and completes the `question` tool call with the user's words (E:`question`).
4. **Background shells (`run_in_background: true` or timed backgrounding):**
   - When `shell` moves to the background, `session.tool.success` arrives immediately with `metadata: { status: "running", shellID: "shl_..." }`, and the current execution step finishes (`session.execution.succeeded`) while the child process keeps running (O:`src/shell/service.ts`; E:`bg-shell`).
   - While running, `shell.output` streams output deltas. When the command exits, `shell.exited` arrives with `{ sessionID, shellID, exit }`, and OpenCode automatically posts a synthetic wake-up message to the session inbox (`session.inbox.delivered` -> `session.execution.started` -> `session.execution.succeeded`) so the model summarizes the finished command (O:`src/shell/service.ts`; E:`bg-shell`).
5. **Retry hook for deterministic failure tests:**
   - OpenCode's default exponential backoff retries transient `429`, `503`, and cut-off streams several times over ~80 seconds. A server plugin using `ctx.session.hook("retry", event => { event.decision = ... })` overrides retry count and delay cleanly (`delay: 10`, `attempt > 2 -> retry: false`), firing `session.retry.scheduled` and failing persistent errors in ~110 ms without altering production code (O:`src/session/retry.ts`; E:`retry-plugin`).

## User prompts, steering, mail and interruption

- `POST /api/session/:id/prompt` accepts `{ "text": "...", "files": [{ "uri": "file:///...", "name": "..." }], "delivery": "steer" | "queue" }` and returns `{ "data": { "status": "queued", "inboxID": "inb_..." } }` (O:`src/server/routes/session.ts`; E:`pictures`, E:`steer`).
  - `file://` URIs pointing to PNG/JPEG files are read by the server and sent inline as base64 image blocks to the model provider (E:`pictures`).
- `POST /api/session/:id/synthetic` accepts `{ "text": "...", "agentTurn": true, "delivery": "steer" | "queue" }` and creates a synthetic message (`synthetic: true` in OpenCode's message store). Framing `text` with a non-user header prevents the model from attributing bot/Mia mail to the human user (O:`src/server/routes/session.ts`; E:`synthetic`).
- **Delivery timing:**
  - With `delivery: "steer"`, an inbox item created while the session is idle starts execution immediately; an inbox item created while a step is streaming or waiting on a tool/permission is delivered as soon as the current step finishes (`session.inbox.delivered`), before the next model request — so both a steered user prompt and steered mail sent during a paused tool approval arrive together in the very next model request (E:`steer-and-mail`).
- **Interruption (`POST /api/session/:id/interrupt` and TUI `Esc`):**
  - `POST /api/session/:id/interrupt` aborts the active stream/tool and emits `session.execution.interrupted` without resuming queued/steered items (`resume` defaults to `false`). Calling `DELETE /api/session/:id/inbox/:inboxID` for any undelivered inbox IDs guarantees pending mail is purged and never runs on a later turn (O:`src/session/session.ts`, O:`src/server/routes/session.ts`; E:`interrupt-mail`).

## Driving OpenCode on a pseudo-terminal (`View::Terminal`)

```sh
OPENCODE_DISABLE_MODELS_FETCH=1 \
OPENCODE_PASSWORD=<secret> \
  opencode --server <http://127.0.0.1:port> --session <ses_id>
```

Empirically verified behaviors on a pseudo-terminal (E:`tui-attach`, E:`tui-osc7501`, E:`tui-draft`, E:`tui-plugin`):

1. **OSC 7501 declared status:** When the terminal emulator echoes `ESC ] 7501 ; ? ST`, OpenCode's TUI emits OSC 7501 status transitions (`idle` on startup and after turns, `working` while running, `blocked` while an approval or question prompt is open, `error` on failed turns).
2. **Draft preservation:** When the user has typed partial text (for example `"half a "`) into the TUI prompt without pressing Enter, sending `POST /api/session/:id/prompt` or `POST /api/session/:id/synthetic` over HTTP runs the turn and streams the response in the TUI **without touching the input buffer**; typing `"thought\r"` afterwards submits `"half a thought"` (E:`tui-draft`).
3. **Approvals and questions on either surface:** When `permission.asked` or `form.created` fires, the TUI displays its native approval/question prompt (`blocked`) and SSE simultaneously delivers the structured request. Answering on the terminal (`Enter` / arrow keys) emits `permission.replied` / `form.replied` over SSE; answering via HTTP dismisses the TUI prompt immediately (E:`tui-attach`).
4. **Paste and pictures in the TUI:** Sending text via bracketed paste (`Terminal::paste`) followed by `Key::Enter` submits prompts cleanly, and pasting an absolute image path (e.g. `/tmp/.../dot.png`) attaches the image inline to the provider request (E:`pictures`).
5. **Tracking `/new`, `/clear` and `/sessions` in the TUI:**
   - Typing `/exit` (or `Ctrl+C` / `Ctrl+D`) exits the TUI client (`Event::Exited`); because `opencode serve --stdio` is owned separately by Mia, the server shuts down cleanly when Mia closes the connection.
   - Typing `/new` or `/clear` in OpenCode's TUI navigates the TUI router to `{ type: "home" }` without calling `POST /api/session` until the user submits a prompt (O:`src/cli/cmd/tui/routes/session/index.tsx`).
   - Adding a tiny plugin directory `<private>/mia` to `OPENCODE_CONFIG_CONTENT` `"plugins": ["<private>/mia"]` solves both `/new`/`/clear` and `/sessions`:
     - `<private>/mia/server.js`: `export default { id: "mia", setup() {} };` (marks the local plugin active on the server so remote `--server` TUI clients load `tui.js` via `/api/plugin`) (O:`src/plugin/loader.ts`; E:`tui-plugin`).
     - `<private>/mia/tui.js`: polls/observes `ctx.ui.router.current()`; whenever the route enters `{ type: "home" }`, calls `ctx.client.session.create()` and `ctx.ui.router.navigate({ type: "session", sessionID: created.id })`, and whenever `route.type === "session"` changes `sessionID`, calls `ctx.client.session.update({ sessionID, metadata: { mia_shown: Date.now() } })`.
     - The server immediately emits `session.metadata.updated` over SSE with the new `sessionID`, allowing Mia to re-apply session permissions, model, and instructions and report `Update::NativeId(new_id)` + `Signal::Ready` without reading terminal text (E:`tui-plugin`).
