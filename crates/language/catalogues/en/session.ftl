# What the user does in a session.

# The field to write in, and what waits there.
what-to-say = Message
mention-someone = Mention someone
commands-of-the-agent = Commands of the agent
to-compact-the-conversation = Sum up the conversation, to make room
to-review-the-changes = Look for mistakes in what has changed
to-describe-the-project = Write down for the agent how to work in this project
to-pursue-a-goal = Go on until a goal is reached
to-choose-the-model = Choose the model and its options
to-begin-a-session = Begin a new session
to-see-the-changes = See what has changed
a-slash-for-commands = / commands
a-dollar-for-skills = $ skills
an-at-sign-for-names = @ names and files
an-exclamation-mark-for-the-shell = ! shell
runs-in-the-shell = Runs in the shell
runs-in-the-shell-after-this-turn = Runs in the shell after this turn
write-to = Write to { $name }
write-to-a-worker-of = Write to { $name }'s worker
send = Send
say-it-now = Say it now
stop-the-turn = Stop
stop-with-escape = Stop · Esc
picture-number = Picture { NUMBER($number) }
take-picture-back = Take back picture { NUMBER($number) }
pictures = { $count ->
    [one] 1 picture
   *[other] { $count } pictures
}
words-and-pictures = { $words } ({ $count ->
    [one] 1 picture
   *[other] { $count } pictures
})
waits-for-the-end-of-the-turn = Waits for the end of this turn
waits-for-the-end-of-the-limit = Waits for the end of the limit
answers-the-question = Answers the question
waiting-to-be-read = Waiting to be read
send-the-first-one = Send the first one
move-prompt-up = Move up
move-prompt-down = Move down
take-back = Take back
prompt-waits = waits
prompt-is-held-back = held back
prompt-is-on-its-way = on its way
may-not-have-arrived = may not have arrived
held-back-after-a-failure = Held back, because the last turn failed
held-back-after-a-stop = Held back, because the last turn was stopped
held-back-after-a-cut = Held back, because the agent was cut off
held-back-until-a-success = Held back until a turn succeeds

# Decisions.
answer = Answer
in-your-own-words = In your own words

# Changes of files.
file-is-new = new
file-is-deleted = deleted
file-is-moved = moved from { $path }
lines-of-file = { $path }, { NUMBER($added) } added, { NUMBER($removed) } removed
lines-of-file-and-more = { $path }, { $what }, { NUMBER($added) } added, { NUMBER($removed) } removed

# Finding text.
find = Find
not-found = Not found
earlier-match = Earlier
later-match = Later
close-the-search = Close

# Models and their options.
model = Model
choose-a-model = Choose a model
options-are-not-known = Which options this model takes is not known
switch-on = On
model-does-not-take-this = The model does not take this
has-to-be-a-number = Has to be a number
has-to-be-between = Has to be between { NUMBER($least) } and { NUMBER($most) }
goes-up-in-steps = Goes up from { NUMBER($least) } in steps of { NUMBER($step) }

session-actions = Session actions
rename = Rename
title-of-the-session = Title
not-seen-yet = not seen yet
archive-session = Archive session
unarchive-session = Unarchive session
session-is-archived = This session is archived.
delete-session = Delete session
delete-session-question = Delete { $name }?
delete-session-loss = Its transcript will be deleted for good.
delete-session-with-worktree-loss = Its transcript and any unmerged worktree changes will be deleted for good.

# Tabs.
