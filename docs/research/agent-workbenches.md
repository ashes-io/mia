# How comparable agent workbenches are used, and what Mia could take from them

Research for "How are comparable agent workbenches used, and what do they do better than Mia?" (issue 379). Read on 2026-12-30, against Mia at `4c1ac4f9`. It builds on `docs/research/orca-mira-bots.md` (branch `research/orca-mira-bots`) and `docs/research/ux-experience.md` (branch `research/ux-experience`) and does not repeat them.

## How to read this

- **Fact**: carries a link, or a file of Mia. **Inference**: every rank, every value and effort, and everything marked *(inference)*.
- I ran none of the products, Mia included. What they do comes from their documentation, changelogs and issues; what Mia does comes from its code, catalogues and documents. Counts of steps are mine, made from documentation.
- `176 👍 172 c` means 176 thumbs up and 172 comments on a GitHub issue. `104 ▲` means votes on a GitHub discussion. Hacker News does not show votes on comments, so its quotes are single voices.
- Votes measure how many people one product annoys, not how good an idea is. Codex and Claude Code have far more users than Orca or T3 Code, so compare numbers within a product only.
- **Value** is high, medium or low for somebody who uses Mia daily; **effort** is S (days or less), M, or L (touches several adapters or the storage).

## Short answer

1. **Mia already has what users of others ask for most in following agents**: panes side by side, one page for everything that needs the user, answers by key, archive, queue and steer, a context ring, no sign-in, no telemetry. See [what to keep](#what-mia-already-has-that-others-are-asked-for).
2. **Its gaps are at the two ends of a task.** At the beginning: the field offers no commands, skills or files, the field of Start does not say from which branch and with which agent, and a worktree lacks the files that git ignores. At the end: nothing marks a session that finished unseen, and the result cannot be run beside the agent.
3. **The loudest complaints are about things taken away** (branch choice, context indicator, grouping, statistics) and about weight and freezing. Adding a control matters less than never moving one that people rely on.

## Patterns worth taking over, ranked

The order is my guess of gain for the effort.

| # | Pattern | Mia today | Value | Effort |
| --- | --- | --- | --- | --- |
| 1 | A worktree gets its ignored files and a setup command | not | high | S–M |
| 2 | `/` for commands and skills, `@` for files | partly | high | M |
| 3 | The start says from which branch, with which agent, with what permission | partly | high | S–M |
| 4 | A mark on what finished unseen | partly | high | S–M |
| 5 | The user chooses which key sends | not | medium | S |
| 6 | Paths open: in the user's editor, or the folder | partly | medium | S |
| 7 | The next one that needs me, new session, reopen a pane: one key each | partly | medium | S |
| 8 | Project commands: run, test, see it in the browser | not | high | L |
| 9 | What is left of each plan, and what a task has used | partly | high | M |
| 10 | Failed checks go to the worker; merge when they pass | partly | medium | M |
| 11 | Work goes on by itself after a limit or a restart | partly | medium | S |
| 12 | Rename a session, and a better first title | not | medium | S |
| 13 | A second window | partly | medium | M |
| 14 | Take over a conversation begun in the CLI | not | medium | M–L |
| 15 | A side question that leaves the conversation alone | not | medium | M–L |
| 16 | Go back to an earlier message, with or without the files | not | high | L |
| 17 | An environment for each project, so that two accounts can coexist | partly | medium | M |
| 18 | An agent that is missing or signed out says so, with the way on | partly | medium | S–M |
| 19 | Finished work leaves the list, and can be brought back | partly | low–medium | S |

### 1. A worktree gets its ignored files and a setup command

- **What**: a file `.worktreeinclude` in the repository lists ignored files, such as `.env`, that are copied into each new worktree. A setup command then installs dependencies.
- **Who**: [Claude Code](https://code.claude.com/docs/en/worktrees), [Codex](https://learn.chatgpt.com/docs/environments/git-worktrees), [Orca](https://github.com/stablyai/orca/blob/main/docs/site/content/docs/model/worktrees.mdx) (also `scripts.setup` in `orca.yaml`), [Mira](https://mira.pro/docs/branches). Codex, Claude Code and Orca read the same file name, so a repository may have it already.
- **Users**: [55 ▲ in T3 Code](https://github.com/pingdotgg/t3code/discussions/6905): without it, setup, dev servers and tests fail. ["the hard part being managing state, especially environments and ports"](https://news.ycombinator.com/item?id=48237005).
- **Mia**: not. `crates/git/src` and `crates/engine/src` have neither. Every worker builds in a worktree and is judged there, so a missing `.env` can make good work look broken *(inference)*.
- **Conflict**: none. The command must wait for the project's trust, like hooks do.

### 2. `/` for commands and skills, `@` for files

- **What**: typing `/` lists what this agent offers, typing `@` completes paths of the project.
- **Who**: all of them: [Claude Code desktop](https://code.claude.com/docs/en/desktop#use-skills), [Orca](https://github.com/stablyai/orca/blob/main/docs/site/content/docs/agents/native-chat.mdx), [Mira](https://mira.pro/docs/queue), [T3 Code](https://github.com/pingdotgg/t3code/blob/main/docs/user/composer.md), [Cursor](https://cursor.com/docs/agent/prompting).
- **Users**: [slash commands, 39 👍](https://github.com/pingdotgg/t3code/issues/2491); [skills missing from the picker, 62 👍 33 c](https://github.com/pingdotgg/t3code/issues/2736).
- **Mia**: partly. `@` completes bots and roles only (`MentionCandidate` in `crates/ui/src/words_field.rs`); a file goes in through "Add files". Nothing completes `/`.
- **Conflict**: none. The list comes from the agent, not from Mia: Claude Code names its commands [when a session starts](https://code.claude.com/docs/en/agent-sdk/slash-commands), ACP has [`available_commands_update`](https://agentclientprotocol.com/protocol/slash-commands). An adapter without such a list shows none. Files and bots share `@`, so the list needs two groups.
- **Instead of templates of prompts**: Codex has [deprecated its custom prompts](https://learn.chatgpt.com/docs/custom-prompts.md) in favour of skills. I would not build a separate store.

### 3. The start says from which branch, with which agent, with what permission

- **What**: beside the project stand the base branch, the agent with its model, and the permission, all with sensible defaults.
- **Who**: [Codex](https://learn.chatgpt.com/docs/environments/git-worktrees) (starting branch, also with uncommitted changes), [Claude Code desktop](https://code.claude.com/docs/en/desktop#start-a-session) (folder, mode, model), [Orca](https://github.com/stablyai/orca/blob/main/docs/site/content/docs/first-session.mdx) ("Branch from").
- **Users**: Codex removed the branch choice and got ["Put the Branch selection BACK", 101 👍 64 c](https://github.com/openai/codex/issues/49532); Claude Code is [asked for it, 90 👍](https://github.com/anthropics/claude-code/issues/23622).
- **Mia**: partly. The field of Start has project, files and work mode (`crates/ui/src/views/start.rs`, `fn field`). Agent and permission can be chosen before the start only in the dialog "Direct session…" (`views/new_session.rs`), which takes no first words. No way to choose the branch was found.
- **Conflict**: with `docs/design.md`, which describes Start as project, mode, words, Enter; change it there first. Not with the requirements, as long as the default stays automatic and the bot still comes from a template. One quiet line below the field, as in a session, would do *(inference)*.

### 4. A mark on what finished unseen

- **What**: a session that ended a turn while the user looked elsewhere carries a mark until it is opened.
- **Who**: [Orca](https://github.com/stablyai/orca/blob/main/docs/site/content/docs/activity.mdx) (an inbox that opens on "Unreads"), [Codex](https://learn.chatgpt.com/docs/reference/commands) ("Mark chat as unread", "Clear all unread indicators").
- **Users**: ["Improve unread visual distinction", 10 👍 10 c](https://github.com/stablyai/orca/issues/67171); ["seeing which sessions are waiting for input"](https://news.ycombinator.com/item?id=48825825) is what one user names first when asked how they work.
- **Mia**: partly. The bell has a dot for finished *items* (`crates/ui/src/window/news.rs`, "Recently finished, with news"). Rows of sessions in the side column have none, so a direct session or a bot's answer ends silently.
- **Conflict**: none if it is not coral. The bell's blue dot is the model. Keep it apart from "needs you": Mira changed its badges to [count only what waits for the user](https://mira.pro/changelog) (15 December).
- **Do not reorder rows by it.** A user of cmux calls moving rows ["a cognitive burden for me"](https://news.ycombinator.com/item?id=47091352), because the keys move with them. Others ask for [sorting by activity, 34 ▲](https://github.com/pingdotgg/t3code/discussions/6964). Mia's fixed order is the safer default *(inference)*.

### 5. The user chooses which key sends

- **What**: `Enter` or `Ctrl Enter` sends; the other one breaks the line.
- **Who**: [Codex](https://learn.chatgpt.com/docs/reference/settings), Orca since [24 December](https://github.com/stablyai/orca/releases/tag/v1.4.322).
- **Users**: [149 👍 46 c in Claude Code](https://github.com/anthropics/claude-code/issues/89673), [43 👍 19 c in Orca](https://github.com/stablyai/orca/issues/21238). Unfinished prompts go out and start work.
- **Mia**: not. "Send, or have it wait" is among the keys that nobody can change (`fixed-keys-send` in `settings.ftl`).
- **Conflict**: the table of keys in `docs/design.md` needs a line. Decide what says it at once when `Ctrl Enter` already sends; T3 Code [adds Shift](https://github.com/pingdotgg/t3code/blob/main/docs/user/composer.md).

### 6. Paths open: in the user's editor, or the folder

- **What**: a file named in a reply or a review can be pressed; a menu offers the editor, the folder, and copying the path.
- **Who**: [Claude Code desktop](https://code.claude.com/docs/en/desktop#open-files-in-other-apps), [Codex](https://learn.chatgpt.com/docs/environments/git-worktrees) ("Open" in the header), [Mira](https://mira.pro/docs/workspace) (at the line).
- **Users**: when it broke in Paradev, [16 👍](https://github.com/ParadevAI/Paradev/issues/5850). Orca is asked for a whole [editor inside, 61 👍](https://github.com/stablyai/orca/issues/7754); opening the user's own is the cheap answer.
- **Mia**: partly. "Open the folder" exists for leftovers (`crates/ui/src/views/projects.rs`) and Mia's data, not for a session or its worktree.
- **Conflict**: with `docs/design.md`: "Only web and mail addresses open." The rule guards against what a reply could trigger; opening a file inside the project in an editor that the user chose keeps its sense.

### 7. The next one that needs me, new session, reopen a pane: one key each

- **What**: a key that goes from one waiting session to the next; `Ctrl N`; a key that brings back the pane closed last; `Ctrl /` for all keys.
- **Who**: [Codex](https://learn.chatgpt.com/docs/reference/commands) has all four ("Next chat needing attention"). Claude Code has [`Ctrl N` and `Ctrl /`](https://code.claude.com/docs/en/desktop#keyboard-shortcuts). Orca reopens closed chats since [24 December](https://github.com/stablyai/orca/releases/tag/v1.4.322).
- **Users**: [jump to the next that needs input, 7 👍](https://github.com/stablyai/orca/issues/12577); [one inbox with keys, 6 👍](https://github.com/stablyai/orca/issues/48900). Few votes, but it is the most frequent move of the day *(inference)*.
- **Mia**: partly. `Ctrl 1` opens "Waits for you" and `Alt 1` to `Alt 9` answer there. `enum Shortcut` in `crates/ui/src/window/keys.rs` has no new session, no next one, no reopening; the list of keys is in the settings.
- **Conflict**: none. Each needs a second key for terminals.

### 8. Project commands: run, test, see it in the browser

- **What**: a project has a few named commands (dev server, tests). One press runs one in the session's folder, in a terminal beside the agent, on a port of its own, and opens the page.
- **Who**: [Codex](https://learn.chatgpt.com/docs/environments/local-environment) (actions), [Conductor](https://www.conductor.build/docs/concepts/testing) (Run, with `$CONDUCTOR_PORT` for each workspace), [T3 Code](https://github.com/pingdotgg/t3code/blob/main/docs/user/t3-json.md) (`previewUrl`), [Claude Code](https://code.claude.com/docs/en/desktop#preview-your-app) (finds the server itself and checks its own work).
- **Users**: ["This is what finally unlocked multi-agent workflow for me. Each session comes with a script that runs a local server in a different port"](https://news.ycombinator.com/item?id=48380889); [ports in Orca, 7 👍](https://github.com/stablyai/orca/issues/5367). One reviewer looks at the plan, ["then the running app before the diff"](https://news.ycombinator.com/item?id=50976463).
- **Mia**: not. It has the browser and terminals for agents, but no shell of the user's and no commands.
- **Conflict**: with `docs/design.md`, where a pane shows a session or a page; a terminal of the user's would be a third kind. No bar of buttons: the entry belongs into the pane's menu, `Ctrl K` and the review.
- **Smaller first step** *(inference)*: the commands and the port alone, given to agents as well, with the page opened in the existing browser.

### 9. What is left of each plan, and what a task has used

- **What**: for each agent the share of its limits that is used and when they begin anew; for each session its tokens.
- **Who**: [Orca](https://github.com/stablyai/orca/blob/main/docs/site/content/docs/agents/usage-tracking.mdx) (warning from 80 percent, tightest limit first), [T3 Code](https://github.com/pingdotgg/t3code/blob/main/docs/user/usage.md), [Claude Code](https://code.claude.com/docs/en/desktop#check-usage).
- **Users**: statistics removed from Claude Code: [126 👍](https://github.com/anthropics/claude-code/issues/102264); [tokens and cost per thread, 62 ▲](https://github.com/pingdotgg/t3code/discussions/13073); [Codex's limit gone from the sidebar, 23 👍](https://github.com/openai/codex/issues/57656).
- **Mia**: partly. Tokens of today for each agent stand in the side column, a mission shows its use, and the context ring is there. Nothing says how much is left before the limit; then "The limit lasts until …".
- **Conflict**: none, if only what agents declare is shown. Codex already sends `account/rateLimits/updated`, which `crates/agents/src/codex/wire.rs` reads. From Claude Code, Mia reads only status and end (`claude/wire.rs`). Orca asks a provider's address with the user's token for more; the README of Mia rules that out ("no direct calls to model providers"). Where an agent says nothing, show nothing.

### 10. Failed checks go to the worker; merge when they pass

- **What**: beside a pull request with failed checks, one button hands them to who made it. A switch merges once checks and reviews pass.
- **Who**: [Codex](https://learn.chatgpt.com/docs/code-review) ("Fix" writes the message, the user sends it), [Claude Code](https://code.claude.com/docs/en/desktop#monitor-pull-request-status) ("Auto-fix", "Merge when ready"), [Orca](https://github.com/stablyai/orca/blob/main/docs/site/content/docs/review/github.mdx), [Conductor](https://www.conductor.build/changelog) ("Ship it", 17 December).
- **Users**: I found no request with many votes. The nearest is [the vanished "Commit & Push" button, 50 👍](https://github.com/openai/codex/issues/47511).
- **Mia**: partly. The review shows state, checks and review (`crates/ui/src/views/changes/landing.rs`) and pushes to an open pull request. Automations can wait for "Checks finished". A button is missing, and merging happens on GitHub.
- **Conflict**: none. Merging on GitHub is outward, so it stays the user's switch. What a check prints is data, not the user's word, as `GLOSSARY.md` says of GitHub events.

### 11. Work goes on by itself after a limit or a restart

- **What**: when a limit ends, the interrupted turn goes on; after a restart, one press continues everything.
- **Who**: [Orca](https://github.com/stablyai/orca/blob/main/docs/site/content/docs/agents/native-chat.mdx) (on by default, with "Don't continue"), [T3 Code](https://github.com/pingdotgg/t3code/blob/main/docs/user/thread-sidebar.md#resume-after-a-usage-limit), [Conductor](https://www.conductor.build/changelog) (after a limit since 23 November, if switched on; after a crash "resume that chat, or all of them at once"), [Antigravity](https://antigravity.google/changelog) (24 November).
- **Users**: [95 👍 in Codex](https://github.com/openai/codex/issues/28931), there for goals.
- **Mia**: mostly. Workers and leads go on when the limit ends, and what waits in the queue goes out (`fn next` in `crates/engine/src/sessions.rs`). After a cut there is one card for all workers. The user's own session without a queue stays where it was: its line says until when the limit lasts, and offers "Go on" only afterwards (`crates/ui/src/standing.rs`).
- **Conflict**: none. Offer it on that line while the limit lasts: "Go on then".

### 12. Rename a session, and a better first title

- **Who**: [Mira](https://mira.pro/docs/layout) (`F2` or a double click), [Codex](https://learn.chatgpt.com/docs/reference/commands).
- **Users**: three requests in Paradev to name work and its branch: [16 👍](https://github.com/ParadevAI/Paradev/issues/7168), [12 👍](https://github.com/ParadevAI/Paradev/issues/7318), [11 👍 11 c](https://github.com/ParadevAI/Paradev/issues/6398).
- **Mia**: not. The title is the first line of the first message, cut (`crates/domain/src/session.rs`); no text for renaming exists. Several lines of one bot differ only by it.
- **Conflict**: none. A helper could write the title as it writes commit messages; Mira had to stop its [title-making conversations from piling up](https://mira.pro/changelog) in the sidebar (27 December).

### 13. A second window

- **Who**: [Orca](https://github.com/stablyai/orca/releases/tag/v1.4.310) since 14 December, Claude Code, [Mira](https://mira.pro/docs/layout).
- **Users**: [298 👍 88 c in Claude Code](https://github.com/anthropics/claude-code/issues/30154), [126 👍 59 c in Orca](https://github.com/stablyai/orca/issues/6074), [74 ▲ in T3 Code](https://github.com/pingdotgg/t3code/discussions/6740).
- **Mia**: partly. The first request is about two sessions side by side, which panes already give. What is missing is a second screen. ADR 0013 says that more than one window may be open.
- **Conflict**: with `docs/design.md`: "Starting Mia again brings the window to the front." It could stay so, with "Move to a new window" on a pane.

### 14. Take over a conversation begun in the CLI

- **Who**: [Orca](https://github.com/stablyai/orca/blob/main/docs/site/content/docs/agents/session-history.mdx) (search and resume all transcripts on the computer), [Claude Code desktop](https://code.claude.com/docs/en/desktop) (`/resume` lists the sessions of the CLI and goes on with the same one), [Mira](https://mira.pro/docs/sessions) (import), [Conductor](https://www.conductor.build/changelog) (offers it at the first start, 0.107.2).
- **Users**: [168 👍 44 c in Claude Code](https://github.com/anthropics/claude-code/issues/28791), [25 👍](https://github.com/pingdotgg/t3code/issues/330) and [31 ▲](https://github.com/pingdotgg/t3code/discussions/6873) in T3 Code, [10 👍 in Paseo](https://github.com/getpaseo/paseo/issues/237).
- **Mia**: not. `Ctrl K` finds what was said in Mia's own sessions only.
- **Conflict**: none. It would be a direct session, not a bot. A newcomer's first task is often the one already open in a terminal *(inference)*. Each adapter needs a list of past sessions; Codex has [`thread/list`](https://github.com/openai/codex/blob/main/codex-rs/app-server/README.md).

### 15. A side question that leaves the conversation alone

- **Who**: `/btw` or `/side` in [Claude Code](https://code.claude.com/docs/en/desktop#ask-a-side-question-without-derailing-the-session), [Cursor](https://cursor.com/docs/agent/overview), Codex, Antigravity, Orca and T3 Code.
- **Users**: [104 ▲ in T3 Code](https://github.com/pingdotgg/t3code/discussions/7311), its second most wanted idea.
- **Mia**: not. A new line with the same bot shares its memory, not what was just said.
- **Conflict**: none. It needs a fork of the conversation, which an adapter would declare. A pane beside the original is the natural place.

### 16. Go back to an earlier message, with or without the files

- **What**: change something said earlier; the conversation returns to that point, the files too if wanted.
- **Who**: [Mira](https://mira.pro/docs/branches) (conversation, code or both), [T3 Code](https://github.com/pingdotgg/t3code/blob/main/docs/user/composer.md#edit-an-earlier-prompt), [Cursor](https://cursor.com/docs/agent/overview) (files only), Orca.
- **Users**: [70 👍 in Codex](https://github.com/openai/codex/issues/11086); an early request in Claude Code drew [83 comments](https://github.com/anthropics/claude-code/issues/353).
- **Mia**: not.
- **Conflict**: none, but it is the costliest one here. T3 Code's snapshots of every turn [ran into timeouts, 39 c](https://github.com/pingdotgg/t3code/issues/26227) and [filled a 96 GB disk](https://github.com/pingdotgg/t3code/issues/38102). If built: the conversation first, files only in a worktree that one session has to itself, and with a limit on size.

### 17. An environment for each project, so that two accounts can coexist

- **What**: a project can give an agent its own variables, for example another configuration folder, and so another account.
- **Users**: the most wanted thing I found: [1287 👍 301 c in Claude Code](https://github.com/anthropics/claude-code/issues/18435); in Orca [45 👍](https://github.com/stablyai/orca/issues/23227), [35 👍](https://github.com/stablyai/orca/issues/11557), [30 👍](https://github.com/stablyai/orca/issues/47020); [per-project GitHub accounts, 49 ▲](https://github.com/pingdotgg/t3code/discussions/35227).
- **Mia**: partly. Variables exist for an agent, for all projects alike (Settings, Agents, "Environment").
- **Conflict**: the way others do it does: saved accounts, a sign-in and switching at the limit are ruled out by "Mia … has no login or credential screens". Variables are not: the user signs in with the CLI, once in each folder.

### 18. An agent that is missing or signed out says so, with the way on

- **Who**: [Mira](https://mira.pro/changelog) ("Install a missing agent right in the conversation, or let another assistant answer", 29 December); [Conductor](https://www.conductor.build/changelog) (the error stays in the chat and the row gets a red mark, 0.107.2); [Orca](https://github.com/stablyai/orca/blob/main/docs/site/content/docs/agents/native-chat.mdx) (Install, then "Check again").
- **Users**: a user of Orca lists ["BYO CLI setup and multi-account auth"](https://github.com/stablyai/orca/discussions/91673) first among what stops newcomers (1 ▲).
- **Mia**: partly. A missing or too old agent is told in the settings, with "How to install it", and in the session that cannot start, with "Try again" (`enum Obstacle` in `crates/domain/src/session.rs`). For an ended sign-in I found no text and no separate failure in `crates/agents/src` or `crates/domain/src`; the turn would fail with the agent's words.
- **Conflict**: no sign-in screen of Mia's own. Opening the agent in Terminal, where it asks by itself, respects the rule. Only a failure that the agent declares may lead there, never a text that looks like one.

### 19. Finished work leaves the list, and can be brought back

- **Who**: [Claude Code](https://code.claude.com/docs/en/desktop#archive-a-session) (archives when the pull request is merged, if switched on), [T3 Code](https://github.com/pingdotgg/t3code/blob/main/docs/user/thread-sidebar.md#settle-snooze-and-archive) (`Ctrl Z` while the notice is there).
- **Users**: [32 👍 in Orca](https://github.com/stablyai/orca/issues/19673) for archiving at all; Codex is told that [an accidental archive looks like deletion](https://github.com/openai/codex/issues/30230) (1 👍).
- **Mia**: partly. Archive and unarchive exist, by hand and one at a time (`archive-session` in `session.ftl`). Nothing undoes or suggests it.
- **Conflict**: none. Suggest it where a merge is told; do not do it silently.

### Looked at, and not recommended

| Pattern | Why not |
| --- | --- |
| Sounds | Asked for often, supported by few: [0](https://github.com/stablyai/orca/issues/92214) to [3 👍](https://github.com/openai/codex/issues/28013). If wanted, one quiet sound for "needs you", off at first |
| Suggested next prompt | Divided: [31 ▲ for it](https://github.com/pingdotgg/t3code/discussions/6839), [59 👍 against Claude's boxes](https://github.com/anthropics/claude-code/issues/102273). It also spends the user's plan |
| Snoozing until a time | Orca, Mira and T3 Code have it. I found no strong demand, and Mia separates "waiting" from "needs you" already |
| Switching accounts at a limit | Needs saved sign-ins: against the requirements |
| Tabs, status bar | Against the requirements or `docs/design.md` |
| Voice | [54 👍 in Orca](https://github.com/stablyai/orca/issues/47597), but left out of v1 in issue 8 |
| Board of cards | Vibe Kanban's users loved it, but Mia's items and overview do that job *(inference)* |

## What changed lately

- **Orca** ships almost daily ([releases](https://github.com/stablyai/orca/releases)). In December: several windows (14), an inbox of unread things (16), answering from the item's card (21), pinned bots and orange counts of what needs the user (25), a start without a project and, still as an experiment for existing users, threads that can be snoozed or marked as done (29), agents from the ACP registry (30).
- **Mira** moved everybody to a new interface on [21 December](https://mira.pro/changelog) and keeps the classic one as a choice. Its inbox was simplified again and again: badges count only what waits for the user (15), sorting by AI is off (27).
- **Conductor** was bought by Meta in November. The [announcement](https://www.conductor.build/announcement) first told of an end in early 2027 ([quoted on Hacker News](https://news.ycombinator.com/item?id=50369878)); it now says "Plans have changed! We'll still be developing Conductor." On 18 December it introduced a chat that leads other chats.
- **The Codex app** is now part of the ChatGPT desktop app, also on Linux. **Cursor** calls itself Grok Build. **Superset** became Paradev.
- **Vibe Kanban's** company [closed in April](https://www.vibekanban.com/blog/shutdown): most users did not pay. The community maintains it.
- **herdr** has a [native app](https://news.ycombinator.com/item?id=50298436) since October, which its users change with mods.
- **T3 Code** is the newcomer that users name most as the way out of Conductor in [that thread](https://news.ycombinator.com/item?id=50369503), beside Orca, herdr and Paseo. This is my reading of the thread, not a count.

## Step by step

"Best" is my choice from the documentation.

| Step | Best of the others | Mia | Difference |
| --- | --- | --- | --- |
| **First start to first task** | Codex: sign in, open a folder, write. Mira: [sign in, then three steps](https://mira.pro/docs/quickstart), skipped if an agent is ready; then three ready tasks to press | Add a folder, trust it, write, `Enter`: four steps, no account | Mia is as short. It lacks a check that an agent is ready (18) and the open work from the CLI (14) |
| **Giving a task** | T3 Code, Cursor: `/`, `@` files and earlier chats, `#` pull requests, files of any kind | Pictures, files by path, work mode, `@` bots, arrow up for earlier words, drafts kept | 2, 3, 5 |
| **Several agents** | Orca: signs, unread, sorting, folders for bots. One team with over a hundred bots [cannot see who works in a closed folder](https://github.com/stablyai/orca/discussions/84427) (2 ▲) | Panes, overview of all with "Waits for you", signs in the column, loudest sign on the project | 4, 7. No filter by project in the overview |
| **Being called and answering** | Mira: [a strip on the screen](https://mira.pro/docs/sessions) that answers without the window. Orca: answers from Slack and phones | One page, card where the work stopped, `Alt` with a number, a notice for each of three kinds | Mia is ahead inside the window. No sound, no answer from the notice itself |
| **Reviewing** | Codex: comments on lines, stage or revert parts, review by another agent. Claude Code: walk through findings one by one | Tree, two columns, "Seen", comments sent together, `F7`, judges in missions | Mia is level. No parts of a file, no single turn |
| **Landing** | Conductor: "Ship it", one press to the merge. Claude Code: two switches | Verified work merges by itself; form for a pull request, written by a helper | Mia is ahead locally; 10 for GitHub |
| **Running the result** | Codex, Conductor, T3 Code: one press, own port, page beside it | Browser only | The largest gap: 8, 1 |
| **The next day** | Orca: search in all transcripts, resume, chat or terminal | Search in what was said, archive, everything goes on without a window, one card for what was cut off | 11, 12, 14 |
| **Undo** | Mira: rewind conversation, code or both; fork from any reply | None within a session; worktrees and "Discarding" protect the rest | 15, 16 |
| **Keyboard** | Codex: about 60 commands with keys, and a page that lists and assigns them | Most things, some fixed | 5, 7 |
| **Usage and cost** | Orca: what is left of each plan. T3 Code: estimated cost | Tokens today, context ring, limits for bots and missions | 9 |
| **Errors, sign-in** | Conductor: the error stays, with a mark on the row | Failures wait for the user in coral, tries again by itself, says until when a limit lasts | 18 |

## What users say

**They praise**

- Seeing who waits. herdr: ["visual indication which agent is working and which is waiting for an input"](https://news.ycombinator.com/item?id=50302116), named first of three reasons to leave tmux after 30 years.
- Work that survives the window, and [agents that come back in the right session after a reboot](https://news.ycombinator.com/item?id=50302996).
- Worktrees without effort: ["the correct way becomes just as fast. That's basically the heart of good UX"](https://news.ycombinator.com/item?id=50372271), on Conductor.
- Restraint. On Conductor: ["doesn't try to be absolutely everything - but does a few things really well"](https://news.ycombinator.com/item?id=50370742).

**They miss** (most votes first; numbers above): several accounts, several windows, one history for CLI and app, the choice of the sending key, going back to a message, the base branch, side questions.

**They doubt** that many agents help at all: ["I find myself to be a huge bottleneck"](https://news.ycombinator.com/item?id=49205397). Review is where time goes. This speaks for Mia's judges and for showing the running result (8), not for more agents at once *(inference)*.

## Complaints that Mia should not repeat

1. **Controls that vanish.** Codex lost its context indicator ([176 👍 172 c](https://github.com/openai/codex/issues/23794)) and branch choice ([101 👍 64 c](https://github.com/openai/codex/issues/49532)). Claude Code lost statistics ([126 👍](https://github.com/anthropics/claude-code/issues/102264)) and grouping by project ([47 👍 64 c](https://github.com/anthropics/claude-code/issues/102088)). Vibe Kanban's new interface brought ["Bring back old UI"](https://github.com/BloopAI/vibe-kanban/issues/2687) (33 👍 39 c). *For Mia*: change a place in one step and say where it went; never remove what shows context, limits or branch.
2. **Weight and freezing.** Codex on macOS ([399 👍](https://github.com/openai/codex/issues/25719)) and Windows ([87 👍 114 c](https://github.com/openai/codex/issues/20214)); its waiting animation alone kept the graphics card busy ([57 👍 60 c](https://github.com/openai/codex/issues/16857)). A user left Superset over glitches and ["2GB! is too much"](https://news.ycombinator.com/item?id=48237990). *For Mia*: being native is an advantage only as long as eight busy panes stay fast.
3. **Words and questions that get lost.** Queued messages in Codex could neither be sent nor changed ([65 👍](https://github.com/openai/codex/issues/45019), [54 👍 49 c](https://github.com/openai/codex/issues/44781)); a question card vanished before it could be answered ([21 👍 29 c](https://github.com/openai/codex/issues/43803)). *For Mia*: its rule that a question stays until it is answered is worth a test in every mode.
4. **A sign-in for a local tool, and telemetry.** Paradev ([23 👍](https://github.com/ParadevAI/Paradev/issues/2685), [12 👍](https://github.com/ParadevAI/Paradev/issues/4894)), Vibe Kanban ([10 👍](https://github.com/BloopAI/vibe-kanban/issues/2952)), telemetry in T3 Code ([37 👍](https://github.com/pingdotgg/t3code/issues/4123)). Mia has neither, and could say so at the first start.
5. **Tools that end.** The thread on Conductor's sale ([222 points, 228 comments](https://news.ycombinator.com/item?id=50369503)) asks for open source and a way to take one's data along. Mia is MIT and keeps its data in one folder.
6. **A dangerous default.** Claude Code's prompt came to rest on "Always allow" ([23 👍](https://github.com/anthropics/claude-code/issues/102136)). *For Mia*: the filled answer is the narrow one.
7. **Growing in all directions.** After a week with Orca: ["buttons that don't work, menus that don't disappear"](https://news.ycombinator.com/item?id=50371064). An issue calls its interface [cluttered since bots came](https://github.com/stablyai/orca/issues/65427) (0 👍). Few voices, but they concern Mia's own model.
8. **Full disks.** Orca is asked for a way [not to create worktrees, 33 👍](https://github.com/stablyai/orca/issues/13846). Its answer in December was copies that [take about 95 percent less space](https://github.com/stablyai/orca/releases/tag/v1.4.314) on some file systems.

## What Mia already has that others are asked for

Not to be lost in a redesign, and worth showing to newcomers.

| Asked for elsewhere | In Mia |
| --- | --- |
| [Several worktrees side by side, 33 👍 27 c](https://github.com/stablyai/orca/issues/8377) | Panes, each with a session |
| [One inbox across all bots, with keys, 6 👍](https://github.com/stablyai/orca/issues/48900) | "Waits for you", `Alt` with a number |
| [Queue and steer, 76 👍](https://github.com/pingdotgg/t3code/issues/231); [queue in Claude Code, 217 👍](https://github.com/anthropics/claude-code/issues/50246) | Both, with order, change and take back |
| Context in sight, 176 👍 (above); [35 👍 in T3 Code](https://github.com/pingdotgg/t3code/issues/9352) | The ring beside the model |
| [Chat that does not jump while one reads, 17 👍](https://github.com/anthropics/claude-code/issues/99736) | "Once they scroll back … nothing moves" |
| [Archiving, 32 👍](https://github.com/stablyai/orca/issues/19673); [seeing archived sessions, 22 👍](https://github.com/anthropics/claude-code/issues/102116) | "Archived" below each project |
| [Agents of one's own, 52 👍 47 c](https://github.com/stablyai/orca/issues/2284) | Settings, ACP or terminal |

## What I could not verify

- **Reddit** refuses automated reading, so its opinions are missing; r/conductorbuild and r/ClaudeCode would be worth a look by hand. The New Stack's review of Conductor refused too.
- **How the products feel.** Nothing here was run. Steps and claims of speed are the makers' own.
- **Mira's users.** It is closed source and has no public list of requests that I found. Its changelog shows what it changed, not what people wanted.
- **Numbers of users.** Stars on GitHub (Orca 227,000, T3 Code 119,000, herdr 57,000) are no measure of use.
- **Mia in use.** Where this says "not", I searched the code and the English texts. The ticket that uses the running app may find a way I missed.
- **What each agent declares** for 2, 9, 14, 15 and 16 was checked only where a link stands. Pi, OpenCode and Antigravity CLI need a look before a design is fixed.
