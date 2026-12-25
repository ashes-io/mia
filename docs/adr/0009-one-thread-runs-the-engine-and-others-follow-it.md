# One thread runs the engine, and others follow it

Everything the engine knows belongs to one thread. Commands, updates from agents, calls of tools and the results of slow work reach that thread as tasks, and it does them one after the other. After each batch of tasks it saves what has changed, all of it in one transaction, and only then sends anything to an agent, answers a tool or shows a change. So "saved before it is acted on" is a property of the loop and not a habit of every function. While agents stream, the batches grow by themselves, and one wait for the disk covers all of them.

Whoever looks on follows a value: the workbench as a whole, or one session with its transcript and what is going on in it. A follower asks for the news when it has time and gets everything new since the last time in one piece. The first news say how things are, so there is no moment between loading and listening in which something could be missed or seen twice.

## Considered options

- **A stream of change events** that the window applies to its own copy: each caller would have to load a state, apply every kind of event in the right order and catch up when it is slow. That is the engine's work done a second time in the window.
- **State behind locks**, which the window reads when it draws: no copies at all, but a lock held while drawing stops the agents, and nothing says when it is safe to act on a change.
- **An actor for each session**: sessions would not wait for each other's saves, but limits, mail, items and workers concern several sessions at once and would need messages between the actors.

## Consequences

- Nothing on the engine's thread may block. Slow work goes to a thread of its own and comes back as a task.
- A change is shown after it is saved, so on a slow disk a command takes effect some tens of milliseconds later.
- The workbench is copied when it changes while someone still looks at the one before. The lists that grow without end are shared between copies. With 200 sessions and 20,000 messages a full copy took 8 ms, and one without the messages far less than one.
- While the disk refuses to save, nothing goes out. Mia tries again every second, and whoever gives a command meanwhile is told.
