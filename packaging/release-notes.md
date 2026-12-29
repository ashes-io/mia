供试用的早期版本。 · An early release, to try out.

![项目群聊旁观时间线与改动侧栏 / Project Room spectator timeline and Changes Side panel](https://raw.githubusercontent.com/ashes-io/mia/pictures/deepen-room-desk-328/room-1400-dark-zh-Hans.png)

<sub>由 Mia 自身绘制，内容为虚构示例。 · Drawn by Mia itself, with made-up content.</sub>

## @VERSION@ 更新内容

- **原生 Windows x86-64 支持与 GitHub Actions 多平台发布流水线（`#335`）**：Mia 现已支持 64 位 Windows（`x86_64-pc-windows-msvc`），具备原生 GPUI Direct3D 11 渲染窗口、基于 Win32 ConPTY 的嵌入式终端、Windows 凭据管理器（Credential Manager）密钥存储、认证本地回环 IPC、Chromium CDP 浏览器桥接与登录自启；推送 `v*` 标签时由 GitHub Actions 并行构建并自动发布 Linux 便携包（`.tar.gz`）、Debian/Ubuntu 安装包（`.deb`）、Arch Linux 安装包（`.pkg.tar.zst`）、Windows 64 位压缩包（`.zip`）与 `SHA256SUMS`。
- **项目点击直达预选「起始页」与项目会话归档 / 删除（`PR #321`）**：点击左侧项目或项目行内新建会话按钮会直接打开已预选该项目的起始页（`Start`）；项目下的会话支持归档、取消归档（收纳于默认折叠的 `已归档 (N)` 分组，保留完整对话记录并移出活跃列表、群聊流与 `@` 提及）以及永久删除。
- **核心工作台与界面架构深化（`PR #329`–`#334`）**：深化 `Workbench` 项目会话、`TemplateSettings` 职责编配与自动生成 `Bot` 回收，移除遗留直连 `Provider` 栈，统一 `Agents` 模型目录规范化与自定义网关上下文窗口回退，共享 `Workflow` 脚本类型与进程内 JSON Schema 兼容转换，并将 `ProjectRoom` 纯内存投影与 `Desk`（`PlaceState`、`SideCustody`）状态边界独立成型。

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

卸载：`sh ~/.local/share/mia/uninstall.sh`，或 `sudo apt remove mia`、`sudo pacman -R mia`。你的数据会保留在 `~/.local/share/mia`。

### Windows（x86-64）

需要 64 位 Windows 10 或 Windows 11、git 2.38 或更新，以及至少一个已安装并登录的 agent（Claude Code、Codex、Pi、Antigravity CLI 或 OpenCode）。

下载 `mia-@VERSION@-windows-x86_64.zip`，解压到任意目录后运行其中的 `mia.exe`（或在终端中将解压目录加入 `PATH`）。你的数据会保留在 `%LOCALAPPDATA%\mia`。

## 说明

- 所有自动化测试都使用模拟的 AI 服务，在无显卡的隔离容器及 Windows CI 环境中运行；真实账号和真实硬件上的长期运行仍在持续试用中。
- Linux 压缩包已在无编译工具的 Debian 12 桌面容器中完成安装、从菜单启动、运行端到端用例与卸载验证；Windows 压缩包已在 Windows x86-64 环境中通过原生单元/集成测试与 CLI 启动自检。全部发行包均构建自 @COMMIT@。

## What's new in @VERSION@

- **Native Windows x86-64 support and GitHub Actions multi-platform release pipeline (`#335`)**: Mia now runs natively on 64-bit Windows (`x86_64-pc-windows-msvc`) with Direct3D 11 GPUI rendering, Win32 ConPTY embedded terminals, Windows Credential Manager secret storage, authenticated loopback local IPC, Chromium CDP browser bridging, and Startup login autostart. Pushing `v*` tags builds and publishes the Linux self-installing archive (`.tar.gz`), Debian/Ubuntu package (`.deb`), Arch Linux package (`.pkg.tar.zst`), Windows 64-bit archive (`.zip`), and `SHA256SUMS` automatically on GitHub Actions.
- **Preselected Start page on project click and project session archive / delete (`PR #321`)**: clicking a trusted project or its inline new-session button in the Side column opens `Start` preselected to that project, and project sessions can now be archived into a collapsed `Archived (N)` group (keeping their transcript while leaving active lists, Room feeds, `@`-mentions, and Presence), unarchived, or permanently deleted.
- **Post-`0.0.5` architecture deepening (`PR #329`–`#334`)**: deepened `Workbench` project sessions, `TemplateSettings` duty staffing, and automatic `Bot` reclamation; retired the vestigial direct-`Provider` stack; unified `Agents` model catalog normalization and gateway context-window fallback; shared `Workflow` script types and in-process JSON Schema coercion; and extracted pure in-process `ProjectRoom` projection alongside `Desk` `PlaceState` and `SideCustody` seams.

## Install

### Linux (x86-64)

You need Linux on x86-64 with Wayland or X11, glibc 2.35 or newer, a driver for Vulkan or OpenGL, git 2.38 or newer, and at least one agent, installed and signed in: Claude Code, Codex, Pi, Antigravity CLI or OpenCode. Unpack `mia-@VERSION@-linux-x86_64.tar.gz` and run `./install.sh`, or download the package for your system and install it with the commands above: `apt` on Debian and Ubuntu, `pacman` on Arch. On Arch you also need the Vulkan driver for your graphics card: `vulkan-radeon`, `vulkan-intel` or `nvidia-utils`.

To remove Mia on Linux, run `sh ~/.local/share/mia/uninstall.sh`, or `sudo apt remove mia` / `sudo pacman -R mia`. Your data stays in `~/.local/share/mia`.

### Windows (x86-64)

You need 64-bit Windows 10 or Windows 11, git 2.38 or newer, and at least one agent installed and signed in: Claude Code, Codex, Pi, Antigravity CLI or OpenCode. Download `mia-@VERSION@-windows-x86_64.zip`, unpack it to a folder of your choice, and run `mia.exe` (or add the folder to your `PATH`). Your data stays in `%LOCALAPPDATA%\mia`.

## Notes

- All automated tests ran against a mock AI service in isolated containers and Windows CI runners without a dedicated graphics card. Real accounts and real graphics hardware still see limited testing outside development.
- The Linux archive was installed, started from the menu, put through the end-to-end tests, and removed in a Debian 12 desktop container without build tools; the Windows archive passed native Windows unit/integration tests and CLI smoke verification. All release packages are built from @COMMIT@.
