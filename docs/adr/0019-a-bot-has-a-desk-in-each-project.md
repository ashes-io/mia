# A bot has a desk in each project

A bot had one Home, one memory and one list of items, whatever project it worked for. Whoever gave it work in two projects found both in one conversation: it mixed them up, carried what it had noted about one into the other, and was busy in one because of the other. The user wants a bot to be used by several projects without any of them affecting another.

**A desk** is what a bot has in one project: its Home, its memory there, its items, workers, teams and automations. A bot can sit at all its desks at the same time. Beside them it has one desk without a project, for everything that belongs to none.

- **What is the same everywhere** is who the bot is: name, position, portrait, identity, agent with model and options, lineup, and what it may do without asking. And what it has noted at the desk without a project, such as how the user wants to be spoken to: it can read that everywhere and changes it only there.
- **What stays at a desk** is everything else. No tool shows a bot what is on another desk of its own, and its instructions hold only the memory of the desk it sits at. Items, workers and automations are named and numbered as before, but a bot sees and changes only those of its desk.
- **Messages stay in a project.** What a bot writes to another one from a desk arrives at the desk of the other in the same project. Only the user carries something from one project to another.
- **Desks do not wait for each other.** Each has its own state and its own pause; an open question, a limit of a team or a long turn at one leaves the others alone. When there are fewer places to work than work, projects take turns. The limits of the user for a whole bot, such as tokens in a day, count over all its desks, because they are about cost.
- **A desk is there** as soon as the bot is needed in a project: when the user picks the project for it, or somebody writes to it from there. It goes when the user takes the bot out of the project or removes the project, after being told what is lost.

## Considered options

- **A copy of the bot for each project**: nothing to build, but then there are three of the same name, and whoever changes the identity of one has to change it for all.
- **One conversation, with the project named in each message**: isolation would depend on how well a model keeps things apart.
- **One memory for all, sorted by project**: the bot reads it all, and what it has read has an effect.

## Consequences

- The address of a bot in messages, items and sessions is a desk and no longer the bot alone.
- What is there already becomes the desk without a project.
- A bot does not know in one project what it did in another, also when that would help. The user can tell it, or write it into its identity.
