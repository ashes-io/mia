# Claude Code and Codex in an embedded terminal

How mia starts, follows, messages and stops the interactive interfaces of **Claude Code 2.1.357** and
**Codex 0.180.0**, without ever reading the screen. Tested on 2026-12-23 in containers without internet, with dummy
keys, against the mock API of the [first study](claude-codex.md), which covers the interfaces for programs.

How to read the evidence:

- **[ran: name]** means the real CLI did this on a pseudo-terminal. `name` is a transcript in
  [`claude-codex-terminal/transcripts/`](claude-codex-terminal/transcripts/): `name.jsonl` has every hook call, escape
  sequence, key and rendered screen; `name.mock.jsonl` has what the model was told; `name.screens.txt` has screens as text.
- **[read: source]** means documentation or source code says so and it was not tested.
- Signals are marked **D** (the vendor documents them) or **O** (only observed, or only in the source).

## Answer

| | Claude Code | Codex |
| --- | --- | --- |
| Setup | `claude --settings '<hooks>' …`, one process | `codex app-server --listen unix://…` started by mia, and `codex --remote unix://…` in the terminal |
| Main signal for the state | **OSC 7501** (D), a status report to the terminal | **app-server events** (D) on mia's own connection |
| Beside it | hooks (D): session id, tool, error kind, mail | OSC 7501 (O): the trust question before a session exists |
| Deliver a message | a background hook that waits for mail and wakes the agent (D) | `turn/start` with `toolOutput` (D) |
| Typing into the terminal | never needed | never needed |
| Survives closing the terminal | no, but it can be resumed | yes, the turn goes on in the server |
| Chat view and terminal at once | not safely: the history splits silently | yes, on the shared server |

Three results shape the design:

1. **mia never has to type.** Both CLIs accept messages beside the keyboard in every state: idle, working, approval open,
   question open, half-typed text in the box. The draft stays, and the model is told that the message is not from the user.
   Typed text always counts as the user's own words, and at the wrong moment it approves a command.
2. **Codex in the terminal can be fully structured.** The terminal and mia are two clients of one server, so terminal mode
   gives mia the same events as chat mode.
