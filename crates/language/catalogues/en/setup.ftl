# The field, and how the agent of a session works: its model, what it may do, and where.

add-files = Add files
agent = Agent
add-to-project-more = Add to project…
edited-reset-to-template = Edited · Reset to template
model-is = Model: { $model }
permission-is = Permission: { $permission }
starts-again-with-this = The agent starts again with this as soon as it is idle. The conversation stays.
context-is-full = Context { NUMBER($percent) }% full

or-say-what-you-think = Or say what you think
messages-wait = { $count ->
    [one] 1 message waits
   *[other] { $count } messages wait
}
messages-wait-for-the-turn = { $count ->
    [one] 1 message waits for this turn to end
   *[other] { $count } messages wait for this turn to end
}
