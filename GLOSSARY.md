# Mia

A desktop workbench in which lasting bots put coding agents to work and show the user what needs them.

## Language

**Workbench**:
Everything Mia knows at one moment: **Projects**, **Bots**, **Sessions**, **Items**, **Messages** and **Automations**. The window is a view of it.
_Avoid_: Workspace, store, model

**Service**:
The part of Mia that does the work: it has the data, runs the **Agents**, and goes on without a window. There is one for each data folder.
_Avoid_: Daemon, server, backend

**Device**:
A computer or a phone from which the user uses a **Service** that runs on another computer. It is let in after it has been paired once, and the user can turn it away again.
_Avoid_: Client, remote, host

**Environment**:
One **Service** that a window can connect to: either this computer's own service or a paired service on another computer. Switching environments reconnects the window live without stopping work on the other services.
_Avoid_: Profile, cluster, server

### Who does the work

**Agent**:
A coding CLI that Mia runs, such as Claude Code, Codex, Pi, Antigravity CLI or OpenCode, or one that the user has added by naming its command. One that the user has **blocked** is started for nothing and offered nowhere until they unblock it.
_Avoid_: Harness, provider, model

**Bot**:
A teammate with a name, a **Position**, a **Portrait**, an **Identity**, a **Memory** and an **Agent**, automatically generated from a **Template** when work begins in a **Project**.
_Avoid_: Assistant, persona, agent

**Template**:
A reusable role blueprint—one of Mia's eighteen built-in specialist templates or a custom one added by the user in settings—defining a **Position**, a **Duty**, a one-line job description, an **Identity**, an optional preferred **Agent** and **Model**, and whether the built-in role is enabled for automatic spawning. Mia spawns **Bots**, **Workers** and **Members** from enabled templates automatically according to actual work.
_Avoid_: Preset, archetype, persona

**Position**:
What a **Bot** is, in a word or two, such as engineer or reviewer. It stands in brackets after its name.
_Avoid_: Title, role, job, duty

**Space**:
What a **Bot** has in one **Project**: its shared **Memory**, its **Homes** and other **Sessions**, its **Items**, **Missions** and **Automations** there. Concurrent **Sessions** in the same space share only the **Bot**'s **Identity** and **Memory**, while keeping their work isolated. Nothing in one space is seen from another; one more space belongs to no project, and the user mostly reads only the name of the project.
_Avoid_: Desk, seat, workspace, instance

**Portrait**:
The picture by which the user knows a **Bot**: a drawn character from the set of people or of animals, or a picture of the user's own. A **Worker** has that of its bot, and a **Member** one of its own.
_Avoid_: Face, avatar, icon, emblem

**Presence**:
How a **Bot** or a **Session** is getting on, as the sign beside it says: at work, in need of the user, waiting, idle, paused, failed, or unknown because the agent does not say.
_Avoid_: Eyes, mood

**Place**:
One of the parts of Mia that the top of the side column leads to: Waits for you, Overview, Messages, Automations.
_Avoid_: Room, tab, section

**Side column**:
The part at the left with the places, the **Bots** with their **Sessions**, and the **Projects**.
_Avoid_: Sidebar, rail, list

**Side panel**:
The part at the right that shows what belongs to the active **Session**: its **Items**, **Changes**, shared **Identity** and **Memory** files, and the **Browser**.
_Avoid_: Inspector, drawer, sidebar

**Pane**:
A part of the content area that shows one **Session** or one **Page**. The user arranges several of them freely, side by side and one above the other.
_Avoid_: Split, tile, tab, view, dock

**Identity**:
The text that says who a **Bot** is, how it works and what it must never do.
_Avoid_: Soul, system prompt

**Memory**:
The durable and short-term notes kept in Mia's dedicated independent memory store across five ownership scopes—**Global** user preferences, **Position/Role** craft keyed by **Template** (universal and project-scoped, inherited by newly auto-generated **Bots** and **Workers**), **Project** shared memory, a **Bot**'s **Space** and cross-project general memory, and isolated **Session** working memory—classified by temporal tier (short-term or long-term) and cognitive kind (semantic facts, procedural checklists, or episodic incidents), searchable offline via bilingual hybrid retrieval. They inform agents and never instruct them.
_Avoid_: Context, history

**Instructions**:
The full text Mia gives an **Agent** when a **Session** starts: its role, its tools, its **Identity** and whatever **Memory** applies to it.
_Avoid_: System prompt, soul

### Where it happens

**Project**:
A folder the user has added to Mia and decided whether to trust. Selecting a trusted project opens Start pre-selected to it, while its ongoing group conversation and background collaboration live in its unified **Room**.
_Avoid_: Repo, workspace

**Room**:
The unified overview conversation of a trusted **Project**, aggregating active **Sessions**, **Missions**, merged deliveries and inline decisions across its **Bots**, with a **Session** filter when several tasks run at once and background collaboration folded on demand.
_Avoid_: Channel, lobby, thread

