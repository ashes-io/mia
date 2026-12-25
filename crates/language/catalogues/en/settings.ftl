# The pages of the settings.

terminal-letters = Size of letters in a terminal

# How the user appears.
you = You
you-only-here = How you appear in mia. Only you see it.
your-name = Name
your-picture = Picture
choose-picture = Choose a picture…
remove-picture = Remove the picture
picture-unreadable = The file cannot be read: { $reason }
picture-unknown = This is no picture that mia knows. Take a PNG, JPEG or WebP.
picture-too-large = The picture is too large for an agent, even when mia makes it smaller.

# What the desktop calls the user for.
notifications = Notifications
notifications-when = The desktop calls you for these while you are not looking at mia
call-questions = Questions
call-questions-when = An agent asks for your word or your permission, and waits for it
call-changes = Finished work
call-changes-when = The changes of a worker are ready for you to look at
call-trouble = Trouble
call-trouble-when = Something has failed or was cut off, and does not go on by itself

# The projects whose logins in the browser last.
lasting-logins = Keep logins
lasting-logins-about = Projects that have this on share one browser profile, where logins stay after mia is closed. What an agent does there, it does as whoever is signed in. It counts for pages that are opened from now on.
lasting-logins-of = Keep logins in { $project }

# The keys that mia answers to.
shortcuts = Keys
shortcuts-how = Click keys to change them. Escape leaves them as they are, Backspace takes them away.
shortcut-search = Search and commands
shortcut-find = Find in the session
shortcut-pane-before = The pane you were in before
shortcut-pane-long-ago = The pane you left the longest ago
shortcut-divide-right = Divide the pane to the right
shortcut-divide-down = Divide the pane downwards
shortcut-side-panel = Side panel
shortcut-next-part = Next part of the window
shortcut-previous-part = Previous part of the window
shortcut-next-change = Next change in a review
shortcut-previous-change = Previous change in a review
shortcut-larger = Make everything larger
shortcut-smaller = Make everything smaller
shortcut-usual-size = The usual size
short-keys = Keys
keys-in-terminal = Also in a terminal
# Read out for the keys of a shortcut. $place is one of the two above.
shortcut-keys = { $shortcut }, { $place }: { $keys }
press-keys = Press the keys…
no-keys = None
usual-keys = Usual keys for { $shortcut }

# Why keys cannot be used.
keys-write = These keys would write something. Hold Ctrl, Alt or Super with them.
keys-lead-to-bot = Ctrl with a number leads to a bot
keys-in-use = These keys do something in texts, lists, pages or terminals already
keys-taken = These keys belong to “{ $shortcut }” already

# Whose the short keys are while a program in a terminal has the keyboard.
short-keys-in-terminal = Short keys in a terminal
short-keys-which = Those in the first column, and Ctrl 1 to Ctrl 9. Finding text always stays with the program. A page in the browser keeps all of them.
short-keys-to-program = Go to the program
short-keys-to-mia = Go to mia

# Keys that nobody can change, and what they do.
fixed-keys = Always the same
fixed-keys-of-bots = Ctrl 2 to Ctrl 9
fixed-keys-inbox = What needs you
fixed-keys-bots = The bots, in their order
fixed-keys-to-pane = Go to the pane that lies there. In a terminal or a page: Ctrl Shift with the arrow
fixed-keys-push-pane = Move the pane there. In a terminal or a page: Ctrl Alt Shift with the arrow
fixed-keys-send = Send, or have it wait for the end of the turn
fixed-keys-say-now = Say it at once while the agent works
fixed-keys-stop = Stop the turn

