open-project = 開啟專案
roles-collaborating = { NUMBER($count) }名角色協作中
roles-on-demand = 按需自動產生角色
work-mode-auto = 自動
what-work-mode-auto-does = 由Mia按任務需要自動選擇領隊與協作模式
how-an-orchestrator-runs = 由領隊拆解分派任務，成員向其回報
write-in-project-room = 輸入要在{ $project }完成的任務，或@指定角色…
empty-project-room = { $project }已就緒
empty-project-room-about = 在下方直接發話即可。Mia會按需從角色模板自動產生領隊與專職成員，並在驗證通過後自動合併程式碼。
background-collaboration = { $steps ->
    [0] 背景協作
   *[other] 背景協作 · { NUMBER($steps) }則溝通
}
expand-spectator = 展開旁觀
collapse-spectator = 收起旁觀
open-mission-beside = 分欄開啟任務檢視
all-threads = 全部
merged-into-branch = 已合併到{ $branch }
merged-into-branch-commit = 已合併到{ $branch }（{ $commit }）
