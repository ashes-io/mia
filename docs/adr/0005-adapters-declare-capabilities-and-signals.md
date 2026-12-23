# Adapters declare capabilities and signals

Each agent CLI has one adapter that says what the agent can do and turns what the agent reports into a small set of signals: started, working, idle, needs approval, needs answer, failed, exited. The rest of mia depends only on these, in Chat and in Terminal mode alike, and never on which agent it is talking to.

Signals come from protocol events, hooks, extensions, exit codes and OSC 7501, the status sequence some CLIs send to their terminal. Text on the screen or in a reply is never interpreted. An agent that gives no signal is in the state Unknown, and mia holds back anything that would be unsafe to do blindly.
