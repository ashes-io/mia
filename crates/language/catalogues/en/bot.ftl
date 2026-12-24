# A bot, what it is made of, and its files.

# The files that the user and the bot both write.
identity = Identity
memory = Memory
write-the-file = Write
change-this = Change
done-with-the-file = Done
discard = Discard
save = Save
button-of-file = { $button } { $file }
file-changed-while-you-wrote = The file has changed while you were writing
how-versions-differ = Lines with a plus are only in your version, lines with a minus only in the file.
keep-my-version = Keep my version
take-that-of-the-file = Take the one in the file
put-both-in-the-editor = Put both in the editor

# What a bot is asked for when it is made.
bot-needs-a-name = It needs a name to be called by
another-bot-has-this-name = Another bot has this name
what-it-is-for = What it is for
what-it-may-do = What it may do
only-the-agent-decides = Only the agent itself decides that
chat-is-mias-own-view = Chat is mia's own view, Terminal the agent's own interface
asking-for-models = Asking { $agent } for its models…

# Whether its agent can run on this machine.
agent-is-installed = Installed
agent-is-too-old = Too old
agent-does-not-run = Does not run
how-to-install-it = How to install it
install-it = { $agent } is not installed. Install it and sign in there once; until then nothing can start with it.
no-such-program = There is no program { $program } that mia could start.

# What is lost with a bot, or with a project that bots work in. $things are those that follow, as
# far as there are any.
bot-goes-with = This goes with it: { $things }. Its folders with its identity and its notes stay, and so does work of its workers that has not been merged.
project-goes-with = What the bots have there goes with it: { $things }. The folder and everything in it stay as they are, and so do the notes of the bots.
project-goes-alone = The folder and everything in it stay as they are.
sessions-that-go = { $count ->
    [one] 1 session with everything said there
   *[other] { $count } sessions with everything said there
}
open-items-that-go = { $count ->
    [one] 1 open item
   *[other] { $count } open items
}
automations-that-go = { $count ->
    [one] 1 automation
   *[other] { $count } automations
}
missions-that-go = { $count ->
    [one] 1 mission
   *[other] { $count } missions
}

# On the page of a new bot: to begin with no template.
someone-else = Someone else
from-an-empty-page = Begins with an empty page.

# On the profile of a bot.
talk-to-it = Talk to it
items-done = Done
tokens-today = Tokens today