search-the-settings = Search the settings
agents = Agents
browser = Browser
providers = Providers
models-heading = Models
helpers = Helpers
limits = Limits
found-by-its-name = Found by its name
it-is-still-in-use = Bots and sessions that use it cannot start until they get another agent.
waiting-for-its-answer = Waiting for its answer…
it-answers = It answers
model-and-options = Model and options
no-program-at-this-path = There is no program at this path
path = Path
how-this-agent-is-run = How mia runs this agent on your machine
usual-choices = Usual choices
what-new-sessions-begin-with = New bots and sessions begin with these. A bot without a model or view of its own follows each change here.
program = Program
environment = Environment
what-the-agent-gets-besides = The agent gets these beside what mia itself was started with
first-installed = First installed
default-agent = Default agent
what-the-usual-agent-does = New bots and sessions begin with it, and it writes the small texts
what-chat-and-terminal-are = Chat is mia's own view, Terminal the agent's own interface
about-agents = The agents mia can run. You install them and sign in to them yourself; mia never sees that sign-in.
newer-version = Newer version
download-version = Download { $version }
versions-cannot-be-read = The list of versions cannot be read: { $reason }
looking = Looking…
look-for-one = Look for one
this-is-the-newest = This is the newest
another-choice-counts-once-all = Another choice counts once all pages are closed
where-chrome-for-testing = Where Chrome for Testing is downloaded from: the address of a copy of Google's list of versions
agents-open-pages = Agents open pages in it, and you see them in mia. What it keeps is apart from the browser you use yourself.
browser-browser-in-use = Browser in use
mirror = Mirror
add = Add
about-own-agents = Any program can be an agent. mia starts it with the command you give here.
arguments = Arguments
name-in-path-or-whole-path = Its name in your PATH, or its whole path
one-on-each-line = One on each line
add-an-agent = Add an agent
about-acp-agents = For programs that speak the Agent Client Protocol (ACP). mia shows what they do and passes on what they ask.
about-terminal-agents = For any program. Unless it reports its state, mia cannot tell whether it works or waits for you: it shows that, and types nothing into it.
value = Value
in-the-system-keyring = In the system keyring
variable = Variable
keep-the-value-secret = Keep the value secret
add-the-variable = Add the variable
value-is-never-shown-again = The value goes to the system keyring and is never shown again
value-can-be-read-by-others = mia keeps the value in its own files, where others may read it
another-variable = Another variable
pixels = pixels
folder = Folder
what-the-folder-of-mia-holds = Sessions, bots and settings. Keys and other secrets are in the system keyring.
your-data = Your data
chosen-model-was-removed = The model chosen here has been removed. Choose another one.
add-a-model-first = Add a model first
choose-an-agent = Choose an agent
chosen-agent-was-removed = The agent chosen here has been removed. Choose another one.
about-helpers = Who writes the small texts around your work. An agent uses its own sign-in, a model one of your providers.
when-a-helper-fails = If the agent or the model fails, mia goes on without it and tries again later
an-agent = An agent
a-model = A model
titles = Titles
about-session-titles = Names a session. When off, the first line of your message is its title.
commit-messages = Commit messages
about-commit-messages = Written from the changes when you ask for one. When off, you write them.
pull-requests = Pull requests
about-pull-request-texts = Title and text, written when you ask for them. When off, you write them.
run-summaries = Run summaries
about-run-summaries = What came of an automation's run. When off, the first line of the reply.
where-it-comes-from = Where it comes from
mia-sees-this-variable = mia sees this variable
replace = Replace…
replace-the-key = Replace the key
delete-the-key = Delete the key
delete-the-key-question = Delete the key?
key-cannot-be-brought-back = It is removed from the system keyring, and mia cannot bring it back.
stored-in-the-system-keyring = Stored in the system keyring
key = Key
store-the-key = Store the key
enter-the-key = Enter the key
key-is-never-shown-again = It goes to the system keyring and is never shown again
no-key = No key
keyring = Keyring
no-limit = No limit
unit-tokens = tokens
when-a-bot-has-used-up-its-day = A bot that has used up its day waits for a word from you, and its automations for tomorrow
which-tokens-are-counted = Such as 500K. Only what agents report is counted, without what came from a cache.
about-limits = They keep bots from talking in circles and from doing too much at once. An empty field stands for the usual value.
among-bots = Among bots
at-one-of-these-limits = At one of these limits, the bots pause until you say something
what-a-bot-uses = What a bot uses in a day
sessions-at-once = Sessions at once
sessions = sessions
you-are-always-answered = An agent you speak to yourself always answers
runs-of-an-automation = Runs of an automation
in-a-day = in a day
which-wakes-are-counted = Only when GitHub or the bot itself sets it off. Times that you set always hold.
turns-without-you = Turns without you
turns = turns
how-much-follows-one-word = How much agents may do in all after one word of yours
messages-in-a-row = Messages in a row
unit-messages = messages
messages-because-of-messages = Each one sent because of the one before
between-the-same-two = Between the same two
# Both numbers are fields.
messages-within-minutes = { $messages } messages within { $minutes } minutes
messages-among-agents = From one bot to another, or between a bot and a worker
label-minutes = Minutes
the-same-words-again = The same words again
how-long-repeats-are-refused = For so long, the same text to the same receiver is refused
waiting-for-a-reply = Waiting for a reply
when-no-answer-came = After that, mia tells whoever asked that no answer came
unknown = Unknown
yes = Yes
no = No
id = Id
tokens-as-a-number = In tokens, such as 200000 or 200K
model-name = Name
id-at-the-provider = The provider's own name for it
context-window = Context window
output-limit = Output limit
what-goes-with-an-option = Its values and its piece of JSON are lost.
new-option = New option
model-done = Done
add-the-option = Add the option
add-an-option = Add an option
option-mia-does-not-know = One that mia does not know…
what-mia-sends = What mia sends
how-a-model-is-tested = With the defaults of its options, and without the headers
what-goes-with-a-model = Its limits and options are lost. Nothing changes at the provider itself.
model-options = Options
about-options-of-a-model = What can be chosen each time this model is asked, with the value that applies otherwise
about-a-model = What mia knows about this model. Models differ, so all of it can be changed.
test = Test
the-question = The question
on-or-off = On or off
any-text = Any text
about-models = The models of your providers that mia can use
no-model-yet = No model yet
models-need-a-provider = Models belong to a provider, so add one of those first
search-the-models = Search the models
no-model-is-called-that = No model is called that
add-models = Add models
choose-models-for-mia = Choose which of its models mia may use
added = Added
no-models-are-listed = The provider lists no models. Type the id of the one you want.
id-is-not-listed = This very id, though it is not listed
name-or-id = Name or id of a model
how-to-find-a-model = Choose from the provider's list, or type an id that is not in it
name-of-the-option = Name of the option
takes = Takes
allowed-values = Allowed values
values-with-commas = As the provider writes them, with commas between them
from = From
to = To
step = Step
range = Range
adds-to-the-request = Adds to the request
default-value = Default value
about-the-usual-value = Sent when nothing else is chosen. Without one, the provider decides.
one-of-several = One of several
a-number = A number
about-json-of-a-switch = A piece of JSON. Without {"{"}value{"}"} in it, it is sent only when the switch is on.
about-json-with-a-value = A piece of JSON, in which {"{"}value{"}"} stands for the value
on = on
settings = Settings
chat-or-terminal = Chat or Terminal
how-mia-reaches-this-provider = How mia reaches this provider
address = Address
protocol = Protocol
about-protocols = The language its API speaks. Most others speak OpenAI Chat Completions.
about-the-address = As the provider gives it, without the last part
remove-the-header = Remove the header
header = Header
provider-value = Value
add-a-header = Add a header
extra-headers = Extra headers
about-headers = Sent with every call and stored as plain text. {"{"}key{"}"} stands for the key.
time-limit = Time limit
retries = Retries
times-after-a-failure = times after a failure that may pass
proxy = Proxy
address-of-the-proxy = Address of the proxy
headers-limits-proxy = Headers, limits, proxy
none = None
another = Another
# What goes when a provider is removed, with its key and without one that mia keeps.
goes-with-its-key = { $count ->
    [0] Its key is deleted from the system keyring.
    [one] Its model goes with it, and its key is deleted from the system keyring.
   *[other] Its { $count } models go with it, and its key is deleted from the system keyring.
}
goes-without-a-key = { $count ->
    [0] Nothing changes at the provider itself.
    [one] Its model goes with it. Nothing changes at the provider itself.
   *[other] Its { $count } models go with it. Nothing changes at the provider itself.
}
about-providers = AI APIs that mia itself calls, for small texts such as commit messages. Your agents do not need any: they use their own sign-in.
no-provider-yet = No provider yet
no-provider-is-needed = mia works without one. Add one to have a model of your choice write for you.
start-over = Start over…
start-over-without-providers = Start over without providers?
what-starting-over-loses = The providers and models that mia cannot read are lost. Keys in the system keyring stay there.
providers-start-over = Start over
providers-are-unreadable = mia cannot read the providers and models it has stored, and leaves them as they are. A newer mia may have written them.
another-one = Another one
fill-in-everything-yourself = Fill in everything yourself
choose-a-provider-to-start-from = Choose what to start from. Everything can be changed.
add-the-provider = Add the provider
add-a-provider = Add a provider
what-a-test-does = One short, real call. It costs a few tokens.
waiting-for-the-answer = Waiting for the answer…
fill-this-in = Fill this in
something-else-has-this-name = Something else has this name
path-must-be-whole = Write the whole path, beginning with /
how-variables-are-named = Use letters, digits and _, and no digit first
write-an-address-that-begins = Write an address that begins with https://. What comes from there is run as a program.
this-must-be-a-number = This must be a number
tokens-must-be-a-number = Write a number of tokens, such as 200000 or 200K
json-must-be-an-object = The piece must be an object, in braces
json-must-have-the-value = Write "{"{"}value{"}"}" where the value goes
models = { $count ->
    [0] No models
    [1] 1 model
   *[other] { $count } models
}
left-behind = { $provider } is removed, but its key is still in the keyring. { $reason }
calls-go-to = Calls go to { $url }
remove-named = Remove { $name }…
options = { $count ->
    [one] 1 option
   *[other] { $count } options
}
add-models-to = Add models of { $provider }
test-with = Test with { $model }
asking = Asking { $provider } for its models…
add-named = Add { $model }
added-named = { $model }, added
show-more = Show { NUMBER($count) } more
look-at = Look at { $provider }
edit = Edit { $option }
remove-option-question = Remove the option { $option }?
key-belongs-to-another-address = The key was entered for { $address } and goes nowhere else. Enter it again for this address.
gives-no-answer = It does not answer as an ACP agent does: { $reason }
where-it-is-looked-up = Without one, mia looks for { $program } in your PATH
back-to = Back to { $page }
answered-in = Answered in { $time }
with-value = With “{ $value }”, mia sends
context-of = { $tokens } context
numbers-from = { NUMBER($least) } to { NUMBER($most) } in steps of { NUMBER($step) }
reads-images = Reads images
calls-tools = Calls tools
reasons-first = Reasons before it answers
keyring-did-not-take-it = The keyring did not take it: { $reason }
value-still-in-the-keyring = Its value is still in the keyring: { $reason }
stays-for-its-secrets = It is still here, because its secrets are still in the keyring: { $reason }
whole-number-between = This must be a whole number from { NUMBER($least) } to { NUMBER($most) }
more-than = This must be more than { NUMBER($least) }
no-json-yet = This is no JSON yet: look at line { NUMBER($line) }, character { NUMBER($position) }

