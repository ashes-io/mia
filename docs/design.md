# Design

What mia looks like and why. Screens are built from these rules; a screen that needs something else changes the rule here first. The drawing behind them, with pictures of the main views in both themes and with every measure, is on the branch `prototype/look-after-orca-and-mira`: where a rule here leaves something open, that drawing decides.

## Ideas

mia takes Orca and Mira as its models. From Orca come the bones: bots in a list with what they are at, a calm conversation, a panel with the items of a bot, state in colour, panes that can be divided. From Mira comes the skin: content that floats as a rounded sheet on a quiet ground, cards, icons on coloured tiles. The user has asked for both, for a look that is not plain, for clean colours, and for small, fine elements. mia's marks, colours and pictures are its own.

1. **Who is at what.** Bots and workers have an emblem, a name, and one line that says what they are doing right now. Whoever looks at the list knows how things stand.
2. **Calm where one reads, colour where one looks.** What is said stands as plain text on a quiet sheet. State, kinds of work, bots and changes have colour, so that the eye finds them.
3. **Many at once.** The user works with several agents at the same time and sees them at the same time, side by side or all of them in the overview.
4. **What needs the user is loud, and only that.** Coral marks what waits for the user and nothing else: never decoration, never an ordinary button. It can be answered on the spot. If nothing on screen is coral, nobody is waiting.
5. **Clean.** Surfaces are neutral, opaque and few. Colour stands on them full and unmixed, and only in small places: emblems, signs, icons, one filled button, the banner of a bot. Never as a veil over a surface, as a glow, as a coloured shadow, or as a gradient behind text, because that is what looks dirty.
6. **Everything answers.** What can be pressed moves when it is touched, what arrives comes in, what is at work can be seen to be at work. Nothing keeps the user waiting for its movement.
7. **Small and fine.** Text and controls are as small as they can be and still be read with ease, edges are as thin as a hair, type is light, and space, not size, sets things apart. Whoever needs it larger makes the whole of mia larger.

Nothing on screen is a cartoon: no animals, no faces, no mascots, no emoji as signs. The user has turned them down.

## Layout

```text
┌────┬──────────────────────────────────────────────────────────────────────────────────┐
│ m  │ ▤ ← →               search, or say what to do   Ctrl K            ▢ ◫ ◨ ▦   – □ × │
│    ├────────────────────┬───────────────────────────────────────┬─────────────────────┤
│ ⌂  │ Work               │ ▣ session ×  ▣ session  +  Chat|Term ◫│ ░░ banner of the ░░ │
│ ✉2 │ 5 busy, 2 for you  │                                       │ ▣ bot               │
│ ▦  │ Bots             + │        ╭ what the user said ╮         │ name, what it is    │
│ 💬 │ ▣ name        2 m  │ what the agent says                   │ Items Changes Files │
│ ◷  │   what it is at    │ ▪ what it did  (item) (worker)        │ ╭ waits for you ──╮ │
│ ▭  │   ⌂ Home session   │ Took 6 min 12 s ›                     │ ╰ answer  answer ─╯ │
│    │   ◔ worker    4 m  │ ╭ changes, a command, a plan ──────╮  │ In progress 2       │
│    │ Projects         + │ ╰──────────────────────────────────╯  │ ◔ item       18 m   │
│ 🔔 │ ▣ project          │                                       │ Waits for others 1  │
│ ⚙  │   ◔ session  12 m  │ ╭ the field ───────────────────────╮  │ Planned 2           │
│ ◯  │ ╭ used today ────╮ │ ╰ + permission      model  send ───╯  │ Done 14             │
│    │ ╰ ▬▬▬▬▬ ▬▬ ▬ ────╯ │ folder  branch                        │                     │
└────┴────────────────────┴───────────────────────────────────────┴─────────────────────┘
```

