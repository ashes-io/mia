供试用的早期版本。 · An early release, to try out.

![多线并发 bot、独立任务会话与分层记忆侧栏 / Multi-line concurrent bots, isolated task sessions, and tiered memory Files panel](https://raw.githubusercontent.com/ashes-io/mia/895d368353a782501a1660386e9d5fc0db614357/multi-mode-memory-344/after-multi-line-bots-1400-dark-zh-Hans.png)

<sub>由 Mia 自身绘制，内容为虚构示例。 · Drawn by Mia itself, with made-up content.</sub>

## @VERSION@ 更新内容

- **多模式隔离项目会话与多线并发 Bot（`PR #346`、`#352`、`#354`）**：项目下支持并行开启多条彼此隔离的任务会话并自动生成专属职责 bot，同一 bot 可通过五处入口（窗格菜单、侧栏右键菜单、侧栏 bot 横幅、bot 档案页与 `Ctrl+K`）发起「与 `<bot>` 新建会话」的多线并发工作；输入区（Composer）支持按会话选择工作模式并显示阵型徽章，任务（Missions）、待办项（Items）、改动视图（Changes）、内部邮件与仓库合并锁全面按会话隔离；项目空间（Project Room）在存在多条活跃会话或任务时提供「活跃线程」筛选条（支持聚焦、分屏打开与按线程发言/停止）及旁观者去重。
- **独立分层与向量化记忆系统（`PR #347`、`#353`、`#354`）**：记忆子系统独立为 `crates/memory` 与独立 SQLite WAL 数据库（`memory/memory.db`），完整建模五层作用域（全局 / 岗位角色 / 项目 / Bot / 会话）× 短期/长期 × 语义/规程/情景记忆；内置离线 384 维双语混合检索（SQLite FTS5 BM25 + 稠密余弦 RRF 融合）、5 层防污染守卫、SHA-256 去重与槽位原子覆盖，提供非阻塞每轮 `<recalled-memory>` 自动召回与 4 个 MCP 记忆工具；侧栏 `Files` 面板支持实时混合搜索、短期记忆晋升与置顶、定位跳转及跨窗格同步，`Settings` 支持管理全局与通用岗位记忆。
- **实机 GUI 打磨与非遮挡拒绝提示（`PR #355`、`#356`）**：完善记忆搜索命中短期/全局条目时的自动展开与跳转、合并并发列表刷新并保护进行中的搜索、提升纯向量中文召回门槛、去重项目空间中同一 bot 的多线旁观者条目（`PR #355`），并将拒绝提示条固定在底部非遮挡区域（`PR #356`）。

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

- **Isolated multi-mode project sessions & multi-line concurrent bots (`PR #346`, `#352`, `#354`)**: projects now launch isolated parallel task sessions with auto-spawned specialist bots and five `New session with <bot>` entry points (pane menu, column context menu, side bot banner, bot profile, and `Ctrl+K`); Composer exposes per-session work-mode selection with user-bubble formation pills; missions, items, changes, mail, and the repository merge lock are scoped per session; and Project Room adds an Active threads strip (filter, split beside, and thread-scoped Say/Stop) with spectator deduplication.
- **Dedicated tiered & vectorized memory system (`PR #347`, `#353`, `#354`)**: extracted memory into `crates/memory` backed by an isolated SQLite WAL database (`memory/memory.db`) across five scopes (Global, Role/Position, Project, Bot, and Session) × Short-term/Long-term × Semantic/Procedural/Episodic tiers, with offline 384-d bilingual hybrid FTS5 + dense cosine RRF search, 5-layer anti-poisoning guards, SHA-256 deduplication, atomic slot supersession, non-blocking per-turn `<recalled-memory>` recall, and four MCP memory tools; the `Files` panel adds live hybrid search, promotion, pinning, jump navigation, and cross-pane sync alongside Global and Role memory editors in `Settings`.
- **Live GUI polish & non-overlapping refusal notice (`PR #355`, `#356`)**: refined memory search jumps into short-term and Global views, coalesced in-flight memory list refreshes without canceling searches, tightened the vector-only CJK cosine floor, deduplicated multi-line bot spectators in Project Room (`PR #355`), and docked the refusal notice in a non-overlapping lower-edge slot (`PR #356`).

## Install

### Linux (x86-64)

You need Linux on x86-64 with Wayland or X11, glibc 2.35 or newer, a driver for Vulkan or OpenGL, git 2.38 or newer, and at least one agent, installed and signed in: Claude Code, Codex, Pi, Antigravity CLI or OpenCode. Unpack `mia-@VERSION@-linux-x86_64.tar.gz` and run `./install.sh`, or download the package for your system and install it with the commands above: `apt` on Debian and Ubuntu, `pacman` on Arch. On Arch you also need the Vulkan driver for your graphics card: `vulkan-radeon`, `vulkan-intel` or `nvidia-utils`.

To remove Mia on Linux, run `sh ~/.local/share/mia/uninstall.sh`, or `sudo apt remove mia` / `sudo pacman -R mia`. Your data stays in `~/.local/share/mia`.

### Windows (x86-64)

You need 64-bit Windows 10 or Windows 11, git 2.38 or newer, and at least one agent installed and signed in: Claude Code, Codex, Pi, Antigravity CLI or OpenCode. Download `mia-@VERSION@-windows-x86_64.zip`, unpack it to a folder of your choice, and run `mia.exe` (or add the folder to your `PATH`). Your data stays in `%LOCALAPPDATA%\mia`.

## Notes

- All automated tests ran against a mock AI service in isolated containers and Windows CI runners without a dedicated graphics card. Real accounts and real graphics hardware still see limited testing outside development.
- The Linux archive was installed, started from the menu, put through the end-to-end tests, and removed in a Debian 12 desktop container without build tools; the Windows archive passed native Windows unit/integration tests and CLI smoke verification. All release packages are built from @COMMIT@.
