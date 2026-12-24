untitled-session = 未命名的会话
unnamed-bot = 未命名的bot
changes-wait-for-you = 改动等你决定
changes-put-off = 改动先放着
in-a-pull-request = 已提PR
merged = 已合并
discarded = 改动已丢弃
done = 完成了
work-not-done = 没有完成
ended-without-a-report = 结束了，但没有交报告
could-not-start = 没能启动
its-program-ended = 程序中途退出了
stopped-by-its-bot = 被bot停下了
stopped-by-you = 你把它停下了
stopped-for-want-of-trust = 项目不受信任，已停下
cut-off-when-mia-ended = mia退出时中断了
someone-who-is-gone = 已经不在的成员
at-limit = 它们已经自己来回很久了，要继续吗？
risk-of-twice = agent还没确认就退出了。再发一次，同一件事可能会做两遍。
the-agent-gives-no-signal = agent没有报告状态
working = 进行中
waits-for-your-approval = 等你批准
waits-for-your-answer = 等你回答
ready = 待命
finished-its-turn = 这一回合已完成
interrupted = 已中断
waits-for-first-word = 等你说第一句话
stopped = 已停止
starting = 正在启动
does-not-respond = 没有反应
it-no-longer-exists = 它已经不存在了
there-is-nothing-in-it = 里面什么也没有
a-picture-is-gone = 其中一张图片已不存在
the-name-is-taken = 这个名字已经有了
someone-else-has-changed-it = 这期间有人改过它了
the-bot-is-paused = 这个bot暂停了
this-time-never-comes = 这个时间不会到来
the-agent-is-at-work = agent正在工作，要等这一回合结束
agent-lacks-this-permission-mode = 这个agent没有这种权限模式
this-is-not-a-folder = 这不是文件夹
folder-name-is-not-text = 文件夹的名字不是有效的文字
agent-has-already-read-it = agent已经读过了
the-item-is-already-closed = 这个事项已经结束了
nothing-is-left-to-decide = 已经不用决定了
workers-are-still-on-it = 还有worker在做这个事项
mia-is-about-to-end = mia正在退出
work-is-done = 活干完了，这些改动怎么处理？
work-ended-early = 活没干完就停了，已有的改动怎么处理？
chat = 聊天
terminal = 终端
before-it-changes-a-file = 修改文件、运行命令前先询问
asks-only-before-commands = 仅在运行命令前询问
never-asks-and-can-do = 不询问，权限与你相同
asks-first = 先询问
edits-files-freely = 可改文件
full-access = 完全访问
cut-off = { $count ->
    [1] mia退出时，“{ $title }”被打断了
   *[other] mia退出时，{ $count }个worker被打断了
}
can-go-on-in = { $time }后可以继续
failed-because = 失败：{ $reason }
no-word-of-models = agent未提供模型列表：{ $reason }

did-it-arrive = { $count ->
    [1] { $name }收到这条消息了吗？
   *[other] { $name }收到这{ $count }条消息了吗？
}

project-is-no-longer-here = 项目已经不在mia里
project-is-not-trusted = 你还没有信任这个项目
does-not-know-the-agent = mia不认识{ $name }这个agent
agent-does-not-have-this-mode = 这个agent没有这种模式
is-not-installed = 未安装{ $program }
program-does-not-run = 无法运行{ $program }：{ $reason }
is-too-old = { $program } { $found }版本过低，mia需要{ $needed }
value-is-no-longer-there = 密钥环中已没有{ $variable }的值
keyring-cannot-be-used = 密钥环无法使用：{ $reason }
no-worktree-could-be-made = 无法为它创建worktree：{ $reason }
agent-no-longer-has-the-conversation = agent已经没有这段对话了
agent-refused = agent拒绝启动：{ $reason }
agent-ended-while-starting = agent启动时退出：{ $words }
agent-did-not-get-ready = agent未及时就绪
system-refused = 系统不允许：{ $reason }
precheck-cannot-be-run = 前置检查运行不了：{ $reason }
precheck-took-too-long = 前置检查花的时间太长
nobody-is-signed-in-to-gh = gh还没有登录，请运行gh auth login
github-cannot-be-asked = 无法查询GitHub：{ $reason }
woke-the-bot-too-often = 一天内唤醒了bot { $count }次，先停一停
bot-has-no-tokens-left = bot用完了今天的token

changes-are-others-by-now = 改动已经变了，请再看一遍
changes-are-gone = 这些改动已经不在了
both-sides-have-changed = 两边都改了{ $files }，有冲突
your-changes-are-not-committed = 你在{ $folder }里对{ $files }的改动还没有提交
no-branch-to-merge-into = 要合并到的分支已经不在了
no-remote-to-push-to = 项目没有可以推送的远程仓库
files-and-more = { $files }和另外{ $count }个文件
