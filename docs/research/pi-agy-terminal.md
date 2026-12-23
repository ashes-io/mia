# How mia follows and messages Pi and Antigravity CLI in a terminal

Research for "How does mia follow and message Pi and Antigravity CLI in a terminal?" (issue 19). Checked on 2026-12-23 against Pi 1.11.0 and Antigravity CLI (`agy`) 1.6.3, running their normal interface on a pseudo-terminal. The structured interfaces are in [pi-agy.md](pi-agy.md). This file reports facts and what follows from them; it does not decide mia's design.

## Short answer

- **Both CLIs declare their state to the terminal.** They send [OSC 7501](https://www.superlogical.com/rex/docs/build/program-status), an escape sequence with the states `idle`, `working`, `blocked`, `done` and `error`. mia's terminal has to answer one support query, and then never needs to read the screen.
- **Pi: load a mia extension with `-e`.** It reports every event over a socket and delivers messages in every state, without typing anything. Session, model, instructions and MCP servers are all set by flags or by the extension.
- **agy: give each session its own mia folder with `--add-dir`.** Hooks and instructions in that folder load for that session only. The user's configuration and the project stay untouched. An MCP server in it works only **from the second turn on**.
- **agy is messaged in two ways.** During a turn, a hook hands over waiting mail. When idle, mia has to paste the message and press Enter.
- **Never type into agy while it is `blocked`.** On an approval prompt a pasted message was dropped and the Enter after it approved the command (T:`agy-mail-into-approval`). A typed `1` approved it at once (T:`agy-typed-into-approval`).
- **agy's API failures are declared after all.** The `Stop` hook gets `terminationReason: "ERROR"`, in the terminal and over ACP.
- **A session can move between the chat view and the terminal, in both directions, one at a time.** History moves. Some settings don't, and mia must pass them again.
- **Neither CLI protects a session that is open twice.** In both, one side's messages vanished from the conversation. mia has to prevent it.

## Sources, and what was run

| Key | Source |
| --- | --- |
| **P:`path`** | [earendil-works/pi](https://github.com/earendil-works/pi/tree/968e93846beaa5c881d32ed95dd8b7be072e323f/packages/coding-agent) at v1.11.0, under `packages/coding-agent/` |
| **A:`page`** | `https://antigravity.google/docs/<page>.md`, Google's official docs |
| **AC** | [agy's changelog](https://github.com/google-antigravity/antigravity-cli/blob/bd19bb8ddc09cb755b6f1c9e311b501013d4200d/CHANGELOG.md), cited by version |
| **T:`name`** | A recording made for this ticket: [`pi-agy-terminal/transcripts/<name>.jsonl`](pi-agy-terminal/transcripts), with the rendered screens in `<name>.screens.txt` |

A **T** source means I ran it: the real CLI on a real pseudo-terminal, in a container without internet, against the mock server. Everything else is read, not run. In transcripts, `>` is what was typed, `<` an escape sequence from the CLI, `ext` a report from the Pi extension, `hook` a report from an agy hook, `#` a note. Long texts are shortened. The 32 runs behind the two stop tables are summed up in `pi-stops.jsonl` and `agy-stops.jsonl`, and only a few of their screens are kept.

The tables below mark each signal as **documented** or **observed**. "Changelog" means that Google's changelog describes it, but no page of the docs does.

## Launch

### Commands

```sh
# Pi. The session id is mia's own choice; the same command resumes it later.
MIA_SOCK=<socket> pi --session-id <id> --provider <p> --model <m> --thinking <level> \
  -e <mia extension> --append-system-prompt <text or file>

# agy, new session, then resume
agy --add-dir <mia folder> --model <m> --effort <level> --mode <mode>
agy --add-dir <mia folder> --conversation <id>
```

mia's terminal must reply to `ESC ] 7501 ; ? ST` with the same bytes. `PI_PROGRAM_STATUS=1` and `AGY_CLI_OSC7501=on` send the reports without asking (P:`docs/terminal-setup.md`, AC 1.4.0).

### What is set where

| | Pi | agy |
| --- | --- | --- |
| Model, thinking | `--model`, `--thinking` | `--model`, `--effort` |
| Permission mode | none; mia's extension asks | `--mode`, or `--settings '{"toolPermission":…}'` |
| Instructions | `--append-system-prompt` | `AGENTS.md` in the mia folder; it arrived in the system prompt |
| MCP server | `pi.registerMcpServer` in the extension | `.agents/mcp_config.json` in the mia folder, from the second turn on |
| Hooks | the extension | `.agents/hooks.json` in the mia folder |
| Any other setting | flags | `--settings` with inline JSON, never saved |
| Session id | **chosen in advance** with `--session-id` | **learned** from the first hook, after the first prompt |
| Resume | the same `--session-id`, or `--session` | `--conversation <id>` |

(P:`docs/cli.md`, A:`cli/reference`, A:`customization-discovery`; T:`pi-launch`, T:`pi-launch-resumed`, T:`agy-launch`.)

- agy's added folder is documented: `agy` reads `AGENTS.md` and `.agents/` in "any folder that you add with `--add-dir`" (A:`customization-discovery`). Hooks from the user's configuration and from the project still ran beside mia's (T:`agy-coexist`). The agent sees the folder as part of its workspace, so nothing private belongs in it.
- **A wrong id does not fail in agy.** It prints a warning and starts a new conversation (T:`agy-chosen-id`). mia should compare the first `conversationId` with the one it asked for.
- `/clear` in agy and `/new` in Pi start another session in the same terminal. The next hook or `session_start` carries the new id (T:`agy-coexist`, T:`pi-new-session`).
- Processes the agent starts inherit mia's environment variables, so a socket address or token placed there is visible to the agent's shell.

### Giving agy a mia tool

| Way | Works from | Catch | Transcript |
| --- | --- | --- | --- |
| MCP server in the mia folder | **the second turn**, also when resuming | it starts with the first prompt | `agy-mcp-in-folder*` |
| MCP server in the user's `~/.gemini/config/mcp_config.json` | the first turn | changes the user's configuration | `agy-mcp-in-user-config` |
| A `mia` shell command, allowed with `--settings '{"permissions":{"allow":["command(mia)"]}}'` | the first turn | **replaces the user's own permission rules** for the session, so mia must pass those along too | `agy-command-allowed` |
| The same command without a rule | the first turn | agy asks before each use, unless the user picks "always allow" | `agy-command-allowed-by-hook` |

With the rule, `mia send x; touch y` still asked: agy checks every part of a compound command. A `PreToolUse` hook that returned only `permissionOverrides` didn't avoid the question.

For the MCP server I also tried waiting 10 seconds before the first prompt, a hook that waits, a plugin in the folder, and the `eager` option. None made it available in the first turn. These were quick probes, and I kept no recording of them.

### First-run screens

| Screen | Who sees it | Avoid it |
| --- | --- | --- |
| Pi: none | a new user lands in the editor, with a warning if no model is set up (T:`pi-first-run`) | – |
| Pi: project trust | anyone, in a project with its own `.pi` settings and no saved decision (T:`pi-trust`) | `--approve` or `--no-approve`, for this run only |
| agy: sign-in | a user who never signed in (T:`agy-signed-out`) | let the user finish it |
| agy: color scheme, then terms and data use | a new user, once (T:`agy-first-run`) | let the user finish it |
| agy: folder trust | **everyone, for every new folder** | `--settings '{"trustedWorkspaces":["<folder>"]}'`, not saved (T:`agy-trust-settings`) |

- **A git worktree of a trusted repository asks again** (T:`agy-trust-worktree`). If mia creates worktrees, agy asks in each one. Passing the folder through `--settings` skips the question, but it is a trust decision, so the user should have made it in mia first.
- mia's own folder caused no question.
- All of these screens report `blocked`, with a `kind` of `auth`, `question` or `permission`.

## Following

### The signal for each state

| State | Pi: extension event (documented) | agy: hook (documented) | OSC 7501, both |
| --- | --- | --- | --- |
| Working | `agent_start` | `PreInvocation` | `working` |
| Finished | `agent_settled` | `Stop` with `NO_TOOL_CALL` | `done` |
| Waiting for an approval | mia's own gate asks, so it knows; also `ui_prompt_start` | **none** | `blocked`, `kind=permission` |
| Waiting for an answer | `ui_prompt_start` | `PreToolUse` for `ask_question`, until its `PostToolUse` | `blocked`, `kind=question` |
| Failed with an API error | `message_end` with `stopReason: "error"`, then `agent_settled` | `Stop` with `terminationReason: "ERROR"` and `error` | `error` |
| Interrupted | `agent_settled` with `aborted: true` | **none** | `idle` straight after `working` |
| Exited | `session_shutdown` | none | the process's exit is the signal |

(P:`docs/extensions.md`, P:`docs/terminal-setup.md`, A:`hooks`, AC 1.4.0; T:`pi-states`, T:`pi-no-extension`, T:`agy-states`, T:`agy-error-*`.)

**What to rely on.** For Pi, the extension: it is documented, complete, and names the session. OSC 7501 agreed with it in every run and also works without an extension. For agy, OSC 7501 is the only signal that covers every state, and only the changelog describes it. Hooks are documented and add the session id, the tool and the error, but say nothing about approvals and interruptions.

Details that matter:

- **`idle` has two meanings in agy.** It follows an interruption or a denied tool, and it can also replace `done` once the user types. During a turn, only `working` or `blocked` followed by `idle` means that the turn was stopped.
- **agy's `Stop` isn't always the end.** With a queued message, `Stop` ran and the next turn began at once, while OSC 7501 stayed `working` (T:`agy-mail`). `Stop` also has `fullyIdle`, which is `false` while background tasks run.
- **`Stop` didn't run after Esc or a denied tool**, although a `USER_CANCELED` reason is documented.
- **Pi retries before it gives up.** Each attempt has its own `agent_end`. Only `agent_settled` and OSC 7501 `error` mean the failure is final.
- **agy's approval prompt has a documented signal too**, but at a price: a `statusLine` command gets `tool_confirmation_pending` (A:`cli/statusline`). Setting one for the session replaces the user's own status line.

### What each report carries

| Report | Data |
| --- | --- |
| Pi `session_start` | reason, session id and file, model, thinking level |
| Pi `message_end` | role, text, `stopReason`, `errorMessage`, `usage` |
| Pi `tool_execution_start`, `…_end` | call id, tool name, arguments, result, `isError` |
| agy, every hook | `conversationId`, `cwd`, `modelName`, `lastUserInput`, `transcriptPath` |
| agy `PreToolUse`, `PostToolUse` | the call's `id`, `name` and `args`, then `result` and `error` |
| agy `Stop` | `terminationReason`, `error`, `fullyIdle`, `continuationActive` |
| OSC 7501 | `state`, `app`, `kind`, `msg`; agy adds `title` |
| OSC 7577, Pi only | the exact command that resumes the session, if mia sets `OSC7577_TOKEN` (P:`docs/terminal-setup.md`) |

In OSC 7501, `msg` is display text: the first line of an error, the question, or, from agy, the command to approve and the first line of its reply. It isn't for decisions.

### Other terminal signals

| Signal | Pi | agy |
| --- | --- | --- |
| Window title | `π - <folder>`; no state | `⚑ 1 needs you · …` while an approval or question is open; display text, and undocumented |
| OSC 9 and bell | none | with `"notifications": true`: the same text for finished, failed and interrupted |
| OSC 9;4 | none seen | with `AGY_CLI_OSC94=on`: a warning state when blocked, an error state after a failure (A:`cli/statusline`) |
| OSC 777 | none | none |

OSC 7501 says more than any of these.

### Transcript files

- **Pi:** a documented JSONL session file (P:`docs/session-format.md`), written during the turn, with `stopReason` and errors. It is good for reading a conversation back.
- **agy:** `transcript.jsonl`, whose path every hook carries. After an HTTP 500 it held only the user's prompt and **no trace of the failure** (T:`agy-error-500`). It can't tell a failed turn from a running one.

## Messaging

### Pi: always through the extension

The extension calls `pi.sendMessage` with a custom type, so the session records it as mia's message and not as the user's (P:`docs/extensions.md`).

| Receiver | What happened | Transcript |
| --- | --- | --- |
| Idle | a turn starts | `pi-mail` |
| Idle, half-typed text in the box | a turn starts, **the draft stays** | `pi-mail` |
| A tool is running | heard at the next model call, in the same run | `pi-mail` |
| Text is streaming | the reply finishes, then Pi answers the message in the same run | `pi-mail` |
| Approval open | waits; the dialog is untouched; heard after the answer | `pi-mail-during-approval` |
| Not running | `pi --session <id> … "<message>"` starts with it | `pi-wake-2` |

`deliverAs: "followUp"` waits until the agent would stop. `pi.sendUserMessage` works too, but looks like the user's own words. Pasting is never needed, and pasting into an open dialog had the same result as in agy: the text was lost and Enter chose "Allow".

mia can also answer an approval itself: the extension closes the dialog when mia's answer arrives first (T:`pi-states`).

### agy: a hook during a turn, the keyboard when idle

| Receiver | Way in | Transcript |
| --- | --- | --- |
| Working | `PreInvocation` hook returns `injectSteps` with a `systemMessage`; heard at that model call | `agy-mail` |
| Finishing its turn | `Stop` hook returns `{"decision":"continue","reason":"<message>"}`; the turn goes on, **a draft stays** | `agy-mail` |
| Approval or question open | leave the mail for the `PreInvocation` hook; **type nothing** | `agy-mail-during-approval` |
| Idle, empty box | bracketed paste, then Enter | `agy-mail` |
| Idle, half-typed text in the box | **no safe way**: the draft and the message were sent as one | `agy-mail` |
| Not running | `agy --conversation <id> … -i "<message>"` starts with it | `agy-wake-2` |

Both hook replies are documented (A:`hooks`). The model sees them as a `<SYSTEM_MESSAGE>` "not actually sent by the user". A pasted message looks like the user's words, so it needs the `<bot_message>` label from [pi-agy.md](pi-agy.md#labelling-the-sender).

A 13 kB paste with Enter right behind it arrived whole (T:`agy-big-paste`). Pasting during a turn also works: agy queues it as a prompt of its own, or puts it into the running turn with `"queuedMessages": "send-immediately"` (T:`agy-mail-now`). The hooks are safer, because nothing is typed.

### When it is safe to type into agy

All of these come from declared signals or from mia's own knowledge, not from the screen:

1. The last OSC 7501 state is `idle` or `done`. I didn't try typing after an `error`.
2. The user has pressed no key in this terminal since the last `working`. mia passes every key on, so it knows. A key could have left a draft or opened a menu.
3. mia holds the user's keys back while it writes.
4. mia pastes, checks that the state is still `idle` or `done`, and only then sends Enter. A paste alone changed nothing on an approval prompt; Enter did.
5. `working`, or a `PreInvocation` whose `lastUserInput` is the message, confirms delivery.

If rule 2 fails, the mail waits: the user's next prompt starts a turn, and the hook delivers it there. A small risk remains, since agy can start a turn by itself when a background task ends.

### agy has a better way in, but not for mia yet

`agentapi send-message <conversation id> "<text>"` is agy's own command for messages between its agents. It woke an idle session, left the draft alone, joined a running turn, and reached the model as a system message (T:`agy-agentapi`). It needs an address and a token that agy gives only to commands the agent runs. For this test, the agent ran a command that saved both to a file. Hooks, the status line and MCP servers didn't get them, and I found no way to set them at launch. A `mia` command run by the agent would get them, but reusing them outside that command is not something Google describes. Only agy's built-in skill files and help text mention the command at all.

## Stopping

| Way | Pi | agy |
| --- | --- | --- |
| End the turn | Esc | Esc or Ctrl+C |
| Ctrl+C twice | exits, also during a turn | exits when idle; during a turn the first one only interrupts |
| Ctrl+D | exits | asks for a second one; twice exits |
| `/quit`, `/exit` | exits, also during a turn | exits, also during a turn |
| **SIGTERM** or SIGHUP | **exits with 0, terminal restored** | **exits with 0, terminal restored** |
| SIGINT | dies at once, terminal modes left on | exits with 0 |
| SIGKILL | dies at once | dies at once |

(T:`pi-stops`, T:`agy-stops`: every way, idle and during a turn.) SIGTERM is the one that works for both in every state, and took under half a second. `ctx.shutdown()` in a Pi extension waits until the agent is idle.

After every one of them, SIGKILL included, the session could be resumed with its history. The half-finished reply is less certain. Pi kept it when it could exit cleanly, but not after SIGINT or SIGKILL. agy kept it even after SIGKILL, but dropped it when Ctrl+C had interrupted the turn first (screens in `*-stop-busy-*-resumed.screens.txt`).

## Hooks that cost, hang or fail

**agy.** Seven hooks run in a turn with one tool call, one after the other:

| Hook command | Turn time, median of 12 (range) |
| --- | --- |
| none | 159 ms (83–567) |
| `true` | 117 ms (99–250) |
| `/bin/sh` script | 118 ms (100–317) |
| Python script | 167 ms (117–350) |

**No cost could be measured.** The turns without hooks were slower than those with `true`, so the differences are noise from a shared machine (T:`agy-hooks-none`, `-true`, `-sh`, `-python`). Failures cost more:

- **A hanging hook stalls the agent.** Each one waits for its timeout, 30 seconds by default, so a turn like this could lose three and a half minutes. With `timeout: 2` it took 14 to 16 seconds (T:`agy-hooks-hang`). Esc still interrupts.
- **A missing command, exit code 1 or invalid JSON is ignored**, and nothing appears on screen (T:`agy-hooks-missing`, `-exit1`, `-badjson`). mia then silently loses that report, while OSC 7501 keeps working.
- So the hook should only hand its input to mia and return, with a short `timeout`.
- For `PreToolUse`, printing nothing leaves the decision to agy. `auto_approve` skipped the prompt and `deny` refused with a reason, after which the turn went on (T:`agy-approve-by-hook`). mia could therefore show approvals in its own window.

**Pi.** The extension runs inside Pi, so no process starts per event. I didn't time it.

- **A missing extension file, or one that throws while loading, stops Pi from starting**, with exit code 1 (T:`pi-broken-missing`, T:`pi-broken-throws`).
- **An event handler that never returns freezes the turn**, and Esc didn't free it (T:`pi-broken-hangs`). Handlers must not wait for mia.
- A handler that throws only shows an error. A missing socket changed nothing.

## Moving a session between the chat view and the terminal

The chat view means `pi --mode rpc` and `agy acp`. Both directions worked for both CLIs, with the same session id (T:`pi-switch-*`, T:`agy-switch-*`).

| | Pi | agy |
| --- | --- | --- |
| History | kept | kept |
| Model, thinking level | **kept** in the session | **lost**: falls back to the user's default |
| Permission mode | mia's extension decides | **lost**: falls back to the default |
| Extra instructions | lost: pass `--append-system-prompt` again | those set through ACP's `_meta` **stay**, also in the terminal; those in the mia folder need `--add-dir` again |
| MCP servers | lost: register again | those passed over ACP are lost; those in the mia folder need `--add-dir` again |
| "Always allow" for this session | lost with the process | not tested |
| Queued message, open approval, running tool | lost | lost |

So mia should keep these settings with the session and pass them on every launch, and switch only when the session is idle. After a chat process was killed with an approval open, the terminal opened the session at rest, with the unanswered call in the history and no prompt (T:`agy-switch-busy-2-terminal`).

**Opening a session twice loses messages.** Each process keeps its own copy of the history and doesn't see the other's:

- **Pi:** both write to one file, which then holds two branches. On reopening, only the branch written last is active (T:`pi-both-reopened`). The other can still be reached with `/tree`.
- **agy:** both write the same step numbers, and a message sent from the chat view was gone afterwards (T:`agy-both-reopened`).
- **Only a second agy terminal shows a warning**, and it still opens. `agy acp` doesn't register: `agy conversations list` called its open session `idle` (T:`agy-both-again-acp`).

## Surprises for an adapter

- **agy:** `PreToolUse` runs for every tool, before agy decides whether to ask. It is not a sign of an approval.
- **agy:** the session id doesn't exist before the first prompt. A session that never got one leaves nothing to resume.
- **Pi:** `--provider` without `--model` is an error, also when resuming.
- **Pi:** `--session` opens a session in its own folder, not in the current one (P:`docs/sessions.md`).
- **Both:** they turn on the kitty keyboard protocol if the terminal offers it. Esc and Ctrl keys then have other byte sequences, and mia must encode the keys it sends accordingly.

Orca, which follows the same CLIs in terminals, reads agy's screen for prompts and a survey before it types, and warns that a digit in its note can answer a prompt ([source](https://github.com/stablyai/orca/blob/5df6ef08e37ff634f99ea3c99030336b4df2b04b/src/main/runtime/terminal/wait/antigravity-mail-screen-guard.ts), read, not run). That matches what happened here. The rules above avoid reading the screen.

## Running it offline

The kit reuses the image, mock and drivers of [pi-agy](pi-agy): [`Dockerfile`](pi-agy-terminal/Dockerfile), [`mock/`](pi-agy-terminal/mock), and in [`drive/`](pi-agy-terminal/drive) the terminal (`term.py`), the scenarios, the Pi extension (`mia_term.ts`) and the hook recorder (`hook.py`).

```sh
docker build -t mia-spike-pa-agents:pi1.11.0-agy1.6.3 ../pi-agy
docker build -t mia-spike-pa-term:pi1.11.0-agy1.6.3 .
sh run.sh up && sh all.sh; sh run.sh down
```

**Not covered:**

- **agy signed in with a Google account**, its `auto` mode, and the shared server (`agy --server`), which needs that sign-in.
- **agy's feedback survey and announcement cards.** They come from Google's servers and never appeared. The changelog says pasting dismisses the survey without answering it (AC 1.5.32).
- **Menus the user has open** (settings, model picker) while mia types; rule 2 is there for them.
- **Windows and macOS, subagents, and compaction.**
