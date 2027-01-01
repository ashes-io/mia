# A bot, what it is made of, and its files.

# The files that the user and the bot both write.
identity = 身份
memory = 记忆
short-term-memory = 短期记忆
project-memory = 项目共享记忆
project-short-term-memory = 项目短期记忆
instructions = 会话指令
what-instructions-are = 会话启动时发送给agent的完整英文系统提示词原文与Mia工具。
view-instructions = 查看指令原文
instructions-of = 会话指令 · { $session }
mia-tools = Mia工具
no-instructions-for-session = Mia未向该会话附加额外指令。
copied-instructions = 已复制
write-the-file = 编写
done-with-the-file = 完成
button-of-file = { $button }{ $file }
file-changed-while-you-wrote = 编辑期间文件已被修改
how-versions-differ = 加号为你的版本独有，减号为文件独有。
keep-my-version = 保留我的版本
take-that-of-the-file = 使用文件中的版本
put-both-in-the-editor = 两份都放入编辑框

# What a bot is asked for when it is made.
bot-needs-a-name = 请输入名称
another-bot-has-this-name = 已有同名bot
what-it-is-for = 职责
what-it-may-do = 权限
only-the-agent-decides = 由agent自行决定
chat-is-mias-own-view = 聊天是Mia的界面，终端是agent自带的界面
asking-for-models = 正在向{ $agent }查询模型…

# Whether its agent can run on this machine.
agent-is-installed = 已安装
agent-is-too-old = 版本太旧
agent-does-not-run = 无法运行
how-to-install-it = 安装方法
install-it = 未安装{ $agent }。安装并登录后，才能用它启动会话。
how-to-install = { $agent }的安装方法
no-agent-yet = Mia通过以下agent工作，目前还没有找到任何一个。点选其一查看安装方法，装好后登录一次即可。
what-blocked-means = 你已屏蔽{ $agent }。Mia不会启动它，也不会在任何地方提供它。
all-agents-are-blocked = 所有agent都已屏蔽，无法开始任务。
choose-agents = 选择agent
unblock = 解除屏蔽
no-such-program = 找不到程序{ $program }

bot-goes-with = 将一并删除：{ $things }。存有身份和笔记的文件夹会保留，worker尚未合并的改动也会保留。
project-goes-with = bot在该项目中的内容将一并删除：{ $things }。项目文件夹及其内容不受影响，bot的笔记也会保留。
project-goes-alone = 文件夹及其内容不受影响。
sessions-that-go = { $count }个会话及其全部内容
open-items-that-go = { $count }个未完成的事项
automations-that-go = { $count }个自动化
missions-that-go = { $count }个任务

# On the page of a new bot: to begin with no template.

# On the profile of a bot.
talk-to-it = 对话
new-session-with = 与{ $bot }新建会话
items-done = 已完成
tokens-today = 今日用量

position = 职位
example-of-a-position = 职位，例如：工程师

no-project = 不分项目
pause-in = 在{ $project }中暂停
go-on-in = 在{ $project }中继续

what-for-in-a-sentence = 用一句话描述职责
what-an-identity-is = 定义身份、工作方式与禁止事项，bot会最先读取。
how-it-works = 运行方式
pause = 暂停
only-you-and-bots-wake-it = 仅由你和其他bot唤醒。
what-wakes-it = 无需你操作即可唤醒。
what-topics-are = 按主题整理的记录，需要时读取。
topics = 专题
nothing-yet = 尚未填写。
what-a-memory-is = 供日后使用的记录，由bot维护，你也可以修改。
nothing-noted-yet = 暂无记录。
search-memory = 搜索记忆…
no-memory-matches = 没有匹配的记忆。
clear-search = 清空搜索
what-project-memory-is = 本项目所有bot与会话共享的持久记忆。
role-memory = 岗位记忆
what-role-memory-is = 同岗位bot共享的经验与规范。
short-term-and-working = 短期与工作记忆（{ NUMBER($count) }）
project-topics = 项目专题
what-project-topics-are = 本项目按主题整理的共享记录。
memory-scope-global = 全局
memory-scope-role = 岗位
memory-scope-project = 项目
memory-scope-bot = Bot
memory-scope-working = 工作中
memory-tier-short-term = 短期
memory-promotion-ready = 可晋升
promote-memory = 晋升
pin-memory = 固定
unpin-memory = 取消固定
jump-to-memory = 定位
global-memory = 全局记忆
what-global-memory-is = 跨所有项目共享的个人偏好与常用事实。
add-memory-note = 添加一条记忆…
to-find-global-memory = memory preferences global notes 记忆 偏好 全局
change-agent-question = 将{ $bot }改用{ $agent }运行？
a-new-conversation-begins = { $agent }不了解你与{ $bot }之前的对话，因此将开始新对话。原有内容仍可查看，{ $bot }的身份与记忆保持不变。
change-to = 改用{ $agent }
keep-named = 保留{ $name }
delete-named = 删除{ $name }
delete-named-question = 删除{ $name }？
