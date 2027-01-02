# Design

What Mia looks like and why. Screens are built from these rules; a screen that needs something else changes the rule here first. The drawing behind them, with pictures of the main views in both themes and with every measure, is on the branch `prototype/look-after-orca-and-mira`: where a rule here leaves something open, that drawing decides.

## Ideas

Mia takes Orca and Mira as its models. From Orca come the bones: bots in a list with what they are at, a calm conversation, a panel with the items of a bot, state in colour, panes that can be divided. From Mira comes the skin: content that floats on a quiet ground, and cards. The user has asked for both, for a look that is not plain, for clean colours, for small, fine elements, and for depth: cards with small radii and shadows, in layers. Mia's marks, colours and pictures are its own.

1. **Who is at what.** Bots and workers have a portrait, a name, and one line that says what they are doing right now. Whoever looks at the list knows how things stand.
2. **Calm where one reads, colour where one looks.** What is said stands as plain text on a quiet pane. State, kinds of work, bots and changes have colour, so that the eye finds them.
3. **Many at once.** The user works with several agents at the same time and sees them at the same time, side by side or all of them in the overview.
4. **What needs the user is loud, and only that.** Coral marks what waits for the user and nothing else: never decoration, never a button. It can be answered on the spot. If nothing on screen is coral, nobody is waiting.
5. **Clean.** Surfaces are neutral, opaque and few. Colour stands on them full and unmixed: in small places such as signs and icons, and as the bots' own colours. Never as a veil over a surface, as a glow, as a coloured shadow, or as a gradient behind text, because that is what looks dirty.
6. **Everything answers.** What can be pressed moves when it is touched, what arrives comes in, what is at work can be seen to be at work. Nothing keeps the user waiting for its movement.
7. **Small and fine.** Text and controls are as small as they can be and still be read with ease, edges are as thin as a hair, type is light, and space, not size, sets things apart. Whoever needs it larger makes the whole of Mia larger.
8. **Layers that mean something.** The ground, on it the panes, in them the cards, above all what floats: whatever lies higher is lighter and throws a deeper, softer shadow. Only what is open, what is alive or what can be acted on is raised. The rest is text and space.
9. **Of today.** Space and weight put things in order, not frames. No box lies in a box, no header is a bar of its own, no button has an outline, no line stands where space does the same.

10. **The characters are what one remembers.** Every bot is somebody, with a face and a colour of their own. They stand on their banners, and what the user says to them stands in their colour, so that it is seen at a glance who is who. Where one reads, everything around them is quiet.

Portraits are the only pictures of people and animals. No emoji stand as signs.

## Layout

```text
┌─────────────────────┬──────────────────────────────────────────┬─────────────────────┐
│ m Mia             ▤ │ ⌂ shop-web · main   3 working  模板  改动 │ Items Changes – □ × │
│ search      Ctrl K  │            ╭ what the user asked ╮       │ ▣ bot               │
│                     │ › 后台协作：已自动生成 3 名角色 · 6 条沟通 │   what it is        │
│ ✉ Waits for you   2 │ ▣ lead (position)                        │ Waits for you     1 │
│ ▦ Overview        8 │   what the lead concluded                │ ╭ ● item     2 m  ╮ │
│ 💬 Messages         │ ✓ Merged into main (a1b2c3d)             │ In progress       2 │
│ ◷ Automations       │                                          │   ◔ item    41 m    │
│ Projects          + │ ╭ ● the question ──────────────────────╮ │     ▬▬▬▬▬▬── 3/5    │
│ ╭ ⌂ shop-web    ● ╮ │ │ answer  answer                       │ │   ◔ item     6 m    │
│   👥 mission  2m  ◔ │ │                                      │ │ Waits for others  1 │
│   ▣ name (pos)    ◔ │ │ the task field                       │ │ Planned           2 │
│ ⌂ stream-kit        │ ╰ +  蜂群                         send ─╯ │ Done             14 │
│ used today  ▬▬▬▬▬▬  │ folder  branch                           │                     │
└─────────────────────┴──────────────────────────────────────────┴─────────────────────┘
```

