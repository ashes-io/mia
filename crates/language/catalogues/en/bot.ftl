# A bot, what it is made of, and its files.

# The files that the user and the bot both write.
identity = Identity
memory = Memory
instructions = Instructions
what-instructions-are = The full verbatim English text and Mia tools given to the agent when this session starts.
view-instructions = View instructions
instructions-of = Instructions · { $session }
mia-tools = Mia tools
no-instructions-for-session = Mia adds no instructions of its own to this session.
copied-instructions = Copied
write-the-file = Write
done-with-the-file = Done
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
chat-is-mias-own-view = Chat is Mia's own view, Terminal the agent's own interface
asking-for-models = Asking { $agent } for its models…

# Whether its agent can run on this machine.
agent-is-installed = Installed
agent-is-too-old = Too old
agent-does-not-run = Does not run
how-to-install-it = How to install it
install-it = { $agent } is not installed. Install it and sign in there once; until then nothing can start with it.
no-such-program = There is no program { $program } that Mia could start.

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

what-is-it-called = What is it called?
position = Position
example-of-a-position = Position, such as Engineer

# The projects it works in, on its profile.
where-it-works = In each it has a conversation, items, workers and a memory of its own.
# Where its Home belongs to none.
no-project = No project
add-to-a-project = Add to a project
pause-in = Pause in { $project }
go-on-in = Go on in { $project }
pause-outside-projects = Pause what belongs to no project
go-on-outside-projects = Go on with what belongs to no project
take-out-of = Take out of { $project }
take-it-out = Take out
take-out-of-question = Take { $bot } out of { $project }?
leaving-goes-with = This goes with it: { $things }. What it has noted there stays, and so does work of its workers that has not been merged.

what-for-in-a-sentence = What it is for, in one sentence
a-habit-can-be-changed = It is woken for this. You can change it under Automations.
by-itself = By itself
it-begins-when-told = It begins when you tell it something, and everything about it can be changed later.
begin-with = Begin with
what-an-identity-is = Who it is, how it works and what it must never do. It reads this before everything else.
no-identity-yet = Nothing yet. It gets along with its job alone, but works better when it knows what matters to you.
how-it-works = How it works
randomize-bot = Randomize
create-the-bot = Create the bot
pause = Pause
only-you-and-bots-wake-it = Nothing wakes it but you and other bots.
what-wakes-it = What wakes it without you.
what-topics-are = What it has noted about larger subjects. It opens them when it needs them.
topics = Topics
nothing-yet = Nothing yet.
what-a-memory-is = What it has noted for later. It writes this itself, and you may correct it.
nothing-noted-yet = It has not noted anything yet.
create-named = Create { $name }
change-agent-question = Run { $bot } with { $agent }?
a-new-conversation-begins = { $agent } knows nothing of your conversation with { $bot } so far, so a new one begins. The old one stays readable, and { $bot } keeps its identity and memory.
change-to = Change to { $agent }
keep-named = Keep { $name }
delete-named = Delete { $name }
delete-named-question = Delete { $name }?