- **The ground** fills the window in one neutral tone. The rail, the list and the top bar stand directly on it. The panes and the side panel are **sheets** on it, with a radius of 10, 8 from each other and from the edge of the window.
- **Rail**, 50 wide: mia's mark in 26, then the places as icons of 20 on tiles of 34: **Work**, **Waits for you** with a coral number, **Overview**, **Messages**, **Automations**, **Projects**; at the foot what is new, the settings and the user. The place that is open has a filled icon in blue on a raised tile. Every icon has its name in a tooltip.
- **Top bar**, 38 high: a button that folds the list away, back and forward, the search in the middle, how the stage is divided, and the window's own buttons where the desktop leaves them to mia.
- **List**, 224 wide: the name of the place in 15 and a line on how things stand. In Work, Waits for you and Overview it has the bots and the projects. Messages and Automations have their own lists here, and the settings their groups.
- **A bot in the list** is a row of 42: emblem of 28 with its state at the lower right corner, name, the time, and below them the one line of what it is at, or in coral the question it has. The bot that is open lies on a raised card and has its sessions below it, in rows of 26: Home, then its workers, each with a sign for its state, the agent that runs it, its name and for how long. Finished ones go after a day, or when their item ends.
- **A project** has a tile with its two letters and below it the sessions that the user has begun in it.
- **At the foot of the list** a card says what has been used today, as a bar with a part for each agent, and has the button that lets everybody pause.
- **Side panel**, 284 wide: the bot of the active session. Above is a banner in the colours of its emblem with its sign large and faint in it, the emblem of 44 on its edge, the name, and what it is. Below are **Items**, **Changes**, **Files**, which are the texts the bot keeps, and **Browser**. Items begins with what waits for the user, as a card that can be answered, then the items in groups with their number: in progress, waits for others, planned, done. A session without a bot has a panel with Changes and Browser. The panel opens by itself when something in it matters, closes when that is over, and otherwise does what the user last told it. Each of its parts can be dragged into a pane.
- **Browser**: back, forward, reload, the address; who has control, "北斗 is using this page" with the button "Let me", or "You have control" with "Hand back to 北斗"; then the page. A ring in the bot's colour shows where it clicks. Pressing or typing in the page takes over. Several pages are tabs of the pane.
- **Pages** that are not a conversation, such as Waits for you, the settings, an automation or the start, are one column of 640 on the stage with a heading of 18.
- Below 1100 pixels the side panel lies over the stage when it is opened. Below 1000 panes stand behind each other once one of them would be narrower than 360. Below 860 the list folds away; a place in the rail draws it over the stage, and picking something or Escape puts it away. The smallest window is 420 by 320.
- The window opens as it was left: its size, the panes with their tabs, dragged widths, theme and language.

## Several agents at once

- **The stage is divided into panes** by the user, to the right and downwards, as often as each keeps 360 by 220. Each pane has tabs of its own, and a tab is a session, in Chat or in Terminal, or a panel. All panes live: what one agent writes is seen while the user writes to another.
- **The row of tabs**, 36 high, is all that a pane has above its content: the tabs, each with an emblem and a title, a button for a new one, and at the right the choice between Chat and Terminal, the button that divides the pane, and what else can be done. Which folder and which branch a session works in stands below its field. The tabs scroll once their titles could no longer be told apart, and fade out where they are cut off.
- **Dividing**: drag a tab, a bot, a worker or a part of the side panel to the edge of a pane, and a shade shows where it will stand; or use the button in the row of tabs; or pick one of four layouts in the top bar, which fills the panes with the sessions used last. The gaps between panes can be dragged, and a double click makes both sides equal. A pane whose last tab is closed goes, and its neighbours take its place.
- **The active pane** has a ring in blue. It alone has the full field; the others have a single line that becomes the full field once it is used. Keys go to the active pane. A pane can fill the stage and go back with the same button. The side panel follows the active pane, and stays closed while more than one pane is open unless the user opens it.
- **The overview** shows everybody at once: a card for each session that is at work, waits for the user or waits for others, those that need the user first, three beside each other and each as high as its content needs, up to 186. It has who it is, the agent, the last thing they said or did, the steps of a declared plan, and what they are doing for how long; a question is answered right there. A click opens the session, a click with `Ctrl` puts it into a pane beside what is open.
- Panes and cards that are not seen draw nothing, and a stage with eight busy agents stays as fast as one with a single one.

## State

Each state has a sign with a shape of its own, so that it is known without its colour. A sign is 14, or 12 on an emblem, where it stands at the lower right corner, cut out with a gap. A word always says the same.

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

Kinds of work have a colour too, that of their filled icon: reading blue, searching violet, changing amber, running green, handing over to somebody teal, an automation violet.

## What needs the user

