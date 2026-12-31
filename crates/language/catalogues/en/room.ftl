# The unified room of a project, where tasks are given and roles spawn from templates on demand.

open-project = Open project
roles-collaborating = { $count ->
    [one] 1 role collaborating
   *[other] { $count } roles collaborating
}
roles-on-demand = Brings in roles as needed
work-mode-auto = Auto
what-work-mode-auto-does = Mia picks the lead and collaboration mode for the task
how-an-orchestrator-runs = A lead divides the goal and integrates the reports
write-in-project-room = Describe a task in { $project }, or mention a @role…
empty-project-room = Ready in { $project }
empty-project-room-about = Describe what to build below. Mia brings in a lead and the specialists it takes, and merges changes locally once they are verified.
background-collaboration = { $steps ->
    [0] Working together
    [one] Working together · 1 update
   *[other] Working together · { NUMBER($steps) } updates
}
expand-spectator = Watch
collapse-spectator = Fold
open-mission-beside = Open mission beside
all-threads = All
merged-into-branch = Merged into { $branch }
merged-into-branch-commit = Merged into { $branch } ({ $commit })
