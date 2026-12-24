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
minutes = { NUMBER($count) } min
hours = { NUMBER($count) } h
days = { NUMBER($count) } d

# Between things that stand in a row.
between-things = ,{" "}
