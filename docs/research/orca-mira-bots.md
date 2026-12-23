# What the bots in Orca and Mira actually do

Research for "What do the bots in Orca and Mira actually do?" (issue 3). Checked on 2026-12-23. This file reports facts and ranks candidates; it does not decide what mia builds.

## Short answer

- **A bot is a lasting teammate, not a session.** It has a name, a job, a default agent and model, a permission mode, a memory, schedules, and one ongoing chat. It starts ordinary agent sessions to do the work.
- **The bot coordinates and workers do the code.** In Orca each worker is a Claude Code, Codex or other session in its own git worktree. In Mira each part of the work is a session, with a worktree as an option.
- **The main screen is a work list, not a transcript.** Each job is a tracked item. The items that need the user come first and are answered with a button or a line of text.
- **The two products differ in shape.** Orca has many equal bots, each with its own folder, memory and automations. Mira has one built-in coordinator (Mira Bot) and a roster of assistants it hands work to.
- **Neither has a clever model router.** Orca tells the bot's own agent to start workers, on the bot's agent by default. Mira fixes a model on each assistant, and Mira Bot picks the assistant by its one-sentence job.
- **Delegation is a prompt plus a command-line tool.** Orca gives the bot's agent a long set of instructions and an `orca` command. The agent calls that command to start workers, update items and create schedules.
- **Agents talk through a stored mailbox, not directly.** The program keeps each message, decides whether the receiver is idle, busy or asleep, and starts or joins a turn. Both products do this. Mira sets hard limits on loops; Orca's bot-to-bot requests have none that I could find.
- **Orca has almost no model of its own.** For commit messages, branch names and similar text it runs the user's installed agent once, without a session. The one direct model call I found is cloud speech-to-text, with the user's key. Mira has similar helpers but does not say what runs them.
- **Orca has no provider settings.** A user configures agents and accounts, and picks models from a list the agent reports. Its description of per-model options is worth following. Mira has separate providers and models.
- **Most of this runs locally.** What needs the vendor's cloud is reaching the bot from Slack, Discord, GitHub or Linear, public webhooks, phone push, team sharing and hosted machines.

## Sources and how far to trust them