3. **Every state has a declared signal, except a few start-up screens of Claude Code.** They are listed under
   [What stays unknown](#what-stays-unknown).

## OSC 7501 or hooks?

Both CLIs report their state with [OSC 7501][osc], `ESC ] 7501 ; state=…:kind=…:app=…:msg=<base64> ST`.

| | Claude Code | Codex |
| --- | --- | --- |
| Asks first | yes: `ESC ] 7501 ; ? ST`; the terminal answers with the same bytes. No answer, no reports [ran: claude-states_plain] | no: it always reports, except in old VTE terminals [ran: codex-states_plain; read: [source][cx-term]] |
| Documented | the feature is, since 2.1.295 ([terminal-config][cc-term]): "working, waiting on you, or done". The exact values are defined by the protocol; that Claude Code uses each of them is observed | no |
| States seen | `idle` `working` `blocked` (`permission`, `question`) `done` `error` `clear` | the same |
| Extra | `msg` with the activity, question or error | child record `startup/trust` |

**Use OSC 7501 as the main signal for Claude Code, and hooks for the details.** In every state both could report, they
agreed, a few milliseconds apart [ran: claude-states]. The difference is at the edges:

- Only OSC 7501 reports the folder trust question, dialogs such as a held message [ran: claude-firstrun,
  claude-inbox_bypass], and that background work is still running after the turn [ran: claude-stop_background].
- OSC 7501 needs no setup and still works when a hook is broken or missing [ran: claude-hook_missing].
- Only hooks carry the session id, the tool and its input, the kind of API error, and why a turn was interrupted.
- With OSC 7501 off (`CLAUDE_CODE_DISABLE_TERMINAL_TITLE=1`, an older version, or tmux in between) the hooks alone still
  cover every state once the session has started.

For Codex both are second choice. Hooks miss API errors entirely, and need a trust step. OSC 7501 has all the states but
no session id, and Codex does not document it. The app-server has everything and is documented.

`msg` is text for people, and hook errors end up in it. mia may show it but must not decide anything from it.

## Claude Code

### Launch

```sh
claude --settings '<settings below>' --mcp-config '{"mcpServers":{"mia":{…}}}' \
  [--session-id <uuid> | --resume <uuid>] [--model <m>] [--effort <level>] [--permission-mode <mode>] \
  [--append-system-prompt <text>] [--name <name>] [-- "<first prompt>"]
```

```json
{"hooks": {
  "SessionStart":      [{"hooks": [{"type": "command", "command": "mia-hook"},
                                   {"type": "command", "command": "mia-mail", "asyncRewake": true, "timeout": 2000000}]}],
  "UserPromptSubmit":  [{"hooks": [{"type": "command", "command": "mia-hook"},
                                   {"type": "command", "command": "mia-mail", "asyncRewake": true, "timeout": 2000000}]}],
  "PermissionRequest": [{"hooks": [{"type": "command", "command": "mia-hook"}]}],
  "Stop": […], "StopFailure": […], "Interrupt": […], "PreToolUse": […], "PostToolUse": […], "SessionEnd": […]
}}
```

- Nothing is written to the user's files. mia's hooks and MCP server run **beside** the user's own [ran: claude-launch].
- mia chooses the session id with `--session-id`. Using an id a second time fails with exit code 1; an unknown id with
  `--resume` too [ran: claude-launch].
- Keep the `--` before the prompt. `--allowedTools` and other list flags swallow a prompt that follows them.
- Without `--permission-mode`, sessions now start in **auto** mode, where a classifier answers most approvals.

What a resume brings back [ran: claude-launch; read: [sessions][cc-sessions], [cli-reference][cc-prompt]]:

| Kept without flags | Lost, pass it again |
| --- | --- |
| model, permission mode (not bypass), appended instructions | **effort**, `--settings` (all hooks), `--mcp-config`, `--allowedTools` |

New `--append-system-prompt` text is **ignored** on resume until the conversation is compacted, because the first
system prompt is recorded. `--system-prompt-snapshot off` makes it count at once.

> **Pitfall:** pass `--permission-mode` on every resume. A session in `default` mode in which the user had typed `/clear` came
> back in **auto** mode, although the docs promise the old mode [ran: claude-wake]. Without `/clear` it was kept.

### First-run screens

| Screen | Who sees it | Signal |
| --- | --- | --- |
| Theme | new user, once | none |
| "Detected a custom API key" (default: No) | anyone who sets `ANTHROPIC_API_KEY`, once per key | none |
| Sign-in | new user without a key | none |
| Security notes | new user, once | none |
| **"Trust this folder?"** (default: **No, exit**) | **everyone, once per new folder** | OSC 7501 `blocked`, `permission` |

A user who has set up the CLI only meets the trust question [ran: claude-firstrun]. Enter alone declines it and ends the
program with code 1. No hook runs before it is answered. It is the user's decision, so mia should leave it alone.

### Following

| State | OSC 7501 (D) | Hook (D) |
| --- | --- | --- |
| Trust question | `blocked`, `permission` | none |
| Ready, new session | `idle` | `SessionStart`: `session_id`, `source`, `model`, `transcript_path` |
| Working | `working` | `UserPromptSubmit`: `prompt`, `prompt_id` |
| Waiting for approval | `blocked`, `permission` | `PermissionRequest`: `tool_name`, `tool_input` |
| Waiting for an answer | `blocked`, `question` | `PermissionRequest` with `tool_name` `AskUserQuestion` and the questions |
| Turn finished | `done` | `Stop`: `last_assistant_message`, `background_tasks` |
| Finished, background work runs | stays `working` | `Stop` with entries in `background_tasks` |
| Interrupted | `idle` | `Interrupt`: `source`, `reason` (`stop`, `permission_denied`) |
| API error | `error` | `StopFailure`: `error` (`server_error`, `rate_limit`, …) |
| Compacting | `working`, then `done` | `PreCompact`, `PostCompact`; no `Stop` |
| New session inside (`/clear`, `/branch`) | `idle` | `SessionEnd`, then `SessionStart` with a **new `session_id`** |
| Exited | `clear` | `SessionEnd`: `reason`, then the exit code |
| Killed | nothing | nothing; the process exit is the only signal |

[ran: claude-states, claude-stop_background, claude-new_session]. Exact input of two hooks:

```json
{"session_id":"eca51850-…","transcript_path":"/home/node/.claude/projects/-work/eca51850-….jsonl","cwd":"/work","prompt_id":"59aea828-…","permission_mode":"default","effort":{"level":"medium"},"model":"claude-opus-5-6","context_window":{"context_window_size":1000000},"hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":"touch /work/approved.txt","description":"Create a marker file"},"permission_suggestions":[…]}
{"session_id":"eca51850-…","transcript_path":"…","cwd":"/work","prompt_id":"cf4e1426-…","effort":{"level":"medium"},"model":"claude-opus-5-6","context_window":{"context_window_size":1000000},"hook_event_name":"StopFailure","error":"server_error","last_assistant_message":"API Error: 500 …"}
```

The others are in the transcript. The `Notification` hook is no state signal: it came 6.5 s after an approval appeared and
60 s after a turn ended [ran: claude-reminders].

### Messaging

`mia-mail` is a hook command that blocks until mia has a message, writes it to stderr and exits with code 2. With
`asyncRewake` it runs in the background and [wakes the agent][cc-async] (D). A delivered message counts as a prompt, so
`UserPromptSubmit` starts the next waiter. Its `prompt` field contains the message, which is mia's receipt.

| State | What happens to the message [ran: claude-wake] |
| --- | --- |
| Ready, idle, interrupted, after an API error or `/clear` | a new turn starts at once |
| Half-typed text in the box | the same, and the draft stays untouched |
| Text is streaming | a new turn follows directly after this one |
| Tool running, approval or question open | nothing is answered or closed; the message arrives with the tool result |
| Not running | start it with `--resume <id>` and the same hooks, then deliver as above |

The model reads it in a system reminder that says it is not user input and must not count as approval. The user sees only
the line "Stop hook feedback". `rewakeSummary` and `rewakeMessage` change that line and the prefix the model sees (tested,
but marked internal in the program), so mia should show the text itself.

Other ways, and why they are second choice:

- **Other hooks can add context** (D): `additionalContext` from `SessionStart`, `UserPromptSubmit`, `PreToolUse` and
  `PostToolUse` reaches the model in the same turn [ran: claude-hook_context]. Good for mail that should arrive **during**
  a long turn. A `Stop` hook can hand over mail too, best as `additionalContext`; `decision: "block"` is shown to the user
  as a hook problem. After 8 continuations in a row Claude Code stops anyway [ran: claude-hook_stop].
- **The session's inbox socket**, which Claude Code's own `SendMessage` uses. It works in every state and shows the text
  [ran: claude-inbox]. The socket is [documented][cc-cross], the message line is not; this is what one session sent
  [ran: claude-inbox_capture]:
  `{"msgV":1,"msg_id":"<uuid>","type":"user","message":{"role":"user","content":"…"},"priority":"next","from":"…"}`.
  A session that bypasses permissions holds such messages for the user, unless `crossSessionInbound` is `accept`
  [ran: claude-inbox_bypass, claude-inbox_accept].

### Stopping

| | Turn running | Idle | Background command running |
| --- | --- | --- | --- |
| Escape, or Ctrl+C once | turn ends, `Interrupt`, tool killed | nothing | nothing |
| Ctrl+C twice | only the turn ends | exits 0 | **asks first** |
| Ctrl+D twice, or `/exit` | exits 0 | exits 0 | **asks first** |
| SIGTERM | exits 143 | exits 143 | exits 143, command killed |
| Terminal closed | exits 0 or 129 | exits 0 or 129 | exits, command killed |

[ran: claude-stop_streaming, claude-stop_tool, claude-stop_idle, claude-stop_background]. **SIGTERM is the clean way to end the
program**: it never asks, `SessionEnd` still runs, and the exit took less than a second. To end only the turn, mia has to send
Escape, and only while the state is `working`. At an approval, Escape refuses the tool and ends the turn.

After any of these, even SIGKILL, `--resume` works [ran: claude-stop_resume]. Finished turns are complete, an open tool call
or approval counts as interrupted. A half-streamed reply and **messages the user had queued by typing are lost**.

## Codex

### Launch

```sh
codex app-server --listen unix://<private dir>/codex.sock \
  -c 'mcp_servers.mia={…}' -c 'developer_instructions="…"'          # started by mia, one per terminal
codex [resume <id>] --remote unix://<private dir>/codex.sock \
  [-m <model>] [-c model_reasoning_effort=…] [-a <policy>] [-s <sandbox>] [-C <folder>]   # in the terminal
```

mia also connects to the socket. It carries the [app-server protocol][cx-app] in WebSocket frames; both `--listen unix://`
and `--remote unix://` are documented. No user file is changed by these flags, and no hooks are needed.

- **The session id** arrives in `thread/started` as soon as the terminal opens, before any prompt [ran: codex-shared_new].
  It cannot be chosen in advance.
- **Subscribing:** `thread/status/changed` reaches every client. The other events and the approval requests need
  `thread/resume {threadId, excludeTurns: true}`, which fails with "no rollout found" until the first turn has started.
  Calling it on the first `active` status worked [ran: codex-shared_new].
- **mia can also create the session** with `thread/start`, but the terminal can only join after the first turn
  [ran: codex-shared].
- Model, effort, approval policy and sandbox work as flags of the terminal. For instructions the server's setting won over
  the terminal's; MCP servers belong on the server too [ran: codex-shared_new].
- **One server per terminal.** After `/clear` a new `thread/started` tells mia the new id, and with several terminals on
  one server mia could not tell whose it is.

What a resume brings back [ran: codex-launch, codex-switch]: model, effort, verbosity, approval policy, sandbox and
instructions. `-c mcp_servers.…` has to be passed again. New `developer_instructions` did not reach the model on resume.

### First-run screens

Tested with the provider in the user's `config.toml`, so without sign-in. A plain folder shows nothing. A repository with a
`.codex/` folder shows **"Trust this folder?"** once, reported as OSC 7501 `blocked`, `permission`, `id=startup/trust` (O),
in both setups [ran: codex-firstrun, codex-shared_trust].

> **Pitfall:** `thread/start` with a `cwd` and a writable sandbox marks the folder as trusted in the user's `config.toml`,
> without asking ([source][cx-trust]; the question no longer appeared [ran: codex-shared_trust]). This also affects chat
> mode. For an unknown folder, let the terminal ask first, or ask the user in mia.

### Following

| State | App-server event (D) | OSC 7501 (O) | Hook (D) |
| --- | --- | --- | --- |
| Trust question | none | `blocked`, `startup/trust` | none |
| Ready, new session | `thread/started` | `idle` | none: `SessionStart` only comes with the first prompt |
| Working | status `active`, `turn/started` | `working` | `UserPromptSubmit` |
| Waiting for approval | flag `waitingOnApproval`, `item/commandExecution/requestApproval` | `blocked`, `permission` | `PermissionRequest` |
| Waiting for an answer | flag `waitingOnUserInput`, `item/tool/requestUserInput` | `blocked`, `question` | `PreToolUse`, `request_user_input` |
| Turn finished | status `idle`, `turn/completed` `completed` | `done` | `Stop` |
| Finished, a command still runs | `idle`, but its `commandExecution` item has no `item/completed` yet; `thread/backgroundTerminals/list` (D, experimental) | `done` | nothing |
| Finished, with an open question that did not stop the turn | `agentMessage` item with `delivery: "async"` and `questions` (O) | `done` | `PreToolUse`, `request_user_input_async` |
| Interrupted | `turn/completed` `interrupted` | `idle` | `Interrupt` |
| API error | status `systemError`, `turn/completed` `failed` with `codexErrorInfo` | `error` | **none** |
| Terminal exited | none; the session goes on | `clear` | none until the server ends |
| Server died | connection closes; the terminal says "Reconnecting" and stays | nothing | nothing |

[ran: codex-shared, codex-shared_new, codex-shared_background, codex-states]. An approval is offered to both clients; the
first answer counts, and `serverRequest/resolved` tells the other. Both directions were tested. Typing in the box turns
OSC 7501 `done` or `error` into `idle`, so `idle` does not mean that a new turn ended.

### Messaging

`turn/start {threadId, input: [], toolOutput: {name, namespace: "mia", kind: "delegation", output}}`, as in chat mode.

| State | What happens to the message |
| --- | --- |
| Idle, or after an API error | a new turn starts at once [ran: codex-shared] |
| Half-typed text in the terminal | the same, and the draft stays [ran: codex-shared] |
| Text is streaming, an approval or a question is open | same turn, after the text, the command or the answer; nothing is closed [ran: codex-shared] |
| No terminal open | a normal turn; the terminal shows it when it comes back [ran: codex-shared] |
| Nothing running | start the server, `thread/resume`, then the same call |

The terminal shows the full text under "Prompt". `codex queue --thread <id> --message <text> --remote unix://…` also works,
idle and working, but its text counts as the user's [ran: codex-queue].

### Stopping

- **Turn:** `turn/interrupt` from mia, or Escape or Ctrl+C in the terminal. The model's shell command **keeps running** as a
  "background terminal" after an interrupt [ran: codex-stop_tool]. `thread/backgroundTerminals/clean` ends it
  [read: [app-server][cx-app]].
- **Terminal only:** close it. The turn goes on in the server [ran: codex-shared].
- **Everything:** interrupt, then SIGTERM to the server. It exits with code 0 and runs `SessionEnd` [ran: codex-shared].
- In the terminal, `/quit` and Ctrl+D twice always exit. **Ctrl+C once exits when idle.** Codex never asks about running
  commands [ran: codex-stop_idle, codex-stop_background].
- Without the shared server, SIGTERM or closing the terminal kills Codex at once: no `SessionEnd`, no `clear`.

`codex resume <id>` works after all of these, also after SIGKILL. The model sees the interrupted turn, followed by a note
from Codex. Messages typed during the turn are kept, a half-streamed reply is lost [ran: codex-stop_resume].

### Without the shared server

If mia ever has to run Codex as a single process, hooks can travel in `-c 'hooks={…}'`. Codex skips them until they are
trusted. The hash it wants comes from `hooks/list` of an app-server started with the same flag, and can go along as
`state={"/<session-flags>/config.toml:stop:0:0"={trusted_hash="…"}}` (O). This ran in most `codex-*` transcripts and left
the user's own trusted hooks working [ran: codex-launch]. States then come from OSC 7501. Messages can only be typed, or
handed over by a `Stop` or tool hook at the end of a turn [ran: codex-hook_stop, codex-hook_context].

## If something is typed anyway

Bracketed paste plus Enter works, also in one write, with several lines and with 6000 characters [ran: claude-paste_idle,
codex-paste_idle]. The model always takes it as the user's words. The state decides what happens:

| State | Claude Code | Codex |
| --- | --- | --- |
| Idle | sent | sent |
| Working | queued, read with the next tool result or in the next turn | the streaming reply is **cut off** and the message read at once |
| Approval open | queued, the approval stays open | the text is dropped and **Enter approves the command** |
| Question open | becomes the **answer** | **picks the first option**, with the text as a note |
| Half-typed text | both are sent as **one message** | the same |

[ran: `claude-paste_*`, `codex-paste_*`]. Typing would be safe only if the last state is `idle`, `done` or `working`, no approval
or question hook is unanswered, and the user has not typed since their last Enter, which mia knows because the keys pass
through it. An approval can still appear between the check and Enter. That gap can be closed: Codex runs the
`PermissionRequest` hook before it shows the approval, so mia can delay the hook's reply until its own typing is done
[ran: codex-paste_lock]. The opposite trap: right after a key press both CLIs hold a dialog back for a moment, so a key sent
as soon as the signal arrives is lost (in Codex for one second, [source][cx-delay]). All this is one more reason not to type.

## Moving between chat view and terminal

Chat view means `claude -p` or `codex app-server`. The same session id was resumed in both directions, each time after the
other side had closed [ran: claude-switch, codex-switch]:

| | Claude Code | Codex |
| --- | --- | --- |
| History, both ways | complete | complete |
| Model | kept | kept |
| Effort | **lost**: back to the default | kept |
| Permission mode | **not taken over** in either direction; the terminal goes back to the last mode it had there | kept, sandbox too |
| Extra instructions | kept; new text ignored until compaction | kept; new text ignored |
| MCP servers, hooks | pass again | pass again |
| Background commands | end with the process | end with the server |
| Open approval, running turn | interrupted | interrupted; with a shared server both go on |
| Messages queued by typing | lost | kept |

**So mia should pass all flags on every start**, whichever mode comes next.

**Both modes at once:**

- **Claude Code** allows it without a warning, and the session splits: neither side sees the other's turns, and the later
  resume kept only the terminal's branch, so the chat turns were gone [ran: claude-both]. The docs say the same
  ([sessions][cc-sessions]). mia must hold a lock per session id, and end one mode before starting the other.
- **Codex** with two processes refuses: `thread … already has an active writer` for the app-server, and "This conversation is
  open in another app" in the terminal [ran: codex-both]. **With the shared server both modes work at once**, so switching
  is only opening or closing the terminal; nothing is lost and a running turn goes on [ran: codex-shared].

## Hook cost and broken hooks

A turn with one tool call runs 4 hooks. With `curl` as the command this cost about 60 ms per turn in Claude Code and 35 ms in
Codex, or 10 to 15 ms per hook [ran: claude-overhead, codex-overhead].

| The command | Claude Code | Codex |
| --- | --- | --- |
| hangs | that step waits for the timeout: 600 s by default, 30 s for `UserPromptSubmit` and `Interrupt` | the same: 600 s, 1 s for `SessionEnd` and `Interrupt` |
| exits with an error, or is missing | the turn goes on; the user sees a line for every failure | the same |
| exits with code 2 | **blocks** the prompt, tool or stop (D) | the same (D, not tested) |

[ran: `*-hook_hangs`, `*-hook_fails`, `*-hook_missing`, `*-hook_server_gone`]. So `mia-hook` should set a short timeout, always exit
with 0, and print nothing when mia is gone.

## Signals not to use

- **Transcript files.** Both vendors say the format is internal and changes ([Claude Code][cc-sessions], [Codex][cx-hooks]).
  They do not show that an approval is open, and in Claude Code the end of a turn came 0.14 s after the hook
  [ran: claude-transcript, codex-transcript].
- **Window title.** Text for people. Claude Code only marks working or not, Codex writes "Action Required"
  [ran: claude-states_plain, codex-states_plain].
- **OSC 9 and OSC 777 notifications.** Neither CLI sent any until a setting asked for it, and they only carry text. In Claude
  Code they came with a delay [ran: claude-notify, codex-notify]. No run contained OSC 9;4 progress or a bell.
- **Codex `notify`.** Only reports finished turns, also those of the hidden session that writes the title, and replaces the
  user's own `notify` setting [ran: codex-notify].

## What stays unknown

mia should show these as unknown:

- Claude Code's theme, API key, sign-in and security screens. No signal at all; only the missing `idle` shows it.
- Codex **without** the shared server: a command that outlives its turn, and an open question that did not stop the turn. Both
  look like `done` [ran: codex-stop_background, codex-states].
- Any program that was killed: the last report stays. mia has to clear the state when the process ends.

## Reproduce

[`Dockerfile`](claude-codex-terminal/Dockerfile) adds the terminal emulator `@xterm/headless` to the image of the first study.
[`kit/`](claude-codex-terminal/kit/) has the recorder (`term.mjs`), the launch commands (`agents.mjs`) and the
scenes. It uses the first study's [`mock.mjs`](claude-codex/kit/mock.mjs), which gained a few scenarios.

```sh
docker build -t mia-spike-cc-agents:cc2.1.357-codex0.180.0 - < ../claude-codex/Dockerfile
docker build -t mia-spike-cc-terminal:cc2.1.357-codex0.180.0 - < Dockerfile
docker network create --internal --subnet <a free /24> mia-spike-cc-net
kit/all.sh                    # everything, about 15 minutes, into out/
kit/run.sh 1 codex shared     # one scene
node kit/publish.mjs          # out/ to transcripts/, without host details
```

The kit itself looks at the screen to know when to press the next key, for example in the first-run screens. No recommended
signal rests on that.

## Not covered

- Real accounts: sign-in screens, usage limits, and how real models react to delivered messages.
- macOS and Windows. Claude Code's inbox and Codex's `unix://` differ there.
- tmux between mia and the CLI, several Codex terminals on one server for long, and very long sessions.
- Commands other than `/clear`, `/compact`, `/branch` and `/fork`; subagents and plan mode.

[osc]: https://www.superlogical.com/rex/docs/build/program-status
[cc-term]: https://code.claude.com/docs/en/terminal-config#see-session-status-in-your-terminal
[cc-sessions]: https://code.claude.com/docs/en/sessions
[cc-prompt]: https://code.claude.com/docs/en/cli-reference#system-prompt-flags-in-resumed-conversations
[cc-async]: https://code.claude.com/docs/en/hooks#run-hooks-in-the-background
[cc-cross]: https://code.claude.com/docs/en/cross-session-messaging#the-sessions-inbox-socket
[cx-app]: https://learn.chatgpt.com/docs/app-server
[cx-hooks]: https://learn.chatgpt.com/docs/hooks
[cx-term]: https://github.com/openai/codex/blob/cc8ab2ea5654c15673ca3095fee461c88429a0c3/codex-rs/tui/src/terminal_capabilities.rs#L590
[cx-trust]: https://github.com/openai/codex/blob/cc8ab2ea5654c15673ca3095fee461c88429a0c3/codex-rs/app-server/src/request_processors/thread_processor.rs#L1665
[cx-delay]: https://github.com/openai/codex/blob/cc8ab2ea5654c15673ca3095fee461c88429a0c3/codex-rs/tui/src/bottom_pane/mod.rs#L266
