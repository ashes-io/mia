# mia

A desktop workbench in which lasting bots put coding agents to work and show the user what needs them.

## Language

**Workbench**:
Everything mia knows at one moment: **Projects**, **Bots**, **Sessions**, **Items**, **Messages** and **Automations**. The window is a view of it.
_Avoid_: Workspace, store, model

**Service**:
The part of mia that does the work: it has the data, runs the **Agents**, and goes on without a window. There is one for each data folder.
_Avoid_: Daemon, server, backend

**Device**:
A computer from which the user opens windows of a **Service** that runs on another one. It is let in after it has been paired once, and the user can turn it away again.
_Avoid_: Client, remote, host

### Who does the work

**Agent**:
A coding CLI that mia runs, such as Claude Code, Codex, Pi or Antigravity CLI, or one that the user has added by naming its command.
_Avoid_: Harness, provider, model

**Bot**:
A lasting teammate with a name, a job, an identity, a memory and a chosen **Agent**. It belongs to no **Project**.
_Avoid_: Assistant, persona, agent

**Portrait**:
The picture by which the user knows a **Bot**: a drawn character from the set of people or of animals, or a picture of the user's own. A **Worker** has that of its bot.
_Avoid_: Face, avatar, icon, emblem

**Presence**:
How a **Bot** or a **Session** is getting on, as the sign beside it says: at work, in need of the user, waiting, idle, paused, failed, or unknown because the agent does not say.
_Avoid_: Eyes, mood

**Place**:
One of the parts of mia that the top of the side column leads to: Waits for you, Overview, Messages, Automations.
_Avoid_: Room, tab, section

**Side column**:
The part at the left with the places, the **Bots** with their **Sessions**, and the **Projects**.
_Avoid_: Sidebar, rail, list

**Side panel**:
The part at the right that shows what belongs to the active **Session**: the **Items** of its **Bot**, changes, files and the browser.
_Avoid_: Inspector, drawer, sidebar

**Pane**:
A part of the content area that shows one **Session** or one **Page**. The user arranges several of them freely, side by side and one above the other.
_Avoid_: Split, tile, tab, view, dock

**Identity**:
The text that says who a **Bot** is, how it works and what it must never do.
_Avoid_: Soul, system prompt

**Memory**:
The notes a **Bot** keeps between **Sessions**. They inform it and never instruct it.
_Avoid_: Context, history

### Where it happens

**Project**:
A folder the user has added to mia and decided whether to trust.
_Avoid_: Repo, workspace

**Session**:
One conversation with an **Agent**, which can be resumed after the program behind it has ended.
_Avoid_: Chat, thread, tab

**Home**:
The one ongoing **Session** in which a **Bot** and the user talk.
_Avoid_: Main chat

**Worker**:
A **Session** a **Bot** starts for one job, in a git worktree of its own.
_Avoid_: Subagent, child

**Worktree**:
The folder and branch a **Worker** has to itself, apart from the user's own checkout.
_Avoid_: Checkout, sandbox

**Target**:
The branch a **Worktree** was started from, and into which its work is merged.
_Avoid_: Base, parent

**Changes**:
What a **Worker** did in its **Worktree**, committed or not.
_Avoid_: Diff, patch

**Landing**:
What becomes of a **Worker**'s **Changes** once its job is over: merged into the **Target**, put into a pull request, sent back to the **Worker**, put off or discarded. Only the user decides it.
_Avoid_: Delivery, integration

**Mode**:
How a **Session** is shown: Chat, mia's own view of the conversation, or Terminal, the **Agent**'s own interface.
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

**Transcript**:
What has happened in a **Session**, entry by entry. It only grows, and leaves out what is still going on.
_Avoid_: History, log

**Browser**:
The Chrome or Chromium that mia shows in its window and that the **Agents** use through tools.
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

### Keeping track

**Item**:
A piece of work that is tracked until it is done or canceled.
_Avoid_: Task, ticket, issue

**Needs you**:
The state of an **Item** or **Session** that cannot go on until the user decides something.
_Avoid_: Blocked, pending

**Waiting**:
The state of an **Item** or **Session** that depends on something outside mia, such as a usage limit that will end, and so interrupts nobody.
_Avoid_: Blocked, paused

**Approval**:
The user's answer to an **Agent** that asks to use a tool. Only the user can give one.
_Avoid_: Permission, confirmation

**Inquiry**:
What an **Agent** asks the user in the middle of a **Turn**: for an **Approval**, or to decide something.
_Avoid_: Prompt, request

**Step**:
One of the parts into which an **Agent** says it has divided its work: ahead, under way or done. mia shows the steps an agent names, and never works out any by itself.
_Avoid_: Plan, task, to-do, progress

**Act**:
What an **Agent** has done with one of mia's own tools, such as creating an **Item** or starting a **Worker**. mia records it itself, so it leads to what it was about.
_Avoid_: Action, deed

**Permission mode**:
What an **Agent** may do in a **Session** without an **Approval**: Ask, Accept edits or Full access.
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
Something one **Bot** or **Worker** sends to another through mia. It never counts as the user's word.
_Avoid_: Mail, notification

**Chain**:
Everything that follows from one word of the user or one **Run**: the **Messages** and the **Turns** they lead to. mia shows it as one conversation.
_Avoid_: Thread, conversation

**Question**:
A **Message** that expects a reply, while the job stays with the sender.
_Avoid_: Request, ask

**Reply**:
The **Message** that answers a **Question**. mia writes it if whoever was asked cannot.
_Avoid_: Response, answer

**Handoff**:
A **Message** that moves an **Item** to another **Bot**.
_Avoid_: Delegation, transfer

**Note**:
A **Message** that informs its receiver and never wakes it.
_Avoid_: Status, FYI

**Nudge**:
What mia itself says to an **Agent**, such as asking a **Worker** for the **Report** it owes.
_Avoid_: Reminder, system message

**Report**:
The **Message** with which a **Worker** ends its job, saying whether it succeeded.
_Avoid_: Result, summary

### Models

**Provider**:
An AI API that mia itself can call: its protocol, address and key source.
_Avoid_: Vendor, account

**Model**:
One model offered by a **Provider** or an **Agent**, with the **Options** it accepts.
_Avoid_: Engine

**Option**:
A setting that a **Model** accepts, such as reasoning effort, with its own kind and allowed values.
_Avoid_: Parameter, knob

**Helper**:
A small text job mia does for the user, such as drafting a commit message.
_Avoid_: AI feature, assistant
