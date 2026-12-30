供试用的早期版本。 · An early release, to try out.

![多环境管理与实时切换（设置 -> 其他电脑）/ Multi-environment management and live switching (Settings -> Other computers)](https://raw.githubusercontent.com/ashes-io/mia/6e6fb1db289ac1f4c22690620f4ba09d90f46022/multi-environment-1230/settings-environments-1400-dark-zh.webp)

<sub>由 Mia 自身绘制，内容为虚构示例。 · Drawn by Mia itself, with made-up content.</sub>

## @VERSION@ 更新内容

- **修复 Windows 启动死锁并补充无终端错误弹窗（`PR #368`）**：修复 Windows 上启动后台服务 `mia serve` 时因标准输出/错误管道句柄继承导致 `mia.exe` 长时间阻塞、无法打开主窗口以及管道调用（如 `mia devices on`）挂起的问题——在拉起后台服务前清除标准句柄的 `HANDLE_FLAG_INHERIT` 标志并直接拉起分离式服务进程，补充原生 Windows `service_start` 回归测试；同时在脱离终端（无 stderr 句柄，如资源管理器双击启动）遇到致命启动错误时弹出 Win32 `MessageBoxW` 错误提示对话框，避免静默退出。
- **修复 Windows 标题栏拖拽区吞掉顶部控件与窗口按钮点击（`PR #369`）**：修复 Windows 标题栏 `WindowControlArea::Drag`（`HTCAPTION`）拦截并吞掉所有可拖拽顶部栏控件（设置页 `←` 返回、侧栏折叠、环境切换器、窗格与侧边面板按钮及标签页等）与窗口控制按钮（最小化 `—` / 最大化 `□` / 关闭 `×`）点击事件的问题，同时保留空白标题栏的原生拖拽与双击最大化；并修复在全新的空白远程工作台进入设置页或其他非起始页后无法通过返回按钮或 `Esc` 离开页面的问题。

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

- **Windows launch deadlock fix & fatal startup error dialog (`PR #368`)**: fixed a Windows startup deadlock where spawning detached `mia serve` inherited stdout/stderr pipe handles—causing `mia.exe` to hang without opening a window and piped invocations (such as `mia devices on`) to block indefinitely—by launching the detached service directly and clearing `HANDLE_FLAG_INHERIT` on std handles before spawning, backed by native Windows `service_start` regression tests; also added a Win32 `MessageBoxW` error dialog for fatal startup failures when launched outside a terminal (no stderr handle attached) instead of exiting silently.
- **Windows titlebar & window button click fix + empty-remote Settings Back/`Esc` fix (`PR #369`)**: stopped Windows titlebar `WindowControlArea::Drag` (`HTCAPTION`) hit-testing from swallowing clicks on all draggable header controls (Settings `←` Back, sidebar fold, environment switcher, pane/side-panel controls, and tabs) and all window buttons (`—` / `□` / `×`), while keeping empty titlebar drag and double-click maximize intact; also fixed navigation guards so users can leave Settings and other non-Start pages via Back or `Esc` on fresh/empty remote workbenches.

## Install

### Linux (x86-64)

You need Linux on x86-64 with Wayland or X11, glibc 2.35 or newer, a driver for Vulkan or OpenGL, git 2.38 or newer, and at least one agent, installed and signed in: Claude Code, Codex, Pi, Antigravity CLI or OpenCode. Unpack `mia-@VERSION@-linux-x86_64.tar.gz` and run `./install.sh`, or download the package for your system and install it with the commands above: `apt` on Debian and Ubuntu, `pacman` on Arch. On Arch you also need the Vulkan driver for your graphics card: `vulkan-radeon`, `vulkan-intel` or `nvidia-utils`.

To remove Mia on Linux, run `sh ~/.local/share/mia/uninstall.sh`, or `sudo apt remove mia` / `sudo pacman -R mia`. Your data stays in `~/.mia`.

### Windows (x86-64)

You need 64-bit Windows 10 or Windows 11, git 2.38 or newer, and at least one agent installed and signed in: Claude Code, Codex, Pi, Antigravity CLI or OpenCode. Download `mia-@VERSION@-windows-x86_64.zip`, unpack it to a folder of your choice, and run `mia.exe` (or add the folder to your `PATH`). Your data stays in `%USERPROFILE%\.mia`.

## Notes

- All automated tests ran against a mock AI service in isolated containers and Windows CI runners without a dedicated graphics card. Real accounts and real graphics hardware still see limited testing outside development.
- The Linux archive was installed, started from the menu, put through the end-to-end tests, and removed in a Debian 12 desktop container without build tools; the Windows archive passed native Windows unit/integration tests and CLI smoke verification. All release packages are built from @COMMIT@.
