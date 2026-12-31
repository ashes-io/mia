<img src="crates/service/assets/mia.svg" width="64" height="64" alt="">

# Mia

桌面上的编程agent工作台：由常驻的bot调度你的agent，需要你决定的事集中呈现。

0.0.9是供试用的早期版本。

[English](README.md) · 简体中文

| 浅色 | 深色 |
| --- | --- |
| ![等你处理的事项（浅色）](https://raw.githubusercontent.com/ashes-io/mia/pictures/readme-1225-110741/inbox-light-zh.webp) | ![等你处理的事项（深色）](https://raw.githubusercontent.com/ashes-io/mia/pictures/readme-1225-110741/inbox-dark-zh.webp) |
| ![一个bot和它的工作（浅色）](https://raw.githubusercontent.com/ashes-io/mia/pictures/readme-1225-110741/bot-light-zh.webp) | ![一个bot和它的工作（深色）](https://raw.githubusercontent.com/ashes-io/mia/pictures/readme-1225-110741/bot-dark-zh.webp) |
| ![对话形式的会话（浅色）](https://raw.githubusercontent.com/ashes-io/mia/pictures/readme-1225-110741/conversation-light-zh.webp) | ![对话形式的会话（深色）](https://raw.githubusercontent.com/ashes-io/mia/pictures/readme-1225-110741/conversation-dark-zh.webp) |

## 简介

你已经在使用Claude Code、Codex这样的编程agent。Mia沿用你的登录和配置来运行它们，并由**bot**负责调度。

每个受信任的项目都有一个群聊式的项目空间，并可并行运行多个彼此隔离的任务会话。你在其中说明目标，按需选择协作方式（直接对话、统筹、蜂群、攻坚或工作流），Mia即会开启独立的任务会话，并根据内置的14种专业模板（或你在设置中添加的自定义模板）自动生成相应职责的bot。每个bot有名字、职位、肖像和分级共享记忆，支持同时承接多条独立会话线；它们在各自独立的git worktree中规划、实现和审查，验证通过后自动合并到本地目标分支，只有发生冲突或必须由你决定的事才会交给你。bot之间可以互发消息，也可以按时间表启动，或在GitHub上有事件时启动。

Mia适合已经在终端里使用编程agent、希望同时使用多个、又不想逐一盯着的人。

- **需要你的事优先。** 所有bot的决定、批准和失败集中在一页。
- **多个agent并排工作。** 窗口可以任意分成多个窗格，每个窗格显示一个会话或浏览器中的一页。
- **多模式隔离会话与多线并发bot。** 同一项目下可并行运行多条不同协作方式的任务会话，同一bot也可同时推进多条独立会话线；项目空间提供活跃线程筛选条，后台沟通过程默认折叠，可随时展开旁观。
- **独立分层与向量化记忆系统。** 事实、规程与短期工作记忆存储在独立的本地数据库（`memory/memory.db`）中，涵盖全局、岗位、项目、bot与会话五层作用域，内置离线双语混合检索（FTS5与稠密向量融合）、防污染守卫与非阻塞自动召回。
- **一窗多环境与界面内远程绑定。** 在起始页、侧栏环境切换器或设置中随时绑定多台远程Mia服务，并在本机与已配对的远程环境间原窗实时切换，同时不中断本地正在进行的后台工作。
- **会话有两种视图。** *Chat*是Mia的对话视图，*Terminal*是agent自己的界面，原样呈现。两种模式下bot的工作方式相同。
- **独立worktree与自动本地合并。** worker在各自的worktree中工作，验证通过的改动会自动合并到本地目标分支；仅在遇到冲突或未提交改动时询问你。被Git忽略但工作需要的文件（如`.env`），写进`.worktreeinclude`即可一并带上，写法与`.gitignore`相同。
- **内置真实的浏览器。** agent通过工具使用它，你随时可以接管。
- **原生界面。** 以Rust编写，由显卡绘制，不使用WebView。

## 系统要求

- x86-64的Linux（Wayland或X11桌面，glibc 2.35或更新；已在Debian 12、Ubuntu 22.04和24.04、Fedora 45、Arch上试用），或x86-64的Windows 10 / 11
- Linux上支持Vulkan或OpenGL的显卡驱动（多数桌面已经具备；在Debian、Ubuntu和Fedora上，Vulkan驱动在`mesa-vulkan-drivers`包中），Windows上使用系统自带的Direct3D 11
- git 2.38或更新；Ubuntu 22.04自带的版本较旧
- 至少一个已安装并登录的agent：

| Agent | 最低版本 | Chat | Terminal |
| --- | --- | --- | --- |
| [Claude Code](https://code.claude.com/docs) | 2.1.357 | 支持 | 支持 |
| [Codex](https://github.com/openai/codex) | 0.180.0 | 支持 | 支持 |
| [Pi](https://pi.dev) | 1.11.0 | 支持 | 支持 |
| [Antigravity CLI](https://antigravity.google/cli) | 1.6.3 | 支持 | 支持 |
| [OpenCode](https://opencode.ai) | 2.6.7 | 支持 | 支持 |

其他agent可以在设置中添加：支持[Agent Client Protocol](https://agentclientprotocol.com)的程序，或任何在终端中运行的程序。

部分功能还会用到[`gh`](https://cli.github.com)（pull request和GitHub事件）、Chrome或Chromium（浏览器，也可以由Mia下载），以及一款中文字体。

## 安装

从[releases](https://github.com/ashes-io/mia/releases)下载压缩包，解压后运行其中的脚本：

```sh
tar xf mia-*-linux-x86_64.tar.gz
cd mia-*-linux-x86_64
./install.sh                    # 仅为自己安装，位于 ~/.local
sudo ./install.sh /usr/local    # 为所有用户安装
```

也可以使用安装包：

```sh
sudo apt install ./mia_*_amd64.deb           # Debian、Ubuntu
sudo pacman -U mia-*-x86_64.pkg.tar.zst      # Arch
```

卸载时运行`sh ~/.local/share/mia/uninstall.sh`，或移除软件包`mia`。你的数据会保留在`~/.mia`。

在Windows上，从releases下载`mia-*-windows-x86_64.zip`，解压后运行其中的`mia.exe`。你的数据会保留在`%USERPROFILE%\.mia`。

## 开始使用

1. 从桌面菜单启动Mia，或在终端运行`mia`。`mia <文件夹>`会把该文件夹添加为项目。
2. 信任这个项目。agent会运行文件夹中自带的hook和服务，因此在你信任之前不会在其中启动。
3. 在起始页写下要做的事。输入框下方可以选择项目、协作方式、哪些操作无需询问，以及agent和模型；保持默认即可开始。Mia会找到或自动生成所需的bot。只想和一个agent直接对话时，点击**直连会话…**。
4. 去做别的事。珊瑚色标记表示有人在等你，蓝点表示有结果还没看，`Ctrl J`依次带你过去。

`Ctrl K`可以找到所有内容，也能完成大部分操作。`Ctrl N`开始新的工作。在输入框中，`/`列出agent的命令，`@`列出文件和可以对话的对象。

Mia由后台服务和窗口组成：服务负责工作，窗口负责显示。工作进行中关闭窗口或断开显示，工作不会中断；再次启动Mia，窗口即会恢复。没有工作时，Mia自动退出。

```sh
mia quit          # 退出Mia，并结束它运行的一切；有工作进行时先询问
mia quit --now    # 不询问，直接退出
mia service       # 不打开窗口，在没有显示器的环境中也能工作
```

可以在设置中让Mia随登录启动，使自动化按时运行。

## 数据、密钥和文件夹

- **Mia保存的内容**位于`~/.mia`（Windows上为`%USERPROFILE%\.mia`）：主数据库保存bot、会话和设置，独立记忆库（`memory/memory.db`）保存分层可检索记忆，以及浏览器数据与缓存、每个bot保存身份和笔记的文件夹和worker的worktree。在Mia未运行时复制这个文件夹，即为一份备份。
- **agent使用自己的登录，Mia不需要单独配置模型API密钥。** Mia不会读取、也不会询问agent的凭据；它们（包括提交说明、pull request描述等简短辅助文本）都直接按你已有的agent配置运行，发送给服务商的内容只涉及你和服务商。设备配对密钥等机密保存在系统的钥匙串中，不会出现在Mia的文件或日志里。
- **Mia自身不向外发送任何内容**：没有遥测，不检查更新，也不直接调用模型服务商。它仅通过`gh`连接GitHub，仅在你配对设备时连接你的另一台电脑，仅在你要求下载浏览器时连接Google。
- **你的项目**：Mia在仓库中为worker建立独立的worktree和分支，验证通过后自动合并到本地目标分支；如遇冲突或未提交的改动，会停下来由你决定。
- **如果Mia出错**，它会在自己的文件夹中留下报告`crash.txt`，并在下次启动时告知你。报告说明错误在Mia中的位置，不包含你的工作内容。

## 构建

构建和测试都在没有网络的容器中进行，只需要Docker。

```sh
scripts/setup                 # 首次，以及docker/或patches/有变化之后
scripts/check                 # 格式、lint和所有测试
scripts/box <命令>            # 在镜像中运行任意命令，例如 cargo test -p mia-ui
scripts/box scripts/package   # 压缩包和安装包，输出到 out/

# 所有控件的图片，两种主题、两种语言
scripts/box cargo run -p mia-ui --example gallery -- out/gallery
# 窗口各种状态的图片，四种尺寸
scripts/box cargo run -p mia-ui --example window -- out/window
```

### 让agent操作Mia

以`mia --debug`启动时，其他程序可以查看和操作它的窗口，窗口中会标明这一点。`mia mcp`是提供这些工具的MCP服务器，例如在Claude Code中：

```sh
mia --debug --data /tmp/mia-to-debug
claude mcp add mia -- mia mcp --data /tmp/mia-to-debug
```

使用`--debug`后，以你的用户身份运行的任何程序都能在Mia中执行你能执行的操作，包括代你回答agent的问题。Mia会拒绝由它启动的agent，也不会告诉它们这一功能，但它们同样以你的用户身份运行，有办法绕过。因此请为它指定单独的数据文件夹，并且只在调试时使用。如何用它验证一处改动，见[docs/testing.md](docs/testing.md)。

设计与取舍记录在[docs](docs)中：[需求](docs/requirements.md)、[设计](docs/design.md)、[约定](docs/conventions.md)和[决策](docs/adr)。

## 许可证

[MIT](LICENSE)。Mia包含的所有内容的许可证随程序提供，位于`share/doc/mia`文件夹。
