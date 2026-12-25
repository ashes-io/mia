# One process with an optional window

> Replaced by [a service does the work, and windows are its clients](0013-a-service-does-the-work-and-windows-are-its-clients.md).

Bots have to keep working while Mia's window is closed. The engine runs inside the one Mia program, on its own threads, and the window is only a view of it: closing the window leaves everything running, and starting Mia again shows the window. When nothing goes on that could finish without the user, there is nothing to leave running, and closing the window ends Mia.

State is saved before it is acted on and agents can be resumed by their own session id, so a crash of the interface costs an interrupted turn and no data.

## Considered options

- **A background service with a separate interface**: would survive a crash of the interface, but needs a second protocol between the two, version checks and its own installation.
