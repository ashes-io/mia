# Bots merge verified changes, and ask on conflicts

When a worker's job or a mission is over, its changes wait on its branch. In a trusted project, making the user click through every clean local merge turns background collaboration among auto-generated bots into manual bookkeeping, while silent merges over dirty checkouts or conflicts would risk the user's work.

- **Mia** clears away any worktree in which nothing would be lost, and recognizes changes that were already merged by hand or through a pull request.
- **Leads and missions merge clean verified work locally.** A leading bot inspects each worker's report and changes and merges verified work into the target branch itself (or discards failed attempts), and Mia merges a completed mission's branch into its target branch once every gate has passed. Completed local merges appear as quiet notices in the project's Room.
- **Obstacles and external publishing go to the user.** Landing escalates to the user only when a merge conflict or uncommitted local file in the checkout stands in the way, when a mission stops early with unmerged work, when the leading bot explicitly asks or cannot run, or when opening a pull request, sending work back, or discarding changes by hand.
- **Every git action checks the seen snapshot** under a per-repository merge lock, so nothing overwrites a branch or worktree that moved underneath it.

## Considered options

- **Only the user lands changes, after the bot speaks first**: we did this earlier so every merge into the target branch stayed behind a user click, and dropped it because template-spawned bots and missions routinely complete verified work across many workers—requiring manual approval for every clean local merge stalled autonomous delivery, whereas untrusted folders cannot run agents at all and pushing or opening pull requests still waits for the user.
- **Mia asks the user the moment a worker reports**: the user would be interrupted before the leading bot had verified the work or sent flawed changes back.
- **Reading free-text replies to guess whether to merge**: an answer in words is prose, and Mia never infers git actions by pattern-matching text.

## Consequences

- Verified local work lands in the target branch without interrupting the user, while coral decisions appear only for real conflicts, local checkout obstacles, early halts, or explicit questions.
- Uncommitted files in the user's checkout are never overwritten: Mia refuses the automatic merge and surfaces the landing card instead.
- If a leading bot is paused, stopped, or unavailable, unmerged worker changes still surface to the user so no work is stranded.