# Why a call to the API of a provider fails and, where that is not plain, what to do.
address-must-begin = The address must begin with http:// or https://, name a server and have no query
proxy-must-look-like = The proxy must look like http://host:port or socks5://host:port
header-cannot-be-sent = The header { $name } has a name or a value that cannot be sent
header-would-be-plain = The header { $name } would be stored as plain text; write {"{"}key{"}"} where the key belongs
proxy-password-would-be-plain = A password in the proxy address would be stored as plain text; set it in the environment variable HTTPS_PROXY instead
password-would-be-plain = A password in the address would be stored as plain text; use the key instead
option-says-no-place = The option { $option } does not say where in the request its value goes
option-cannot-have-this = The option { $option } cannot have this value: { $reason }
variable-is-not-set = The environment variable { $name } is not set, at least not for mia. If you have just set it, start mia again; one that only a shell sets is missing when mia is started from the desktop.
no-key-for-this-address = No key is stored for this address
key-cannot-be-sent = The key contains characters that cannot be sent
keyring-does-not-work = The system keyring does not work: { $reason }
key-needs-an-encrypted-line = Keys go to another computer only over a paired and encrypted connection
cannot-reach = Cannot reach { $host }: { $reason }
proxy-makes-no-connection = The proxy { $proxy } makes no connection: { $reason }
no-answer-within = { $seconds ->
    [one] There was no answer within one second
   *[other] There was no answer within { $seconds } seconds
}
connection-broke = The connection broke before the answer was complete: { $reason }
server-has-moved = The server says that its address is now { $address }
nothing-answers-at = Nothing answers at { $url }: { $message }
answer-does-not-follow-the-protocol = The server's answer does not follow the protocol chosen for it
key-was-refused = The key was refused: { $message }
provider-has-no-such-model = The provider has no such model: { $message }
provider-refused = The provider refused the request (status { $status }): { $message }
too-many-requests = Too many requests: { $message }
provider-has-a-problem = The provider has a problem (status { $status }): { $message }
answer-was-cut-off = The answer was cut off because it reached the output limit
model-gave-no-answer = The model gave no answer ({ $reason })
call-was-cancelled = The call was cancelled

