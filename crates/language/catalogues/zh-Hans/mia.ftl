cannot-open-window = 无法打开Mia的窗口
no-desktop = 未找到桌面环境，Mia需要Wayland或X11。
closed-desktop = 无法连接桌面：{ $reason }
no-graphics = 没有可用的图形驱动。请安装显卡的Vulkan驱动，然后重新启动Mia。Debian、Ubuntu和Fedora上的包名是mesa-vulkan-drivers，NVIDIA官方驱动已包含。（{ $reason }）
quitting-cuts-off = 仍有工作进行中，运行mia quit --now可中断工作并退出。
not-debugged = Mia已在运行，但未启用--debug。请先运行mia quit退出。
opens-later = Mia稍后打开
older-mia-works = 更新前的Mia仍在工作，完成后新版会自动打开。运行mia quit --now可立即结束。

mia-crashed = Mia上次运行时发生内部错误，错误报告不含你的工作内容。
open-the-report = 打开报告
silent-shell = { $shell }未能执行完配置文件，Mia可能找不到你的agent和密钥。请修复配置文件，或从终端启动Mia。
service-returns = 后台服务已停止，正在重新启动
service-stops-again = 后台服务再次停止
service-lost = 后台服务无法启动：{ $reason }
service-is-back = 后台服务已恢复，中断的工作可以继续

usage =
    用法： mia [OPTIONS] [FOLDER]    打开窗口，把这个文件夹作为项目
           mia [OPTIONS] quit        结束Mia，有工作进行时先询问
           mia [OPTIONS] quit --now  结束Mia，中断正在进行的工作
           mia [OPTIONS] service     不开窗口运行，直到没有事情可做
           mia [OPTIONS] devices     查看或更改其他电脑的访问（on、off、pair、turn-away）
           mia [OPTIONS] connect CODE [--name NAME]
                                     与另一台电脑上的Mia配对
           mia [OPTIONS] disconnect [--all | NAME]
                                     移除已配对的电脑，改在本机工作
           mia [OPTIONS] env [use|rename|remove]
                                     查看或切换本机与已配对的远程环境
           mia [OPTIONS] mcp         供MCP客户端查看和操作以--debug运行的Mia
           mia --version

    选项：
           --data DATA               所有数据都放在这个文件夹，与其他Mia互不相干
           --debug                   允许你的任何程序通过`mia mcp`查看和操作窗口，
                                     如同你本人。Mia不会把这件事告诉它的agent，也会拒绝
                                     它们，但它们以你的身份运行：使用--debug时，只交给
                                     它们你放心让它们自己做的工作

    供agent和Mia自己使用：
           mia mcp                   向启动它的agent提供Mia的工具
           mia hook [--wait] EVENT   把agent的hook转交给Mia，或者等待消息
           mia keep PROGRAM ...      变成这个程序，但在Mia结束时一起结束
           mia ask SHELL             变成这个shell，让它说出自己的环境
           mia tell                  说出环境
           mia workflow              执行工作流的脚本，直到需要agent
           mia start                 启动服务，可以连接后返回
           mia serve [SHELL]         在现有的环境里作为服务运行
           mia window CALL           为这次调用打开一个窗口
no-home-folder = 没有主目录，无处存放数据
mia-has-just-ended = Mia刚刚结束