**Session**:
One isolated line of conversation and work with an **Agent**, which can be resumed after the program behind it has ended; its **Workers**, **Mission**, **Proposal** and **Items** stay apart from other sessions even under the same **Bot**. When archived, it keeps its **Transcript** under the **Project**'s archived list, is left out of active lists, **Room** feeds, `@`-mentions and **Presence**, and returns when unarchived or spoken to again.
_Avoid_: Chat, thread, tab

**Home**:
A top-level **Session** of a **Space** in which a **Bot** and the user talk and may start **Workers** or a **Mission**. A **Bot** may hold several concurrent homes in the same **Space**, sharing only its **Identity** and **Memory** while isolating all work.
_Avoid_: Main chat

**Worker**:
A **Session** a **Bot** or the **Lead** of a **Mission** starts for one job, in a git worktree of its own.
_Avoid_: Subagent, child

**Worktree**:
The folder and branch a **Worker** has to itself, apart from the user's own checkout.
_Avoid_: Checkout, sandbox

**Leftover**:
A **Worktree** that belongs to no **Session** any more, with work in it that is nowhere else.
_Avoid_: Orphan, stale worktree

**Target**:
The branch a **Worktree** was started from, and into which its work is merged. For a **Member** it is the branch of the **Mission**.
_Avoid_: Base, parent

**Changes**:
What a **Worker** did in its **Worktree**, committed or not. For a **Session** that works in the project's own folder: all that is not committed there, whoever did it.
_Avoid_: Diff, patch

**Landing**:
What becomes of the **Changes** of a **Worker** or a **Mission** once the work is over: verified local merges into the **Target** are performed automatically by the **Lead** or **Mission**, while conflicts, pull requests, revisions or discards are decided with the user when needed.
_Avoid_: Delivery, integration

**Mode**:
How a **Session** is shown: Chat, Mia's own view of the conversation, or Terminal, the **Agent**'s own interface.
_Avoid_: Surface, view type

**Turn**:
One stretch of an **Agent**'s work, from being prompted to falling idle.
_Avoid_: Run, response

**Queue**:
What the user has said in a **Session** and the **Agent** has not begun with. It goes out one by one, each as a **Turn** of its own.
_Avoid_: Backlog, outbox

**Steer**:
To say something to an **Agent** in the middle of its **Turn**, instead of adding it to the **Queue**. Only the user can.
_Avoid_: Interject, inject

**Agent command**:
What the user can name in their words and the **Agent** knows, behind the prefix that it has in the agent's own interface: `/`, `$` or `@`. It is a command, a skill or a subagent, and comes with the agent, or from the **Project** or the user.
_Avoid_: Slash command, macro, prompt template, shortcut

**Built-in command**:
An **Agent command** that the agent's own interface carries out by itself, such as the choice of the model. In Chat Mia has a place for it or asks the agent for it.

**Command for the shell**:
What the user writes behind an exclamation mark at the beginning. It is run where the **Agent** works, without asking, and only the user can write one.
_Avoid_: Bash mode, shell escape

**Picture**:
An image that the user gives an **Agent** with their words. Mia keeps it with the **Session**, and shows the agent the picture itself or tells it where the file is.
_Avoid_: Image, attachment, photo

**Transcript**:
What has happened in a **Session**, entry by entry. It only grows, and leaves out what is still going on.
_Avoid_: History, log

**Browser**:
The Chrome or Chromium that Mia shows in its window and that the **Agents** use through tools.
_Avoid_: Webview, preview

**Page**:
One web page open in the **Browser**. It belongs to a **Session**, and only that session's **Agent** can see it.
_Avoid_: Tab, target

**Control**:
Who may act on a **Page** right now: the **Agent** or the user. The other one can only look.
_Avoid_: Lock, focus

**Permit**:
What the user has allowed the **Agent** of one **Session** in the **Browser** beyond what all may do: to open **Pages** of a host in a private network, or to give files to a site.
_Avoid_: Approval, exception

### Working together

**Mission**:
One goal at which auto-generated **Members** work together under a **Lead**, on a branch of its own. It ends when the goal is reached (and its branch merged into the **Target**), given up or canceled.
_Avoid_: Task, job, run, swarm

**Formation**:
How a **Mission** is arranged: who leads, who talks to whom, and who judges. There are Orchestrator, Swarm, Teamwork and Workflow.
_Avoid_: Mode, pattern, strategy

**Proposal**:
A **Mission** before it begins: goal, **Formation** and limits, and the **Brief** or script that the user has to approve. The user changes it, begins it or dismisses it.
_Avoid_: Draft, plan, request

**Lead**:
Whoever divides the goal, hands out the parts and says when it is reached: the **Bot**, a **Member** with that duty, or the script of a **Workflow**.
_Avoid_: Coordinator, manager, sentinel

**Member**:
A **Worker** in a **Mission**, with a name, a **Duty** and an **Agent** of its own.
_Avoid_: Subagent, teammate

