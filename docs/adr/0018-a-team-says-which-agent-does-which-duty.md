# A team says which agent does which duty

Several agents work together on a mission, and each duty wants something else: a lead that plans well, builders that are fast, judges that do not share the blind spots of whoever did the work. The user has to be able to say which agent does what, with which model and how hard it thinks, and to see at once what applies.

**A team** is one lasting table with a row for each duty. An entry in it is an agent, one of its models, and the options of that model; what an entry leaves open is as the user has set it for that agent. The user can have several teams with names, such as one for every day and one for what must not go wrong. One of them is the usual one, and a bot can have another.

- **A row can have several entries, in order.** The first that can work does. An entry can say in a few words what it is for, such as "hard parts" or "simple and repetitive": then the lead can name it for a part of the work. It can name only what is in the team.
- **An entry is an agent with its model, or "as the bot", or one of the user's bots**, who then takes part with its own identity and agent.
- **Judges rather run elsewhere.** A judging duty prefers an entry with another agent than the one whose work it judges, then one with another model, then any. Where it had to take the same one, the judgement says so. The user can turn this off for a row.
- **A mission takes a copy when it begins.** Before that the user sees who will do each duty, as things stand at that moment, and can change it for this mission alone or keep it as a team. Later changes count for members that come after them. A member at work can get another model or other options from its next turn on; for another agent, a new member takes over its worktree.
- **When an entry cannot work**, because the agent is missing, does not have mia's tools, no longer has the model or has reached a limit, the next one does, and the user sees which and why. If a limit ends the work in the middle, the next entry takes over; without one, the member waits until the limit ends. If nobody is left for a duty, the user is asked.
- **How hard it thinks** is an option like others, and belongs to the model: names, number and default of its levels are different everywhere. The adapter says which option it is, and gives its levels from the least to the most. mia shows the agent's own word and how far up it is, and never turns the "high" of one model into that of another. With another model it is that model's default again.
- **Without any setup** everybody is as the bot, and judges run on another agent where one is installed. mia never picks a model by name: what is good changes every month, and mia does not know what the user pays for.
- **Duties that the user adds** have a row in every team, "as the bot" until it is changed. Workflows name duties and never models, so that they work for everybody.
- **What an agent may do without asking** is not in the team. A mission has the permission mode of its bot, and none of its members can raise it.

## Considered options

- **Levels that inherit from each other**, for all, for a bot, for a formation, for a duty, each for agent, model and options: every wish can be said, and nobody can tell any more what applies. With one table that is copied, what the user sees is what runs.
- **The lead picks any model it likes**: the most expensive one gets the smallest job, and names are made up.
- **mia rates models as strong or fast**, or sorts work by how hard it is: a guess that is out of date with the next release.
- **One scale of effort for all models**: "medium" would mean four different things, and some models have no such option at all.

## Consequences

- A usage limit of one maker does not stop a mission whose team has a second entry.
- The same goal can cost very different amounts with two teams. The user sees tokens by duty and by agent, as far as agents report them.
- An option that an agent adds tomorrow shows up in the table by itself, because its description does.