# The groups of the pages.
about-mia = mia
the-ai-of-mia = AI for mia itself
name-and-picture = Name and picture
look-and-language = Look and language
settings-found = { $count ->
    [0] No setting goes by that name
    [one] One setting found
   *[other] { $count } settings found
}

# On the page of the look and the language.
look-counts-at-once = Every change can be seen at once
how-mia-looks = How mia looks
how-mia-speaks = How mia speaks
size-of-mia = Size
what-size-applies-to = For all of mia, also with { $larger } and { $smaller }
percent = { NUMBER($number) } %

# Names of groups of rows.
how-you-appear = How you appear
call-me-for = Call me for
keys-of-mia = Keys of mia
in-terminals = In a terminal
agents-on-this-machine = Agents on this machine
new-sessions = New sessions
its-command = Its command
how-much-they-do = How much they do
texts-about-work = About work
texts-about-changes = About changes
your-providers = Your providers
connection = Connection
what-it-can-do = What it can do

# Whether mia can use an agent.
agent-is-ready = Ready
agent-cannot-be-used = Cannot be used

# When mia starts by itself, and which one it is.
start-and-version = Start and version
starts-and-is = When mia starts by itself, and which one this is
in-the-background = In the background
when-you-log-in = Start when you log in
starts-without-a-window = Without a window, so that automations run on time. If none is planned, mia ends again.
this-program = About mia
version = Version
made-with = Made with
what-others-have-made = What others have made and mia contains: code, fonts and icons
show-the-licences = Show the licences

