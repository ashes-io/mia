# The bot speaks first, and only the user lands changes

When a worker's job is over, its changes wait in its worktree. Three parties could say what becomes of them: the bot that gave the job, the user, and mia.

- **mia** looks at the changes and removes a worktree in which nothing would be lost. By itself it never commits, merges, pushes or discards.
- **The bot** gets the report first and says what it makes of it. As long as it is in a turn, about to begin one, or has another worker on the same item, nobody bothers the user. No tool of an agent lands anything.
- **The user** is asked as soon as the bot is done, or cannot say anything because it is paused, stopped or at a limit. Their click does it at once, and the bot hears of it in a message, so that it can bring its item up to date.

A bot may put the question itself, with its recommendation, and then names the worker whose changes it is about. mia adds its own buttons to that question, which do what they say, and whatever the user does with the changes also answers it. A bot that forgets to name the worker does no harm: while an item waits for an answer, the changes of its workers are shown on the same card.

Every button that acts carries the snapshot that the user has seen. If the worktree is another one by then, nothing happens and mia looks again.

## Considered options

- **The bot merges when it is satisfied**, with a tool. That is one click less and one safeguard less: what an agent writes can steer the bot that reads it, and a merge can run the project's hooks.
- **mia asks the moment a report arrives.** The user would be asked twice about the same thing, and before anyone has checked it.
- **The bot asks, and mia reads the answer.** An answer is text. Guessing from it whether "ok" means merging is exactly what mia does not do.

## Consequences

- Without a word from the bot the user is still asked, so no work is forgotten because an agent was.
- If a bot stays in a long turn, the question comes late. The changes can be opened and landed at any time all the same.
- Whoever merges by hand, or on GitHub, is noticed: by comparing contents, or by the state of the pull request together with its last commit. A squash merge counts, too.
