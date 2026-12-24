# Design

What mia looks like and why. Screens are built from these rules; a screen that needs something else changes the rule here first. The drawing behind them, with pictures of the main views in both themes and with every measure, is on the branch `prototype/look-of-rooms`: where a rule here leaves something open, that drawing decides.

## Ideas

mia works and feels like Discord: rooms, presence, talk, and an answer to every touch. The user has asked for that likeness, and for a finish that is finer than Discord's. mia's marks, colours and pictures are its own.

1. **Somebody is there.** Bots and workers have an emblem, a name in their colour, and something they are doing right now. Wherever a program would show a row in a table, mia shows who it is and what they are at.
2. **Every bot has a room.** Its colour and its emblem make clear at a glance where one is. The rail is the row of rooms.
3. **Many at once.** The user works with several agents at the same time and sees them at the same time, side by side or all of them in the overview.
4. **Work is a conversation.** What bots, workers and the user say stands in one stream, as in a group chat. What they do is told in the same stream, small and lively.
5. **What needs the user is loud, and only that.** Coral marks what waits for the user and nothing else: never decoration, never an ordinary button. It can be answered on the spot. If nothing on screen is coral, nobody is waiting.
6. **Everything answers.** What can be pressed moves when it is touched, what arrives comes in, what is at work can be seen to be at work. Nothing keeps the user waiting for its movement.
7. **Fine.** Sheets that lie on a deep ground, edges as thin as a hair, light from above, thin icons, type of even weight. Colour is precious: it belongs to the bots, to the one main action and to what needs the user.

Nothing on screen is a cartoon: no animals, no faces, no mascots, no emoji as signs. The user has turned them down.

## Layout

```text
┌──────┬───────────────────┬──────────────────────────────────────────────────────────┐
│ rail │ room              │ tabs of open sessions            ▢ ◫ ◨ ▦          – □ × │
│ 68   │ 252               ├────────────────────────────────┬─────────────────────────┤
│      │                   │ emblem title  topic  Chat|Term │ emblem title      ◫ ⤢ × │
│ mia  │ emblem, name      │                                │                         │
│ ──   │ Home session      │ the conversation               │ another agent, here in  │
│ bots │ ⌄ waits for you   │                                │ its own terminal        │
│      │ ⌄ in progress     │                                ├─────────────────────────┤
│      │   # item          │                                │ emblem title      ◫ ⤢ × │
│ +    │     ╰ worker      │ ⋯ what is being done, how long │                         │
│      │ ╭ busy now, you ╮ │ ╭ what you write ───────────╮  │ and a third one         │
└──────┴───────────────────┴────────────────────────────────┴─────────────────────────┘
```

- **The ground** is the deepest tone and carries the rail and the top row. The room and every pane are **sheets** on it, with a radius of 14, 8 from each other and from the edge of the window.
- **Rail**: mia itself, a short line, then an emblem of 42 for each bot, and a button for a new one. A pill at the edge of the window is 7 high for a room with news, 26 for the one that is open. What needs the user is a coral number at the lower right corner of the emblem.
- **The room of a bot**: its emblem and name, what it is and how much it has on its hands, on a faint glow of its two colours that fades downwards; its Home session; and its items as channels, in groups that fold: what waits for the user, in progress, what waits for others, planned, done. The workers of an item hang below it on a thread.
- **mia's own room** has the search, then **Waits for you**, **Overview**, **Messages**, **Automations** and **Projects**, and below them the sessions, each with who it is and what they are doing.
- **At the foot of every room** lies a raised card: who is busy right now, as small emblems, what they have used today, and a button that lets all of them pause; below it the user, with what has finished since they last looked, and the settings.
- **Top row**, 46 high: the open sessions as tabs, how the stage is divided, and the window's own buttons where the desktop leaves them to mia. The tabs scroll once their titles could no longer be told apart, and fade out where they are cut off.
- **Beside the conversation of a pane** may stand who is here, 232 wide: everybody who has a part in it, by what they are doing: busy, waiting for the user, idle. Each with an emblem, a name, and in words what they are at, taken from what the agent declares and never guessed.
- **Panels** are panes too: changes, browser, the item, the profile of a bot. One opens by itself when something in it matters, closes when that is over, and otherwise does what the user last told it.
- **Browser**: back, forward, reload, the address; a line that says who has control, "阿青 is looking at this page" with the button "Let me", or "You have control" with "Hand back to 阿青"; then the page. A ring in the bot's colour shows where it clicks. Pressing or typing in the page takes over. Several pages are a button with their number and a list.
- **Settings** have their groups in the room, below the user's own name and picture, and one page, 680 wide, on the stage.
- Below 1100 pixels panes stand behind each other as tabs once one of them would be narrower than 360. Below 860 the room folds into the rail: an emblem draws it over the stage, and picking a session or Escape puts it away. The smallest window is 420 by 320.
- The window opens as it was left: its size, the open tabs, the panes with what they show, dragged widths, theme and language.