**Duty**:
What a **Member** is there to do: to lead, explore, build, review, challenge or audit, or something the user has added.
_Avoid_: Role, job, function

**Board**:
Where all **Members** of a **Mission** write and read. A post on it is a **Message** to everybody and wakes only those it names.
_Avoid_: Channel, room, feed

**Gate**:
What others have to say about an **Item** of a **Mission** before its **Changes** are joined to the mission's branch.
_Avoid_: Check, verification, sign-off

**Judgement**:
What one **Member** says at a **Gate** about work that is not its own: passed, or sent back with what is wrong. It holds for exactly the **Changes** it has seen.
_Avoid_: Verdict, approval, review

**Round**:
What happens at a **Gate** with work that was handed in once: each **Duty** of the gate has a **Judgement** on it, and all that is wrong goes back together. After three rounds that ended so the **Lead** decides how it goes on.
_Avoid_: Iteration, attempt, cycle

**Brief**:
What a **Mission** is to reach, how one can tell for each part, and what it must not do. In Teamwork the user approves it before anything begins.
_Avoid_: Spec, prompt, plan

**Milestone**:
A part of the goal that is built, joined and judged as a whole before the next one begins.
_Avoid_: Stage, sprint, phase

**Workflow**:
A script that leads a **Mission**: which **Agents** work, in what order or at the same time, and in what form each gives its result. It can be kept and run again.
_Avoid_: Pipeline, recipe, macro

**Phase**:
A named part of a **Workflow**, under which the user sees who works in it.
_Avoid_: Stage, step, milestone

### Keeping track

**Item**:
A piece of work that is tracked until it is done or canceled.
_Avoid_: Task, ticket, issue

**Needs you**:
The state of an **Item** or **Session** that cannot go on until the user decides something.
_Avoid_: Blocked, pending

**Waiting**:
The state of an **Item** or **Session** that depends on something outside Mia, such as a usage limit that will end, and so interrupts nobody.
_Avoid_: Blocked, paused

**Approval**:
The user's answer to an **Agent** that asks to use a tool. Only the user can give one.
_Avoid_: Permission, confirmation

**Inquiry**:
What an **Agent** asks the user in the middle of a **Turn**: for an **Approval**, or to decide something.
_Avoid_: Prompt, request

**Step**:
One of the parts into which an **Agent** says it has divided its work: ahead, under way or done. Mia shows the steps an agent names, and never works out any by itself.
_Avoid_: Plan, task, to-do, progress

**Act**:
What an **Agent** has done with one of Mia's own tools, such as creating an **Item** or starting a **Worker**. Mia records it itself, so it leads to what it was about.
_Avoid_: Action, deed

**Permission mode**:
What an **Agent** may do in a **Session** without an **Approval**: Ask, Accept edits or Full access. The user can choose one for all **Members** of a **Mission** at once.
_Avoid_: Sandbox, trust level

**Automation**:
A rule that wakes a **Bot** at a time or on an event.
_Avoid_: Schedule, trigger, cron job

**Run**:
One time an **Automation** was due or started by hand, and what came of it.
_Avoid_: Execution, job

**Plan**:
What an **Automation** has its **Bot** do, and when. The user writes it, or the **Bot** for itself.
_Avoid_: Task, configuration

**Precheck**:
A command of the user's that has to succeed before a **Run** begins by itself.
_Avoid_: Condition, guard, hook

**GitHub event**:
Something that happened to an issue or pull request, which an **Automation** can wait for. What it says never counts as the user's word.
_Avoid_: Notification, webhook

### Talking to each other

**Message**:
Something one **Bot** or **Worker** sends to another through Mia. It never counts as the user's word.
_Avoid_: Mail, notification

**Chain**:
Everything that follows from one word of the user or one **Run**: the **Messages** and the **Turns** they lead to. Mia shows it as one conversation.
_Avoid_: Thread, conversation

**Question**:
A **Message** that expects a reply, while the job stays with the sender.
_Avoid_: Request, ask

**Reply**:
The **Message** that answers a **Question**. Mia writes it if whoever was asked cannot.
_Avoid_: Response, answer

**Handoff**:
A **Message** that moves an **Item** to another **Bot**.
_Avoid_: Delegation, transfer

**Note**:
A **Message** that informs its receiver and never wakes it.
_Avoid_: Status, FYI

**Nudge**:
What Mia itself says to an **Agent**, such as asking a **Worker** for the **Report** it owes.
_Avoid_: Reminder, system message

**Report**:
The **Message** with which a **Worker** ends its job, saying whether it succeeded.
_Avoid_: Result, summary

### Models

**Model**:
One model offered by an **Agent**, with the **Options** (such as reasoning effort) it accepts.
_Avoid_: Engine

**Option**:
A setting that a **Model** accepts, such as reasoning effort, with its own kind and allowed values.
_Avoid_: Parameter, knob

**Helper**:
A small text job Mia runs through the user's **Agent**, such as drafting a commit message or pull request description.
_Avoid_: AI feature, assistant
