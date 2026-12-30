# The unified room of a project, where tasks are given and roles spawn from templates on demand.

open-project = Open project
roles-collaborating = { $count ->
    [one] 1 role collaborating
   *[other] { $count } roles collaborating
}
roles-on-demand = Spawns roles on demand
work-mode-auto = Auto
what-work-mode-auto-does = Mia picks the lead and collaboration mode for the task
how-an-orchestrator-runs = A lead divides the goal and integrates the reports
write-in-project-room = Describe a task in { $project }, or mention a @role…
empty-project-room = Ready in { $project }
empty-project-room-about = Describe what to build below. Mia spawns the lead and specialists from role templates automatically, and merges verified changes locally.
background-collaboration = { $roles ->
    [one] Background collaboration: 1 role spawned · { NUMBER($steps) } internal updates
   *[other] Background collaboration: { $roles } roles spawned · { NUMBER($steps) } internal updates
}
expand-spectator = Spectate
collapse-spectator = Fold
open-mission-beside = Open mission beside
all-threads = All
merged-into-branch = Merged into { $branch }
merged-into-branch-commit = Merged into { $branch } ({ $commit })
