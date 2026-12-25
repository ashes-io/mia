# A workflow is a script that Mia can run again

In a workflow a script leads the mission: which agents work, at the same time or one after the other, what each is told, and what form its result has. An agent writes the script, or the user does; it can be kept and used again, and an automation can start it.

The script is written in **Starlark**, a small dialect of Python that runs inside Mia. It has the building blocks that Antigravity has as well (`phase`, `log`, `agent`, `parallel`, `pipeline`), so that models know how to write it. It can do nothing else: no files, no network, no clock, no other programs. The same results always lead to the same next step.

So Mia never has to keep a running script. It keeps the results, and **runs the script from the start** whenever a new one is there: calls whose result is known return it at once, and the first unknown ones say which agents have to work now. A restart of Mia, a break of days, or a member that is replaced change nothing.

- An agent gives its result with Mia's tool, in the form that the script asks for. Mia checks it against that form and tells the agent what is wrong, before the script gets it. Nothing is read out of a text.
- The language has no endless loop, and calls cannot nest deeply, so every script ends. A limit on steps and on agents catches the rest.
- **It runs in a program of its own**, never in the service, where all sessions are: Mia starts itself for each run, hands over the text with arguments and results, and reads the next step. That program gets an empty environment and has limits for memory and time from the system. Whatever a script does to it, for example with brackets that nest thirty thousand deep, is an error of this workflow that the user and the bot can read, and nothing else stops.
- Agents of a workflow are members like all others: with duty, agent, model, worktree, gates and the limits of the mission.
- The user sees a script before it runs for the first time, and again when it has changed. What runs is what they have seen: Mia keeps the text with the mission.
- Kept workflows are files, in the project under `.mia/workflows`, where they are shared through its repository, or in Mia's own folder for all projects.

## Considered options

- **Python**, as Antigravity does: it has to be there or be shipped, it can do everything the user can, and a program that runs for hours is gone after a restart.
- **A list of steps in TOML or JSON**: nothing to learn at first, but loops, conditions and passing on results would become a language after all, and a worse one.
- **Running it inside the service**, on a thread: simpler by one program. But a stack that overflows or memory that runs out ends the whole process, and with it every session.
- **Rhai or Lua**: smaller to build in. Models know them less well, and both have endless loops.
- **The bot leads and follows a written plan**: that is the orchestrator formation. It costs a turn for each step and may leave some out.

## Consequences

- One more dependency (Apache-2.0), in a crate of its own that knows nothing of agents and is tested without any.
- A script must not depend on anything but its arguments and results. What it wants to know about the project, it asks an agent.
