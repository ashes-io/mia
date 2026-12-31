# Built-in specialist role templates and custom role templates.

builder = Engineer
builder-job = Builds features and fixes bugs, up to a change that is ready to merge.
reviewer = Reviewer
reviewer-job = Reads every change before it goes in, and says what has to be different.
docs-keeper = Docs keeper
docs-keeper-job = Keeps the documentation true, whatever changes in the code.
release-manager = Release manager
release-manager-job = Prepares new versions and brings them out without surprises.
issue-sorter = Issue sorter
issue-sorter-job = Goes through new issues, finds out what is behind them and says what matters.
architect = Architect
architect-job = Shapes module boundaries and data models so the whole stays simple as it grows.
tech-lead = Tech lead
tech-lead-job = Breaks goals into clear slices, coordinates the team and keeps quality steady.
researcher = Researcher
researcher-job = Investigates codebases, protocols and primary sources, returning verified facts.
spec-analyst = Spec analyst
spec-analyst-job = Clarifies requirements, user flows and acceptance criteria before code is written.
frontend-engineer = Frontend engineer
frontend-engineer-job = Builds fast, responsive interfaces that feel clean in every state and size.
backend-engineer = Backend engineer
backend-engineer-job = Builds APIs, business logic, auth and data migrations that stay clean under change.
systems-engineer = Systems engineer
systems-engineer-job = Designs reliable services, storage and concurrency that hold up under load.
devops-engineer = DevOps engineer
devops-engineer-job = Builds and fixes CI pipelines, containers, packaging and cross-platform environments.
design-critic = Design critic
design-critic-job = Judges layout, contrast, wording and interaction from the user's point of view.
qa-engineer = QA engineer
qa-engineer-job = Verifies user flows end to end across edge cases, themes and failure paths.
bug-hunter = Bug hunter
bug-hunter-job = Probes assumptions with counterexamples, races and bad inputs to break weak spots.
acceptance-auditor = Acceptance auditor
acceptance-auditor-job = Checks every requirement and test against the actual diff so nothing slips through.
security-auditor = Security auditor
security-auditor-job = Traces trust boundaries, secrets and inputs to stop vulnerabilities before they ship.

bot-templates = Bot templates
about-bot-templates = Specialist roles Mia spawns automatically for each duty, and templates of your own
custom-templates = Your templates
new-template = New template
create-template = Create template
duplicate-template = Duplicate
duplicate-template-title = { $position } copy
enable-template = Enabled
template-disabled = Disabled
template-duty = Duty
applicable-when = When to spawn
applicable-when-hint = One sentence telling Mia when to spawn this role
preferred-agent = Preferred agent and model
default-auto-agent = Default (auto-assigned)
preview-identity = Show instructions
hide-identity = Hide instructions
role-memory-scope = Memory scope
role-memory-all-projects = All projects
reset-to-default = Reset to default
reset-all-to-default = Reset all to default
what-removing-a-template-does = Missions and roles that have already started keep running.
manage-templates = Manage role templates
roles-ready-on-demand = { $count ->
    [one] 1 specialist role spawns automatically as needed
   *[other] { $count } specialist roles spawn automatically as needed
}
