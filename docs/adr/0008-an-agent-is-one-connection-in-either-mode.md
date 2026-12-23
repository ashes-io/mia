# An agent is one connection in either mode

Opening an agent yields a connection: input, interruptions, answers and settings go in, and updates come out. It is the same whether the session is shown in Chat or in Terminal, and everything about how the CLI is reached stays behind it: its process, its protocol, its handshake, its waiting hooks, or a server that it shares with its own interface. In Terminal the caller lends the adapter a way to start a program on a terminal, and passes on what the agent's hooks say. There the agent shows its work and keeps its transcript itself, so the updates are fewer: signals, the name of the conversation, what was taken of the input, what the user is asked, and changes of the permission mode.

What an agent says is told in two forms. An entry of the transcript is complete, makes sense by itself and is stored. All that is still going on, such as half a sentence or a running tool, is only an update to the live state, which is never stored.

## Considered options

- **Adapters that only translate**, with functions from the CLI's lines and hooks to plain data, and an engine that owns every process: easy to test, but the engine would have to know about handshakes, waiting hooks and second connections, and an agent that is reached in a new way would change it.
- **Storing every update**: a replay would be exact, but a long answer would leave thousands of entries that say nothing by themselves.
