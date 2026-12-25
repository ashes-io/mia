# What is said in more than one place.

# This language, in its own words.
language-name = English
like-the-system = Like the system

needs-you = { $count ->
    [0] Nothing needs you
    [1] One thing needs you
    [2] Two things need you
    [3] Three things need you
    [4] Four things need you
    [5] Five things need you
    [6] Six things need you
    [7] Seven things need you
    [8] Eight things need you
    [9] Nine things need you
   *[other] { $count } things need you
}

# Times are short: how long ago something happened, or how long it still takes.
just-now = now
seconds = { NUMBER($count) } s
minutes = { NUMBER($count) } min
hours = { NUMBER($count) } h
days = { NUMBER($count) } d

# Between things that stand in a row.
between-things = ,{" "}
# Between whole sentences.
between-sentences = {" "}

milliseconds = { NUMBER($count) } ms

# What counts as long as nothing else is chosen.
default-is = Default ({ $value })

# Between the parts of a sentence, such as the things that somebody did one after the other.
between-clauses = ,{" "}
# Such as 1 h 5 min.
larger-and-smaller = { $larger } { $smaller }
count-of-tokens = { $count } tokens

# What pages and places are called.
messages = Messages

# Behind the field of a number.
unit-seconds = seconds
unit-hours = hours

# On buttons, and next to fields.
allow = Allow
cancel = Cancel
change-this = Change
choose-something = Choose…
close = Close
default = Default
delete-something = Delete…
discard = Discard
do-not-allow = Do not allow
keep-it = Keep it
look-again = Look again
looking-for-it = Looking for it…
name = Name
not-installed = Not installed
off = Off
open-the-folder = Open the folder
project = Project
save = Save
search = Search
shown-as = Shown as
stop = Stop
try-again = Try again

# A day and a time on it.
yesterday-at = Yesterday, { $time }
today-at = Today, { $time }
tomorrow-at = Tomorrow, { $time }

# The one of the languages of the component library that fits.
locale-of-the-components = en

# Fonts for the letters that the ones of mia lack, the first choice first. A character that several
# languages share has its shape from here.
fonts = Noto Sans
