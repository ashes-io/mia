to-the-end = To the end
the-conversation = Conversation
copy = Copy
the-agent-made-room = The agent summed up what came before, to make room
went-on-in-the-terminal = The conversation went on in the agent's own interface. The agent remembers what was said there, but it is not shown here.
no-such-command = There is no /{ $name } in the chat, and the agent was told nothing. If its own interface has it, switch to that.
no-goal = The agent has no goal to pursue now
mia-let-it-go-on = Mia told the agent to go on where it was cut off
mia-asked-for-the-report = Mia asked the agent for the report that is still missing
mia-reminded-of-the-question = Mia reminded the agent of a question that still waits for its answer
mia-said-how-the-mission-stands = Nobody in the mission is at work, so Mia told the agent how it stands
mia-said-that-the-context-is-full = Its context is nearly full, so Mia asked the agent to hand the lead over
step-failed = Failed
show-all = Show all
show-less = Show less
message-is-lost = A message that Mia no longer has
an-automation = An automation
wakes-the-bot = wakes the bot
hands-out-a-job = hands out a job
asks = asks
replies = replies
cannot-answer-says-mia = cannot answer, says Mia
hands-this-over = hands this over
reports-done = reports: done
reports-not-done = reports: not done
has-not-reported-says-mia = has not reported, says Mia
changes-were-put-off = changes put off
sent-back-to-work = sent back to work
hands-in-its-work = hands in its work
finds-the-work-good = finds the work good
finds-faults = finds something wrong
work-was-joined = work joined
sent-back-too-often = sent back too often
changes-were-proposed = changes are in a pull request
changes-were-merged = changes merged
changes-were-discarded = changes discarded
mentions-you = mentions
names-you-on-the-board = calls you on the board
pull-request-opened = pull request opened
reviewed = reviewed
comment-is-new = new comment
pull-request-closed = pull request closed
checks-finished = checks finished
issue-opened = issue opened
label-is-new = new label
assigned-to-you = assigned to you
input = Input
output = Output
nothing-more-is-known = Nothing more is known
thought-about-it = thought about it
tool-failed = failed
not-allowed = not allowed
tool-cut-off = cut off
thought-once = Thought
thinking = Thinking
answered = You were asked about { $title }
more-lines = { $count ->
    [one] 1 more line
   *[other] { $count } more lines
}
you-said = You: { $text }
you-showed-it = You answered with a picture
cannot-go-back = What came before cannot be loaded: { $reason }

# What an agent did in several steps. mia sets these side by side, with a capital letter at the
# beginning.
read-files = { $count ->
    [one] read 1 file
   *[other] read { $count } files
}
changed-files = { $count ->
    [one] changed 1 file
   *[other] changed { $count } files
}
searched-times = { $count ->
    [one] searched 1 time
   *[other] searched { $count } times
}
ran-commands = { $count ->
    [one] ran 1 command
   *[other] ran { $count } commands
}
opened-pages = { $count ->
    [one] opened 1 page
   *[other] opened { $count } pages
}
used-other-tools = { $count ->
    [one] used 1 other tool
   *[other] used { $count } other tools
}
how-many-failed = { NUMBER($count) } failed

# One step, while it goes on and afterwards.
reading = Reading { $what }
has-read = Read { $what }
changing = Changing { $what }
has-changed = Changed { $what }
searching-for = Searching for { $what }
searched-for = Searched for { $what }
running = Running { $what }
has-run = Ran { $what }
opening = Opening { $what }
has-opened = Opened { $what }
using = Using { $what }
has-used = Used { $what }
thought-that = Thought: { $what }
thinking-that = Thinking: { $what }

# What became of a file.
has-created-file = Created { $file }
has-deleted-file = Deleted { $file }
has-moved-file = Moved { $file } from { $from }
lines-changed = { NUMBER($added) } added, { NUMBER($removed) } removed

is-a-draft = draft
was-merged = merged
was-not-merged = not merged
approved = approved
changes-requested = changes requested
checks-passed = passed
checks-failed = failed: { $checks }

program-ended-with = The agent's program ended unexpectedly, with code { $code }
program-was-killed = The agent's program was killed
turn-failed-because = The turn failed: { $reason }
match-of = { NUMBER($nth) } of { NUMBER($count) }
match-of-more = { NUMBER($nth) } of { NUMBER($count) } …

# A turn that is over, folded into one line.
turn-took = Took { $time }
turn-took-for = Took { $time } · { $work }
turn-without-a-trace = What was done

# What was said.
quote = Quote
was-read = Read

# The steps into which an agent has divided its work.
is-at-step = { $step }, step { NUMBER($nth) } of { NUMBER($count) }
