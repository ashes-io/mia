供试用的早期版本。 · An early release, to try out.

![多环境管理与实时切换（设置 -> 其他电脑）/ Multi-environment management and live switching (Settings -> Other computers)](https://raw.githubusercontent.com/ashes-io/mia/6e6fb1db289ac1f4c22690620f4ba09d90f46022/multi-environment-1230/settings-environments-1400-dark-zh.webp)

<sub>由 Mia 自身绘制，内容为虚构示例。 · Drawn by Mia itself, with made-up content.</sub>

## @VERSION@ 更新内容

- **界面内远程绑定与多环境实时切换（`PR #364`、`#365`）**：支持随时在界面内绑定、重命名和移除多台远程 Mia 服务（覆盖起始页、侧栏环境切换器、`设置 -> 其他电脑` 与 `Ctrl K` 命令面板），并配套 `mia env [use|rename|remove]` 和 `mia disconnect [--all | <name>]` 命令行操作；客户端支持在同一窗口中于本机（`此电脑`）与多台已配对远程环境间实时切换（切换前自动保存窗口记忆与草稿、干净关闭旧连接且不中断本机正在运行的后台任务）；远程服务优雅关闭或连接断开时保留客户端窗口并通过「在此电脑上工作」一键切回本机而不丢失已保存配对，空闲本地服务在切回远程后立即退出；全部连接诊断与断开提示均已完成四语本地化（`en`、`zh-Hans`、`zh-Hant`、`ja`）。
- **统一默认数据与缓存目录为 `~/.mia`（`PR #363`）**：未指定 `--data` 时，所有持久化数据与缓存（`mia.db`、`memory/memory.db`、浏览器数据与缓存、会话、worktree、远程设备注册表与崩溃报告）统一存放于 `~/.mia`（Windows 上为 `%USERPROFILE%\.mia`）；该变更采用全新目录路径，不自动迁移旧目录（`~/.local/share/mia` / `%LOCALAPPDATA%\mia`），`--data` 自定义路径覆盖与卸载保留数据行为保持不变。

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

- **In-GUI remote binding & live multi-environment switching (`PR #364`, `#365`)**: bind, rename, and remove multiple remote Mia services anytime inside the GUI (Start, the side-column environment switcher, `Settings -> Other computers`, and `Ctrl K`), alongside `mia env [use|rename|remove]` and `mia disconnect [--all | <name>]` in the CLI; switch live in the same window between `This computer` and paired remotes (flushing window memory/drafts and closing old connections cleanly without interrupting busy local background work); recover from graceful remote shutdown or lost connections via `Work on this computer` without losing saved pairings while letting idle local services exit promptly; and view localized connection diagnostics across all four locales (`en`, `zh-Hans`, `zh-Hant`, `ja`).
- **Unified default data & cache directory `~/.mia` (`PR #363`)**: when `--data` is omitted, all persistent data and caches (`mia.db`, `memory/memory.db`, browser profile/downloads/caches, sessions, worktrees, remote registry, and crash reports) now live under a single root `~/.mia` (`%USERPROFILE%\.mia` on Windows); this is a clean break with no automatic migration from `~/.local/share/mia` or `%LOCALAPPDATA%\mia`, while `--data` overrides and uninstall data preservation remain unchanged.

## Install

### Linux (x86-64)

You need Linux on x86-64 with Wayland or X11, glibc 2.35 or newer, a driver for Vulkan or OpenGL, git 2.38 or newer, and at least one agent, installed and signed in: Claude Code, Codex, Pi, Antigravity CLI or OpenCode. Unpack `mia-@VERSION@-linux-x86_64.tar.gz` and run `./install.sh`, or download the package for your system and install it with the commands above: `apt` on Debian and Ubuntu, `pacman` on Arch. On Arch you also need the Vulkan driver for your graphics card: `vulkan-radeon`, `vulkan-intel` or `nvidia-utils`.

To remove Mia on Linux, run `sh ~/.local/share/mia/uninstall.sh`, or `sudo apt remove mia` / `sudo pacman -R mia`. Your data stays in `~/.mia`.

### Windows (x86-64)

You need 64-bit Windows 10 or Windows 11, git 2.38 or newer, and at least one agent installed and signed in: Claude Code, Codex, Pi, Antigravity CLI or OpenCode. Download `mia-@VERSION@-windows-x86_64.zip`, unpack it to a folder of your choice, and run `mia.exe` (or add the folder to your `PATH`). Your data stays in `%USERPROFILE%\.mia`.

## Notes

- All automated tests ran against a mock AI service in isolated containers and Windows CI runners without a dedicated graphics card. Real accounts and real graphics hardware still see limited testing outside development.
- The Linux archive was installed, started from the menu, put through the end-to-end tests, and removed in a Debian 12 desktop container without build tools; the Windows archive passed native Windows unit/integration tests and CLI smoke verification. All release packages are built from @COMMIT@.