- **Waits for you** is what mia opens with when something does. Its heading says how many things there are; below it are the cards, and below those what is in progress, with the steps of its plan if the agent declares one.
- **A card that asks** is raised, with an edge of one pixel in coral: emblem, name and item of who asks, the question in 14, below it what it is about in a well (a branch with its size, a command with the reason for it), and the answers. The one that is meant to be given is coral; the others are plain. They stand side by side and wrap, no wider than their words. What an answer applies to is said in its tooltip. Whoever wants to use their own words finds a small button at the end.
- **It stands also where it stopped the work**: in the conversation if the agent itself has stopped, and in the panel of its bot, as the same card without its first line. Answering it in one place answers it everywhere. Only the answers that the agent offers are there.
- **A notice of the desktop** calls the user while mia is not in front or has no window, only for what begins to need them. A click on it leads there. What comes within two seconds is one notice, and there is no other for half a minute.

## Coming and going

- There is one mia. Starting it again brings its window to the front, and `mia <folder>` adds the folder as a project.
- **Closing the window** ends mia if nothing goes on. While an agent works, a limit is about to end or an automation is planned, mia goes on without it. The first time that happens, mia says so before the window closes: what goes on, how to get the window back, and a button to quit instead. After that it closes without a word.
- **The way back** is to start mia again, which works on every desktop. Where there is a tray, mia's mark is in it for as long as the window is closed: a press opens the window, and the menu says how things stand, opens and quits.
- **Quitting** (`Ctrl Q`, search, the tray, or the menu that a launcher has for mia's icon) asks only if it cuts something off, and names it. When the system or the desktop ends mia, nobody is asked.

## Conversation

- **What the user says** stands at the right in a bubble in pale blue, or deep blue in the dark, no wider than three quarters. **What the agent says** is plain text over the full width of the column, without an emblem and without a frame, because in its own session there is no doubt who speaks. The column is at most 660 wide and stands in the middle.
- **Somebody else** who speaks in a session, such as the bot that gave the task or another bot, has their emblem, their name in their colour, what this message is, and the time.
- **What was done** is a row for each: the icon for the kind of work in its colour, few words, and what it was done to. Items, workers and branches in it are pills with their sign, and lead there. More than three rows between two things said become one, "Read 2 files, ran 1 command".
- **A turn that is over folds** to one line, "Took 6 min 12 s ›", with what was said last below it. It opens to everything that was done.
- **Changes** are a card with the file, how much was added and removed, and the lines in colour. **A command** is a card with the command and its last lines, and for as long as it runs its sign and how long. **A plan** that the agent declares is a card with the step it is at and a bar for each: done green, the present one amber. mia never counts progress that nobody has declared.
- **What a message of the user has become** stands below it, small and faint: read, waits for the end of the turn, has not arrived, can be taken back. These are the states that mia knows of, never an invention.
- **Long things are cut** after 12 lines, with "Show all" below. Of a command's output the end is kept, because it tells how it went.
- **Above the field** a line says what is being done, with the sign for work, and for how long. In the same place stands when it is tried again, until when a limit lasts, or what went wrong with a button that leads on.
- **Under the pointer** a message has a small bar: copy, quote, and what else can be done with it.
- **The end stays in sight** while the user is there. Once they scroll back or select something, nothing moves under them, and a button leads to what is new.
- Text is Markdown, with code in colour and a button to copy it. Headings in it are 16, 14.5 and 13. An image is a link: showing it would tell its server that the text was read. Only web and mail addresses open. Mentioning somebody with `@` shows their name on their colour.
- `Ctrl F` finds text in everything that was said and done, also where it is folded, from the end backwards.

What mia could not do is said in a small notice at the lower edge, which takes no focus and stays until it is closed.

## Writing

- **The field** is a raised card at the lower edge of a pane, with a radius of 9. Above are the words, growing to twelve lines; below them a row: what to add and what the agent may do without asking at the left, its model at the right, and one button that sends, or stops while the agent works. Below the card stand the folder and the branch. Opening a session puts the keyboard there.
- The model opens the one control for a model and its options. The choice is sent once, when the user closes it, because an agent in Terminal mode starts again for it. Full access is ink on the stage, inverted, so that it is seen at a glance; the other permissions are plain. How full the context is, is a ring beside the model, and from 80 percent on also said in words.
- `Enter` sends, `Shift Enter` breaks the line. While the agent works, `Enter` lets the words wait for the end of the turn and `Ctrl Enter` says them at once. What will happen is said beside the button as soon as something is written.
- `Escape` stops the turn, from anywhere in the session.
- **What waits stands above the field**, joined to it, in the order in which the agent will read it. Each line can be said now, changed or taken back. If a turn fails or is stopped, everything is held back; a line says why, with a button that goes on.
- What was not sent is kept for each session. The arrow up brings back what was said before. What could not be sent comes back into the field.
- A file is passed on by its path, dropped anywhere on the session or pasted.

## Terminal mode

The agent's own interface fills the pane without a frame, in mia's type and colours. The row of tabs stays the same; permission, model and context stand in one line below. While no program runs, the place says why and offers the way on.

What is said there is not in the conversation, so a line in it says that it went on elsewhere. An agent that can follow the background of its terminal is told to, because the user may have chosen its colours for another one.

Chat and Terminal cannot be exchanged in the middle of a turn. The choice is dimmed then and says why.

## Bots

- **A new bot** needs a name and nothing else; everything has a value that works. Who it is stands at the left, how it works at the right, and below 960 pixels one after the other. Its emblem is drawn at once and can be changed. One that is not ready yet waits while the user looks elsewhere.
- **Templates** come first, as cards with a large icon on a coloured tile and what the template brings along, such as when it starts by itself. Trying another one keeps what was written for the one before.
- **The profile** has the same order. What is changed there counts at once. Only the texts of its files are saved with a button, because the bot writes them too. When both have written, both versions stand there as a diff, and nothing is lost until the user has chosen.
- **An agent that cannot be used** stays among the others, with what is wrong in place of its version and what to do below.
- **Picking a bot** brings its Home session into the active pane, with the keyboard in the field, and its panel beside it. If its session does not run, the first words start it; they stay in the field until the bot has got them. The profile opens as a tab from the banner.
- **An item** opens in the side panel in place of the list of items, with a way back: how it stands and what it is, when it counts as done, its question if it has one, what the user can do about it, its sessions with what came of them, and what has happened so far, the newest first. Whatever ends it while workers are at it asks first.
- **The changes of a worker** ask by themselves once its bot has nothing more to say: how large they are, and buttons that do at once what they say. While the item has a question, they stand below it on the same card, which has one answer in coral and not two.
- **A session of the user's own** begins with a dialog that has the same lines as a bot: agent, model, mode and permission, below the project.
- **Automations and messages** have their list beside the rail and one entry of it on the stage. Below 860 pixels there is one of the two, with a way back. What the user has changed or written there waits while they look elsewhere.
- **An automation** says when it runs in words, with its next three times below, so that nobody has to know cron, though those who do can write it. Its plan is saved with a button, because half a plan must not run. Its history says what came of each run, and why one was left out. In the list, those that fail come first.
- **Messages** are one conversation for all that follows from one word of the user, or one run of an automation. Each says who told whom, and as long as it has not arrived, what is open and what the user can do about it. Everybody in it has their emblem and name, the user stands at the right; the user writes to one of them, or mentions others with `@`.

## Emblems

- **An emblem** is a rounded square, its radius 28 percent of its size, with a white sign on a ground that runs through three bright neighbours of one colour from the upper left to the lower right; a hair of light along its edge, nothing dark in it. The sign is made of one to five shapes in white at full, nine or five tenths, so that where they overlap there is depth.
- Signs: petals, two discs, arcs, prism, moon, star, wave, ring. Together with the grounds they make 64 emblems; a new bot gets one whose sign and ground nobody has yet. In place of it the user may choose a picture of their own.

| Ground | From | Over | To | Middle |
| --- | --- | --- | --- | --- |
| jade | `#34E0A1` | `#0FBF8F` | `#00A596` | `#12C796` |
| amber | `#FFC53D` | `#FF9A2E` | `#FF7A2F` | `#FF9A2E` |
| iris | `#8E9BFF` | `#6B72FF` | `#6250F5` | `#6B72FF` |
| orchid | `#FF8CCB` | `#F05CC0` | `#C94BE8` | `#F05CC0` |
| moss | `#B5E550` | `#6CCB4A` | `#2DB55F` | `#6CCB4A` |
| sky | `#4FD8FF` | `#1FA8FF` | `#2B7BFF` | `#1FA8FF` |
| rose | `#FF9BA8` | `#F7647F` | `#E8457A` | `#F7647F` |
| slate | `#A3AEC2` | `#7C899F` | `#5F6C84` | `#8793A8` |

- Sizes: 44 on a banner, 28 in the list, 26 on cards, 22 where somebody speaks, 15 in a tab, 12 to 14 where it only accompanies a name.
- A worker has the emblem of its bot. A name in a bot's colour is its middle colour mixed with ink until it can be read: at least 4.5 to 1.
- An agent such as Claude Code is a small tile with a letter: C on orange, X on graphite, π on violet, A on sky. A project is a tile with two letters. The user is a circle, with an initial or a picture.
- **mia's own mark** is an `m` of two arches in white on a ground from `#FF7A50` over `#FF5630` to `#F5402A`, the one exception to the rule of coral, because it is mia's signature.
- **Large icons**, on the cards of the start and of templates, are filled and white on a tile of 32 in one full colour.

## Colour

| Name | Light | Dark | Use |
| --- | --- | --- | --- |
| ground | `#F1F2F5` | `#101113` | the window |
| sheet | `#FFFFFF` | `#191A1D` | panes, side panel |
| raised | `#FFFFFF` | `#232529` | cards, the field, menus, dialogs, plain buttons, the bot and the place that are open |
| on the ground | `#FFFFFF` | `#1B1C1F` | the search, the card for use |
| well | `#F6F7F9` | `#121315` | what lies in a sheet: code, changes, commands, terminals, pills |
| line | `#E6E8EC`, stronger `#D9DCE2` | `#2A2C31`, stronger `#363940` | edges, dividers |
| hover, selected | `#F3F4F7`, `#ECEEF2` | `#1F2024`, `#2A2C31` | rows, tabs |
| ink | `#16181D` | `#F4F5F7` | text |
| soft | `#4A4F5A` | `#B9BCC4` | secondary text, icons |
| faint | `#626875` | `#9498A2` | labels, times, hints |
| blue | `#1D5CF0` | `#7AA5FF` | mia's own colour: links, focus, what is selected, waits for others |
| blue, filled | `#1D63F5` | `#2F6BFF` | the main button of a view, sending, switches; white on it |
| words of the user | `#E5EEFF` | `#1F3A78` | the bubble |
| **coral** | `#C92B0B` | `#FF8563` | **waits for the user, only** |
| coral, filled | `#DB330D`, white on it | `#FF6B45`, `#240800` on it | the answer that is meant to be given |
| coral, sign | `#F24E26` | `#FF6B45` | the disc, the edge of a card that asks |
| amber, sign | `#F09A00` | `#FFC53D` | at work, changing; never for text |
| green | `#077845`, sign `#0FA35F` | `#4ADE95`, sign `#2BD07F` | done, running, added |
| red | `#D11A48` | `#FF7D9A` | failed, removed |
| violet | `#7038F0`, sign `#8B5CF6` | `#B79CFF`, sign `#9B7BFF` | searching, automations, branches |
| teal | `#0A7390`, sign `#0A9CBD` | `#5AD1EE`, sign `#22C3E6` | handing over, agents |
| lines added, removed | `#E5F8EE`, `#FFEBEF` | `#12301F`, `#3A1620` | changes |

Every colour is opaque: what lies on something else has a value of its own and is not mixed from two. The bubble and the lines of changes are the only coloured surfaces that carry text besides filled buttons. Text keeps a contrast of at least 4.5 to 1 on every surface it appears on; a test measures all pairs in both themes.

**Edges and shadows.** Sheets and cards have an edge of one pixel in line. What is raised has, besides, a neutral shadow: 10 down, 24 soft, drawn in by 10, 14 percent in the light, and 12, 28, 12 and 60 percent in the dark. Menus and dialogs have it twice as deep. A card that asks has its edge in coral and is otherwise like any other.

A failure that needs the user is shown in coral like any other decision. A failure that will resolve itself, such as a usage limit with a known end, is *waiting*. Destructive actions are ordinary buttons that ask once, naming what will be lost.

## Icons

**Fluent System Icons**, bundled: *regular* as a rule, *filled* for the place that is selected, for what is switched on, for kinds of work, and in filled buttons. 16 everywhere and 20 in the rail, each in the drawing that was made for that size and never scaled, except with the whole of mia. In the settings they stand white on a tile of 18 in a full colour. mia draws its own only where the set has none.

## Type

- **Figtree** for the interface and **JetBrains Mono** for code and terminals, both bundled. Chinese falls back to the system's Noto Sans CJK SC or its equivalent, also inside monospaced text. Code shows its characters as they are, without ligatures.
- Sizes: 22 for the heading of the start, 18 for that of a page, 15 to 16 for the name of a place, of the overview and of a bot on its panel, 13 to 14 for a question, 13 for what is said, 12.5 for names, rows and tabs, 12 for buttons and details, 11 to 11.5 for labels, times, second lines and code. Nothing smaller except a number in a badge and a letter on a tile.
- **The whole of mia** can be made larger or smaller, from 80 to 200 percent, with `Ctrl +`, `Ctrl -` and `Ctrl 0` and in the settings. Every size here goes through that one factor, type, icons, rows and gaps alike.
- Weights: 400 as a rule, 500 for names, titles, buttons and what is selected, 600 for headings of places and pages. Nothing is heavier. Chinese is regular, medium and bold at the same places.
- What is said has a line height of 21.

## Shape

- Radius 6 for rows, tabs, buttons and tiles of icons, 8 for wells, cards of work and bots in the list, 9 for cards, the field and tiles in the rail, 10 for sheets and bubbles, whose lower right corner is 3; circles only for the user, signs and numbers.
- Buttons are 26 high, small ones 24, items 27, sessions in the list 26, bots 42, the row of tabs 36, the top bar 38. Settings have rows of at least 50, with the name at the left and the control at the right edge. What can be pressed answers in the whole of its row, also where it looks smaller.
- Spacing in steps of 2, usually 6, 8 and 12.

## Motion

Movement is quick and quiet: 140 to 220 milliseconds, slowing down towards the end, without bouncing.

- Under the pointer a row fills and a card that can be opened lifts by 1. Pressed, a button shrinks to 98 percent.
- A message comes in from 6 below while it fades in. A card that asks does the same, and the number in the rail pulses once.
- The arc of whoever is at work runs around once in 1.6 seconds, all arcs together.
- When an item is done, its sign turns into the tick and light runs over the emblem of its bot once.
- Places change by fading with a slide of 8. Panes move to their new places when the stage is divided.
- Nothing moves in a window or a pane that is not seen, and with reduced motion everything is there at once. A window in which nobody is busy draws no frames.

## Words

- Plain, short and friendly, as one speaks to somebody one works with: "5 个正在工作", "这一步做完就看". Never cute.
- Of equal quality in every language; no language is a translation of another one's grammar. A text belongs to its language's catalogue as a whole sentence with its places for names and numbers, never as pieces that the code puts together.
- Every view is made for texts half as long again as the English ones.
- Headings say what is the case: "1 件事等你决定", "Two things need you", "没有等你处理的事".
- Buttons say what happens: "合并到 main", not "确定". Errors say what went wrong and what to do now.
- Times are relative and short: "6 分", "6 min".

## Keyboard

Everything can be reached without a mouse, and focus is always visible as a ring in blue. Inside a terminal, every key belongs to the program except the few that mia names in its settings.

| Key | | In a terminal |
| --- | --- | --- |
| `Ctrl K` | search and commands | `Ctrl Shift K` |
| `Ctrl 1` | what waits for you | |
| `Ctrl 2` … `Ctrl 9` | the bots, in the order of the list | |
| `F6`, `Shift F6` | the next or previous part of the window: rail, top bar, list, each pane, side panel | `Ctrl F6` |
| `Ctrl Tab`, `Ctrl Shift Tab` | the next or previous tab of the pane | the same |
| `Ctrl Shift W` | close the tab | the same |
| `Ctrl Shift B` | open or close the side panel | the same |
| `Ctrl \`, `Ctrl Shift \` | divide the pane to the right, or downwards | `Ctrl Shift \` to the right |
| `Alt` with an arrow | the pane in that direction | `Ctrl Shift` with it |
| `Ctrl Shift Enter` | let the pane fill the stage, and back | the same |
| `Ctrl F` | find in the session | `Ctrl Shift F` |
| `Enter`, `Ctrl Enter` | send, or while the agent works, wait and say it at once | |
| `Escape` | stop the agent's turn | |
| `Ctrl ,` | settings | |
| `Ctrl +`, `Ctrl -`, `Ctrl 0` | make mia larger, smaller, or as it was | the same |
| `Ctrl Q` | quit mia | `Ctrl Shift Q` |
| arrow keys | move within a list or a row of tabs, or move the edge that has focus | |
