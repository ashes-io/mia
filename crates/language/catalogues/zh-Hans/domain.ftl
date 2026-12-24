untitled-session = 未命名会话
unnamed-bot = 未命名bot
changes-wait-for-you = 改动等你决定
changes-put-off = 改动已搁置
in-a-pull-request = 已提PR
merged = 已合并
discarded = 改动已丢弃
done = 已完成
work-not-done = 未完成
ended-without-a-report = 已结束，未提交报告
could-not-start = 启动失败
its-program-ended = 程序意外退出
stopped-by-its-bot = 已由bot停止
stopped-by-you = 已由你停止
stopped-for-want-of-trust = 项目未受信任，已停止
cut-off-when-mia-ended = 因mia退出而中断
someone-who-is-gone = 已移除的参与者
at-limit = 已连续往来多次，是否继续？
risk-of-twice = agent在确认前退出。重新发送可能使同一件事执行两次。
the-agent-gives-no-signal = agent没有报告状态
working = 工作中
waits-for-your-approval = 等你批准
waits-for-your-answer = 等你回答
ready = 待命
finished-its-turn = 这一回合已完成
interrupted = 已中断
waits-for-first-word = 等待你的第一条消息
stopped = 已停止
starting = 正在启动
does-not-respond = 无响应
it-no-longer-exists = 已不存在
there-is-nothing-in-it = 内容为空
a-picture-is-gone = 其中一张图片已不存在
the-name-is-taken = 此名称已被使用
someone-else-has-changed-it = 期间已被他人修改
the-bot-is-paused = 此bot已暂停
this-time-never-comes = 此时间不会出现
the-agent-is-at-work = agent正在工作，请等待本回合结束
agent-lacks-this-permission-mode = 此agent不支持该权限模式
this-is-not-a-folder = 这不是文件夹
folder-name-is-not-text = 文件夹名称不是有效文本
agent-has-already-read-it = agent已读取
the-item-is-already-closed = 此事项已结束
nothing-is-left-to-decide = 已无需决定
workers-are-still-on-it = 仍有worker在处理此事项
mia-is-about-to-end = mia正在退出
work-is-done = 工作已完成，如何处理这些改动？
work-ended-early = 工作提前结束，如何处理已有改动？
chat = 聊天
terminal = 终端
before-it-changes-a-file = 修改文件、运行命令前先询问
asks-only-before-commands = 仅在运行命令前询问
never-asks-and-can-do = 不询问，权限与你相同
asks-first = 先询问
edits-files-freely = 可改文件
full-access = 完全访问
cut-off = { $count ->
    [1] mia退出时，“{ $title }”已中断
   *[other] mia退出时，{ $count }个worker已中断
}
can-go-on-in = { $time }后可以继续
failed-because = 失败：{ $reason }
no-word-of-models = agent未提供模型列表：{ $reason }

did-it-arrive = { $count ->
    [1] { $name }是否已收到此消息？
   *[other] { $name }是否已收到这{ $count }条消息？
}

project-is-no-longer-here = 项目已从mia移除
project-is-not-trusted = 项目未受信任
does-not-know-the-agent = mia不支持名为{ $name }的agent
agent-does-not-have-this-mode = 此agent不支持该模式
is-not-installed = 未安装{ $program }
program-does-not-run = 无法运行{ $program }：{ $reason }
is-too-old = { $program } { $found }版本过低，mia需要{ $needed }
value-is-no-longer-there = 密钥环中已没有{ $variable }的值
keyring-cannot-be-used = 密钥环无法使用：{ $reason }
no-worktree-could-be-made = 无法创建worktree：{ $reason }
agent-no-longer-has-the-conversation = agent已不再保留此对话
agent-refused = agent拒绝启动：{ $reason }
agent-ended-while-starting = agent启动时退出：{ $words }
agent-did-not-get-ready = agent未及时就绪
system-refused = 系统不允许：{ $reason }
precheck-cannot-be-run = 无法运行前置检查：{ $reason }
precheck-took-too-long = 前置检查超时
nobody-is-signed-in-to-gh = gh尚未登录，请运行gh auth login
github-cannot-be-asked = 无法查询GitHub：{ $reason }
woke-the-bot-too-often = 一天内已唤醒bot { $count }次，暂停唤醒
bot-has-no-tokens-left = bot今日的token已用完

changes-are-others-by-now = 改动已更新，请重新查看
changes-are-gone = 改动已不存在
both-sides-have-changed = 双方都修改了{ $files }，存在冲突
your-changes-are-not-committed = 你在{ $folder }中对{ $files }的改动尚未提交
no-branch-to-merge-into = 目标分支已不存在
no-remote-to-push-to = 项目没有可推送的远程仓库
files-and-more = { $files }和另外{ $count }个文件
