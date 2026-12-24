# 任务中各职责由谁担任。
team = 团队
teams = 团队
about-teams = 为任务中的每种职责指定agent、模型和思考强度
new-team = 新建团队
no-team-yet = 还没有团队
no-team-is-needed = 未设置时，任务成员跟随bot，负责裁定的成员优先使用不同的agent。
team-number = 团队{ NUMBER($number) }
name-of-the-team = 团队名称
the-usual-team = 默认
make-it-the-usual-team = 设为默认
copy-the-team = 复制
copy-of = { $team }（副本）
what-removing-a-team-does = 使用它的bot将改用默认团队。
what-the-team-of-a-bot-is-for = 其任务默认使用的团队，可为单个任务另选
used-by = 使用者
used-by-bots = { $count ->
    [0] 没有bot使用
   *[other] { $count }个bot使用
}

duty-lead = 领队
duty-explore = 探索
duty-build = 实现
duty-review = 审查
duty-challenge = 测试
duty-audit = 审计
duty-gone = 已移除的职责
lead-does = 拆解、分派、决策
explore-does = 只读，调研
build-does = 编写代码
review-does = 检查改动
challenge-does = 寻找反例与漏洞
audit-does = 核实证据
rather-on-another-agent = 优先不同agent

as-the-bot = 跟随bot
or-else = 备选
add-another-entry = 添加备选
who-does-it = 由谁担任
a-bot = bot
what-as-the-bot-means = 使用任务所属bot的agent和模型
a-bot-takes-part = 以自己的身份和agent参与
good-for = 适用场景
good-for-example = 复杂任务
put-before = 前移
take-out = 移除

cannot-use-tools-of-mia = 无法使用mia的工具
model-is-gone = 该agent已不提供此模型
at-its-limit-until = 额度{ $time }恢复
bot-is-gone = 该bot已不存在
bot-is-paused = 已暂停
has-much-in-common = 与被裁定者过于相近

edit-the-duty = 编辑{ $duty }
add-a-duty = 添加职责
about-own-duties = 自定义职责适用于所有团队，工作流也可按名称使用
what-the-duty-is = 职责
text-of-a-duty = 说明
what-the-text-of-a-duty-is-for = 提供给担任该职责的成员
text-of-a-duty-example = 将新增的文案翻译为三种语言
what-it-does-to-the-project = 对项目的影响
it-changes-it = 修改项目
what-changing-means = 成果合入任务分支
it-judges = 裁定
what-judging-means = 判断他人的成果是否合格
it-only-looks = 只读
what-looking-means = 不产生改动，仅报告结论
what-removing-a-duty-does = 所有团队将一并移除该职责，已开始的任务不受影响。

formation-orchestrator = 统筹
formation-swarm = 蜂群
formation-teamwork = 攻坚
formation-workflow = 工作流
how-an-orchestrator-works = 由{ $bot }分派，成员向其汇报
how-a-swarm-works = 成员在公共留言板上协作
how-teamwork-goes = 按里程碑推进，逐关验收
how-a-workflow-goes = 按脚本执行，结果结构化
