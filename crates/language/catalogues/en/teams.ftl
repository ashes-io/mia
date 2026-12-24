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

cannot-use-tools-of-mia = Cannot use mia's tools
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
