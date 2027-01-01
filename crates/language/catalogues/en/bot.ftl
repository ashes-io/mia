# A bot, what it is made of, and its files.

# The files that the user and the bot both write.
identity = Identity
memory = Memory
short-term-memory = Short-term memory
project-memory = Project memory
project-short-term-memory = Project short-term memory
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
how-to-install = How to install { $agent }
no-agent-yet = Mia works through agents such as these, and has found none. Choose one to see how to install it, and sign in to it once.
what-blocked-means = You have blocked { $agent }. Mia starts it for nothing and offers it nowhere.
all-agents-are-blocked = You have blocked every agent, so nothing can begin.
choose-agents = Choose agents
unblock = Unblock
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

# On the profile of a bot.
talk-to-it = Talk to it
new-session-with = New session with { $bot }
items-done = Done
tokens-today = Tokens today

position = Position
example-of-a-position = Position, such as Engineer

# Where a session belongs to no project, and per-project pause in a bot's panel.
no-project = No project
pause-in = Pause in { $project }
go-on-in = Go on in { $project }

what-for-in-a-sentence = What it is for, in one sentence
what-an-identity-is = Who it is, how it works and what it must never do. It reads this before everything else.
how-it-works = How it works
pause = Pause
only-you-and-bots-wake-it = Nothing wakes it but you and other bots.
what-wakes-it = What wakes it without you.
what-topics-are = What it has noted about larger subjects. It opens them when it needs them.
topics = Topics
nothing-yet = Nothing yet.
what-a-memory-is = What it has noted for later. It writes this itself, and you may correct it.
nothing-noted-yet = It has not noted anything yet.
search-memory = Search memory…
no-memory-matches = No matching memories.
clear-search = Clear search
what-project-memory-is = Shared across every bot and session in this project.
role-memory = Role memory
what-role-memory-is = Craft and lessons shared across bots in this role.
short-term-and-working = Short-term & working ({ NUMBER($count) })
project-topics = Project topics
what-project-topics-are = Shared notes on larger subjects across this project.
memory-scope-global = Global
memory-scope-role = Role
memory-scope-project = Project
memory-scope-bot = Bot
memory-scope-working = Working
memory-tier-short-term = Short-term
memory-promotion-ready = Ready to promote
promote-memory = Promote
pin-memory = Pin
unpin-memory = Unpin
jump-to-memory = Jump
global-memory = Global memory
what-global-memory-is = Your preferences and facts shared across all projects.
add-memory-note = Add a memory note…
to-find-global-memory = memory preferences global notes 记忆 偏好 全局
change-agent-question = Run { $bot } with { $agent }?
a-new-conversation-begins = { $agent } knows nothing of your conversation with { $bot } so far, so a new one begins. The old one stays readable, and { $bot } keeps its identity and memory.
change-to = Change to { $agent }
keep-named = Keep { $name }
delete-named = Delete { $name }
delete-named-question = Delete { $name }?
