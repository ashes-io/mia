供试用的早期版本。 · An early release, to try out.

![在设置的 agent 列表中用开关屏蔽 agent / Blocking an agent with its switch in the settings](https://raw.githubusercontent.com/ashes-io/mia/c1d9e0c950719a288ab42990e8f31b73276b8829/block-an-agent-0101/settings-blocked-agents-light-en.png)

<sub>由 Mia 自身绘制，内容为虚构示例。 · Drawn by Mia itself, with made-up content.</sub>

## @VERSION@ 更新内容

**屏蔽不想用的 agent**（`PR #421`）

- 在“设置 → Agent”列表里，每个 agent 都有一个开关。关闭后，Mia 不会启动它，不会自己选它，也不会在任何地方提供它。
- 正在进行的回合会做完。设定用它的 bot 由你的默认 agent 接手新工作，权限不会变大。
- 已有的会话仍可查看，旁边就能解除屏蔽。你的其他设置都不改动，重新打开开关就全部恢复。

**Mia 以自己的名字运行 agent**（`PR #415`）

- 在聊天中，Claude Code、Codex 和 OpenCode 会如实告诉服务商，驱动它们的程序是 Mia。此前 Mia 让 Codex 自称 Codex。
- **升级时请注意**：如果你的网关只接受 Codex 自己的名称，升级后它会拒绝请求。请在“设置 → Agent → Codex → 环境变量”中，将 `CODEX_INTERNAL_ORIGINATOR_OVERRIDE` 设为 `codex_cli_rs`。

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

**Block an agent that you do not want** (`PR #421`)

- Every agent has a switch in the settings, under **Agents**. Switched off, Mia starts it for nothing, never chooses it by itself and offers it nowhere.
- A turn that is under way is finished. A bot that is set to the agent begins new work with your usual one, and may do no more than it was allowed.
- Conversations with it can still be read, and unblock it right there. Nothing else that you have set up is changed, so switching it on again brings all of it back.

**Mia runs agents under its own name** (`PR #415`)

- In a chat, Claude Code, Codex and OpenCode tell their provider truthfully that Mia is the program that drives them. Until now Mia had Codex introduce itself as Codex.
- **When you upgrade**: a gateway that accepts Codex only under its own name will refuse it from now on. Set the variable `CODEX_INTERNAL_ORIGINATOR_OVERRIDE` to `codex_cli_rs` in the settings, under **Agents**, **Codex**, **Environment**.

## Install

### Linux (x86-64)

You need Linux on x86-64 with Wayland or X11, glibc 2.35 or newer, a driver for Vulkan or OpenGL, git 2.38 or newer, and at least one agent, installed and signed in: Claude Code, Codex, Pi, Antigravity CLI or OpenCode. Unpack `mia-@VERSION@-linux-x86_64.tar.gz` and run `./install.sh`, or download the package for your system and install it with the commands above: `apt` on Debian and Ubuntu, `pacman` on Arch. On Arch you also need the Vulkan driver for your graphics card: `vulkan-radeon`, `vulkan-intel` or `nvidia-utils`.

To remove Mia on Linux, run `sh ~/.local/share/mia/uninstall.sh`, or `sudo apt remove mia` / `sudo pacman -R mia`. Your data stays in `~/.mia`.

### Windows (x86-64)

You need 64-bit Windows 10 or Windows 11, git 2.38 or newer, and at least one agent installed and signed in: Claude Code, Codex, Pi, Antigravity CLI or OpenCode. Download `mia-@VERSION@-windows-x86_64.zip`, unpack it to a folder of your choice, and run `mia.exe` (or add the folder to your `PATH`). Your data stays in `%USERPROFILE%\.mia`.

## Notes

- All automated tests ran against a mock AI service in isolated containers and Windows CI runners without a dedicated graphics card. Real accounts and real graphics hardware still see limited testing outside development.
- The Linux archive was installed, started from the menu, put through the end-to-end tests, and removed in a Debian 12 desktop container without build tools; the Windows archive passed native Windows unit/integration tests and CLI smoke verification. All release packages are built from @COMMIT@.
