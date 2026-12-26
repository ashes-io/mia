<img src="crates/service/assets/mia.svg" width="64" height="64" alt="">

# Mia

A desktop workbench in which lasting bots put your coding agents to work, and which shows you what needs your decision.

0.0.1 is the first release, to try out. Much is still being built.

English · [简体中文](README.zh-CN.md)

| Light | Dark |
| --- | --- |
| ![Waits for you, light theme](https://raw.githubusercontent.com/ashes-io/mia/pictures/readme-1225-110741/inbox-light-en.webp) | ![Waits for you, dark theme](https://raw.githubusercontent.com/ashes-io/mia/pictures/readme-1225-110741/inbox-dark-en.webp) |
| ![A bot with its work, light theme](https://raw.githubusercontent.com/ashes-io/mia/pictures/readme-1225-110741/bot-light-en.webp) | ![A bot with its work, dark theme](https://raw.githubusercontent.com/ashes-io/mia/pictures/readme-1225-110741/bot-dark-en.webp) |
| ![A session as a conversation, light theme](https://raw.githubusercontent.com/ashes-io/mia/pictures/readme-1225-110741/conversation-light-en.webp) | ![A session as a conversation, dark theme](https://raw.githubusercontent.com/ashes-io/mia/pictures/readme-1225-110741/conversation-dark-en.webp) |

## What it is

You have coding agents such as Claude Code or Codex. Mia runs them, with your sign-in and your configuration, and puts **bots** in charge of them.

A bot is a teammate that stays. It has a name, a job, notes it keeps from one conversation to the next, and an agent of your choice. You tell it what you want. It plans the work, hands each piece to a worker in a git worktree of its own, looks at what comes back, and asks you only what you alone can decide. Bots can also write to each other, and wake up on a schedule or when something happens on GitHub.

Mia is for people who already work with a coding agent in a terminal and want more than one of them at a time, without watching each.

- **What needs you comes first.** Decisions, approvals and failures from all bots are on one page.
- **Several agents side by side.** Divide the window into panes as you like. Each shows one session or a page of the browser.
- **One bot, many projects.** In each project it has notes, conversations and work of their own.
- **Two ways to see a session.** *Chat* is Mia's own view of the conversation. *Terminal* is the agent's own interface, unchanged. Bots work the same in both.
- **Your checkout stays yours.** Workers have worktrees. You review their changes, and merge them, open a pull request or drop them.
- **A real browser in the window**, which agents can use through tools and you can take over.
- **Native.** Written in Rust and drawn by the graphics card. No web view.

## What you need

- Linux on x86-64 with Wayland or X11, and glibc 2.35 or newer; tried on Debian 12, Ubuntu 22.04 and 24.04, Fedora 45 and Arch
- a graphics driver for Vulkan or OpenGL, which most desktops have; on Debian, Ubuntu and Fedora the one for Vulkan is in the package `mesa-vulkan-drivers`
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

To remove Mia again, run `sh ~/.local/share/mia/uninstall.sh`, or remove the package `mia`. Your data stays in `~/.local/share/mia`.

## Begin

1. Start Mia from the menu of your desktop, or with `mia` in a terminal. `mia <folder>` adds that folder as a project.
2. Trust the project. No agent starts in a folder before you do, because agents run hooks and servers that they find there.
3. Create a bot: a name, what it is for, and the agent it works with.
4. Tell it what you want.

`Ctrl K` finds everything and does most things.

Mia is a service that works and a window that shows it. If you close the window while something goes on, or lose it with your display, the work goes on, and starting Mia again brings the window back. With nothing left to do, Mia ends by itself.

```sh
mia quit          # end Mia and all it runs; it asks first if something is at work
mia quit --now    # without asking
mia service       # work without a window, even where there is no display
```

In the settings you can have Mia start when you log in, so that automations run on time.

## Your data, keys and folders

- **What Mia stores** is in `~/.local/share/mia` (or `$XDG_DATA_HOME/mia`): one database with bots, sessions and settings, a folder for each bot with its identity and notes, and the worktrees of the workers. Copy the folder while Mia is not running, and you have a backup.
- **Agents keep their own sign-in.** Mia never sees or asks for it. They run with your own configuration, and what they send to their providers is between you and them.
- **Keys** that you give to Mia, for the few texts it has written by a model of your choice, are in the keyring of your system, or are read from a variable or a program that you name. They are never in Mia's files or logs.
- **Mia itself sends nothing home**: no telemetry, no update check. It connects to the providers that you set up, to GitHub through `gh`, and to Google only if you have it download a browser.
- **Your projects**: in a repository, Mia adds worktrees and their branches, and changes your checkout only when you merge.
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
