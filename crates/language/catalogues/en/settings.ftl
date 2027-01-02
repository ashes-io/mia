# The pages of the settings.

terminal-letters = Size of letters in a terminal

# How the user appears.
you = You
you-only-here = How you appear in Mia. Only you see it.
your-name = Name
your-picture = Picture
choose-picture = Choose a picture…
remove-picture = Remove the picture
picture-unreadable = The file cannot be read: { $reason }
picture-unknown = This is no picture that Mia knows. Take a PNG, JPEG or WebP.
picture-too-large = The picture is too large for an agent, even when Mia makes it smaller.

# What the desktop calls the user for.
notifications = Notifications
notifications-when = The desktop calls you for these while you are not looking at Mia
call-questions = Questions
call-questions-when = An agent asks for your word or your permission, and waits for it
call-changes = Finished work
call-changes-when = The changes of a worker are ready for you to look at
call-trouble = Trouble
call-trouble-when = Something has failed or was cut off, and does not go on by itself

# The projects whose logins in the browser last.
lasting-logins = Keep logins
lasting-logins-about = Projects that have this on share one browser profile, where logins stay after Mia is closed. What an agent does there, it does as whoever is signed in. It counts for pages that are opened from now on.
lasting-logins-of = Keep logins in { $project }

# The keys that mia answers to.
shortcuts = Keys
shortcuts-how = Click keys to change them. Escape leaves them as they are, Backspace takes them away.
shortcut-search = Search and commands
shortcut-find = Find in the session
shortcut-next-for-you = The next that waits for you, or has news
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
keys-lead-to-bot = Ctrl with a number leads to a project
keys-in-use = These keys do something in texts, lists, pages or terminals already
keys-taken = These keys belong to “{ $shortcut }” already

# Whose the short keys are while a program in a terminal has the keyboard.
short-keys-in-terminal = Short keys in a terminal
short-keys-which = Those in the first column, and Ctrl 1 to Ctrl 9. Finding text always stays with the program. A page in the browser keeps all of them.
short-keys-to-program = Go to the program
short-keys-to-mia = Go to Mia

# Keys that nobody can change, and what they do.
fixed-keys = Always the same
fixed-keys-of-bots = Ctrl 2 to Ctrl 9
fixed-keys-inbox = What needs you
fixed-keys-bots = The projects, in their order
fixed-keys-of-answers = Alt 1 to Alt 9
fixed-keys-answers = Give the answer with that number to the question in the active pane
fixed-keys-to-pane = Go to the pane that lies there. In a terminal or a page: Ctrl Shift with the arrow
fixed-keys-push-pane = Move the pane there. In a terminal or a page: Ctrl Alt Shift with the arrow
fixed-keys-send = Send, or have it wait for the end of the turn
fixed-keys-say-now = Say it at once while the agent works
fixed-keys-stop = Stop the turn

search-the-settings = Search the settings
agents = Agents
browser = Browser
limits = Limits
found-by-its-name = Found by its name
it-is-still-in-use = Bots and sessions that use it cannot start until they get another agent.
waiting-for-its-answer = Waiting for its answer…
it-answers = It answers
model-and-options = Model and options
no-program-at-this-path = There is no program at this path
path = Path
how-this-agent-is-run = How Mia runs this agent on your machine
usual-choices = Usual choices
what-new-sessions-begin-with = New bots and sessions begin with these. A bot without a model or view of its own follows each change here.
program = Program
environment = Environment
what-the-agent-gets-besides = The agent gets these beside what Mia itself was started with
first-installed = First installed
default-agent = Default agent
what-the-usual-agent-does = New bots and sessions begin with it, and it writes the small texts
what-chat-and-terminal-are = Chat is Mia's own view, Terminal the agent's own interface
about-agents = The agents Mia can run. You install them and sign in to them yourself; Mia never sees that sign-in.
newer-version = Newer version
download-version = Download { $version }
versions-cannot-be-read = The list of versions cannot be read: { $reason }
looking = Looking…
look-for-one = Look for one
this-is-the-newest = This is the newest
another-choice-counts-once-all = Another choice counts once all pages are closed
where-chrome-for-testing = Where Chrome for Testing is downloaded from: the address of a copy of Google's list of versions
agents-open-pages = Agents open pages in it, and you see them in Mia. What it keeps is apart from the browser you use yourself.
browser-browser-in-use = Browser in use
mirror = Mirror
add = Add
about-own-agents = Any program can be an agent. Mia starts it with the command you give here.
arguments = Arguments
name-in-path-or-whole-path = Its name in your PATH, or its whole path
one-on-each-line = One on each line
add-an-agent = Add an agent
about-acp-agents = For programs that speak the Agent Client Protocol (ACP). Mia shows what they do and passes on what they ask.
about-terminal-agents = For any program. Unless it reports its state, Mia cannot tell whether it works or waits for you: it shows that, and types nothing into it.
value = Value
in-the-system-keyring = In the system keyring
variable = Variable
keep-the-value-secret = Keep the value secret
add-the-variable = Add the variable
value-is-never-shown-again = The value goes to the system keyring and is never shown again
value-can-be-read-by-others = Mia keeps the value in its own files, where others may read it
another-variable = Another variable
pixels = pixels
folder = Folder
what-the-folder-of-mia-holds = Sessions, bots and settings. Keys and other secrets are in the system keyring.
your-data = Your data
replace = Replace…
key = Key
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
when-no-answer-came = After that, Mia tells whoever asked that no answer came
no = No
id = Id
test = Test
added = Added
takes = Takes
from = From
to = To
step = Step
default-value = Default value
on = on
settings = Settings
chat-or-terminal = Chat or Terminal
address = Address
protocol = Protocol
header = Header
proxy = Proxy
another = Another
# What goes when a provider is removed, with its key and without one that mia keeps.
fill-this-in = Fill this in
something-else-has-this-name = Something else has this name
path-must-be-whole = Write the whole path, beginning with /
how-variables-are-named = Use letters, digits and _, and no digit first
write-an-address-that-begins = Write an address that begins with https://. What comes from there is run as a program.
tokens-must-be-a-number = Write a number of tokens, such as 200000 or 200K
models = { $count ->
    [0] No models
    [1] 1 model
   *[other] { $count } models
}
left-behind = { $provider } is removed, but its key is still in the keyring. { $reason }
remove-named = Remove { $name }…
options = { $count ->
    [one] 1 option
   *[other] { $count } options
}
edit = Edit { $option }
gives-no-answer = It does not answer as an ACP agent does: { $reason }
where-it-is-looked-up = Without one, Mia looks for { $program } in your PATH
back-to = Back to { $page }
keyring-did-not-take-it = The keyring did not take it: { $reason }
value-still-in-the-keyring = Its value is still in the keyring: { $reason }
stays-for-its-secrets = It is still here, because its secrets are still in the keyring: { $reason }
whole-number-between = This must be a whole number from { NUMBER($least) } to { NUMBER($most) }

