# A mission has a branch of its own, and others judge the work

Mia is there to let several agents reach one goal together, in the patterns that Antigravity has for that and with every agent that Mia supports. Until now a bot could hand out jobs and get reports. That is half of the orchestrator pattern: workers could not talk to each other, "succeeded" was what a worker believed, everything ran on the bot's own agent and model, and the user had to land each worker's changes one by one.

**A mission** is one goal at which a team works. It has a lead, members with duties, and a branch. How it is arranged is its **formation**:

| | Orchestrator | Swarm | Teamwork | Workflow |
| --- | --- | --- | --- | --- |
| For | one goal in several parts | broad work that divides cleanly | a project of hours or days | the same steps for many things, or steps in a fixed order |
| Lead | the bot | the bot | a member of its own, a fresh one for each milestone; the bot stays with the user | a script |
| Who talks to whom | each member with the lead | everybody, on the board | each member with the lead | nobody, results go to the script |
| Before it begins | – | – | the user approves the brief | the user sees the script |
| Who judges | a reviewer, or the lead | a reviewer for two to four builders | reviewer, challenger and auditor at each milestone, then an auditor for the whole | what the script says |

- **A formation is data**: who leads, who may write to whom, which gates there are, what the user has to approve first. The engine knows these properties and never asks which formation it is. Agents are told what their duty is in a text for each duty.
- **Mia keeps the rules, agents do the thinking.** Who may start members, that an item with an open gate is not done, that nobody judges their own work, how often work may go back, how much a mission may use: the engine decides these, whatever an agent writes. What is mere watching costs no tokens: Mia itself wakes the lead when everybody is silent and the goal is not reached.
- **A gate** is passed by a **judgement**: a call of Mia's tool by a member with a judging duty who has not worked on it. It holds for exactly the changes that were looked at, and is void when they change. Judges get a worktree with those changes on top of the mission's branch; what they write there is never joined. A judge rather runs on another agent than the one whose work it judges. Failed work goes back to the member who did it, with what is wrong, and after three rounds to the lead.
- **The mission's branch.** Members work in worktrees that start from it. Work that has passed its gate is joined to it by Mia: without a checkout and without hooks, as a merge of trees. A conflict goes to the member, who solves it in their own worktree and is judged again. What only the user can mend, such as a full disk or a git without an author, is asked of them once; Mia looks every minute whether it is mended, and the others go on meanwhile.
- **The mission lands as one change**: once the goal is reached, Mia merges the mission's branch locally into the target branch with everything that was judged on the way, asking the user only if a conflict or uncommitted local file stands in the way, or if the mission stops early with unmerged work.
- **Members** are spawned automatically from specialist templates for each duty, carrying that template's identity and preferred agent, model and options (with optional per-mission overrides). A member can take over from another one with its worktree, also on another agent, for example when a usage limit has been reached.
- **The board** is messages, stored first as all others. A post wakes only those it names. The others are told how many posts there are that they have not read, and read them with a tool. The user can post too, and only their posts are the word of the user.
- **What is known in a mission is in Mia**: brief, milestones, items, posts, judgements. No agent has to remember it. That is why a lead can be replaced by a fresh one between milestones, and why a mission goes on after a restart.
- **Limits belong to the mission**: members at work at the same time, turns, tokens as far as agents report them, and time. They take the place of those of a chain. When one is reached the mission stops and the user is asked.

## Considered options

- **Leaving it to the agents.** Antigravity has these patterns built in, and other agents have sub-agents. But then only the models of one maker work together, and Mia cannot show who does what or go on when the program ends. What an agent starts inside itself stays its own business.
- **Only instructions**, without new rules in the engine: cheap, and as reliable as the weakest model that takes part. A lead that is told "the reviewer has approved" believes it.
- **One shared folder for everybody**, as Swarm does by default: faster to begin, but two agents that build at the same time break each other's work, and nobody can say whose change it is.
- **Files in the project for plan and progress**, as Teamwork does: they would land in the user's repository, and every agent could change what was judged.

## Consequences

- A goal costs several times as much as with one agent. The user sees what a mission has used and sets how far it may go.
- A project has to be a git repository for a mission that changes something, as for workers already.
- The formations can grow: one more is a new row of data and texts for new duties.
