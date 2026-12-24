# Design

What mia looks like and why. Screens are built from these rules; a screen that needs something else changes the rule here first. The prototype behind it, with screenshots, is on the branch `prototype/look`.

## Ideas

1. **Attention first.** The first thing on screen is what needs the user, and it can be answered on the spot, without opening anything.
2. **One colour means one thing.** Cinnabar, the red of a seal, marks what needs the user and nothing else: never decoration, never a brand accent, never an ordinary button. If nothing on screen is cinnabar, nobody is waiting.
3. **Bots have faces.** Each bot is a small animal head with its own shape and hue. Its eyes tell its state, so a glance at the rail is enough.
4. **Quiet everything else.** Celadon-tinted neutrals, hairlines instead of boxes, shadows only on what floats. The agents' own interfaces sit in the middle and must look at home.

## Layout

```text
┌ title bar: mia · search or tell a bot what to do · theme, notifications, settings ┐
│ rail │ column            │ stage                              │ side panel         │
│ 66   │ 310               │ rest, at least 480                 │ 400, closable      │
│      │                   │                                    │                    │
│ inbox│ what needs you    │ tabs of open sessions, Chat|Terminal│ Changes · Browser │
│ faces│ in progress       │ the session                        │ Items · Profile    │
│ +    │ waiting           │                                    │                    │
│ ⋯    │                   │ branch · model · waiting mail      │                    │
└──────┴───────────────────┴────────────────────────────────────┴────────────────────┘
```

- **Title bar**: the window's own where the desktop allows it. The bell tells what has finished since the user last looked, with a jade dot. What needs the user is not in it, because the rail and the inbox say that.
- **Rail**: the inbox of all bots, then one face per bot, then Messages, Automations and Projects.
- **Column**: shows whatever the rail selects. For the inbox: everything that needs the user, in progress, waiting, and, folded, what is planned, sessions that belong to nothing else, and closed items. For a bot: the same for that bot, and its Home session.
- **Stage**: one session, or a grid of up to four to watch at once. Open sessions share the tab row, which scrolls once their titles could no longer be told apart, and fades out where it is cut off.
- **Side panel**: about the session on the stage. It opens by itself when something in it matters, closes when that is over, and otherwise does what the user last told it.
- **Browser**, in the side panel: the pages of the session, with back, reload and an address field, and one line that says who has control. "阿青 is using this page" while the agent does: a jade ring shows where it clicks, and pressing or typing in the page takes over. "You have control" while the user does, with the button "Hand back to 阿青". It can fill the stage, because 400 pixels are few for a page.
- **Pages**: Messages, Automations, Projects, a new bot and the settings take the place of column, stage and side panel. Opening a session leads back.
- Below 1100 pixels the side panel covers the stage instead of squeezing it, and opens only when asked. Below 860 the column folds into the rail: a face draws it over the stage, and picking a session or Escape puts it away. Below 620 the title bar keeps only the mark, a short search field and the buttons. The smallest window is 420 by 320.
- The window opens as it was left: its size, the open tabs, the selected place, dragged widths, theme and language.

## Conversation

A session in Chat mode, made for reading.

- **Three voices.** What the agent says stands on the panel without a frame. The user's own words stand at the right, on canvas, letter by letter as they were typed. Messages from other bots have a hairline around them and the face and name of the sender, and say what the message is: a question, a job, a report. An automation has the same frame, with a clock in place of the face: what it wakes the bot for, and below it what has happened on GitHub. None of them ever looks like the user's words.
- **Work is quiet.** A tool or a thought is one line: an icon for the kind, what it is about, how long it took if that was more than a second, and a word only if it did not succeed. It opens to its input, output and changes. More than three between two things said become one sentence, "Read 2 files, ran 1 command"; while the agent works, the last three stay in sight.
- **Long things are cut** after 12 lines, with "Show all" below. Of a command's output the end is kept, because it tells how it went.
- **What stops the work stands where it stopped**, as the same card that is in the column. Only the answers that the agent offers are there, each with what it applies to. In the conversation they stand side by side, no wider than their words, because a wide bar in seal shouts; in the column they stand below each other. The question names who asks: the bot, or the agent of a session without one.
- **The last line says how things stand now**: at work, about to try again and when, until when a limit lasts, or what went wrong with a button that leads on.
- **The end stays in sight** while the user is there. Once they scroll back or select something, nothing moves under them.
- Text is Markdown, with code in colour and a button to copy it. Headings in it are 18, 16 and 15. An image is a link: showing it would tell its server that the text was read. Only web and mail addresses open.
- `Ctrl F` finds text in everything that was said and done, also where it is folded, from the end backwards.

