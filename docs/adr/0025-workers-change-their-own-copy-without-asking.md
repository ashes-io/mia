# Workers change their own copy without asking

A new bot asks before it changes a file or runs a command, and its workers did the same. In use, a change of fifteen lines by one worker asked the user fifteen times, and a mission of three asked twenty times before the first of them was done. Whoever answers that often no longer reads the questions, so asking protects less, not more.

A worker therefore has at least the permission mode **Accept edits**, whatever its bot has. It works in a worktree of its own, which nobody else uses. What it changes there reaches the project only once its lead, a judge or the user has looked at it (ADR 0020). Commands still ask, because a command can reach beyond the worktree.

When the user changes the permission mode of a session, its workers that are at a job follow. One choice answers for everybody who works on the same thing, instead of one for each.

## Considered options

- **Full access for workers**: comparable products do this, and nothing would ask any more. A worktree is no sandbox, though: a command can delete the user's files or publish something. The user can choose it, but Mia does not choose it for them.
- **A list of commands that are safe**: each agent has rules of its own for that, and what is safe depends on the project. Mia would judge commands by their text.
- **Asking as before**: the questions come from several agents at once and are about files that the user cannot tell apart yet.

## Consequences

- An agent that knows only Ask and Full access goes on asking.
- A bot with Full access still has workers with Full access.
