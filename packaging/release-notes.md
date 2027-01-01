供试用的早期版本。 · An early release, to try out.

![在开始页选择 agent、模型和权限 / Choosing the agent, its model and what it may do on Start](https://raw.githubusercontent.com/ashes-io/mia/9fb617a5e30cbe726987428e57067d90a3ee5449/easier-to-use/start/agent.webp)

<sub>由 Mia 自身绘制，内容为虚构示例。 · Drawn by Mia itself, with made-up content.</sub>

## @VERSION@ 更新内容

这一版的重点是更顺手：第一个任务少走弯路，输入方式和各家 CLI 一致，团队遇到问题时自己接着做。

**输入框的写法与 agent 自己的 CLI 一致**（`PR #394`、`PR #406`）

- `/` 列出 agent 的命令，`$` 列出 Codex 的技能，`@` 列出文件、子代理和可以对话的对象。`/compact`、`/review` 等内置命令真正执行，不再当作普通文字发给模型。
- `!` 让 shell 执行后面的内容，输出直接显示在对话里。只有你在会话输入框里写下的 `!` 才会执行。
- 聊天里没有的命令会明确提示，不占用模型的一次回合。

**开始一个任务**（`PR #383`、`PR #392`、`PR #393`）

- 在“开始”页就能添加项目、选择 agent、模型和权限；没有安装 agent 时会告诉你怎么安装。
- 读取你信任的项目不再询问；在自己副本里工作的成员可以直接改文件，执行命令仍会询问。
- 有新结果的会话带蓝点，可以重命名。`Ctrl N` 新建会话，`Ctrl J` 跳到下一件等你处理的事。

**改动与审阅**（`PR #395`、`PR #396`、`PR #398`）

- 直接在项目文件夹里工作的会话，也能逐行查看未提交的改动并留下评论。
- `.worktreeinclude` 里列出的忽略文件（例如 `.env`）会带到成员的副本中。

**多个 agent 协作**（`PR #377`、`PR #391`、`PR #401`–`PR #405`）

- 有工作在身的成员回合失败后会自动重试三次；某个 agent 一直失败时，由团队里的下一个接手。
- 任务成员可以不经询问做什么，只需说一次，对之后加入的成员也有效。
- 工作流里能看清谁在做什么；等你确认的任务卡片一直在视线内。
- 内置角色模板增加到 18 个，除技术负责人外都可以单独停用。
- 提问的答案用 `Alt 1`、`Alt 2` 直接选择，键盘焦点在哪里都可以。

**自动化**（`PR #399`、`PR #400`）

- 不需要先有 bot 就能设置自动化；等你批准时，它会说明在等什么。

## 安装

### Linux（x86-64）

需要 x86-64 的 Linux（Wayland 或 X11）、glibc 2.35 或更新、Vulkan 或 OpenGL 驱动、git 2.38 或更新，以及至少一个已安装并登录的 agent：Claude Code、Codex、Pi、Antigravity CLI 或 OpenCode。

```sh
tar xf mia-@VERSION@-linux-x86_64.tar.gz
cd mia-@VERSION@-linux-x86_64
./install.sh
```

也可以下载安装包，在下载目录运行：

```sh
sudo apt install ./mia_@VERSION@_amd64.deb              # Debian、Ubuntu
sudo pacman -U mia-@VERSION@-1-x86_64.pkg.tar.zst       # Arch
```

Arch 上还需要适合你显卡的 Vulkan 驱动：`vulkan-radeon`、`vulkan-intel` 或 `nvidia-utils`。

卸载：`sh ~/.local/share/mia/uninstall.sh`，或 `sudo apt remove mia`、`sudo pacman -R mia`。你的数据会保留在 `~/.mia`。

### Windows（x86-64）

需要 64 位 Windows 10 或 Windows 11、git 2.38 或更新，以及至少一个已安装并登录的 agent（Claude Code、Codex、Pi、Antigravity CLI 或 OpenCode）。

下载 `mia-@VERSION@-windows-x86_64.zip`，解压到任意目录后运行其中的 `mia.exe`（或在终端中将解压目录加入 `PATH`）。你的数据会保留在 `%USERPROFILE%\.mia`。

## 说明

- 所有自动化测试都使用模拟的 AI 服务，在无显卡的隔离容器及 Windows CI 环境中运行；真实账号和真实硬件上的长期运行仍在持续试用中。
- Linux 压缩包已在无编译工具的 Debian 12 桌面容器中完成安装、从菜单启动、运行端到端用例与卸载验证；Windows 压缩包已在 Windows x86-64 环境中通过原生单元/集成测试与 CLI 启动自检。全部发行包均构建自 @COMMIT@。

## What's new in @VERSION@

This version is about being easier to use: fewer detours in the first task, a field that works like each agent's own CLI, and teams that go on by themselves when something fails.

**You write to an agent as in its own CLI** (`PR #394`, `PR #406`)

- `/` offers the commands of the agent, `$` the skills of Codex, and `@` files, subagents and everybody you can speak to. Built-in commands such as `/compact` and `/review` are carried out and no longer go to the model as plain text.
- `!` has the shell run the rest, and what it prints stands in the conversation. Only an exclamation mark that you write in the field of a session is run.
- A command that does not exist in the chat gets a line that says so, and costs no turn of the model.

**Beginning a task** (`PR #383`, `PR #392`, `PR #393`)

- On Start you add a project and choose the agent, its model and what it may do. Without any agent, Start tells how to install one.
- Reading a project that you trust no longer asks. Members who work in a copy of their own change files there freely; commands still ask.
- Sessions with news have a blue dot, and can be renamed. `Ctrl N` begins a session, `Ctrl J` leads to the next thing that waits for you.

**Changes and review** (`PR #395`, `PR #396`, `PR #398`)

- A session that works right in the project's folder shows what is not committed there, line by line, and takes your comments.
- Ignored files that `.worktreeinclude` names, such as `.env`, come along into the copies of the members.

**Agents working together** (`PR #377`, `PR #391`, `PR #401`–`PR #405`)

- Whoever has a job tries again up to three times after a failed turn, and the next in the team takes over from an agent that keeps failing.
- What the members of a mission may do without asking is said once, and goes for those that come later too.
- A workflow shows who does what, and the card of a mission that waits for you stays in sight.
- There are 18 built-in role templates, and each but the tech lead can be switched off.
- `Alt 1`, `Alt 2` … answer a question from wherever the keyboard is.

**Automations** (`PR #399`, `PR #400`)

- An automation can be set up without a bot, and says what it waits for when it needs your approval.

## Install

### Linux (x86-64)

You need Linux on x86-64 with Wayland or X11, glibc 2.35 or newer, a driver for Vulkan or OpenGL, git 2.38 or newer, and at least one agent, installed and signed in: Claude Code, Codex, Pi, Antigravity CLI or OpenCode. Unpack `mia-@VERSION@-linux-x86_64.tar.gz` and run `./install.sh`, or download the package for your system and install it with the commands above: `apt` on Debian and Ubuntu, `pacman` on Arch. On Arch you also need the Vulkan driver for your graphics card: `vulkan-radeon`, `vulkan-intel` or `nvidia-utils`.

To remove Mia on Linux, run `sh ~/.local/share/mia/uninstall.sh`, or `sudo apt remove mia` / `sudo pacman -R mia`. Your data stays in `~/.mia`.

### Windows (x86-64)

You need 64-bit Windows 10 or Windows 11, git 2.38 or newer, and at least one agent installed and signed in: Claude Code, Codex, Pi, Antigravity CLI or OpenCode. Download `mia-@VERSION@-windows-x86_64.zip`, unpack it to a folder of your choice, and run `mia.exe` (or add the folder to your `PATH`). Your data stays in `%USERPROFILE%\.mia`.

## Notes

- All automated tests ran against a mock AI service in isolated containers and Windows CI runners without a dedicated graphics card. Real accounts and real graphics hardware still see limited testing outside development.
- The Linux archive was installed, started from the menu, put through the end-to-end tests, and removed in a Debian 12 desktop container without build tools; the Windows archive passed native Windows unit/integration tests and CLI smoke verification. All release packages are built from @COMMIT@.