What mia could not do is said in a small notice at the lower edge, which takes no focus and stays until it is closed.

## Writing to an agent

- **The field** stands below the conversation, on raised, as wide as the text above it. It grows to twelve lines and then scrolls. Opening a session puts the keyboard there.
- `Enter` sends, `Shift Enter` breaks the line. While the agent works, `Enter` lets the words wait for the end of the turn and `Ctrl Enter` says them at once. What will happen is said beside the buttons as soon as something is written.
- `Escape` stops the turn, from anywhere in the session.
- **What waits stands above the field** in the order in which the agent will read it. Each line can be said now, changed or taken back. If a turn fails or is stopped, everything is held back; a line says why, with a button that goes on.
- What was not sent is kept for each session. The arrow up brings back what was said before. What could not be sent comes back into the field.
- A file is passed on by its path, dropped anywhere on the session or pasted.

## Status line

Below the session, in both modes, 34 pixels high: the agent with its model and options, what it may do without asking, project and branch, and at the right which messages wait and how full the agent's context is. In a narrow window the branch goes first, then the project; the permission always stays whole.

- The model opens the one control for a model and its options. The choice is sent once, when the user closes it, because an agent in Terminal mode starts again for it.
- Full access is ink on panel, inverted, so that it is seen at a glance. The other permissions are plain.
- The context is a thin bar. From 80 percent on it says so in words.

## Terminal mode

The agent's own interface fills the session without a frame, on panel, in mia's type and colours. Tabs and status line stay the same. While no program runs, the place says why and offers the way on.

What is said there is not in the conversation, so a line in it says that it went on elsewhere. An agent that can follow the background of its terminal is told to, because the user may have chosen its colours for another one.

Chat and Terminal cannot be exchanged in the middle of a turn. The choice is dimmed then and says why.

## Bots

- **A new bot** needs a name and nothing else; everything has a value that works. Who it is stands at the left, how it works at the right, and below 960 pixels one after the other. Its eyes are large until it has a name, because that is what it needs. One that is not ready yet waits while the user looks elsewhere.
- **Templates** come first, as tiles. Trying another one keeps what was written for the one before.
- **The profile** has the same order. What is changed there counts at once. Only the texts of its files are saved with a button, because the bot writes them too. When both have written, both versions stand there as a diff, and nothing is lost until the user has chosen.
- **An agent that cannot be used** stays among the others, with what is wrong in place of its version and what to do below.
- **A word to a bot** can be said in its column. The words stay in the field until the bot has got them, and then its Home comes on the stage, because the answer will be there.
- **An item** is shown in the side panel, beside the session where it is worked on, or else beside the Home of its bot: how it stands and what it is, when it counts as done, its question if it has one, what the user can do about it, its sessions with what came of them, and what has happened so far, the newest first. Whatever ends it while workers are at it asks first.
- **The changes of a worker** ask by themselves once its bot has nothing more to say: how large they are, and buttons that do at once what they say. While the item has a question, they stand below it on the same card, which has one answer in seal and not two.
- **A session of the user's own** begins with a dialog that has the same lines as a bot: agent, model, mode and permission, below the project.
- **Automations and messages** are pages with a list at the left and one entry of it at the right. Below 860 pixels there is one of the two, with a way back. What the user has changed or written there waits while they look elsewhere.
- **An automation** says when it runs in words, with its next three times below, so that nobody has to know cron, though those who do can write it. Its plan is saved with a button, because half a plan must not run. Its history says what came of each run, and why one was left out. In the list, those that fail come first.
- **Messages** are one conversation for all that follows from one word of the user, or one run of an automation. Each says who told whom, and as long as it has not arrived, what is open and what the user can do about it. The user's own words stand at the right, as in a session, and can be said to anyone who still listens.

## Colour

