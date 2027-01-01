untitled-session = Untitled session
unnamed-bot = Unnamed bot
# The position of a bot, right behind its name.
in-brackets = {" "}({ $words })
changes-wait-for-you = Changes wait for you
changes-put-off = Changes put off
in-a-pull-request = In a pull request
merged = Merged
discarded = Discarded
done = Done
work-not-done = Not done
ended-without-a-report = Ended without a report
could-not-start = Could not start
its-program-ended = Its program ended
its-agent-is-at-its-limit = Its agent is at its usage limit
its-agent-kept-failing = Its agent kept failing
stopped-by-its-bot = Stopped by its bot
stopped-by-you = Stopped by you
stopped-for-want-of-trust = Stopped, because the project is not trusted
cut-off-when-mia-ended = Cut off when Mia ended
someone-who-is-gone = Someone who is gone
at-limit = This has gone on for long without you. Go on?
mission-is-proposed = Begin a mission for “{ $goal }”?
begin-the-mission = Begin
dismiss-the-proposal = Not like this
before-it-can-begin = Before it can begin: { $hurdle }.
mission-has-stopped = The mission “{ $goal }” has stopped. Go on?
mission-out-of-turns = Its agents have worked as many turns as you allow a mission.
mission-out-of-tokens = Its agents have used as many tokens as you allow a mission.
mission-out-of-time = It has gone on for as long as you allow a mission.
mission-is-silent = Nobody in it is at work any more, the goal is not reached, and whoever leads it did nothing about that.
nobody-judges-the-work = Work is waiting to be judged, but nobody who was asked has given a judgement.
work-cannot-be-joined = Mia cannot join the work in the mission “{ $goal }”
why-it-cannot-be-joined = The reason: { $hurdle }. Mia tries again every minute.
mission-lacks-a-lead = One member after the other that was to lead it has failed.
mission-does-not-pass = Judges have found something wrong with it again and again.
let-the-mission-go-on = Go on
end-the-mission = End the mission
risk-of-twice = The agent ended before it confirmed. If it is sent again, something may be done twice.
the-agent-gives-no-signal = The agent gives no signal
working = Working
waits-for-your-approval = Waits for your approval
waits-for-your-answer = Waits for your answer
ready = Ready
finished-its-turn = Finished its turn
interrupted = Interrupted
waits-for-first-word = Waits for your first word
stopped = Stopped
starting = Starting
does-not-respond = Does not respond
it-no-longer-exists = it no longer exists
there-is-nothing-in-it = there is nothing in it
others-use-the-name = others address it by its name
a-picture-is-gone = a picture that belongs to it is gone
the-name-is-taken = the name is taken
someone-else-has-changed-it = someone else has changed it meanwhile
the-bot-is-paused = the bot is paused
this-time-never-comes = this time never comes
the-agent-is-at-work = the agent is at work, and has to end its turn first
agent-lacks-this-permission-mode = the agent does not have this permission mode
this-is-not-a-folder = this is not a folder
folder-name-is-not-text = the folder has a name that is not valid text
agent-has-already-read-it = the agent has already read it
the-item-is-already-closed = the item is already closed
belongs-to-a-mission = it belongs to a mission that goes on
others-have-to-judge-it-first = others have to judge the work first
nothing-is-left-to-decide = nothing has to be decided any more
workers-are-still-on-it = workers are still on the item
mia-is-about-to-end = Mia is about to end
secrets-need-an-encrypted-line = secrets go to another computer only over a paired and encrypted connection
work-is-done = The work is done. What becomes of the changes?
work-ended-early = The work ended before it was done. What becomes of the changes?
chat = Chat
terminal = Terminal
before-it-changes-a-file = Before it changes a file or runs a command
asks-only-before-commands = Asks only before it runs a command
never-asks-and-can-do = Never asks, and can do all that you can
asks-first = Asks first
edits-files-freely = Edits files freely
full-access = Full access
cut-off = { $count ->
    [one] Mia ended while a worker was on “{ $title }”
   *[other] Mia ended while { $count } workers were at work
}
can-go-on-in = Can go on in { $time }
failed-because = Failed: { $reason }
no-word-of-models = The agent did not say which models it has: { $reason }

# What there is to decide about messages that may or may not have reached someone.
did-it-arrive = { $count ->
    [one] Did { $name } get this message?
   *[other] Did { $name } get these { $count } messages?
}

# Why an agent does not start, or an automation does not do what it is for.
project-is-no-longer-here = The project is no longer in Mia
project-is-not-trusted = You have not trusted the project
does-not-know-the-agent = Mia does not know the agent { $name }
you-have-blocked-this-agent = You have blocked this agent
agent-does-not-have-this-mode = The agent does not have this mode
is-not-installed = { $program } is not installed
program-does-not-run = { $program } does not run: { $reason }
is-too-old = { $program } { $found } is too old, Mia needs { $needed }
value-is-no-longer-there = The value of { $variable } is no longer in the keyring
keyring-cannot-be-used = The keyring cannot be used: { $reason }
no-worktree-could-be-made = No worktree could be made for it: { $reason }
agent-no-longer-has-the-conversation = The agent no longer has the conversation
agent-refused = The agent refused: { $reason }
agent-ended-while-starting = The agent ended while it was starting: { $words }
agent-did-not-get-ready = The agent did not get ready in time
system-refused = The system refused: { $reason }
precheck-cannot-be-run = The precheck cannot be run: { $reason }
precheck-took-too-long = The precheck took too long
nobody-is-signed-in-to-gh = Nobody is signed in to gh. Run gh auth login
github-cannot-be-asked = GitHub cannot be asked: { $reason }
woke-the-bot-too-often = Woke the bot { NUMBER($count) } times within a day, so it takes a break
bot-has-no-tokens-left = The bot has used up its tokens for today

# Why mia did not do something. Follows "That was not done".
changes-are-others-by-now = the changes are others by now, so look at them once more
changes-are-gone = the changes are no longer there
both-sides-have-changed = both sides have changed { $files }
your-changes-are-not-committed = your own changes to { $files } in { $folder } are not committed
no-branch-to-merge-into = the branch to merge into no longer exists
no-remote-to-push-to = the project has no remote to push to
git-has-no-author = git does not know your name and email address, so set user.name and user.email with git config
disk-is-full = the disk is full, so make some room
repository-is-locked = the repository is locked by { $file }, so remove that file if no git is at work
there-is-no-repository = there is no git repository in the project's folder
files-and-more = { $files } and { NUMBER($count) } more

# Why the script of a workflow cannot go on. Where that is in the script can follow in a line below.
script-is-wrong = The script has a mistake: { $why }
script-agent-has-failed = An agent has failed, and the script has nothing to go on with: { $why }
script-is-not-the-same-every-time = The script asked for something else here before. What it does must not depend on who is ready first
script-name-stands-for-two = “{ $name }” has another duty or entry earlier in the script
script-duty-does-not-exist = There is no duty “{ $duty }”
script-entry-does-not-exist = The team has no entry “{ $entry }” for this duty
script-asks-for-too-many = The script asks for more than { NUMBER($count) } agents
script-has-taken-too-many-steps = The script took more than { NUMBER($count) } steps without coming to an end
script-has-taken-too-long = The script took more than { NUMBER($count) } seconds
script-cannot-be-run = The script could not be run to its end: { $why }
script-place = Line { NUMBER($line) }, column { NUMBER($column) }
