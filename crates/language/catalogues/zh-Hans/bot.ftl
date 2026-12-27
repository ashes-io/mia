# A bot, what it is made of, and its files.

# The files that the user and the bot both write.
identity = 身份
memory = 记忆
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
no-such-program = 找不到程序{ $program }

bot-goes-with = 将一并删除：{ $things }。存有身份和笔记的文件夹会保留，worker尚未合并的改动也会保留。
project-goes-with = bot在该项目中的内容将一并删除：{ $things }。项目文件夹及其内容不受影响，bot的笔记也会保留。
project-goes-alone = 文件夹及其内容不受影响。
sessions-that-go = { $count }个会话及其全部内容
open-items-that-go = { $count }个未完成的事项
automations-that-go = { $count }个自动化
missions-that-go = { $count }个任务

# On the page of a new bot: to begin with no template.
someone-else = 空白
from-an-empty-page = 不使用模板，自行设定。

# On the profile of a bot.
talk-to-it = 对话
items-done = 已完成
tokens-today = 今日用量

what-is-it-called = 输入名称
position = 职位
example-of-a-position = 职位，例如：工程师

# The projects it works in, on its profile.
where-it-works = 各项目的对话、事项、worker与记忆相互独立。
no-project = 不分项目
add-to-a-project = 加入项目
pause-in = 在{ $project }中暂停
go-on-in = 在{ $project }中继续
pause-outside-projects = 暂停项目以外的工作
go-on-outside-projects = 继续项目以外的工作
take-out-of = 移出{ $project }
take-it-out = 移出
take-out-of-question = 将{ $bot }移出{ $project }？
leaving-goes-with = 将一并删除：{ $things }。该项目中的笔记会保留，worker尚未合并的改动也会保留。

what-for-in-a-sentence = 用一句话描述职责
a-habit-can-be-changed = 按时唤醒执行，可在“自动化”中修改。
by-itself = 自动执行
it-begins-when-told = 创建后由你发起工作，以上设置可随时修改。
begin-with = 选择模板
what-an-identity-is = 定义身份、工作方式与禁止事项，bot会最先读取。
no-identity-yet = 尚未填写。仅有职责也能工作，补充你的要求后效果更好。
how-it-works = 运行方式
randomize-bot = 随机
create-the-bot = 创建
pause = 暂停
only-you-and-bots-wake-it = 仅由你和其他bot唤醒。
what-wakes-it = 无需你操作即可唤醒。
what-topics-are = 按主题整理的记录，需要时读取。
topics = 专题
nothing-yet = 尚未填写。
what-a-memory-is = 供日后使用的记录，由bot维护，你也可以修改。
nothing-noted-yet = 暂无记录。
create-named = 创建{ $name }
change-agent-question = 将{ $bot }改用{ $agent }运行？
a-new-conversation-begins = { $agent }不了解你与{ $bot }之前的对话，因此将开始新对话。原有内容仍可查看，{ $bot }的身份与记忆保持不变。
change-to = 改用{ $agent }
keep-named = 保留{ $name }
delete-named = 删除{ $name }
delete-named-question = 删除{ $name }？