## Several agents at once

- **The stage is divided into panes** by the user, to the right and downwards, as often as each keeps 360 by 220. A pane shows one session, in Chat or in Terminal, or a panel. Each has its own header, its own field and its own place in the conversation, and all of them live: what one agent writes is seen while the user writes to another.
- **Dividing**: drag a tab, a channel or somebody who is here to the edge of a pane, and a shade shows where they will stand; or use the button in a pane's header; or pick one of four layouts in the top row, which fills the panes with the sessions used last. Dragging a pane's header moves it. The gaps between panes can be dragged, and a double click makes both sides equal.
- **The active pane** has a ring in the colour of its bot. It alone has the full field; the others have a single line that becomes the full field once it is used. Keys go to the active pane. A pane can fill the stage and go back with the same button.
- What belongs together stays together: the panes are remembered as an arrangement that comes back when one of its tabs is picked.
- **The overview** shows everybody at once: a tile for each session that is at work, waits for the user or waits for others, those that need the user first. A tile has who it is, the last thing they said, the steps of a declared plan, and what they are doing for how long; a question is answered right there. A click opens the session, a click with `Ctrl` puts it beside what is open.
- Panes and tiles that are not seen draw nothing, and a stage with eight busy agents stays as fast as one with a single one.

## What needs the user

- **Waits for you** is the first place in mia's own room and what mia opens with. Its heading says how many things there are; below it are the cards, and below those what is in progress, with the steps of its plan if the agent declares one.
- **A card that asks** is raised, with a radius of 14: emblem, name and item of who asks, the question in 16, below it what it is about in a well (a branch with its size, a command with the reason for it), and the answers. The one that is meant to be given is coral; the others are filled in grey. They stand side by side and wrap, no wider than their words. What an answer applies to is said in its tooltip. Whoever wants to use their own words finds a small button at the end.
- **It stands also where it stopped the work**, in the conversation, as the same card without its first line. Answering it in one place answers it in both. Only the answers that the agent offers are there.

## Coming and going