| Name | Light | Dark | Use |
| --- | --- | --- | --- |
| canvas | `#E9EEEB` | `#0E1311` | behind everything, selected rows on a panel |
| panel | `#FAFBFA` | `#141A17` | column, stage, side panel |
| raised | `#FFFFFF` | `#1B2320` | inputs, buttons, menus, dialogs |
| line | `#D9E0DB` | `#26302B` | hairlines |
| ink | `#17201B` | `#E3E9E5` | text; the main button of a view is ink on panel, inverted |
| soft | `#55625A` | `#9BA8A0` | secondary text, icons |
| faint | `#5F6C64` | `#7F8D85` | labels, times, hints |
| jade | `#1D7558` | `#62C19C` | working, passed, focus ring, links |
| jade tint | `#DCECE4` | `#1A2F27` | selection, highlights |
| **seal** | `#C4371F` | `#F1694C` | **needs you, only** |
| seal tint | `#FAEAE5` | `#33201B` | background of a decision |
| added, removed | `#23794F`, `#9C4A5C` | `#74C79C`, `#D68A9B` | diffs, on `#E3F2E9`, `#F6E8EB` and `#18291F`, `#2E1E23` |

Text keeps a contrast of at least 4.5 to 1 on every surface it appears on. Every text colour may stand on canvas, panel and raised; on a tint only ink, soft and the tint's own colour. State is never shown by colour alone: eyes, an icon or a word goes with it.

A failure that needs the user is shown in seal like any other decision. A failure that will resolve itself, such as a usage limit with a known end, is *waiting*. Destructive actions are ordinary buttons that ask once, naming what will be lost.

## Faces

- Shapes: pointed, round, tall and folded ears. Hues: `#8FC1AC`, `#E0B04E`, `#92A6DC`, `#C79BC4`, `#A3BC7C`, `#7DB9CC`, `#C9A98B`, `#A8B0AB`. A new bot gets a combination nobody has yet. None of the hues comes near seal.
- Eyes, always in `#17201B`: open pills when working, closed arcs when idle, large and round when it needs the user, crosses when it failed, flat lines when paused. Unknown state shows no pupils: two small rings.
- A working bot blinks now and then; one that needs the user looks up once when the need arises. Nothing else moves, and nothing moves when reduced motion is set.
- mia's own mark is the pointed head in seal: the one exception to the colour rule, because it is mia's signature.

## Type

- **Instrument Sans** for the interface and **JetBrains Mono** for code and terminals, both bundled. Chinese falls back to the system's Noto Sans CJK SC or its equivalent, also inside monospaced text.
- Sizes: 20 for the one heading of a view, 15 for reading, 14 for names and controls, 13 for lists and code, 12 for labels and times. Nothing smaller. Weights 400, 500 and 600.
- Reading text has a line height of 1.65 and stays within 740 pixels.

## Shape and motion

- Spacing in steps of 2, usually 8, 10 and 14. Radius 6 for controls, 8 for rows, 10 for cards, 12 for the main surface.
- Controls are 28 high, rows 34, two-line rows 52.
- Changes take 120 to 180 milliseconds and ease out. New needs slide in; nothing bounces.

## Words

- Plain and short, in Simplified Chinese and English of equal quality; neither is a translation of the other's grammar.
- Headings say what is the case: "1 件事等你决定", "Two things need you", "没有等你处理的事".
- Buttons say what happens: "合并到 main", not "确定". Errors say what went wrong and what to do now.
- Times are relative and short: "6 分", "6 min".

## Keyboard

Everything can be reached without a mouse, and focus is always visible as a jade ring. Inside a terminal, every key belongs to the program except the few that mia names in its settings.

| Key | | In a terminal |
| --- | --- | --- |
| `Ctrl K` | search and commands | `Ctrl Shift K` |
| `Ctrl 1` | the inbox | |
| `Ctrl 2` … `Ctrl 9` | the bots, in the order of the rail | |
| `F6`, `Shift F6` | the next or previous part of the window: rail, column, tabs, session, side panel | `Ctrl F6` |
| `Ctrl Tab`, `Ctrl Shift Tab` | the next or previous open session | the same |
| `Ctrl Shift W` | take the session off the stage | the same |
| `Ctrl Shift B` | open or close the side panel | the same |
| `Ctrl F` | find in the session | `Ctrl Shift F` |
| `Enter`, `Ctrl Enter` | send, or while the agent works, wait and say it at once | |
| `Escape` | stop the agent's turn | |
| `Ctrl ,` | settings | |
| arrow keys | move within a list or a row of tabs, or move the edge that has focus | |