# Using mia from another computer.
other-computers = Other computers
other-computers-about = Pair another computer once to open windows of this mia from there.
access-from-other-computers = Access from other computers
paired-device-warning = Whoever has a paired device can do with this machine whatever you can: read and change files in projects, run commands through agents, and use your keys.
allow-paired-devices = Allow paired devices
name-of-this-computer = Name of this computer
encryption-on-the-line = Encryption
mias-own-certificate = mia’s own certificate
mias-own-certificate-about = Listens on your network with TLS, pinned by the pairing code
your-own-proxy = Your own proxy on this machine
your-own-proxy-about = Listens on 127.0.0.1 only; devices still prove their key
listening-port = Port
public-or-proxy-address = Public or proxy address
public-address-hint = Optional address put into pairing codes, such as studio.example:7443 or wss://mia.studio.example
listening-on = Listening on
certificate-fingerprint = Certificate SHA-256
pair-a-device = Pair a device
turn-on-to-pair = Turn on access above before pairing a device.
one-time-code-left = Valid for { $left } · works once
copy-pairing-code = Copy code
paired-devices = Paired devices
no-paired-devices = No device is paired yet.
connected-now = Connected now
last-there = Last there { $when }
turn-away = Turn away
this-device = This device
connected-to-computer = Connected to { $name } ({ $address })
work-on-this-computer = Work on this computer
