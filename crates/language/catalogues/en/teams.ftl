# Who does which duty in a mission.
team = Team
teams = Teams
about-teams = Which agent does which duty in a mission, with which model and how hard it thinks
new-team = New team
no-team-yet = No team yet
no-team-is-needed = Without one, everybody in a mission runs like its bot, and whoever judges rather runs on another agent.
team-number = Team { NUMBER($number) }
name-of-the-team = Name of the team
the-usual-team = Usual
make-it-the-usual-team = Make it the usual one
copy-the-team = Copy
copy-of = { $team } (copy)
what-removing-a-team-does = Bots that use it go on with the usual team.
what-the-team-of-a-bot-is-for = What its missions begin with, unless another one is chosen for a mission
used-by = Used by
used-by-bots = { $count ->
    [0] No bot uses it
    [one] One bot uses it
   *[other] { $count } bots use it
}

duty-lead = Lead
duty-explore = Explore
duty-build = Build
duty-review = Review
duty-challenge = Challenge
duty-audit = Audit
duty-gone = Removed duty
lead-does = Plans and decides
explore-does = Finds out, changes nothing
build-does = Writes the code
review-does = Checks the changes
challenge-does = Looks for what breaks it
audit-does = Verifies the evidence
rather-on-another-agent = Rather on another agent

as-the-bot = As the bot
or-else = or
add-another-entry = Add another one
who-does-it = Who does it
a-bot = Bot
what-as-the-bot-means = Runs with the agent and the model of the bot whose mission it is
a-bot-takes-part = Takes part itself, with its own identity and agent
good-for = Good for
good-for-example = hard parts
put-before = Move forward
take-out = Remove

cannot-use-tools-of-mia = Cannot use Mia's tools
model-is-gone = The agent no longer has this model
at-its-limit-until = At its limit until { $time }
bot-is-gone = This bot no longer exists
bot-is-paused = Paused
has-much-in-common = Too much like the one it judges

edit-the-duty = Edit { $duty }
add-a-duty = Add a duty
about-own-duties = A duty of your own is there in every team, and workflows can name it
what-the-duty-is = What it is
text-of-a-duty = Instructions
what-the-text-of-a-duty-is-for = What a member with this duty is told
text-of-a-duty-example = Translate every new text into three languages
what-it-does-to-the-project = What it does to the project
it-changes-it = Changes it
what-changing-means = Its work is joined to the branch of the mission
it-judges = Judges
what-judging-means = Says whether the work of others is good
it-only-looks = Only looks
what-looking-means = Changes nothing that others get to see
what-removing-a-duty-does = All teams lose it. Missions that have begun keep it.

formation-orchestrator = Orchestrator
formation-swarm = Swarm
formation-teamwork = Teamwork
formation-workflow = Workflow
how-an-orchestrator-works = { $bot } hands out the work and gets the reports
how-a-swarm-works = Everybody works together on one board
how-teamwork-goes = From milestone to milestone, each one judged
how-a-workflow-goes = By a script, with results in a fixed form
what-an-orchestrator-is-for = For one goal in several parts
what-a-swarm-is-for = For much that can be done side by side
what-teamwork-is-for = For projects of hours or days
what-a-workflow-is-for = For the same steps many times over
nobody-can-do-it = Nobody in the team can do this now
runs-elsewhere = On another agent than whoever builds
shares-with-the-builder = Runs on the same agent as whoever builds
in-place-of = Instead of { $who }: { $why }
home-session = Home

missions = Missions
at-a-limit-of-a-mission = At one of these limits, a mission stops and asks you
members-at-once = Members at once
unit-members = members
other-members-wait = The others wait until there is room
turns-of-a-mission = Turns of all members
whose-turns-count = Those of whoever leads are among them
tokens-of-a-mission = What a mission uses
which-tokens-count = Only what agents report is counted, without what came from a cache
time-of-a-mission = How long it goes on
when-that-time-begins = It counts again from the moment you let it go on
the-bot-decides = The bot decides
what-the-bot-decides = Alone or as a mission, whichever suits the goal
how-it-works-is = How it works: { $way }

new-mission = New mission
goal = Goal
reached-when = Reached when
change-the-goal = Change the goal
brief = Brief
script = Script
change-the-text = Edit
done-writing = Done
no-team = No team
keep-in-the-team = Keep in the team
limits-are = Limits: { $limits }
have-the-brief-written = Have the brief written
have-the-script-written = Have the script written
what-must-be-true = What must be true
how-to-tell = How to tell
how-it-is-checked = Checked by: { $check }
requirement-number = Requirement { NUMBER($number) }
add-a-requirement = Add a requirement
off-limits = Off limits
read-the-brief = Read the brief
read-the-script = Read the script