- **The ground** fills the window in one neutral tone. The side column stands directly on it. The panes and the side panel lie on it, with a radius of 10, 8 from each other and from the edge of the window. There is no bar over them, so that they have the whole height.
- **Side column**, 232 wide, plain on the ground. From the top: Mia's mark and name with the button that folds the column away; a quiet environment switcher row (showing this computer or the active paired remote with its connection sign, switching live between this computer and saved remotes, or opening the dialog to connect to another computer); the search (`Ctrl K` groups what it finds and names its keys at the foot); the places as four rows one below the other, 30 high, each with its icon, its name and a number at the right: **Waits for you** with a coral one, **Overview**, **Messages** and **Automations** with a faint one; the **projects** (with `+` to add a project folder), where pressing a trusted project or the new-session button right after its name opens **Start** pre-selected to that project (while `Ctrl` or its menu opens the unified **Project Room**), and below a project stand its active missions, its sessions and auto-generated bots (`名字（职位）`, portrait and live state sign), and a folded **Archived** row when sessions have been archived; and at the foot what has been used today, as a bar with a part for each agent, with the button that lets everybody pause, above the user, what is new, and the settings. Projects scroll; the rest stays. In the settings, their two groups (**Mia** and **Agents**) stand here.
- **A project in the column** is a row of 30 with its folder icon, name, a new-session button right after the name on trusted projects, and its loudest state sign; the project, mission, session or place that is open lies on a raised card, and nothing else in the column does. Below a project stand its active missions and non-archived sessions, each with its anime portrait or sign, its name (`名字（职位）`, or the session's own task title when a bot holds several concurrent lines or a named task) and live state sign so the user sees them come alive, can press one to inspect its session or worktree, can start a new concurrent session with that bot from its menu, and can rename, archive, unarchive or delete a session (asking once before deleting); a worker stands set in below the session it works for, and a session whose turn ended while the user looked elsewhere has a blue dot until it is on screen; archived sessions fold into `Archived (N)` beneath the project.
- **Side panel**, 300 wide: follows the active session (or Room). Its parts for a bot session are **Items**, **Changes**, **Files** and **Browser**. **Items** begins with the banner of the bot, 82 high, with its name, its position, what it is, and on a line of their own, so that the name stays whole, quick actions to start a new concurrent session with that bot, add an item, or pause; below the banner stand only this session's own line of work (its open proposals, items and workers, never leaking sibling lines of the same bot) in groups—waits for you, in progress, waits for others, planned, done, automations—with sibling concurrent sessions of that bot listed quietly under **Other sessions** for one-click switching. What waits for the user lies on a card, the rest are plain rows. **Changes** likewise scopes its other-workers list to workers of this session or its mission; for a bot in a project, what is not committed in the project's own folder stands below that list. **Files** shows **Instructions** for the active session followed by the shared texts—**Identity**, **Memory · \<project\>** (shared across all concurrent lines of this bot in the project), **Project memory · \<project\>** (shared across every bot and new task in the project; omitted when no project applies), and folded **Topics**—refreshing live while visible with three-way conflict resolution on concurrent edits. A project **Room** offers **Files** (and **Changes** once anybody has worked there) showing **Project memory · \<project\>**; a raw direct session in a project offers **Changes**, **Files** (**Instructions** and **Project memory · \<project\>**), and **Browser**. The panel opens by itself when something in it matters, closes when that is over, and otherwise does what the user last told it.
- **Browser**: the pages of the session in a list, then the one that is shown: back, reload, the address; who has control, "北斗 is using this page" with the button "Let me", or "You have control" with "Hand back to 北斗"; then the page. Where there is room, all of that stands in one row. A blue ring shows where the agent clicks. Pressing or typing in the page takes over; moving the mouse and turning the wheel do not. A page can also have a pane of its own, and looks the same there. It is as large as the rest of Mia, and one that nobody sees draws nothing.
- **What a page asks**, for an answer or for files, lies on a card over it, with the name of the site. A file that it has given, and an address that only another program can open, are told below it until the user puts that away. An empty page, one that has crashed, a browser that has ended and one that is missing each say so in place of the page, with the way on.
- **The window's own buttons**, where the desktop leaves them to Mia, stand at the right end of whatever header is at the upper right corner of the window, a little apart from the header's own. The window is moved by the top of the side column, by the header of the side panel or of a page, and by that of a pane that is alone.
- **Content uses the width it has.** A conversation, a list, a page reaches from edge to edge of its pane, with 16 left free at each side. Nothing stands in a narrow column in the middle. Pages such as Waits for you and the settings put their cards in two columns from 900 on, the overview as many as fit at 270 each.
- **A page** begins with its name in 18 and beside it, faint, how things stand, in one row of 52, also when the page is empty.
- Below 1100 pixels the side panel lies over the panes when it is opened. Below 860 the side column folds away; a button in the header at the upper left draws it over the panes, with a button beside it on a page that leads back to the sessions, and picking something or Escape puts it away. The smallest window is 420 by 320.
- The window opens as it was left: its size, the panes, dragged widths, theme and language.

## Several agents at once

- **The content area is an arrangement of panes** that the user makes: divided to the right and downwards, as often and in whatever proportions they like, as long as each pane keeps 280 by 180. **Each pane shows one session**, in Chat or in Terminal, or one page of a browser. There are no tabs: what is open is seen, all of it and at the same time, and what one agent writes appears while the user writes to another. Only the content area can be arranged; the side column and the side panel keep their places.
- **The header of a pane**, 44 high, is all it has above its content, on the same surface and without a line below it. While there are several panes, the whole of it takes hold of the pane. It has the portrait, the title (showing a concurrent bot session's task title as primary label and `名字（职位） · project · agent` as secondary metadata when a bot runs several lines), whose it is, its state, a mission shortcut icon when the session belongs to or leads an active mission, the choice between Chat and Terminal, and the buttons that divide the pane, let it fill the content area, and close it. On bot-backed sessions, the pane actions menu (`…`) includes **New session with \<bot\>**. Only the active pane shows these buttons; the others have one with three dots until the pointer is over them. A pane that is alone has only the button that divides. Which folder and which branch a session works in stands below its field, where there is room.
- **Dragging**: a pane by its header, a bot, a worker or a session from the side column, or a page from the side panel. What is dragged floats under the pointer, and the place where it will stand is shown at its full size in pale blue: at one of the four sides of a pane, or along a whole side of the content area. In the middle of a pane, the two change places. Escape puts everything back.
- **Dividing** with the button or the key asks in the new pane what to show, with the sessions that need the user first. Where that side has no room, the pane is divided the other way. The gaps between panes can be dragged, and a double click makes both sides equal. The neighbours of a pane that is closed take its place; its session goes on.
- **Pressing a session in the side column** goes to its pane if it has one. Otherwise it takes the place of what the active pane shows; with `Ctrl` it gets a pane beside it. A page in the side panel gets a pane with `Ctrl` too, and is then only named in the panel, because it is seen in one place at a time.
- **The active pane** has a ring in blue while there is more than one. Keys go to it, and the side panel follows it. The side panel stays closed while more than one pane is open unless the user opens it.
- **Where the content area is too small** for its panes, they shrink to what they need at least, and then only the active one is shown until there is room again. The arrangement itself does not change.
- **The overview** shows everybody at once: a card for each session that is at work, waits for the user or waits for others, those that need the user first. At its top is a banner of 50 with the bot, the title, whose it is and the state as a pill; below it the last thing they said or did, the steps of a declared plan, and what they are doing for how long; a question is answered right there. A click opens the session, a click with `Ctrl` puts it into a pane beside what is open. A mission has one card for its whole team, with how many items are done and everybody's portrait and sign; a member has a card of its own only while it needs the user.
- Panes and cards that are not seen draw nothing, and eight busy panes stay as fast as a single one.

## State

Each state has a sign with a shape of its own, so that it is known without its colour. A sign is 14, or 13 in a header, and stands at the right end of its row, never on a portrait. A word always says the same.

| State | Sign | Colour |
| --- | --- | --- |
| at work | an arc that runs around on a faint ring | amber |
| waits for the user | a full disc with an exclamation mark | coral |
| waits for others | a clock | blue |
| planned | a ring of dashes | faint |
| done | a full disc with a tick | green |
| failed | a full disc with a cross | red |
| stopped | a ring with a bar across | faint |
| unknown | a ring of dots | faint |
| at rest, and the user has not looked since its last turn ended | a small dot | blue |

Kinds of work have a colour too, that of their filled icon: reading blue, searching violet, changing amber, running green, handing over to somebody teal, an automation violet.

## What needs the user

- **Waits for you** is what Mia opens with when something does. Its heading says how many things there are; below it are the cards, and below those what is in progress, with the steps of its plan if the agent declares one.
- **A card that asks** has a banner of 48 with who asks and about which item; then the coral sign with the question in 14, below it what it is about in a well (a branch with its size, a command with the reason for it, or the changes, whose file is named once), and the answers. The one that is meant to be given is in ink; the others are plain. They stand side by side and wrap, no wider than their words, and carry the number that gives them together with `Alt`. What an answer applies to is said in its tooltip. Below the answers of a question about a tool stands, as a quiet choice, what whoever asks may do without asking, because the user thinks of that when they are asked once too often; it is left out above the field of the session itself, which has it already. For a member of a mission it goes for all members, and the menu says so. Where the card stands in a list or in the panel, a small button at the end opens a field for the user's own words.
- **It stands also where it stopped the work**: joined to the top of the field if the agent itself has stopped, and in the panel of its bot. Above the field, what is written in the field answers the question, so the card has no field of its own; for an approval, where only the offered choices apply, what is written waits for the end of the turn as usual. Answering a question in one place answers it everywhere.
- **A notice of the desktop** calls the user while Mia is not in front or has no window, only for what begins to need them. A click on it leads there. What comes within two seconds is one notice, and there is no other for half a minute.

## Coming and going

- There is one Mia for each data folder: a service that works, and a window that shows it. Starting Mia again brings the window to the front, and `mia <folder>` adds the folder as a project.
- **However the window goes**, the work goes on: closed, crashed, switched to another environment, or with the display it was on. A new window or switching back shows everything as it is by then. Mia ends with its window only if no agent works, no limit is about to end, no automation is planned and access from other devices is off, and otherwise as soon as that is so and the user has seen what needs them.
- **Closing the window** while something goes on is explained the first time, before it closes: what goes on, how to get the window back, and a button to quit instead. After that it closes without a word.
- **The way back** is to start Mia again, which works on every desktop. Where there is a tray, Mia's mark is in it for as long as no window is open: a press opens one, and the menu says how things stand, opens and quits.
- **Starting with the login** is a switch in the settings, off at first. The service then starts without a window, so that automations run on time, and ends again if none is planned.
- **If the service breaks**, the window stays as it is and says so in the band below the top row, for as long as it lasts. Mia starts the service again by itself. If that is not possible, or it breaks once more within a minute, the band says so and has a button. When it is back, the band says what that means for work that was cut off, or leads to the report.
- **After an update** the Mia from before works on until nobody is busy, and then the new one takes over, windows included. Whoever starts Mia meanwhile gets a message of the desktop that says what they are waiting for.
- **Quitting** (`Ctrl Q`, search, the tray, or the menu that a launcher has for Mia's icon) asks only if it cuts something off, and names it. When the system or the desktop ends Mia, nobody is asked.
- **When no window can open**, because there is no desktop or no driver to draw with, Mia says so where it was started: in the terminal, or else as a message of the desktop. It names what to install.
- **What the user should know about Mia itself** is said once, in a band below the top row that covers nothing: that it crashed the last time, with a button for the report; that the login shell did not get through its profile; and that no font on the system has the characters of the language.

## Conversation

- **What the user says** stands at the right in a bubble in the colour of the bot it is said to, or a neutral one where there is none, no wider than three quarters; when sent with a chosen work mode, a quiet formation pill stands below the bubble. A link in it is underlined and has the colour of the text. **What the agent says** is plain text over the full width of the pane, without a portrait and without a frame, because in its own session there is no doubt who speaks. A conversation that is shorter than its pane begins at the top.
- **Pictures** that the user shows stand in the bubble above the words: one alone 150 high, several side by side 90 high. Each has rounded corners and a hairline, and is as wide as it needs, between 0.6 and 1.8 times its height; the rest is cut off. A click shows the whole of it over the window. One that is gone leaves a quiet tile that says so.
- **Somebody else** who speaks in a session, such as the bot that gave the task or another bot, has their portrait, their name, what this message is, and the time.
- **What was done** is a card with a row for each, without lines between them: the icon for the kind of work in its colour, few words, and what it was done to. Items, workers and branches in it are pills with their sign, and lead there; whoever has a portrait has it there too. A file has its path as seen from the folder the agent works in, one of its project begins with the name of the project, and any other is named whole; a command stands as it runs. More than three rows between two things said become one, "Read 2 files, ran 1 command".
- **A turn that is over folds** to one line, "› Took 6 min 12 s · changed 3 files, ran 7 commands", with what was said last below it. It opens to everything that was done. What the agent remarked where it did nothing else stays as it is.
- **Changes** are a card with the file, how much was added and removed, and the lines in colour. **A command** is a card with the command and its last lines, and for as long as it runs its sign and how long. **A plan** that the agent declares is a card with the step it is at, how many there are, and one thin bar in the bot's colour for how far it is. Mia never counts progress that nobody has declared.
- **What a message of the user has become** stands below the last bubble in a session ("Read", until the agent acts) and below an inter-bot message ("has not arrived", "can be taken back"), small and faint; prompts that wait for the end of a turn stand in the queue joined above the field. These are the states that Mia knows of, never an invention.
- **Long things are cut** after 12 lines, with "Show all" below. Of a command's output the end is kept, because it tells how it went.
- **Above the field** a line says what is being done, with the sign for work, and for how long. In the same place stands when it is tried again, until when a limit lasts, or what went wrong with a button that leads on.
- **Under the pointer** a message has a small bar: copy, quote, and what else can be done with it.
- **The end stays in sight** while the user is there. Once they scroll back or select something, nothing moves under them, and a button leads to what is new.
- Text is Markdown, with code in colour and a button to copy it. Headings in it are 16, 14.5 and 13. An image is a link: showing it would tell its server that the text was read. Only web and mail addresses open. A name with `@` stands in blue, or underlined in the user's own bubble, and opens their session.
- `Ctrl F` finds text in everything that was said and done, also where it is folded, from the end backwards.

What Mia could not do is said in a small notice at the lower edge, which takes no focus and stays until it is closed.

## Writing

- **The field** is a card at the lower edge of a pane, 10 from its sides, with the deepest shadow of all cards. Above are the words, growing to twelve lines; below them a row: what to add, what the agent may do without asking, and—in any top-level bot session belonging to a trusted project that is not already leading an active mission—the task's work mode chip (`自动` / `统筹` / `蜂群` / `攻坚` / `工作流`) at the left, its model with the tile of its agent at the right, and one button that sends, or stops while the agent works. The work mode choice is isolated per session, resets to `自动` on send, and stays hidden on raw direct sessions, projectless sessions, workers, and active mission leads. Below the card stand the folder and the branch. Opening a session puts the keyboard there.
- The model opens the one control for a model and its options. The choice is sent once, when the user closes it, because an agent in Terminal mode starts again for it. Full access is ink on the pane, inverted, so that it is seen at a glance; the other permissions are plain. What the user chooses for a bot goes for its workers that are at a job, too. How full the context is, is a ring beside the model, and from 80 percent on also said in words.
- `Enter` sends, `Shift Enter` breaks the line. While the agent works, `Enter` lets the words wait for the end of the turn and `Ctrl Enter` says them at once. What will happen is said beside the button as soon as something is written.
- `Escape` stops the turn, from anywhere in the session.
- **What waits stands above the field**, joined to it, in the order in which the agent will read it. Each line can be said now, changed or taken back. If a turn fails or is stopped, everything is held back; a line says why, with a button that goes on.
- **What the field completes** floats above the word that is being written, seven lines and a half at most, and closes with `Esc`; `Enter` or `Tab` writes the line that stands out. It offers what the agent has in its own interface, behind the same prefix, and writes it the same way. A slash at the beginning offers commands, those of the project first: the name, what can be written after it, and what it is for, in columns. Skills stand there too, or behind `$` where the agent has them there. `@` offers names with their portraits, then the agent's subagents and skills if it has them there, and below them files and folders, those whose name begins with the word first and hidden ones last. A file is written as `@` and its path for an agent that reads it then by itself, and as the mere path for the others. The empty field mentions only the prefixes behind which there is something. What an agent has declared once is known on Start, too.
- **Commands that the agent's own interface carries out** work here as well. The choice of the model opens the control for it, a new session opens Start, and what has changed opens beside the conversation; the field is empty again then, and the agent hears nothing. Others, such as compacting, go to the agent. One that exists only in that interface, or nowhere at all where the agent would refuse it, gets a line that says so, and the model is not bothered with it.
- **An exclamation mark at the beginning** has the shell run the rest, where the agent works, and nothing is completed then. Only the field of a session takes one, not the one that begins a task. Beside the button stands that it runs in the shell. It is shown like a command of the agent's, can be stopped like a turn, and what it printed stays in sight when that turn folds. Whether the agent hears of it is as in its own interface: Claude Code answers to it at once, Codex, OpenCode and Pi read it with the next words (Pi not behind `!!`), and Antigravity never does.
- No command goes out in the middle of a turn. It waits in the queue, and cannot be said now.
- What was not sent is kept for each session. The arrow up brings back what was said before. What could not be sent comes back into the field.
- **A picture** can go with everything that the user says: in a session, with the first words on the start page, into a conversation among bots, and with an answer. Pasted or dropped anywhere there, it stands above the words, 60 high, with a small cross on ink that takes it back. In the queue, a line says how many pictures go with its words. One that no agent would take is made smaller, or refused with the reason.
- Another file is passed on by its path. In Terminal mode a picture is passed on that way, too.

## Terminal mode

The agent's own interface fills the pane without a frame, in Mia's type and colours. The header stays the same; permission, model and context stand in one line below. While no program runs, the place says why and offers the way on.

What is said there is not in the conversation, so a line in it says that it went on elsewhere. An agent that can follow the background of its terminal is told to, because the user may have chosen its colours for another one.

Chat and Terminal cannot be exchanged in the middle of a turn. The choice is dimmed then and says why.

## Bots, Templates and Project Rooms

- **The position** stands in brackets after the name wherever the name stands for the bot: `阿青（工程师）`, `Qing (Engineer)`, regular and softer than the name. Where there is no room, it is cut first. In running text and in pills only the name stands.
- **Every bot is generated automatically from a template** according to actual work, with a gender-matched short name and anime person portrait. There is no manual bot creation, no manual joining of bots to projects, and no manual team setup.
- **Start** is immediate action, and nothing that a task needs lies anywhere else: the field footer holds the project, with "Add a project…" as its last entry, the task's work mode (`自动`, `统筹`, `蜂群`, `攻坚`, `工作流`), what may be done without asking, and the agent with its model, the last two as in the field of a session. Whoever writes what is to be built and presses `Enter` opens a **brand-new isolated session** directly. What stands in the way (no agent, no project, one that is not trusted) is said below the field one at a time, with the button that mends it. By default Mia automatically spawns a fresh dedicated bot from templates (inheriting project shared memory so it never starts amnesiac); when the prompt starts with `@` naming an existing bot, Mia opens a new concurrent session on that bot instead. Opening **New session** (from a trusted project row, its `+` button, `Ctrl K`, a split pane chooser, or closing the last pane) shows this same Start page, with the raw botless direct agent session dialog available from it.
- **Multi-line bot sessions** let an existing bot run several tasks at once in the same project, sharing only its Identity and Memory while isolating conversations, work modes, items, workers, missions, proposals, and changes. A new concurrent session for an existing bot can be started from **New session with \<bot\>** (in the pane actions menu, side column right-click menu, side panel bot banner, bot profile, or `Ctrl K`) or via `@<bot>` on Start, and sibling sessions open side by side in panes with distinct task titles.
- **A Project Room** is the calm overview conversation of a trusted project:
  - Its header of 52 shows the project name, git branch, live count and tiny portraits of auto-generated bots currently working (or that roles spawn on demand), and quick actions for **Bot templates** and **Changes** (with **Files** for shared project memory available in the side panel).
  - When two or more active sessions or missions run in the project, a quiet **active-sessions strip** stands at the top (`All` plus one pill per active session or mission with portrait or icon, title, and live sign): clicking filters the feed, spectator view, field, and stop action to that session, while `Ctrl`-click opens it in a pane beside the Room.
  - Its feed shows only what matters to the user: the user's tasks at the right; key replies and conclusions from the auto-spawned Lead or `@`-mentioned specialist at the left with portrait and `名字（职位）` (carrying subtle clickable task-title attribution chips in `All` when several front-stage sessions exist); what was said on the way to them belongs to the background; completed local merges as quiet notices (`已合并到 main (a1b2c3d)`); and all intermediate tool calls, worker reports, Swarm board posts, gate judgements and inter-bot messages folded by default behind one line (`› 后台协作：… [展开旁观]`) that unfolds into a compact spectator timeline with an open-beside button for the active mission—or one compact pill per mission when several missions run at once.
  - Open mission proposals, tool approvals and questions (`Alt 1` … `Alt 9`), item decisions, and any merge conflict that needs the user stand inline right above the task field, tagged with their originating session title so concurrent decisions from the same bot never look alike.
  - The task field at the foot carries the task's work mode chip (`自动` / `统筹` / `蜂群` / `攻坚` / `工作流`) and `@`-mention completion across both available templates and active auto-generated bots in the project. On `All`, sending dispatches a new isolated task (or opens a new concurrent line if the targeted bot session already has an active mission or proposal); when filtered to a single session, sending speaks directly to that session.
- **The profile** of an auto-generated bot, opened from its panel banner or search, has the character at the left on a banner of 300 by 164, below it the name, what it is, how much it has done, actions to talk to it or open a new concurrent session with it, and its shared **Identity**, **Memory · \<project\>**, **Project memory · \<project\>**, and folded **Topics** files.
- **An agent that cannot be used** stays among the others, with what is wrong in place of its version and what to do below. One that the user has **blocked** is not among them, not even greyed out. It stays in the list of the settings, where every agent has a switch at the right that blocks it and unblocks it at once; "Blocked" stands there in place of its sign, and its page says what that means, with a button that unblocks it. What is set to use it, such as a bot or a template, and a conversation with it say so where they stand; for a bot and a conversation the same button is beside it.
- **What deleted workers have left** stands below its project, with what is nowhere else, until the user deletes it. What loses nothing is gone before anyone sees it.
- **An item** opens in the side panel in place of the list of items, with a way back: how it stands and what it is, when it counts as done, its question if it has one, what the user can do about it, its sessions with what came of them, and what has happened so far, the newest first. Whatever ends it while workers are at it asks first.
- **Verified local merges** into the target branch are performed by the bots themselves; a landing card asks the user only when a conflict or uncommitted local change stands in the way, or when a mission ended early with unmerged work.
- **Automations and messages** have their list at the left of the page and one entry of it beside it. Below 860 pixels there is one of the two, with a way back. What the user has changed or written there waits while they look elsewhere.
- **An automation** says when it runs in words, on the banner of its bot, with its next three times below, so that nobody has to know cron, though those who do can write it. A new one asks first what is to be done, then for whom and when, and that is enough: it is named after its task, and in a project Mia finds the bot. Its plan is saved with a button, because half a plan must not run. Its history says what came of each run, how long it took and what the bot said last, and why one was left out. As long as a run goes on, its session is one press away; one that waits for the user says for what, in coral, and is not said to be at work. In the list, those that wait for the user come first, then those that fail.
- **Messages** are one conversation for all that follows from one word of the user, or one run of an automation. Each is a card beside the portrait of who says it, with who told whom and what kind of message it is above, and as long as it has not arrived, what is open and what the user can do about it. Everybody in it has their portrait and name, the user stands at the right; the user writes to one of them, or mentions others with `@`.

## Missions

A mission is a team at work on one goal. The user has to see at any moment who is at what, what has been judged, and what it costs, and be able to step in.

- **In the side column** a mission is a row below the project of its bot, with three people as its icon; while it is open, its members stand below it, with portrait, name and sign.
- **A mission has a pane** like a session. Its header has the portrait of the bot, the goal, and beside it who leads, the formation and the project; at the right how it stands, which is "needs you" as soon as somebody in it needs the user, and the buttons that pause it and open the panel. Below the header one line says how it is getting on: how many items are done, as a bar with a part for each; what it has used of its limit; for how long; how many work at the same time.
- **A member** has a portrait of its own, its name, its **duty** as a small pill with an icon, the tile of its agent with model and effort, what it is at in a few words, and its sign. Members stand in groups: the lead first, then at work, on standby, which costs nothing, and replaced. Below them, what has been used by each agent or for each duty, and a compact summary of how they work together and who judges. A click opens the session of a member in a pane beside the mission; the next member takes its place there, and with `Ctrl` each gets a pane of its own. Where a member says that its turn failed, its work can be handed over to another agent.
- **The board** (Swarm) stands beside the members (or below a collapsible team bar in a narrow pane), with an inline choice between **Board** and **Tasks** and a strip of active tasks above: each post has portrait, name, duty, what kind it is if it is more than words, time and number, folding posts over twelve lines behind "Show all". Names with `@` are in blue. A judgement begins with its sign and its result, then what is wrong and where, the item, and which round it is. The user's posts stand at the right in the colour of the bot. The field below writes to everybody, or to those named with `@`.
- **Milestones** (Teamwork) stand one below the other on a line with their signs, each a card: number, name, how far it is, and what has been judged about the whole. The one under way shows its items, each with who does it and its gate. Above them is the lead, who it is by now and what it said last.
- **Phases** (Workflow) stand one below the other, each with a card for every agent in it: what the script calls it, how the request begins, who does it, and its result in one line, as words and not as JSON. What has not begun lies flat, and a phase that is still ahead has only its name. The panel shows the script with the lines that run now, the team, and what the script has logged.
- **A gate** is a row of signs with the name of the duty: passed, sent back, being judged, not yet. Where work was sent back, every round is there.
- **In the panel** of a mission are its items in groups: under way, to come with what they wait for, joined to the branch of the mission. In Teamwork it is the brief: the goal, how each requirement is met or not, what is off limits. The limits stand below, with what the members may do without asking.
- **How to work on something** is chosen on Start, in a Project Room, or in any top-level project bot session's field (when not already leading a mission): Mia decides automatically, or one of the four formations, each with a small drawing of who talks to whom. Multiple missions may run concurrently in one project—and even under the same bot—each bound to its own session and branch.
- **A mission begins with a card** in the conversation when approval is needed: the goal, the four formations with what each is good for, the duty assignments, the limits, what the members may do without asking, and one button in ink. As long as it waits for the user it stands below all that was said, so that no explanation pushes it out of sight; a line is left where it was proposed. Where the user has to approve a brief or a script, it stands on the same card.
- **A device is paired** on a page of the settings (**Settings -> Other devices**). The pairing code stands there as a QR code for a phone, black on white in both themes so that every camera reads it, and beside it as text for a computer, with the time it has left.
- **Bot templates** are configured on a page of the settings (**Settings -> Bot templates**): all eighteen built-in specialist templates grouped by duty alongside custom templates added by the user, each with its localized position, duty tag, one-line job, per-template enable/disable toggle (with **Tech lead** always enabled as default coordinator), one-click **Duplicate** into an editable custom template, expandable verbatim English Identity preview accompanied by a localized duty behavior cue and global/project-scoped role memory management, optional preferred agent, model and thinking effort selector (defaulting to automatic assignment), per-template reset to default, and a one-click reset of all templates to defaults. Limits in **Settings -> Limits** start at high defaults and offer an explicit **Unlimited** toggle for every cap.

## Portraits

- **A portrait** is a character, head and shoulders, as finely drawn as in a Japanese anime film: thin tapered lines in colour, clear shades with soft transitions, eyes in several layers with lights in them, hair and fur in single strands, cloth and things that tell who it is. Every face is its own, in age, shape and expression, and looks at the user. The ground is the character's colour, lighter towards the upper left, with a few printed dots. The radius is 24 percent of the size.
- There are two sets of 24: **people** and **animals**. All are drawn for Mia, of nobody who exists. A new bot gets one of the people that no bot has yet; the user can pick another from both sets, have one picked at random, or take a picture of their own.
- Each exists three times: as a whole from 33 on; below that closer, without the dots, so that the face stays readable; and as a **bust** without a ground. All heads begin at the same height. They are pictures of 288 pixels, 128 for the close one, so that no bust is shown larger than 200. Sizes: 52 where one is picked, 30 in the side column, 26 to 32 on cards and beside messages, 20 in a header, 17 to 24 where it only accompanies a name.
- **A banner** is a surface in the ground of the portrait, in the dark in a deep tone of the same colour, with printed dots that grow towards the upper right corner. The bust is exactly as high as the banner and never reaches beyond it; it covers no text and no control. Text on it is ink in the light and white in the dark, and signs stand on it in a pill.
- **The bot's own colours**, for each portrait: the ground and the dots of its banner in both themes, the bubble, which in the dark is the ground of the banner, and the bar. `look/portraits/tones.tsv` in the drawing has them all. A picture of the user's own gets the colours of the portrait whose ground is nearest to its own.
- **The start** has six busts side by side that look over the upper edge of the field.
- A worker has the portrait of its bot.
- An agent such as Claude Code is a tile with a white letter, 30 in the settings and 16 beside a model: C on `#E8703A`, X on `#3B4152`, π on `#7C5CFF`, A on `#2F6BFF`, O on `#0A7D8C`. A project is an icon of a folder. The user is a circle, with an initial or a picture.
- **Mia's own mark** is three pieces that interlock to a hexagon: several agents, one whole. All its cuts lie on a grid of 60 degrees, and the opening in the middle is the sign for running. The pieces go from `#5CE1FF` to `#19B5F5`, from `#3F86FF` to `#1F55EE` and from `#9B7BFF` to `#6A3DF5`, the only gradients in Mia. In the window it stands without a ground, 20 beside the name; as an icon of the desktop it lies on `#0D0F15` with a radius of 23 percent. Both are in `look/logo` of the drawing.

## Review

What a session has changed in its worktree, in the panel Changes, while it changes it. A session that works in the project's own folder shows there all that is not committed yet, whoever has changed it: Mia cannot tell the user's changes from the agent's, and says so on top.

- **On top** stands how much it is and whether it fits into the branch it is for. What the user had not committed when the work began is not in it: one faint line says so here, and nothing else does.
- **The files** are a tree: folders first, and folders that hold nothing but a folder share a line with it. A sign tells what happened to a file, and the colour of added or removed only goes with it.
- **One file is open**, line by line. What is the same is folded, and long lines are broken. Its bar has the choice between one column and before and after side by side: from 720 pixels on the files stand beside the lines instead of above them, and from 680 pixels for the lines alone, before and after stand side by side, enlarging the panel if it is narrower.
- **Seen** is a mark on exactly this content. Once the worker changes the file again, the mark is gone.
- **The user stays where they are**, at their file and line, while the worker goes on.
- **Comments** stand below the lines they are about, and wait there. They go out together, as one message to the worker, to its bot, or to whoever works in the project's own folder, and while there are any, nothing else is offered.
- **At the foot** stands what can be done now, the likely thing first: merge, or have a conflict resolved, then a pull request, and the rest behind "More", held back while a comment is still being written. What needs words opens a form in the same place, where a helper can write them and the user has the last word. Why something was not done stands there too. In the project's own folder there is no foot: Mia commits, merges and discards nothing that lies with the user already.
- **Discarding** says what would be lost for good, counted, before the button that does it.

## Colour

| Name | Light | Dark | Use |
| --- | --- | --- | --- |
| ground | `#EFF0F3` | `#09090B` | the window |
| pane | `#FAFAFB` | `#131416` | panes, side panel, terminals |
| card | `#FFFFFF` | `#1E1F22` | cards, the field, what is open in the side column, what floats |
| well | `#F3F4F6` | `#191A1D` | what lies in a card: a command, a branch |
| quiet | `#EDEEF1` | `#26272B` | plain buttons, pills, choices, code within a sentence |
| hover | `#F0F1F4`, on the ground `#E6E8EC` | `#1B1C1F` | rows |
| line | `#ECEDF0` | `#222327` | between rows of settings, of tables and of long lists, nowhere else |
| track | `#E4E6EB` | `#303238` | what is left of a bar, the ring of who is at work |
| place for a pane | `#E3ECFF` | `#1D2A48` | where a dragged pane will stand |
| ink | `#15171C` | `#F4F4F6` | text |
| ink, filled | `#17191E`, `#FFFFFF` on it | `#F2F3F5`, `#17191E` on it | the main button of a view, sending, switches |
| soft | `#4B4F59` | `#B2B5BD` | secondary text, icons |
| faint | `#646873` | `#8F939D` | labels, times, hints |
| tile | `#E6E8ED` | `#151619` | the search and the places in the side column |
| words of the user | `#ECEDF1` | `#26282C` | the bubble where no bot is spoken to |
| blue | `#1D5CF0` | `#7AA5FF` | links, focus, the active pane, waits for others |
| **coral** | `#C92B0B`, sign `#F24E26` | `#FF8563`, sign `#FF6B45` | **waits for the user, only** |
| amber, sign | `#F09A00` | `#FFC53D` | at work, changing; never for text |
| green | `#077845`, sign `#0FA35F` | `#4ADE95`, sign `#2BD07F` | done, running, added |
| red | `#D11A48` | `#FF7D9A` | failed, removed |
| violet | `#6B34E8`, sign `#7C5CFF` | `#B79CFF`, sign `#9B87FF` | searching, automations, branches |
| teal | `#0A7390`, sign `#0A9CBD` | `#5AD1EE`, sign `#22C3E6` | handing over, agents |
| lines added, removed | `#E9F9F0`, `#FFF0F2` | `#14281D`, `#341920` | changes |

Every colour of a surface is opaque: what lies on something else has a value of its own and is not mixed from two. Lines of changes, the place for a pane, and the banners and bubbles of bots are the only coloured surfaces. Text keeps a contrast of at least 4.5 to 1 on every surface it appears on; a test measures all pairs in both themes.

**Edges and shadows.** The edge of a layer is a breath of one pixel, not a line. Its shadow is soft, mostly below it, in the neutral tone `#141721` in the light and in black in the dark, never coloured. Written as down, soft, drawn in, strength:

| Layer | Light: edge and shadows | Dark: edge in white and shadows |
| --- | --- | --- |
| card, what is open in the side column | 4.5 %; 1 1 0 3 %; 4 10 -4 10 % | 5 %; 1 2 0 30 %; 6 14 -6 60 % |
| pane, side panel | 3 %; 1 2 0 3 %; 14 34 -16 16 % | 4.5 %; 16 40 -16 90 % |
| the field | 5 %; 2 4 -1 5 %; 18 40 -14 22 % | 7.5 %; 2 6 0 35 %; 20 44 -14 95 % |
| menus, dialogs, what is dragged | 6 %; 8 16 -4 10 %; 36 72 -16 36 % | 10 %; 10 20 -4 60 %; 40 80 -16 100 % |

A filled coral pill, `#DB330D` with white on it, in the dark `#FF6B45` with `#240800`, says "waits for you" on a banner. Behind a dialog and the search everything is dimmed by a tenth, in the dark by four tenths.

A failure that needs the user is shown in coral like any other decision. A failure that will resolve itself, such as a usage limit with a known end or a failed turn that Mia lets the agent try again, is *waiting*. Destructive actions are ordinary buttons that ask once, naming what will be lost.

## Icons

**Fluent System Icons**, bundled: *regular* as a rule, *filled* for the place that is selected, for what is switched on, for kinds of work, and in filled buttons. 16 everywhere, in the drawing that was made for that size and never scaled, except with the whole of Mia. Mia draws its own only where the set has none.

## Type

- **Figtree** for the interface and **JetBrains Mono** for code and terminals, both bundled. Chinese and Japanese fall back to the system's Noto Sans CJK or its equivalent, also inside monospaced text, and each language names its own variant first, because they share characters and not their shapes. Code shows its characters as they are, without ligatures.
- Sizes: 26 for the heading of the start, 18 for the name of a page, 14 for that of a bot on its panel and for a question, 13.5 for the title of a pane, 13 for what is said, 12.5 for names, rows and titles, 12 for buttons and details, 11 to 11.5 for labels, times, second lines and code. Nothing smaller except a number in a badge and a letter on a tile. Times, counts and line numbers use tabular figures.
- **The whole of Mia** can be made larger or smaller, from 80 to 200 percent, with `Ctrl +`, `Ctrl -` and `Ctrl 0` and in the settings. Every size here goes through that one factor, type, icons, rows and gaps alike.
- Weights: 400 as a rule, 500 for names, titles, buttons and what is selected, 600 for headings and the titles of panes. Nothing is heavier. Chinese is regular, medium and bold at the same places.
- What is said has a line height of 22.

## Shape

- Radii are small: 7 for rows, buttons, choices and wells, 8 for cards, 10 for panes, the field, bubbles and what floats; the lower right corner of a bubble is 3. Circles only for the user, for sending, for signs, numbers and switches.
- **Cards** are for what is alive: what an agent did, a change, a question, a session in the overview, a group of settings. A card never lies in a card; what needs a place of its own in one is a well.
- **Plain buttons** are filled in the quiet tone, the main one in ink. Buttons that are only an icon have nothing around them until the pointer is over them.
- Buttons are 28 high, small ones 26, places 29, sessions in the column 27, bots 44, the header of a pane 44, that of a page 52. Settings have rows of at least 52, with the name at the left and the control at the right edge. What can be pressed answers in the whole of its row, also where it looks smaller.
- Spacing in steps of 2, usually 6, 8 and 12.

## Motion

Movement is quick and quiet: 140 to 220 milliseconds, slowing down towards the end, without bouncing.

- Under the pointer a row fills and a card that can be opened lifts by 1. Pressed, a button shrinks to 98 percent.
- A message comes in from 6 below while it fades in. A card that asks does the same, and the coral number pulses once.
- The arc of whoever is at work runs around once in 1.6 seconds, all arcs together.
- When an item is done, its sign turns into the tick and light runs over the portrait of its bot once.
- Places change by fading with a slide of 8. Panes move to their new places when the arrangement changes. A pane that is taken up rises from its place.
- Nothing moves in a window or a pane that is not seen, and with reduced motion everything is there at once. A window in which nobody is busy draws no frames.

## Words

- Plain, short and composed, as in a well-made tool: "3 人工作中", "待命", "稍后". Neither chatty nor official, and never cute.
- What a bot has in one project is its 项目空间, where it has to be named at all; else the name of the project says it.
- The words for missions in Chinese: 任务, 团队, 领队, 成员, 里程碑, 任务书, 裁定; the duties 探索, 实现, 审查, 测试 (which looks for counterexamples), 审计; the formations 统筹, 蜂群, 攻坚, 工作流.
- Of equal quality in every language; no language is a translation of another one's grammar. A text belongs to its language's catalogue as a whole sentence with its places for names and numbers, never as pieces that the code puts together.
- Every view is made for texts half as long again as the English ones.
- Headings say what is the case: "1 件事等你决定", "Two things need you", "没有等你处理的事".
- Buttons say what happens: "合并到 main", not "确定". Errors say what went wrong and what to do now.
- Times are relative and short: "6 分", "6 min".

## Keyboard

Everything can be reached without a mouse, and focus is always visible as a ring in blue. Inside a terminal, every key belongs to the program except the few that Mia names in its settings, and inside a page of the browser, every key belongs to the page except those of the second column below and the ones that are named for a page.

| Key | | In a terminal or a page |
| --- | --- | --- |
| `Ctrl K` | search and commands; `Ctrl Enter` opens beside the active pane | `Ctrl Shift K` |
| `Ctrl 1` | what waits for you | |
| `Ctrl 2` … `Ctrl 9` | the projects, in the order of the list | |
| `Ctrl N` | a new session | `Ctrl Shift N` |
| `Ctrl J` | the next that waits for you, the oldest first, or else the next session with news | `Ctrl Shift J` |
| `F6`, `Shift F6` | the next or previous part of the window: side column, each pane, side panel | `Ctrl F6` |
| `Ctrl Tab`, `Ctrl Shift Tab` | the pane that was active before, and further back | the same |
| `Ctrl Shift W` | close the pane | the same |
| `Ctrl B` | fold the side column away, and back | `Ctrl Shift E` |
| `Ctrl Shift B` | open or close the side panel | the same |
| `Ctrl \`, `Ctrl Shift \` | divide the pane to the right, or downwards | `Ctrl Shift \` to the right |
| `Alt` with an arrow | the pane in that direction | `Ctrl Shift` with it |
| `Alt Shift` with an arrow | move the pane in that direction | `Ctrl Alt Shift` with it |
| `Alt 1` … `Alt 9` | the answer with that number in the active pane, as long as nothing lies over it | |
| `Ctrl Shift Enter` | let the pane fill the content area, and back | the same |
| `Ctrl F` | find in the session, or in the open file of a review | `Ctrl Shift F` |
| `F7`, `Shift F7` | the next or previous change of the review beside the session, opening Changes if there are any, and on into the next file | |
| `Space` | in a review, the file is seen, and the next one opens | |
| `Enter` | in the files of a review, to the lines | |
| `C` | in the lines of a review, a comment on the selected lines or on the current change | |
| `Ctrl L`, `Ctrl R`, `Ctrl W` | in a page: its address, load it again, close it | |
| `Alt ←`, `Alt →` | in a page: back, forward | |
| `Enter`, `Ctrl Enter` | send, or while the agent works, wait and say it at once | |
| `Escape` | stop the agent's turn | |
| `Ctrl ,` | settings | |
| `Ctrl +`, `Ctrl -`, `Ctrl 0` | make Mia larger, smaller, or as it was | the same |
| `Ctrl Q` | quit Mia | `Ctrl Shift Q` |
| arrow keys | move within a list, or move the edge that has focus | |
