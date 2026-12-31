# Templates give each duty its identity and preferred agent

Different duties in a project or a mission call for different specialist instructions and, when the user wishes, different agents, models, and thinking effort: a lead that plans well, builders suited to the task, and judges that do not share the blind spots of whoever wrote the changes. At the same time, collaboration in a trusted project must begin immediately without upfront bot creation or staffing tables.

Mia ships fourteen built-in specialist **templates** across all duties, alongside custom templates that the user adds in `Settings -> Bot templates`. Each template defines a localized position, a duty, a one-line job description, an English identity, and an optional preferred agent, model, and model options (such as thinking effort), with per-template and all-templates reset to defaults.

- **Bots, workers, and members spawn on demand.** When work starts in a project or a mission staffs a duty, Mia picks the fitting template—by `@`-mention, template identifier, duty, or task affinity—and generates the bot, worker, or member automatically with a gender-matched name and portrait. Where a template leaves its agent automatic, or its preferred agent is unavailable, Mia falls back to the user's default or another installed tool-capable agent.
- **Judges rather run elsewhere.** Judging duties still prefer an installed agent other than the one whose changes they judge, then another model, and record on the judgement when only the same one could run.
- **Missions keep per-mission overrides and standstill takeover.** A proposal or mission can override duty assignments for that mission alone, and when a member hits a usage limit or cannot continue, another agent or model can take over its worktree without losing progress. When its agent is at a limit or keeps failing, Mia does that by itself if the team has somebody else who can work, and asks somebody else in place of a judge; an agent that keeps failing comes last in the mission until somebody there has done something well with it.
- **Thinking effort and permissions keep their boundaries.** Thinking effort stays an option of each model as declared by its adapter, without translating levels across models; workflows name duties rather than models; and permission mode stays outside templates so no member can raise what its bot allows.

## Considered options

- **Manual named team tables paired with manually created bots**: we did this earlier—having the user create bots, join them to projects, and maintain named `Team` tables mapping each duty to ordered `(agent, model)` rows—and dropped it because it required upfront staffing administration before work could start and split specialist identity from duty staffing, whereas templates unite position, duty, identity, and optional preferred agent in one blueprint that works out of the box.
- **The lead picks models by name, or Mia ranks models as strong or fast**: model names and capabilities change with every release, and Mia does not know what the user pays for.
- **One shared scale of thinking effort across all models**: effort levels and defaults differ everywhere, and some models have no such option at all.

## Consequences

- Any trusted project can run multi-agent tasks and missions immediately with zero setup, while users who want specific agents, models, or effort levels for particular roles configure them once on `Settings -> Bot templates`.
- Built-in template identities remain in verbatim English for reliable instruction following across agents, while positions and generated bot names follow the user's naming language.
