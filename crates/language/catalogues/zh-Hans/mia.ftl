cannot-open-window = mia打不开窗口
no-desktop = 这里没有桌面。mia需要Wayland或X11桌面。
closed-desktop = 连不上桌面：{ $reason }
no-graphics = 没有可用的图形驱动。请安装显卡的Vulkan驱动，再启动mia。Debian、Ubuntu和Fedora上的包名是mesa-vulkan-drivers，NVIDIA的官方驱动自带。（{ $reason }）
quitting-cuts-off = 还有工作没做完。运行mia quit --now会中断它并退出mia。
not-debugged = mia已经在运行，但启动时没有加--debug。请先运行mia quit退出它。
opens-later = mia稍后打开
older-mia-works = 更新前的mia还在工作，做完后新版会自动打开。想马上结束它，可以运行mia quit --now。

mia-crashed = mia上次运行时自己出了错。错误报告里没有你的工作内容。
open-the-report = 打开报告
silent-shell = { $shell }没能执行完自己的配置文件，mia可能找不到你的agent和密钥。请修好配置文件，或者在终端里启动mia。
service-returns = mia的后台服务停了，正在重新启动。
service-stops-again = mia的后台服务刚恢复不久，又停了。
service-lost = mia的后台服务停了，重新启动没有成功：{ $reason }
service-is-back = mia的后台服务停过一次，现在已恢复。被中断的工作可以继续。
