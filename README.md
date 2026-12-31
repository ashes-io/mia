<img src="crates/service/assets/mia.svg" width="64" height="64" alt="">

# Mia

A desktop workbench in which lasting bots put your coding agents to work, and which shows you what needs your decision.

0.0.9 is an early release, to try out.

English · [简体中文](README.zh-CN.md)

| Light | Dark |
| --- | --- |
| ![Waits for you, light theme](https://raw.githubusercontent.com/ashes-io/mia/pictures/readme-1225-110741/inbox-light-en.webp) | ![Waits for you, dark theme](https://raw.githubusercontent.com/ashes-io/mia/pictures/readme-1225-110741/inbox-dark-en.webp) |
| ![A bot with its work, light theme](https://raw.githubusercontent.com/ashes-io/mia/pictures/readme-1225-110741/bot-light-en.webp) | ![A bot with its work, dark theme](https://raw.githubusercontent.com/ashes-io/mia/pictures/readme-1225-110741/bot-dark-en.webp) |
| ![A session as a conversation, light theme](https://raw.githubusercontent.com/ashes-io/mia/pictures/readme-1225-110741/conversation-light-en.webp) | ![A session as a conversation, dark theme](https://raw.githubusercontent.com/ashes-io/mia/pictures/readme-1225-110741/conversation-dark-en.webp) |

## What it is

You have coding agents such as Claude Code or Codex. Mia runs them, with your sign-in and your configuration, and puts **bots** in charge of them.

Each trusted project has its own group-chat **room** and can run multiple isolated **sessions** in parallel. Write a goal and pick a work mode—direct, orchestrator, swarm, teamwork or workflow—and Mia opens a dedicated task session and spawns specialist bots automatically from eighteen built-in role templates, or from custom templates you add in the settings. Each bot has a name, a position, a portrait, and tiered shared memory; it can work across multiple concurrent sessions, plans, builds and judges work in git worktrees of its own, merges verified changes into your target branch locally, and asks you only what you alone can decide. Bots also write to each other, and wake up on a schedule or when something happens on GitHub.

Mia is for people who already work with a coding agent in a terminal and want more than one of them at a time, without watching each.

- **What needs you comes first.** Decisions, approvals and failures from all bots are on one page.
- **Several agents side by side.** Divide the window into panes as you like. Each shows one session or a page of the browser.
- **Isolated multi-mode sessions & multi-line bots.** Run parallel task sessions per project in any work mode (direct, orchestrator, swarm, teamwork or workflow), open multiple concurrent lines on the same bot, and filter active threads in the project room while background chatter stays folded until you want to spectate.
- **Dedicated tiered & vectorized memory.** Facts, procedures and working notes live in an isolated local memory database (`memory/memory.db`) across Global, Role, Project, Bot and Session scopes, with offline bilingual hybrid search (FTS5 + dense vectors), anti-poisoning guards, and non-blocking per-turn recall.
- **Multiple environments in one window.** Pair remote Mia services right inside the GUI—at Start, in the side-column switcher, or in Settings—and switch live between this computer and saved remotes without interrupting busy local work.
- **Two ways to see a session.** *Chat* is Mia's own view of the conversation. *Terminal* is the agent's own interface, unchanged. Bots work the same in both.
- **Worktrees and automatic local merges.** Workers build in git worktrees of their own. Verified changes are merged into your target branch automatically; Mia asks you only when a conflict or uncommitted change stands in the way. Files that git ignores and the work needs, such as `.env`, come along if `.worktreeinclude` names them, with patterns as in `.gitignore`.
- **A real browser in the window**, which agents can use through tools and you can take over.
- **Native.** Written in Rust and drawn by the graphics card. No web view.

## What you need

- Linux on x86-64 with Wayland or X11, and glibc 2.35 or newer (tried on Debian 12, Ubuntu 22.04 and 24.04, Fedora 45 and Arch), or Windows 10 or 11 on x86-64
- a graphics driver for Vulkan or OpenGL on Linux (on Debian, Ubuntu and Fedora the one for Vulkan is in the package `mesa-vulkan-drivers`), or Direct3D 11 on Windows
- git 2.38 or newer; the one of Ubuntu 22.04 is older
- at least one agent, installed and signed in:

| Agent | From version | Chat | Terminal |
| --- | --- | --- | --- |
| [Claude Code](https://code.claude.com/docs) | 2.1.357 | yes | yes |
| [Codex](https://github.com/openai/codex) | 0.180.0 | yes | yes |
| [Pi](https://pi.dev) | 1.11.0 | yes | yes |
| [Antigravity CLI](https://antigravity.google/cli) | 1.6.3 | yes | yes |
| [OpenCode](https://opencode.ai) | 2.6.7 | yes | yes |

You can add others in the settings: any program that speaks the [Agent Client Protocol](https://agentclientprotocol.com), or any that runs in a terminal.

For some things Mia also uses [`gh`](https://cli.github.com) (pull requests and GitHub events), Chrome or Chromium (the browser, which Mia can also download for you), and a font for Chinese if you want to read any.

## Install

Download the archive from the [releases](https://github.com/ashes-io/mia/releases), unpack it and run the script in it:

```sh
tar xf mia-*-linux-x86_64.tar.gz
cd mia-*-linux-x86_64
./install.sh                    # for you alone, into ~/.local
sudo ./install.sh /usr/local    # or for everyone
```

There are packages too:

```sh
sudo apt install ./mia_*_amd64.deb           # Debian, Ubuntu
sudo pacman -U mia-*-x86_64.pkg.tar.zst      # Arch
```

To remove Mia again, run `sh ~/.local/share/mia/uninstall.sh`, or remove the package `mia`. Your data stays in `~/.mia`.

On Windows, download `mia-*-windows-x86_64.zip` from the releases, unpack it and run `mia.exe`. Your data stays in `%USERPROFILE%\.mia`.

## Begin

1. Start Mia from the menu of your desktop, or with `mia` in a terminal. `mia <folder>` adds that folder as a project.
2. Trust the project. No agent starts in a folder before you do, because agents run hooks and servers that they find there.
3. Write down on Start what is to be done. Below the field you choose the project, how it is worked on, what may be done without asking, and the agent with its model; what is there already will do. Mia finds or spawns the bots that the work needs. If you want one agent and nobody between, press **Direct session…**.
4. Do something else. A coral mark says that somebody needs you, a blue dot that something has finished, and `Ctrl J` leads from one to the next.

`Ctrl K` finds everything and does most things. `Ctrl N` begins something new. In a field, `/` offers the commands of the agent, and `@` its files and everybody you can speak to.

Mia is a service that works and a window that shows it. If you close the window while something goes on, or lose it with your display, the work goes on, and starting Mia again brings the window back. With nothing left to do, Mia ends by itself.

```sh
mia quit          # end Mia and all it runs; it asks first if something is at work
mia quit --now    # without asking
mia service       # work without a window, even where there is no display
```

In the settings you can have Mia start when you log in, so that automations run on time.

## Your data, keys and folders

- **What Mia stores** is in `~/.mia` (`%USERPROFILE%\.mia` on Windows): one database with bots, sessions and settings, a dedicated memory database (`memory/memory.db`) for tiered searchable memory, browser data and caches, a folder for each bot with its identity and notes, and the worktrees of the workers. Copy the folder while Mia is not running, and you have a backup.
- **Agents keep their own sign-in, and Mia needs no LLM API keys of its own.** Mia never sees or asks for your agents' credentials. They run with your own configuration—including for small helper texts such as commit or pull-request drafts—and what they send to their providers is between you and them. Secrets such as device-pairing keys live in the keyring of your system and never appear in Mia's files or logs.
- **Mia itself sends nothing home**: no telemetry, no update check, and no direct calls to model providers. It talks to GitHub through `gh`, to another computer of yours only when you pair one, and to Google only if you have it download a browser.
- **Your projects**: in a repository, Mia runs workers in worktrees and branches of their own, merges verified changes into your target branch locally, and stops to ask you if uncommitted work or a conflict is in the way.
- **If Mia fails**, it leaves a report in its folder, `crash.txt`, and tells you at the next start. The report says where in Mia the mistake is and contains nothing of your work.

## Build it

Everything is built and tested in a container without a network. You need Docker and nothing else.

```sh
scripts/setup                 # once, and after docker/ or patches/ have changed
scripts/check                 # formatting, lints and all tests
scripts/box <command>         # any command in the image, e.g. cargo test -p mia-ui
scripts/box scripts/package   # the archive and the packages, in out/

# pictures of every control in both themes and every language
scripts/box cargo run -p mia-ui --example gallery -- out/gallery
# pictures of the window in every state, at four sizes
scripts/box cargo run -p mia-ui --example window -- out/window
```

### Letting an agent use Mia

`mia --debug` opens a Mia that other programs can see and use, and says so in its window. `mia mcp` is an MCP server with the tools for that, for example in Claude Code:

```sh
mia --debug --data /tmp/mia-to-debug
claude mcp add mia -- mia mcp --data /tmp/mia-to-debug
```

With `--debug` everything that runs as your user can do in Mia what you can do there, and so answer what an agent asks you. Mia refuses this to the agents it starts and does not tell them of it, but they run as your user too and could get around that. So use it with data of its own, and only while you debug. [docs/testing.md](docs/testing.md) shows how to try out a change with it.

How it is made is written down in [docs](docs): the [requirements](docs/requirements.md), the [design](docs/design.md), the [conventions](docs/conventions.md) and the [decisions](docs/adr).

## Licence

[MIT](LICENSE). The licences of everything that Mia contains come with it, in the folder `share/doc/mia`.