- There is one mia. Starting it again brings its window to the front, and `mia <folder>` adds the folder as a project.
- **Closing the window** ends mia if nothing goes on. While an agent works, a limit is about to end or an automation is planned, mia goes on without it. The first time that happens, mia says so before the window closes: what goes on, how to get the window back, and a button to quit instead. After that it closes without a word.
- **The way back** is to start mia again, which works on every desktop. Where there is a tray, mia's mark is in it for as long as the window is closed: a press opens the window, and the menu says how things stand, opens and quits.
- **Quitting** (`Ctrl Q`, search, the tray, or the menu that a launcher has for mia's icon) asks only if it cuts something off, and names it. When the system or the desktop ends mia, nobody is asked.

## Conversation

- **One stream.** Everybody stands at the left with an emblem of 34, a name in their colour, a tag for what they are or what this message is, and the time. The user too, under the name and picture they have chosen. Messages of the same person within five minutes stand below each other without repeating who it is; then the time appears under the pointer.
- **What a message has become** stands below it, small and faint with a thin icon: read, waits for the end of the turn, has not arrived, can be taken back. These are the states that mia knows of, never an invention.
- **Work is told in tags** with a hair-thin edge: one for what was read, searched or thought, with an icon and few words. What is at work now, a command or an edit, is a card with its last lines, as long as it runs and for the latest one. Every tag and card opens to its input, output and changes. More than three between two things said become one, "Read 2 files, ran 1 command".
- **A plan** that the agent declares is a line with its steps as short bars. mia never counts progress that nobody has declared.
- **Long things are cut** after 12 lines, with "Show all" below. Of a command's output the end is kept, because it tells how it went.
- **Above the field** a line says who is at work and on what, with three dots in the bot's colour that bounce, and for how long. In the same place stands when it is tried again, until when a limit lasts, or what went wrong with a button that leads on.
- **Under the pointer** a message lifts slightly and has a small bar: copy, quote, and what else can be done with it.
- **The end stays in sight** while the user is there. Once they scroll back or select something, nothing moves under them, and a button leads to what is new.
- Text is Markdown, with code in colour and a button to copy it. Headings in it are 18, 16 and 14.5. An image is a link: showing it would tell its server that the text was read. Only web and mail addresses open. Mentioning somebody with `@` shows their name on their colour.
- `Ctrl F` finds text in everything that was said and done, also where it is folded, from the end backwards.

What mia could not do is said in a small notice at the lower edge, which takes no focus and stays until it is closed.

## Writing

- **The field** is a raised card at the lower edge of a pane, with a radius of 13. Above are the words, growing to twelve lines; below them a row: what to add and what the agent may do without asking at the left, its model at the right, and one button that sends, or stops while the agent works. Opening a session puts the keyboard there.
- The model opens the one control for a model and its options. The choice is sent once, when the user closes it, because an agent in Terminal mode starts again for it. Full access is ink on the stage, inverted, so that it is seen at a glance; the other permissions are plain. How full the context is, is a ring beside the model, and from 80 percent on also said in words.
- `Enter` sends, `Shift Enter` breaks the line. While the agent works, `Enter` lets the words wait for the end of the turn and `Ctrl Enter` says them at once. What will happen is said beside the button as soon as something is written.
- `Escape` stops the turn, from anywhere in the session.
- **What waits stands above the field**, joined to it, in the order in which the agent will read it. Each line can be said now, changed or taken back. If a turn fails or is stopped, everything is held back; a line says why, with a button that goes on.
- What was not sent is kept for each session. The arrow up brings back what was said before. What could not be sent comes back into the field.
- A file is passed on by its path, dropped anywhere on the session or pasted.

## Terminal mode

The agent's own interface fills the pane without a frame, in mia's type and colours. The header stays the same; permission, model and context stand in one line below. While no program runs, the place says why and offers the way on.

What is said there is not in the conversation, so a line in it says that it went on elsewhere. An agent that can follow the background of its terminal is told to, because the user may have chosen its colours for another one.

Chat and Terminal cannot be exchanged in the middle of a turn. The choice is dimmed then and says why.

## Bots

- **A new bot** needs a name and nothing else; everything has a value that works. Who it is stands at the left, how it works at the right, and below 960 pixels one after the other. Its emblem is drawn at once and can be changed. One that is not ready yet waits while the user looks elsewhere.
- **Templates** come first, as cards with a banner in their two colours and the emblem on its edge. Trying another one keeps what was written for the one before.
- **The profile** has the same order. What is changed there counts at once. Only the texts of its files are saved with a button, because the bot writes them too. When both have written, both versions stand there as a diff, and nothing is lost until the user has chosen.
- **An agent that cannot be used** stays among the others, with what is wrong in place of its version and what to do below.
- **A word to a bot** can be said in its room. The words stay in the field until the bot has got them, and then its Home comes on the stage, because the answer will be there.
- **An item** is shown in the side panel, beside the session where it is worked on, or else beside the Home of its bot: how it stands and what it is, when it counts as done, its question if it has one, what the user can do about it, its sessions with what came of them, and what has happened so far, the newest first. Whatever ends it while workers are at it asks first.
- **The changes of a worker** ask by themselves once its bot has nothing more to say: how large they are, and buttons that do at once what they say. While the item has a question, they stand below it on the same card, which has one answer in coral and not two.
- **A session of the user's own** begins with a dialog that has the same lines as a bot: agent, model, mode and permission, below the project.
- **Automations and messages** have their list in mia's own room and one entry of it on the stage. Below 860 pixels there is one of the two, with a way back. What the user has changed or written there waits while they look elsewhere.
- **An automation** says when it runs in words, with its next three times below, so that nobody has to know cron, though those who do can write it. Its plan is saved with a button, because half a plan must not run. Its history says what came of each run, and why one was left out. In the list, those that fail come first.
- **Messages** are one conversation for all that follows from one word of the user, or one run of an automation. Each says who told whom, and as long as it has not arrived, what is open and what the user can do about it. It looks like any conversation, with everybody at the left; the user writes to one of them, or mentions others with `@`.

## Emblems

- **An emblem** is a rounded square, its radius 31 percent of its size, with a white sign on a ground of two colours. The ground runs from the upper left to the lower right, with a soft light in the upper left; the edge has a thread of light, brighter above. The sign is made of one to five shapes in white at full, nine or five tenths, so that where they overlap there is depth.
- Signs: petals, two discs, arcs, prism, moon, star, wave, ring. Together with the grounds they make 64 emblems; a new bot gets one whose sign and ground nobody has yet. In place of it the user may choose a picture of their own.

| Ground | From | To | Middle |
| --- | --- | --- | --- |
| jade | `#4FE0B0` | `#0B8F86` | `#2BC59B` |
| amber | `#FFC766` | `#EE7A36` | `#F7A24B` |
| iris | `#A3AEFF` | `#5459EA` | `#7F88F6` |
| orchid | `#FFA3D3` | `#BF4DC6` | `#E37BCD` |
| moss | `#C9E274` | `#55A03A` | `#93C456` |
| sky | `#7CDCF7` | `#1F7FD3` | `#4BB0E6` |
| clay | `#F6BFA0` | `#B8614C` | `#DB8F77` |
| slate | `#B4C1CB` | `#596976` | `#8595A1` |

- Sizes: 42 in the rail, 36 at the head of a room, 34 in a conversation, 28 in lists, 24 in the header of a pane, 16 to 22 where it only accompanies a name.
- **The state is around the emblem, never in it.** At work: an arc in its middle colour runs around it on a faint track. Needs the user: a coral disc at the lower right, cut out with a gap. Idle or paused: the emblem at six tenths, paused with a small sign for it. Failed: a small cross on a disc in ink. Unknown: a ring of dots. A word always says the same.
- A worker has the emblem of its bot. A name in a bot's colour is its middle colour mixed with ink until it can be read: at least 4.5 to 1.
- The user is a circle, with an initial or a picture. An agent such as Claude Code is an emblem with a letter in place of the sign.
- **mia's own mark** is an `m` of two arches in white on a ground from `#FF8A66` to `#D63A1E`, the one exception to the rule of coral, because it is mia's signature.

## Colour

| Name | Light | Dark | Use |
| --- | --- | --- | --- |
| ground | `#E8EBEA` | `#0C0E0F` | the window, the rail, the top row |
| room | `#F2F4F3` | `#131617` | the sheet of the room |
| pane | `#FFFFFF` | `#191D1E` | the sheets of the stage |
| raised | `#FFFFFF` | `#212627` | cards that ask, the field, the card at the foot of the room, groups of settings, menus, dialogs |
| well | `#F4F6F5` | `#141819` | what lies in a sheet: code, commands, output, what a question is about |
| line | ink at 8, 13 % | ink at 6, 11 % | the edge of sheets and wells, and of tags |
| hover, selected, pressed | ink at 4.5, 7.5, 11 % | the same | on any of them |
| ink | `#181D1B` | `#ECF0EE` | text |
| soft | `#525D59` | `#AAB4B0` | secondary text, icons |
| faint | `#5F6A66` | `#8A9591` | labels, times, hints |
| green | `#0B7752` | `#4AD3A0` | mia's own colour: the main button of a view, sending, passed, links, focus |
| **coral** | `#CF3B19` | `#FF7455` | **waits for the user, only** |
| added, removed | `#0B7752`, `#B8365A` | `#4AD3A0`, `#F07A97` | changes, on a tint of 12 percent |

Text on green and coral is white in the light, and `#07231A` and `#2B0C04` in the dark. Text keeps a contrast of at least 4.5 to 1 on every surface it appears on. State is never shown by colour alone: a sign or a word goes with it.

**Edges and light.** A sheet has an edge of one pixel in line. What is raised has that edge and a shadow: 10 down, 28 soft, drawn in by 10, 18 percent in the light and 60 in the dark. Menus and dialogs have it twice as deep. Filled buttons have a thread of light along their upper edge.

A failure that needs the user is shown in coral like any other decision. A failure that will resolve itself, such as a usage limit with a known end, is *waiting*. Destructive actions are ordinary buttons that ask once, naming what will be lost.

## Icons

**Fluent System Icons**, bundled: *regular* as a rule, *filled* for the place that is selected, for what is switched on, and in filled buttons. 20 as a rule and 16 beside small text, each in the drawing that was made for that size and never scaled. mia draws its own only where the set has none.

## Type

- **Figtree** for the interface and **JetBrains Mono** for code and terminals, both bundled. Chinese falls back to the system's Noto Sans CJK SC or its equivalent, also inside monospaced text. Code shows its characters as they are, without ligatures.
- Sizes: 25 to 28 for the heading of a page, 16 for the name of a room and for a question, 14.5 for what is said, 14 for names and the header of a pane, 13.5 for rows and buttons, 13 for details, 12 to 12.5 for labels, times, tags and code. Nothing smaller except a number in a badge.
- Weights: 450 as a rule, 550 for what is selected, for buttons and questions, 620 to 650 for names and headings. Nothing is heavier. Chinese has no such steps: up to 500 it is regular, from there on medium, and bold only for the heading of a page.
- What is said has a line height of 23.

## Shape

- Radius 8 for small controls, 9 for rows and buttons, 11 for wells and cards of work, 13 for the field and groups, 14 for sheets and cards that ask; circles only for the user, numbers and dots.
- Buttons are 32 high, small ones 28, rows 34, rows of somebody 44 to 46, threads 30, the header of a pane 46. Settings have rows of at least 58, with the name at the left and the control at the right edge.
- Spacing in steps of 2, usually 8, 12 and 16.

## Motion

Movement is quick and quiet: 140 to 220 milliseconds, slowing down towards the end, without bouncing.

- Under the pointer an emblem in the rail grows by a twentieth and its pill lengthens; a row fills; a card that can be opened lifts by 1. Pressed, a button shrinks to 98 percent.
- A message comes in from 6 below while it fades in. A card that asks does the same, and the emblem of its bot in the rail pulses once.
- The arc around whoever is at work runs around once in two seconds. The three dots above the field rise in turn.
- When an item is done, light runs over the emblem of its bot once.
- Rooms change by fading with a slide of 8. Panes move to their new places when the stage is divided.
- Nothing moves in a window or a pane that is not seen, and with reduced motion everything is there at once. A window in which nobody is busy draws no frames.

## Words

- Plain, short and friendly, as one speaks to somebody one works with: "5 个正在工作", "这一步做完就看". Never cute.
- Of equal quality in every language; no language is a translation of another one's grammar. A text belongs to its language's catalogue as a whole sentence with its places for names and numbers, never as pieces that the code puts together.
- Every view is made for texts half as long again as the English ones.
- Headings say what is the case: "1 件事等你决定", "Two things need you", "没有等你处理的事".
- Buttons say what happens: "合并到 main", not "确定". Errors say what went wrong and what to do now.
- Times are relative and short: "6 分", "6 min".

## Keyboard

Everything can be reached without a mouse, and focus is always visible as a ring in the brand's colour. Inside a terminal, every key belongs to the program except the few that mia names in its settings.

| Key | | In a terminal |
| --- | --- | --- |
| `Ctrl K` | search and commands | `Ctrl Shift K` |
| `Ctrl 1` | the inbox | |
| `Ctrl 2` … `Ctrl 9` | the bots, in the order of the rail | |
| `F6`, `Shift F6` | the next or previous part of the window: rail, room, tabs, each pane | `Ctrl F6` |
| `Ctrl Tab`, `Ctrl Shift Tab` | the next or previous open session | the same |
| `Ctrl Shift W` | take the session off the stage | the same |
| `Ctrl Shift B` | open or close who is here, or the panel beside it | the same |
| `Ctrl \`, `Ctrl Shift \` | divide the pane to the right, or downwards | `Ctrl Shift \` to the right |
| `Alt` with an arrow | the pane in that direction | `Ctrl Shift` with it |
| `Ctrl Shift Enter` | let the pane fill the stage, and back | the same |
| `Ctrl F` | find in the session | `Ctrl Shift F` |
| `Enter`, `Ctrl Enter` | send, or while the agent works, wait and say it at once | |
| `Escape` | stop the agent's turn | |
| `Ctrl ,` | settings | |
| `Ctrl Q` | quit mia | `Ctrl Shift Q` |
| arrow keys | move within a list or a row of tabs, or move the edge that has focus | |