# Why a call to the API of a provider fails and, where that is not plain, what to do.

# The groups of the pages.
about-mia = Mia
name-and-picture = Name and picture
look-and-language = Look and language
settings-found = { $count ->
    [0] No setting goes by that name
    [one] One setting found
   *[other] { $count } settings found
}

# On the page of the look and the language.
look-counts-at-once = Every change can be seen at once
how-mia-looks = How Mia looks
how-mia-speaks = How Mia speaks
size-of-mia = Size
what-size-applies-to = For all of Mia, also with { $larger } and { $smaller }
percent = { NUMBER($number) } %

# Names of groups of rows.
how-you-appear = How you appear
call-me-for = Call me for
keys-of-mia = Keys of Mia
in-terminals = In a terminal
agents-on-this-machine = Agents on this machine
new-sessions = New sessions
its-command = Its command
how-much-they-do = How much they do
connection = Connection

# Whether mia can use an agent.
agent-is-ready = Ready
agent-cannot-be-used = Cannot be used
use-named = Use { $agent }

# When mia starts by itself, and which one it is.
start-and-version = Start and version
starts-and-is = When Mia starts by itself, and which one this is
in-the-background = In the background
when-you-log-in = Start when you log in
starts-without-a-window = Without a window, so that automations run on time. If none is planned, Mia ends again.
this-program = About Mia
version = Version
made-with = Made with
what-others-have-made = What others have made and Mia contains: code, fonts and icons
show-the-licences = Show the licences

# Using mia from another computer or a phone.
other-devices = Other devices
other-devices-about = Pair a phone or another computer once, and use this Mia from there.
access-from-other-devices = Access from other devices
paired-device-warning = Whoever has a paired device can do with this machine whatever you can: read and change files in projects, run commands through agents, and use your keys.
allow-paired-devices = Allow paired devices
name-of-this-computer = Name of this computer
encryption-on-the-line = Encryption
mias-own-certificate = Mia’s own certificate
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
pairing-code-to-scan = Pairing code to scan
scan-the-pairing-code = Scan it with Mia on your phone
or-paste-the-pairing-code = On a computer, paste the code into Mia instead.
paired-devices = Paired devices
no-paired-devices = No device is paired yet.
connected-now = Connected now
last-there = Last there { $when }
turn-away = Turn away
environments = Environments
environments-about = Switch between this computer and paired remote computers.
local-service = Local service
current-environment = Current
switch-to-this = Switch
environment-name = Environment name
remove-environment = Remove
remove-environment-question = Remove { $name }?
remove-environment-loss = This removes the saved connection and its key from this computer. You will need a new pairing code to connect again.
work-on-this-computer = Work on this computer
connect-error-invalid-code = The pairing code is not valid.
connect-error-code-rejected = The pairing code was rejected, expired, or used already.
connect-error-untrusted-certificate = The certificate of the other computer does not match the pairing code.
connect-error-turned-away = This device was turned away or access from other devices is off.
connect-error-too-many-attempts = Too many attempts; wait a moment and try again.
connect-error-version-mismatch = The other computer runs Mia { $service }, and this device has { $window }.
connect-error-unencrypted-address = An unencrypted address is allowed only on 127.0.0.1 or ::1.

unlimited = Unlimited
unlimited-all = Unlimited all
reset-default-limits = Reset defaults
