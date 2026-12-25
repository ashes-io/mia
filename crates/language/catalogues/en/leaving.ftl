# Before the window closes while mia goes on, and before mia ends in the middle of work.

close-the-window = Close the window
mia-keeps-working = mia keeps working
sessions-go-on = { $count ->
    [one] One session goes on without the window.
   *[other] { $count } sessions go on without the window.
}
automations-still-run = { $count ->
    [one] One automation still runs at its time.
   *[other] { $count } automations still run at their times.
}
how-to-get-the-window-back = To get the window back, start mia again.

quit-in-the-middle-of-work = Quit in the middle of work?
keep-working = Keep working
quoted = “{ $name }”
sessions-and-more = { $names } and { NUMBER($count) } more
sessions-are-cut-off = { $count ->
    [one] { $names } is cut off and can go on when mia runs again.
   *[other] { $names } are cut off and can go on when mia runs again.
}
until-then-no-automation-runs = Until then no automation runs.