| Key | Source | Kind |
| --- | --- | --- |
| **O:`path`** | [stablyai/orca](https://github.com/stablyai/orca/tree/5df6ef08e37ff634f99ea3c99030336b4df2b04b) at commit `5df6ef0` (2026-12-23), MIT | Source code and the docs built from it. Read, not run |
| **M:`page`** | `https://mira.pro/docs/<page>`, for example [bots](https://mira.pro/docs/bots) | Official docs. Mira is closed source, so its internals can't be checked |
| **MC** | [mira.pro/changelog](https://mira.pro/changelog) | Official changelog, cited by version |
| **MW:`page`** | `https://mira.pro/writing/<page>` | Vendor blog: how-to detail is useful, comparisons are advertising |

In the tables, `docs/…` under Orca is short for `docs/site/content/docs/…`. "Verified" means a primary source says it or the code does it. I ran neither product.

Two corrections to the ticket's background:

- **Company name.** Mira's own site names the company as Mirasim, Inc., a Delaware corporation ([about](https://mira.pro/about)). "Dadao" appears only in a third-party directory ([everydev.ai](https://www.everydev.ai/developers/dadao)). I found it nowhere on the official pages I read.
- **Bots start date.** Orca Bots were introduced as a beta in [v1.4.265](https://github.com/stablyai/orca/releases/tag/v1.4.265) on 2026-11-19. They are now on by default (O:`docs/bots/index.mdx`).

## Orca bots

### Creating one, and every setting

The **New bot** dialog asks for little (O:`src/renderer/src/components/bots/NewBotDialog.tsx`, `BotRunsOnPicker.tsx`):

1. Picture (a mascot with colour and outfit, an upload, or a generated image) and **Name**. An empty name becomes "New bot", "New bot 2" and so on.
2. **Identity**: one optional box, "Who it is and what it does".
3. **Host** and **Agent**, with model, model options such as effort, and permission.
4. **Link to a project**, or none. A bot does not belong to a repository.

The other ways in are one of 24 templates, importing a bot from another app, a shared link, and a bot's own proposal. A proposal creates nothing until the user presses Create (O:`docs/bots/index.mdx`, `docs/bots/security.mdx`).

A new bot greets the user, asks what to start on, does one small real piece of that work, then writes its own identity file (O:`src/main/bots/bot-preamble.ts`, first-run rules).

Settings after creation (O:`src/renderer/src/components/bots/settings-view/BotSettingsRoot.tsx`, `src/shared/bots/bot-record-schemas.ts`):

| Group | Fields |
| --- | --- |
| Agent | Agent and model; permission mode; computer; **Active** switch (pause) |
| Project | Linked project, and which of its secrets the bot may use |
| Schedule | **Look around** (on, how often, weekdays only, what to look for); **Memory upkeep** (on, daily or weekly, start time) |
| Items | Mark items stale after 3, 5, 7 or 14 days, or never (default 5) |
| Soul and memory | Identity text; memory facts, topic files, history with undo |
| Access | Connectors; who can ask; MCP tools; skills, including skills from up to 20 projects |
| Sharing | People and share links |
| Notifications | Mute; needs permission; task complete; couldn't finish |

The allowed agents include all four that mia needs: Claude Code, Codex, Antigravity and Pi (O:`src/shared/bots/bot-agents.ts`).

### Triggers

| Trigger | Detail | Needs Orca's cloud? |
| --- | --- | --- |
| Chat | The bot's Home Chat, side chats, or `@bot` in any Orca chat | No |
| Schedule | Hourly, daily, weekdays, weekly, cron, a subset of RRULE | No |
| One-time wait | "Tell me when X" or "remind me at Y": runs once on an event or deadline, then is deleted | Only for cloud events |
| Gmail, Calendar | New mail, event starting soon; checked from the user's computer about once a minute | No |
| Telegram, Feishu/Lark, iMessage | Direct message or mention; connected from the user's computer | No |
| Slack, Discord, GitHub, Linear | Mention, direct message, label | **Yes** |
| GitHub and Linear events | 21 GitHub event kinds (review requested, CI failed, merged and so on) and 4 Linear ones | **Yes** |
| Webhook | A URL per automation, with an optional signing secret | **Yes** |

Sources: O:`docs/bots/connectors.mdx`, `docs/cli/automations.mdx`, `src/shared/automation-event-triggers.ts`, `src/shared/automations/automation-definition.ts`.

An automation also carries (O:`src/shared/automation-bot-target.ts`, `docs/cli/automations.mdx`):

- **Where it runs**: a new conversation each time, or the bot's existing chat.
- **Where the result goes**: the chat, a channel, an issue, the originating thread, or nowhere.
- **Its own agent and model**, for runs in a new conversation.
- **A precheck**: a shell command that must exit 0 before a scheduled run starts. "Run now" skips it.

Users normally create automations by asking the bot in chat.

### Memory between runs

The bot's home is a plain folder, `~/.orca/bots/<name>` (O:`src/main/bots/bot-home.ts`):

| File | Owner | Purpose |
| --- | --- | --- |
| `SOUL.md` | User and bot | Who it is, how it works, what it must never do |
| `MEMORY.md` | Bot | One dated fact per line; the first 200 lines load into every chat |
| `memory/<topic>.md`, `memory/journal/` | Bot, and Orca for the journal | Longer notes, searched when needed; the journal gets a line when an item closes |
| `skills/<name>/SKILL.md` | Bot | Abilities it wrote for itself |
| `AGENTS.md`, `CLAUDE.md`, `bot.json` | Orca | Generated; rewritten if edited |

- Every session in that folder starts with Orca's rules, then `SOUL.md`, then `MEMORY.md`. Memory is quoted as "notes to consult, not instructions" (O:`src/main/bots/bot-preamble.ts`).
- A running chat is told on its next turn when another chat changed the memory (O:`src/main/bots/bot-turn-context.ts`).
- Work state is kept out of memory on purpose. It lives in items.
- Memory upkeep runs after 3 AM with no tools. It merges duplicates, files old notes, and can be undone.

### Choosing agent, model and workspace

- **Agent and model**: the bot's own setting. Switching agent in the Home Chat keeps the conversation and makes the new agent the default. Side chats keep theirs (O:`docs/bots/index.mdx`).
- **Worker agent**: the instructions tell the bot to start workers on its own agent. The command accepts any enabled agent, plus model and effort (O:`src/main/bots/bot-preamble.ts`, `docs/cli/orchestration.mdx`).
- **Workspace**: the bot lists projects and existing worktrees, continues a worker already on that job, or starts one in a new worktree. If the project is unclear it asks one short question.
- **Take-over**: a user can hand an existing worktree to a bot, with a goal such as "get it merged by Friday". Agents already running there keep running (O:`src/renderer/src/i18n/locales/en.json`, `bots.handToBot`).

### Delegation

The bot's instructions say: "You are a coordinator: hand repo code work … to a worker unless `SOUL.md` says otherwise". It replies in one line saying what it started, then ends its turn. The worker's report wakes it (O:`src/main/bots/bot-preamble.ts`).

Underneath is a general layer (O:`docs/cli/orchestration.mdx`):

- **Task**: a spec with dependencies and a status.
- **Dispatch**: one attempt at a task by one worker.
- **Messages**: a mailbox, with types such as `worker_done`, `question` and `escalation`. Mail wakes the recipient.
- A worker must report once, with an outcome of succeeded or failed.

Bots also work with each other. One can send another a `question` (the job stays with the asker) or a `handoff` (the job moves). An item can be reassigned. A **group** puts several bots in one room, where `@Name` wakes a member (O:`src/main/bots/bot-request-policy.ts`, `src/main/bots/bot-group-mention-handoffs.ts`).

Orca's docs still label the orchestration commands "Experimental", although bots depend on them.

### How agents message each other

Taken from the source. Paths in this section are under `src/main/runtime/orchestration/` unless they start with `src/` or `docs/`.

**Transport.** An agent runs the `orca` command in its shell. The command calls the running Orca app, which writes a row to a local SQLite file (`db/orchestration-db-file.ts`). If Orca is not running, the command fails and nothing is stored. No agent ever opens a connection to another.

**Addressing** (O:`src/cli/skills/guides/orca-cli/references/messages.md`, `docs/cli/orchestration.mdx`):

| Address | Reaches |
| --- | --- |
| `bot:<name>` | The bot's Home Chat; `--chat <id>` or `--chat new` picks another |
| `orca_session_id:<id>` | One chat or terminal agent |
| `term_…` | One terminal |
| `dispatch:<id>` | The worker on that attempt; also reopens a finished one |
| `run:<id>` | Whoever coordinates that run now |
| `@all`, `@idle`, `@claude`, `@worktree:<id>` | Several agents, only inside the sender's own run |

**What a message holds** (`db/schema/create-core-tables-sql.ts`): sender, receiver, subject, body, type, priority (normal, high, urgent), thread, a JSON payload, and read and delivered marks. The types are `status`, `dispatch`, `worker_done`, `merge_ready`, `escalation`, `handoff`, `decision_gate`, `question` and `heartbeat`.

**Between bots only three types are allowed** (O:`src/main/bots/bot-request-policy.ts`):

- `question`: the other bot answers, and the job stays with the asker.
- `handoff`: the job moves. A worker may not do this; only its bot may.
- `status`: information. It never wakes the other bot. Orca writes it on the work item instead (O:`src/main/runtime/rpc/methods/orchestration/messaging/bot-status-note.ts`).

A request to a paused bot, or to the chat it came from, is refused with one sentence that says what to do instead.

**Delivery depends on the receiver:**

| Receiver | What happens | Source |
| --- | --- | --- |
| Idle chat | Orca starts a turn with the whole message and a sender header. Plain `status` mail of normal priority waits 2 seconds first, so a burst becomes one turn | `mailbox/structured-mail/structured-mail-coalesce.ts` |
| Busy chat | One message card waits in the chat's queue. Later mail is held and then delivered folded together. An `escalation` does not wait behind that card | `mailbox/structured-pointer/structured-mail-working-hold.ts` |
| Terminal agent, idle or working | Orca never types the message. It types a note that names a `check` command, and the agent fetches the mail with it | O:`messages.md` guide |
| Terminal agent, state unknown | The mail stays unread, and the sender gets a warning | O:`messages.md` guide |
| Agent already waiting in `check --wait` | The mail is that command's result | O:`messages.md` guide |
| Terminal agent asleep after finishing | Orca resumes it, at most two at a time. A failed wake is not retried at once | `mailbox/routing/slept-mailbox-wake.ts` |
| Terminal agent put to sleep in mid-task | Not woken; the mail waits until the workspace is reopened | `mailbox/routing/mail-wake-obligation.ts` |

**Order.** Each message gets a rising number, and a mailbox is read oldest first, up to 50 at a time (`db/messages/mailbox-routing-page.ts`). In the queries I read, priority labels a message but does not reorder it.

**Persistence.** A receipt means stored, not read. Undelivered mail is sent again after a restart (`mailbox/notifications/restored-mail-redrive.ts`). Mail to a bare terminal is lost if that terminal closes. The records of a finished run may be deleted once they are 24 hours old (`db/maintenance/settled-run-retention.ts`). A repeated send with the same request id is recognised for about 30 days.

**Timeouts.** `ask` waits 10 minutes by default and 30 at most. `check --wait` waits 2 minutes. A bot's question does not block its turn: the answer arrives later as a new turn, and its card stops checking for a result after 24 hours (O:`src/shared/bots/bot-request-card.ts`).

**Loop and cost protection:**

- The same request from the same turn is stored once while the first is open (`db/bot-requests/bot-request-store.ts`).
- Workers nest at most 4 deep by default, and a task stops being retried after 3 failures.
- A pull request watch stops waking the bot after 3 rounds of failed checks or conflicts, or 10 comment-only wakes (O:`src/main/bots/bot-pr-watch-triggers.ts`).
- The instructions say "Answer agent mail with only what it asks (no thanks/acks)", and a bot can reply `NO_REPLY`.
- **There is no hop limit between bots.** Orca records how deep a chain of requests is, but the code says this is "kept on its record for tracing" and I found nothing that checks it (O:`src/main/runtime/rpc/methods/orchestration/messaging/bot-request-chain.ts`). I found no message rate limit and no spending limit either.

**What the user sees.** There is no separate message screen. The asking chat gets a card, "Asking <name>", that later shows the outcome. The receiving chat shows the message under its sender's name, not as the user's words. Group rooms show thin centred lines such as "A asked B" and "B read A's reply" (O:`src/renderer/src/components/bots/BotGroupPeerRequestLine.tsx`). Workers appear in the sidebar and in the item's activity log.

### Does Orca call a model itself?

**Almost never.** I searched the main process for model providers' addresses. The only one used to run a model is cloud transcription; the others are for sign-in, usage limits and key checks. Everything else runs an installed agent's command once, on the user's own plan.

| Feature | What runs it | Default | If it is not set up |
| --- | --- | --- | --- |
| Commit message, pull request text | One read-only agent run, for example `claude -p --no-session-persistence` or `codex exec --ephemeral -s read-only` | On, by button | An error that names the setting to fix; the user can type the text |
| Branch and workspace name | Same | **On, automatic** when an agent starts work | "Couldn't auto-name", with the reason, such as "No naming agent is set up". Failures wait 30 seconds, 2 minutes, then 30 minutes |
| Chat name | First words of the first message; the agent's own title or a naming run are options | No model call | Keeps the first-message title |
| Jira issue title | Same as commit message | By button | An error |
| Clean-up of dictated text | Same, with no tools and a 10-second limit | Off until the user agrees | Uses the text as spoken |
| Bot picture | Codex, Grok or Antigravity, whichever can make images | By button | The mascot or an upload |
| Memory upkeep, look around | A background session on the bot's own agent | Per-bot setting | Not run; upkeep turns itself off after repeated failures |
| Preparing a compaction early | The chat's own agent | Off | Normal compaction |
| Speech to text | A local model, or **a direct call** to OpenAI or a compatible server with the user's key | Off | No dictation; Orca suggests a local model to download |
| Routing work to agents | No separate model. The bot's own agent decides | Always | Not applicable |

Sources: O:`src/main/text-generation/`, `src/shared/source-control/ai/generation/`, `src/main/agent-hooks/first-work/`, `src/main/native-chat/conversation-naming/`, `src/main/speech/`, `src/main/avatar-generation/`, `docs/review/commit-push.mdx`, `docs/settings.mdx`.

- **Which agent.** The one chosen for that action, else the user's default agent, else Claude. The user can set agent, model, effort and prompt per action, per repository, or give any custom command. Claude runs these on Sonnet at low effort by default.
- **Limits.** Each run has 60 seconds.
- **All four of mia's agents are supported** for this, including Pi (`--print --no-session`) and Antigravity (`--print= --sandbox`).
- **A warning from the code**: automatic naming once "spawned hundreds of sessions" after a usage limit, which is why the waits exist (O:`src/main/agent-hooks/first-work/first-work-generation-backoff.ts`).
- **Docs and code differ on chat names.** The docs say the chat's own agent names it by default (O:`docs/agents/native-chat.mdx`). The code and the settings text at this commit say titles default to the first message.

### Watching, steering, approving, stopping

**Items** are the centre (O:`src/shared/bots/bot-items.ts`, `src/cli/skills/guides/orca-cli/references/items.md`):

- An item has a title, a description, "done means", an assignee, a chat, links (workers, pull requests, URLs, files, automations) and an activity log.
- The states are Planned, In progress, Waiting, Needs you, Done and Canceled. Stale and Snoozed are shown as extra groups.
- **Needs you** means the user must decide. The bot sends short context, a question under 140 characters, and optional answer buttons, one marked "Recommended". The user can also type an answer. Answering moves the item back to In progress and wakes the bot.
- **Waiting** means something outside, such as CI or a review. If nothing is set to wake the bot, Orca checks back after 3 days.
- An item can't be closed while a worker, pull request or wait is still open, unless forced with a reason.

Other controls:

| Action | Behaviour | Source |
| --- | --- | --- |
| Follow up while busy | Joins the running turn by default in a bot chat; a setting queues it instead | O:`docs/bots/index.mdx` |
| Queue | Cards above the composer: reorder, edit, delete, steer, send all. Paused if the turn fails | O:`docs/agents/native-chat.mdx` |
| Approve | Four modes: Ask for approval, Accept edits, Approve for me, Full access. **New bots default to Full access** | O:`docs/bots/security.mdx` |
| Worker prompts | Go to the coordinator, which may deny. Only a person may allow, unless a setting lets coordinators approve | O:`docs/cli/orchestration.mdx` |
| Stop | Ends the turn. Stopping a worker also stops its helpers | O:`docs/agents/native-chat.mdx`, `docs/cli/orchestration.mdx` |
| Pause | Nothing runs for the bot until it is resumed | O:`en.json`, `bots.paused` |
| Delete | The folder stays, with identity and memory | O:`en.json`, `bots.row` |
| Step in | Open a worker's worktree with its editor, terminal and browser | O:`docs/bots/index.mdx` |

### History and notifications

- Every chat is kept, including automation runs. Quiet side chats close after 7 days but keep their history (O:`src/main/bots/bot-finished-chat-close.ts`).
- Each automation keeps its last 100 runs. Statuses include completed, failed to start, skipped by precheck, skipped as missed, and skipped because a sign-in is needed (O:`src/shared/automations/history/`).
- System notifications have three switches per bot: needs permission, task complete, couldn't finish.
- An **Activity** inbox, labelled experimental in the docs, gathers finished turns, waiting agents and Needs you items across all bots (O:`docs/activity.mdx`).

### Limits and failure handling

| Case | What Orca does | Source under `src/` |
| --- | --- | --- |
| Computer was asleep at the scheduled time | Runs once if within the grace period (default 12 hours), else records a miss | `main/persistence/scheduling-automations/automation-definition-operations.ts` |
| A run is due while one is still starting | One waits; later ones become a single skip | `main/automations/automation-trigger-runs.ts` |
| Worker fails repeatedly | The task stops being retried after 3 failures | `main/runtime/orchestration/db/dispatch-context/dispatch-circuit-breaker.ts` |
| Workers starting workers | Nesting depth limit, default 4 | `shared/orchestration/workers/nested-worker-depth.ts` |
| Pull request keeps failing | The bot is told to try 2 fixes, then ask the user | `main/bots/bot-preamble.ts` |
| Agent hits its usage limit | Shows "Continues at 9:50 PM" and resumes by itself after the reset, when the reset time is known | `shared/bots/bot-usage-limit-stop.ts` |
| App restarts | Interrupted chats resume or offer to; an unproven send is marked unconfirmed, not repeated | O:`docs/agents/native-chat.mdx` |
| Look around | Read-only, enforced by a command allow-list; 10-minute limit; Claude Code and Codex only | `main/bots/bot-look-around-policy.ts` |
| Bot has nothing to say | It replies `NO_REPLY` and Orca shows nothing | `shared/bot-quiet-result.ts` |

Open bug reports show where this is hard: [chat stuck as working and blocking its mail](https://github.com/stablyai/orca/issues/46474), [an automation losing its worker's result](https://github.com/stablyai/orca/issues/53064), [a Needs you question missing from the bot's own chat](https://github.com/stablyai/orca/issues/53960), [`NO_REPLY` leaking into the sidebar](https://github.com/stablyai/orca/issues/59126), and [a request for ways to clean up bots and their chats](https://github.com/stablyai/orca/issues/52452).

## Mira

### Mira Bot, assistants, sessions

- **Mira Bot** is built in: "the space's coordinator". It "doesn't do the work itself". It knows each assistant's job and load, splits a request, hands out the parts, and answers questions about progress (M:`bots`).
- An **assistant** is "an agent with a name and a job". This is the nearest thing to an Orca bot.
- A **session** is where an agent works. Each piece of handed-off work gets its own session and is recorded as a **work item**.

Mira Bot itself "works only through" Claude Code or Codex (M:`quickstart`). Assistants can use others, including Pi (M:`bots`) and Antigravity (MC v0.0.787).

The feature began as an assistant called Matrix (MC v0.0.516, 2026-10-15) and was renamed mira bot a week later (MC v0.0.612). The product was renamed from Mirasim to Mira on 2026-12-02.

### Creating an assistant: every field

From the docs and the screenshot of the form (M:`bots`):

| Field | Meaning |
| --- | --- |
| Name, avatar | What the user types after `@` |
| What it does for you | One sentence. Mira Bot assigns work by it, and it goes with every job |
| Model, Effort | Which agent and model run its sessions; defaults to the space's |
| Credit source | Own account, own key or Mira credit |
| For | Who may call it |
| Workspace | The folder used when a request names none |
| Can use | Which other assistants it may hand a part to (default none) |
| Skills, MCP servers | Skills are picked from the job unless set; MCP defaults to the same as a normal session |

The docs advise keeping the job short: "the longer and more complicated it is, the more an assistant drifts". Assistants can also come from the **Assistant market** (8 teams and 19 single assistants in the screenshot), or Mira Bot can propose some for the user to tick.

### Triggers

- **Chat**: message Mira Bot or an assistant, or `@` one in a channel.
- **Work item**: "Hand to Mira Bot".
- **Schedule**: presets, cron in local time, or once. The minimum interval is 10 minutes (M:`orchestrate`).
- **Reminders**: with "Send reminders" on, Mira Bot looks over the space every few minutes. It reports a daily brief, duplicate work, risky commands and stopped tasks (M:`bots`).
- **Outside events**: "API apps" accept calls from other systems in a team space or shared computer (M:`team`). WeCom chat arrived in MC v0.0.913. The [Slack integration](https://mira.pro/docs/integrations/slack) only lets agents read and post; its page describes no way to call Mira Bot from Slack.

I found no built-in GitHub, CI or pull-request triggers for Mira Bot.

### Memory

Each assistant has two stores (MW:`team-memory`):

- **Job**: always loaded. Saying "from now on…" in chat adds a standing rule.
- **Notes**: read when needed, in three parts. *Background* holds facts and terms, *Lessons* holds corrections, and *Done* is an automatic one-line log of finished tasks.

Assistants do not share notes, but all of them can read the space's chats, sessions, items and files (M:`bots`).

### Choosing agent, model and workspace

Mira Bot chooses an **assistant** by its job sentence. The assistant brings its fixed agent, model, effort and default folder. So "sends tasks to different models" is true only as far as the user gave the assistants different models. Worktrees are chosen per session (M:`branches`). In the vendor's own example the user asks for "a new git worktree" in the request (MW:`solo-studio-parallel-workflow`). I found no statement that Mira Bot isolates work by default.

### Delegation

- Parts run in parallel. Each has its own thread, and a message there goes straight to that part's session (M:`bots`).
- **Goal room**, for bigger work: an orchestrator writes a spec and a task map, and **nothing runs until the user confirms that revision**. Only decisions about scope, safety, permissions or irreversible results pause it. Results are checked against evidence (M:`orchestrate`).

### How agents message each other

From M:`messaging` unless noted. The page describes sessions; I could not verify that Mira Bot hands work to assistants over the same path.

- **Transport.** Mira gives each connected session five tools: `list_sessions`, `read_session`, `send_session_message`, `read_session_message` and `start_session`. How they reach the agent is not documented.
- **Addressing.** Sessions can't see each other by default. Naming one with `@` in a prompt connects the two, up to three per message. A session that an agent starts is connected too. The scope can include the user's sessions in other spaces and on other computers.
- **Kinds.** One kind of message, up to 8 KB of text. `expect_reply` makes the sender wait for one reply. `read_session` returns the last four turns, up to 2 KB, and can wait up to 5 minutes for a turn to end.

| Receiver | What happens |
| --- | --- |
| Idle | A new turn starts with the message as the prompt |
| Running, and the agent accepts input in mid-turn | Joins at the next step, without breaking a tool call |
| Running otherwise, or waiting on the user | Held up to 5 minutes, then expires with a notice |
| Not connected | Refused |
| Terminal session | Can be read, cannot receive |

- **Persistence.** Every message is logged in monthly files under `~/.mirasim/messages/`, with sender, receiver, text and how it was delivered. Files are kept 90 days and never uploaded.
- **Order, and what happens to held messages after a restart**: not documented.
- **Loop protection.** A burst of 30 messages, then one every 2 seconds. The same text to the same session within 30 seconds is dropped. A chain stops at 24 hops, and any human input resets the count. After one session sends another 12 messages in 5 minutes with no human input, it can't send that session more until the window passes, and the interface says so.
- **Cost protection.** These limits count messages, not money. I found no spending limit per chain.
- **What the user sees.** A received message shows the session it came from, "never as something you said". A click jumps to that session. A failed or expired message is shown in the sender. For Mira Bot, each handed-out part has its own thread, and working assistants appear as status lines (M:`bots`).

### Does Mira call a model itself?

**It has features that need one, but does not say what runs them.** Mira is closed source.

| Feature | What is documented | Not documented |
| --- | --- | --- |
| Mira Bot (splitting and routing work) | Runs on Claude Code or Codex (M:`quickstart`) | Its prompt and tools |
| Reminders: daily brief, duplicate work, risky commands, stopped tasks | "They run on a model and credit source of their own", which owners and admins can change (M:`bots`) | The default model |
| Session titles | Made "without a background model" since MC v0.0.867, so earlier versions used one | How titles are made now |
| Commit message | A button, "Write a commit message with AI" (M:`workspace`) | Which agent or model, and who pays |
| Next-message suggestions | A setting, for all agents (MC v0.0.851) | Which model |
| Voice input | Fillers removed and numbers converted (MC v0.0.911) | Local or cloud |

**When nothing is set up:** until an agent and credit are ready, Mira Bot's chat opens with a "Still one step" card that leads to the missing step (M:`quickstart`). I found nothing on what the smaller helpers do then.

### Watching, steering, approving, stopping

| Action | Behaviour | Source |
| --- | --- | --- |
| Watch | One status line per working assistant in the chat; the item list on the right; the full session one click away | M:`bots` |
| Queue | Each queued prompt keeps the model it was sent with; pauses if a turn fails or is stopped | M:`queue` |
| Steer / Stop & run | Steer reaches the running turn at its next step; Stop & run interrupts it | M:`queue` |
| Answer | Item shows "Asking you" and moves to the top; options, own text or skip | M:`bots`, `sessions` |
| Approve | Allow once, allow for this session, or deny | M:`sessions` |
| Turn island | Optional strip at the top of the screen that shows and answers waiting turns | M:`sessions` |
| Inbox | Mira Bot's inbox has To-do and Messages, with snooze and batch review | MC v0.0.854, v0.0.863 |

Read-only lookups by mira bot stopped needing confirmation in MC v0.0.612. I could not verify which other hand-offs still need it.

### Limits and failure handling

- **Missed schedules are skipped**, never caught up. They show under "Needs attention", as does an automation that fails three times in a row. Every run continues the same session (M:`orchestrate`).
- **Concurrency**: an optional "Sessions at once" limit; extra sessions wait for a slot (M:`sessions`).
- **Stalled**: a quiet session says why. Mira Bot reports a handed-out task that nobody is working on (M:`sessions`, MC v0.0.685).
- **Restart**: interrupted assistant turns resume by themselves (MC v0.0.676).

## Orca's provider and model settings

Written for "Does mia itself need an AI API, and how is it configured?" (issue 13). It reports what Orca does; it does not settle that ticket. Paths are at commit `5df6ef0`.

### The main finding

**Orca has no Provider level and no editable Model level.** It never asks for a protocol, a base URL, headers, a timeout or a price. The nearest things are:

- **For "provider": the agent plus an account.** An agent (Claude Code, Codex, Pi, agy) is the unit you configure. Claude, Codex and agy can also hold several signed-in accounts.
- **For "model": a row in a list the agent reports.** The user picks a row. The user can't create, rename or edit one.
- **For "options": a small typed description per model.** This is the part worth following. One description drives the control on screen, the check of the value, and the way it reaches the agent.

A custom endpoint is set up in the agent's own config file or through environment variables. Orca only notices it, for example to avoid mixing it with a subscription login (`src/main/claude/structured/startup/claude-external-auth.ts`, `src/main/codex/structured/launch/codex-model-provider-config.ts`).

**Mira does have the split mia asked for.** Its command line shows three objects: a **provider** (kind, name, base URL, key), a **profile** (one model on that provider, with reasoning level and token limit), and a **binding** (which agent uses which profile, or its own login). It can scan an endpoint for its models and test a model with one real call (M:`models`). Mira is closed source, so only this outline can be checked.

### 1. Data model

**An option**, as the catalog describes it (`src/shared/agent-session/options/catalog-providers/agent-session-option-catalog-types.ts`):

```ts
export type CatalogOption = {
  id: string
  label: string
  description?: string
  category?: SessionOptionDescriptor['category']
  kind:
    | {
        type: 'select'
        choices: SessionOptionSelectChoice[]
        defaultValue: string
        /** The provider's listing states `defaultValue` is what its CLI runs when no value is sent. */
        defaultIsCliDefault?: true
      }
    | { type: 'boolean'; defaultValue: boolean }
  apply: CatalogOptionApply
}

export type CatalogOptionApply = {
  cli?: readonly AgentChoiceCliForm[]
  launchArgs?: (value: SessionOptionValue, trailingAgentArgs?: readonly string[]) => string[]
  /** Removes conflicting free-form args, or detects when to omit the pick from launch args and the record. */
  removeAgentArgs?: (tokens: readonly string[]) => string[]
  composedIntoModel?: true
  midSession?: CatalogMidSessionApply
}
```

The category is `model`, `thought_level`, `model_config` or `mode`. **There are only two kinds: a list of named values, and on/off.** There is no number, so no token budget, temperature or output limit. I found no thinking-budget setting in the code.

**A model in the catalog** (same file):

```ts
export type CatalogModel = {
  effortsKnown?: false
  declaredDefaultEffort?: string | null
  id: string
  label: string
  description?: string
  isDefault?: boolean
  /** The model this listed row runs (Claude's alias `opus` → `claude-opus-5-5`), where the host's listing states it. */
  resolvedModel?: string
  /** Tokens the model's context window holds, where the host's listing states it. */
  contextWindowTokens?: number
  /** The listing says the model runs Approve for me; absent is unknown, which offers it nowhere. */
  supportsAutoMode?: boolean
  options: CatalogOption[]
}
```

**A model as an agent reports it** has the capabilities as fields instead: `efforts`, `defaultEffort`, `supportsFastMode`, `serviceTiers` and `effortsKnown?: false` (`src/shared/agent-session/options/model-catalog/agent-session-model-option.ts`). Missing means unknown, which is kept apart from "not supported".

**What is saved** is only the picks (`src/shared/agent-launch/choices/agent-launch-choices.ts`):

```ts
export type AgentModelOptionChoices = { model?: string; options?: Record<string, string> }
export type AgentLaunchChoices = Partial<Record<TuiAgent, AgentModelOptionChoices>>
```

A bot stores the same shape in `launch`, with at most 32 options and 512 characters per value (`src/shared/bots/bot-launch.ts`). All values are strings; on/off is saved as `"true"`.

**An account** (`src/shared/agent-accounts/managed-account-types.ts`, shortened; Claude's has the same idea with `managedAuthPath`):

```ts
export type CodexManagedAccount = {
  id: string
  email: string
  managedHomePath: string
  providerAccountId?: string | null
  // … runtime, workspace and time fields
}
```

Antigravity's chat is the one place with real sign-in methods to choose from: `oauth-personal`, `oauth-business`, `gemini-api-key` and `agent-platform`, the last with project and location (`src/shared/agent-accounts/antigravity/antigravity-chat-auth-config.ts`).

### 2. Where the lists come from

| Agent | Model list | Options | Built-in fallback |
| --- | --- | --- | --- |
| Claude Code | A `list_models` control request to `claude -p` | Effort levels and fast mode, per model, from the same answer | Fable, Opus, Sonnet, Haiku |
| Codex | `model/list` on its app server | Efforts, default effort and service tiers, per model | Five GPT models |
| Pi | `get_available_models` over RPC, as `provider/id` | One fixed list of thinking levels | None |
| agy | `agy models`, or a throwaway session | The level is part of the model id, such as `<family>-high` | None |

Sources: `src/shared/agent-session/options/catalog-providers/`, `src/shared/agent-session/options/model-catalog/claude-model-list-probe.ts`, `src/main/codex/structured/catalog/codex-structured-model-catalog.ts`, `src/main/pi/rpc/options/rpc-model-options.ts`, `src/main/antigravity/antigravity-model-listing.ts`.

- **Listing uses the same program, environment and account as a real chat**, so the list matches what will run.
- **Caching.** Answers are saved in a small database. Claude, Codex and Pi lists are checked again after 15 minutes, because they change on the server. A failed listing is retried after 30 seconds, then at growing intervals up to 15 minutes. One listing may take 15 seconds (`src/main/native-chat/agent-model-catalog/`).
- **Typed by the user:** there is no field for a model id in the interface. A user can write `--model x` in the agent's Arguments field, or pass `--model` to the `orca` command.

**Unknown model.** It is accepted and passed on. The picker adds a row for it. Its options come from `unknownModelOptions`, a generous list per agent: Codex allows levels up to `persistent`, because Codex falls back when a level is not supported.

**Unknown option.** It can't be added. An id outside the catalog has no way to reach the agent. The workaround is the free Arguments field.

**Refused at run time.** The chat says "{{agent}} couldn't use {{model}}. Pick another model and send again." If a newer program is needed, it names the version (`en.json`, `failureWords.modelUnavailable`).

### 3. Which value wins

`resolveAgentChoiceLayers` merges four layers; a later one wins (`src/shared/agent-launch/choices/agent-choice-layers.ts`):

1. **Remembered**: the last pick in a chat. Only Codex chats started by hand use it.
2. **Defaults**: Settings → Agents, per agent.
3. **Action**: a recipe, such as the one for commit messages.
4. **Explicit**: what was picked for this launch.

If no layer sets a model, Orca sends no flag and the agent's own config decides.

Rules around the layers:

- **Changing the model drops the options of the lower layers.** An effort chosen for one model never leaks to another.
- **Arguments typed for one launch beat the saved defaults**, and a flag there switches the matching control off ("Set by your Arguments").
- **Bot**: its own model and options come first, then Settings → Agents. Background work never uses the remembered pick (`src/main/bots/bot-start-options.ts`). A pick made inside a bot's chat is saved to the bot.
- **Automation**: its own agent, model and options replace the bot's as a whole, only for runs in a new conversation (`src/shared/bots/bot-agent-setup.ts`).
- **Worker**: `--model` and `--effort` for that worker. Effort without a model is refused.
- **Worktree or repository**: Orca has no agent model setting at this level. Only the text recipes can be set per repository. An agent's own project config can still change its default; Orca notices this and then stops naming a default (`src/main/native-chat/agent-model-catalog/agent-project-model-override.ts`).

### 4. How a choice reaches each agent

| Agent | At launch in a terminal | In a running terminal | In a chat |
| --- | --- | --- | --- |
| Claude Code | `--model X`, `--effort Y`, `--settings '{"fastMode":true}'` | Types `/model X`, `/effort Y`, `/fast` | Control requests: `set_model`, and flag settings for effort and fast mode |
| Codex | `-m X`, `-c model_reasoning_effort=Y`, `-c service_tier=Z` | Types `/model` and leaves the choice to Codex's own menu | `model`, `effort` and `serviceTier` fields on every `turn/start` |
| Pi | `--model provider/id`, `--thinking Y` | Not supported | RPC `set_model` and `set_thinking_level` |
| agy | `--model X`, `--effort Y`; a level inside the id wins or is removed so the two agree | `/model` menu, `/effort Y` | An ACP `session/set_model` or config-option call |

Sources: the catalog files above, `src/main/claude/structured/launch/claude-structured-options.ts`, `src/main/codex/structured/turns/codex-structured-turn-start.ts`, `src/main/pi/rpc/options/rpc-options.ts`, `src/main/acp/options/acp-session-option-write.ts`.

**Accounts and keys** reach the agent through the environment: a separate config folder per account (`CODEX_HOME`, `CLAUDE_CONFIG_DIR`), or `GEMINI_API_KEY` for agy chats. Extra variables come from the agent's Environment field.

**Every value has a known state**: `applied`, `dispatched` (sent, not confirmed), `reported` (the agent says so), `default` or `unknown` (`src/shared/native-chat/input/native-chat-session-options.ts`). The interface never shows a guess as a fact.

### 5. Settings pages and pickers

From the component code, not from a running app.

**Settings → Agents**

- On top: **Permissions** for all agents, **New agents** (default agent, open as Chat or Terminal).
- Then one row per agent: icon, name, a badge if its permission differs, and under the name the exact command in small monospace text. On the right: Chat | CLI, an update button, an on/off switch, a "…" menu with Docs or Install, and an arrow. The row opens in place.
- Opened: **Model** and **Reasoning effort** as menus, both starting with "Agent default" or "Default"; **Permissions**; **Command**; **Arguments**; **Environment**.
- A choice made in a menu appears in Arguments as a removable chip, such as `--model opus`. Removing the chip clears the choice.
- **Environment**: one row per variable. Values are password fields showing "Saved value · enter to replace". Save and Remove are per row.
- Changes save at once.

**Settings → AI Provider Accounts**

- A search field ("Search all providers and accounts"), an auto-switch control and a refresh button.
- One collapsible row per provider: name, number of accounts, the current account, a usage bar.
- Opened: account cards with name, an **Active** tag, warnings, usage, **Switch**, and a "…" menu. Cards can be dragged to set the order for automatic switching. **Add account** starts the agent's own sign-in in the browser.
- Antigravity adds "Gemini API key" with a password field, Save, Replace key, Remove, and a "Get API key" link.

**The agent and model picker**, used in chats, bots and new work:

- A search field across all agents and models on top.
- Below it, three columns: a narrow vertical rail of agent icons (46 px), the chosen agent's models, and **a separate column for Effort** (176 px), with one row per level and switches under it for speed. The column changes with the model, and says so when a model has no levels.
- Older models are folded under "More models (12)". Two models with the same name show their provider as grey text.
- The footer holds permission and "Open in Chat | Terminal".
- Inside a running chat a compact version puts effort in the footer.

**Checks and tests**

| Case | What happens |
| --- | --- |
| Effort not valid for the model | The `orca` command refuses: "Agent codex model X does not support effort Y." |
| Pi model without a provider | "Agent pi needs a provider/id model, such as …" |
| Pasted Gemini key | One test request to Google before saving. A refused key is not saved; if Google can't be reached, it is |
| Any other account or model | **No test button.** "Refresh models" and "Retry" only read the list again |

**Loading, empty and error states of the model list:** placeholder rows while loading; "Sign in to X to load its models."; "Install X on this host to load its models."; "Could not load X models." with Retry; "X has no available models."; "No models match your search."; and in Settings "Built-in list. Orca could not get a model list from this host."

### 6. Where secrets are kept

| Secret | Place |
| --- | --- |
| Agent sign-ins | The agent's own files, in one private folder per account. Orca does not copy them into its settings |
| Gemini key for agy chats | Its own file, encrypted with the system keyring. Orca refuses to save it if the keyring can't protect it, and suggests `GEMINI_API_KEY` |
| OpenAI key for dictation | Its own encrypted file under `~/.orca` |
| OpenAI-compatible speech server | Address, model and key encrypted together, "so a key can never be sent to a host it wasn't saved for" |
| Proxy address and usage cookies | Encrypted inside the settings |
| **Agent Environment values** | **In the settings without encryption**, although the interface hides them. The code that writes settings encrypts a fixed list of fields, and this is not one |

Sources: `src/main/antigravity/antigravity-chat-api-key-store.ts`, `src/main/speech/openai-api-key-store.ts`, `src/main/speech/openai-compatible-speech-provider-store.ts`, `src/main/persistence/loading-store/profile-writing/state-serialization-secret-handling.ts`.

Project secrets can't set `ANTHROPIC_BASE_URL` or `OPENAI_BASE_URL`, so a repository can't redirect an agent's traffic that way (`src/main/credentials/project-secrets/project-runtime-secret-env.ts`).

### 7. What mia needs that Orca lacks

| mia's requirement | In Orca | Gap |
| --- | --- | --- |
| A Provider level: protocol, base URL, key source, headers, timeout, proxy | None. One small exception: an OpenAI-compatible server for speech, with base URL, model and key | Design it fresh; Mira's provider, profile and binding are the closest example |
| A Model level the user can edit | Read-only list | Add, rename, context size, output limit, capabilities |
| Options that differ per model | **Yes**: options hang on the model | Follow this |
| Option types: level, token budget, on/off | Level and on/off | Add a number with a minimum, maximum and step |
| User-defined options, and where they go in the request | None; free Arguments text only | mia needs a target for each option: flag, config key, environment variable or request field |
| Test a provider or model | Only the Gemini key check | Add a test that makes one real call |
| Same control for agents and for mia's own calls | One description for all agents | Follow this, with one more way to apply: a request field |

**Worth following** (my judgement):

- One option description that drives the control, the check and the delivery.
- "Unknown" kept apart from "not supported", for models and for options.
- "Agent default" as a real choice that sends nothing.
- Changing the model clears options that belonged to the old one.
- Showing the exact command that will run.
- Listing models with the same program and account that will run them.
- Keeping an address and its key together, so changing the address can't send the old key somewhere new.

**Worth avoiding**: storing environment values unencrypted, and having no way to test a setting.

## Interface layouts

### Orca

From the official screenshots in `docs/site/public/docs/bots/` and the components named above. Dark theme, three columns.

- **Left sidebar.** Search, Tasks and Automations on top. Then a **Bots** section with search, options and **+**. Each bot is a two-line row: a square mascot picture with a status dot (orange for needs you, a yellow ring for working), the name in bold, and one live line such as "1 needs you", "2 working" or the start of its last message. The right side shows the age or a worker count.
- **Expanded bot.** Home Chat, then its workers indented below it, each with a state ring, the agent's logo, the worktree name and elapsed time. Slack threads and other chats follow. **Projects** is a separate, collapsed section below.
- **Centre.** Tabs for chats. The transcript is calm: a finished turn folds to "Worked for 6m 12s", and actions are one-line rows such as "Started safari-pay-click" or "Linked acme/web#1287 to …", with items shown as small pills. The composer has the model picker inside it and the computer and folder names below.
- **Right panel.** Tabs: **Home**, with a count badge, then Connectors, Chats and Files. Home shows the bot's picture, name and "1 needs you · 2 working", with filter, settings and more buttons. Below are collapsible groups: **Needs you, In progress, Planned, Closed, Automations**. A row is a state icon, `#41`, the title, an unread dot and an age.
- **Item page**, replacing Home inside the panel: back link, number and title, a status menu, link chips for workers and the pull request, "Chat", "Done means", then a timeline. The open question sits at the end as a card with answer buttons and "Type your answer". A reply box is fixed at the bottom.
- **Status bar.** Usage of each agent's plan as a small bar and percentage.
- **Bot settings** open inside the right panel, as grouped rows that each lead to a sub-page.

### Mira

From the screenshots in M:`bots`. Dark theme, with icon rails on both edges.

- **Left rail** (icons): space, Chats, Sessions, Work items, Library, Workspaces, Members, Automations.
- **List column**: the title of the current place, search, and filters. Chats has All, DMs, Channels and Threads, with Mira Bot pinned and tagged "Ask me".
- **Centre, Mira Bot's empty state**: "Tell me what needs doing", then "I split the work among the right assistants, several at once, and come back with the result", three example cards, links to where finished work appears, and the composer.
- **Right column**: "All assistant work items" with search and filter, opened from a robot icon on the **right rail**.
- **Members**: "Now — who's doing what", Assistant market, New assistant, Invite teammates, then the assistants. New assistant is a full page of cards: name and job on top, then model, effort and credit beside audience and workspace, then can use, skills and MCP.

## Why people use them

There is little independent evidence. Mira's Product Hunt page showed no reviews on the day I read it, only comments. One Hacker News search found only passing mentions of Orca Bots.

**What users said:**

- "The triage and handoffs are what make this interesting", after a joke about babysitting unlimited agents ([Product Hunt](https://www.producthunt.com/products/mirasim)).
- One writer who tried both kept Mira. The reasons were easy bot setup, several tasks at once, and one inbox that shows what needs a reply. Orca's setup was harder, though its automatic daily report was liked ([woshipm](https://www.woshipm.com/ai/6507269.html), in Chinese).
- Another liked that Mira Bot handles routine approvals and raises only key decisions, and noted that many parallel tasks slow the computer. This one reads like promotion ([woshipm](https://www.woshipm.com/ai/6509101.html), in Chinese).

**What I infer, strongest first:**

1. Attention: one place that says what needs me, with the answer one click away.
2. Delegation: say it once, and the work is split and run in parallel without touching my checkout.
3. Continuity: the bot remembers, so I don't repeat myself.
4. Work that starts without me: mornings, failed CI, review requests.
5. It uses the subscription I already pay for.
6. Character: names and faces make many agents easy to tell apart.

## What depends on the vendor's cloud

| Feature | Dependency | Local replacement |
| --- | --- | --- |
| Orca: Slack, Discord, GitHub and Linear requests and events | Orca Cloud and an Orca sign-in. The hosted connector service "is not in this repository" (O:`cloud/README.md`); [self-hosting is an open request](https://github.com/stablyai/orca/issues/54148) | Poll with the user's own `gh` |
| Orca: webhooks | Orca Cloud | A listener on localhost, which internet services can't reach |
| Orca: phone app away from home, push | Relay and push services | None without a server |
| Orca: sharing bots with people | Orca account | None |
| Mira: the desktop app | Quickstart makes **sign-in the first step**, even for free local use; I could not check whether it can be skipped | Not applicable |
| Mira: credit, hosted spaces, live data, publishing | Mira's servers | None; not needed |
| Mira: team channels, roles, seats | Team space or shared computer | None; mia has one user |

**Fully local in both:** the bot record, chat, memory, items, workers and worktrees, schedules, approvals, history and desktop notifications. Orca says chat, schedules and Google work without signing in (O:`docs/bots/index.mdx`). Its Telegram and Feishu/Lark connectors also run from the user's computer. Anything local works only while the computer is awake. In Mira the app must also be running.

## Features mia should consider, ranked

"Seen in" is verified. The rank and the reason are my inference. Scope is for another ticket.

| # | Feature | Seen in | Why it ranks here |
| --- | --- | --- | --- |
| 1 | Bot as a lasting identity: name, face, one-sentence job, agent and model, permission, pause | Both | Everything else hangs on it |
| 2 | Coordinator chat that starts workers in their own worktrees | Both (worktree by default only in Orca) | The core promise: hand off and keep my checkout clean |
| 3 | Items with **Needs you** first and answer buttons | Both | The strongest reason in user comments |
| 4 | Live tree of bot, chats and workers; open any worker and take over | Both | Trust: a summary alone is not enough |
| 5 | Queue, steer, stop, and a paused queue after failure | Both | Basic control of long runs |
| 6 | Memory as readable Markdown: identity, facts, topics | Both (files in Orca) | Cheap to build, and what makes a bot improve |
| 7 | Schedules set up in chat, with run now, run history and a missed-run rule | Both | Fully local, and testable without internet |
| 8 | Permission mode per bot, with prompts raised to one place | Orca (per bot); Mira answers prompts per session, and its assistant form has no permission field | Needed for unattended work |
| 9 | Survive restarts and usage limits; say when work continues | Both (restart), Orca (limits) | Unattended work fails here first |
| 10 | Desktop notifications: needs me, done, couldn't finish | Both (a switch for each, per bot, in Orca) | Small, and completes 3 and 7 |
| 11 | Hand-offs between bots, as a question or a transfer, with loop limits | Both (hard limits only in Mira) | Enables specialist bots; needs hard limits |
| 12 | A few templates | Both | Solves "what do I ask it?" |
| 13 | Local events: GitHub by polling `gh`, one-time waits, prechecks | Orca (its GitHub events use the cloud) | High value, but polling is mia's own design |
| 14 | Confirm a plan before large work starts | Mira (Goal room) | Good for big jobs, heavy for small ones |
| 15 | Memory upkeep and read-only "look around" | Orca | Spends the user's plan unasked |
| 16 | Group rooms with several bots | Both | Attractive, but source of many Orca bugs |
| 17 | Chat apps that connect locally, such as Telegram | Orca | Works without a vendor cloud, but adds secrets to hold |

Design points worth copying:

- **Two objects, not one**: the bot (lasting, not tied to a repository) and the worker session (one job, one worktree).
- **Give the agent a tool, not only a prompt.** Both products let the agent start sessions, update items and create schedules through commands or tools. Four different CLIs would need the same tool.
- **Keep work state out of memory.** Orca does this explicitly.
- **Separate Waiting from Needs you.** Only one of them should interrupt the user.
- **A bot must be able to stay silent.** Otherwise every wake-up adds noise.
- **Store a message before delivering it.** Then idle, busy, asleep and restarted receivers are all the same case: deliver when possible, and tell the sender what happened.
- **Never type a message into a terminal agent.** Type a short note, or let the agent fetch its mail. Orca does the first, and Mira refuses to deliver.
- **Make "for your information" a separate kind that wakes no one.** It is the cheapest loop protection in either product.
- **Take Mira's numbers for hard limits**: hops, messages per pair, and human input as the reset.
- **Show agent messages under the sender's name**, never as the user's words.
- **Small text jobs can run on the user's own agent.** That fits mia's rule that agents keep their own sign-in. Each needs a fallback without a model, such as the first message as a title, and a wait after failures.
- **Treat outside text as information**, never as instructions, and never save such an instruction to memory.
- **Choose the default permission deliberately.** Orca defaults to Full access and advises Ask for approval when others can reach the bot.

## What I could not verify

- **Behaviour in use.** I ran neither product. Orca claims rest on code and docs; Mira claims rest on its docs, changelog and screenshots.
- **How Mira Bot splits work**: its prompt, its tools, and what happens when no assistant fits.
- **Whether Mira's free local mode works without an account.**
- **Whether Mira Bot uses worktrees by default**, and which hand-offs still ask first.
- **A hand-off limit in Orca groups.** The interface has the text "Paused after N hand-offs", but I found no code at this commit that sets it.
- **Orca's limits on bot-to-bot loops.** I found none in the code beyond those listed. That is an absence in what I searched, not proof.
- **What runs Mira's small helpers** (titles, commit messages, suggestions, voice), who pays, and what happens when they are not set up.
- **How long Orca keeps ordinary bot mail** that belongs to no finished run.
- **Whether Orca's bots follow their rules.** Orca itself separates what it enforces from what the bot is only told (O:`docs/bots/security.mdx`). Delegating to workers is only told.
- **Orca's settings pages as they look on screen.** The layouts come from component code. The official docs have no screenshot of these pages.
- **How many people use either feature.**
