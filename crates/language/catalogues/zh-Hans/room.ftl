open-project = 打开项目
roles-collaborating = { NUMBER($count) }名角色协作中
roles-on-demand = 按需自动生成角色
work-mode-auto = 自动
what-work-mode-auto-does = 由Mia按任务需要自动选择领队与协作模式
how-an-orchestrator-runs = 由领队拆解分派任务，成员向其汇报
write-in-project-room = 输入要在{ $project }完成的任务，或@指定角色…
empty-project-room = { $project }已就绪
empty-project-room-about = 在下方直接发话即可。Mia会按需从角色模板自动生成领队与专职成员，并在验证通过后自动合并代码。
background-collaboration = { $steps ->
    [0] 后台协作
   *[other] 后台协作 · { NUMBER($steps) }条沟通
}
expand-spectator = 展开旁观
collapse-spectator = 收起旁观
open-mission-beside = 分屏打开任务视图
all-threads = 全部
merged-into-branch = 已合并到{ $branch }
merged-into-branch-commit = 已合并到{ $branch }（{ $commit }）
