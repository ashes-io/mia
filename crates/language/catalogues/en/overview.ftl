# Everybody at once.

overview = Overview
who-is-at-work = { $needs ->
    [0] { NUMBER($busy) } at work
   *[other] { NUMBER($busy) } at work, { $needs } waiting for you
}
everybody = All { NUMBER($count) }
only-those-who-wait = Waits for you { NUMBER($count) }
nobody-is-at-work = Nobody is at work
who-is-shown-here = Whoever works, waits for you or waits for somebody else is shown here.
your-session = Your session
worker-of = A worker of { $bot }
needs-you-now = Needs you
