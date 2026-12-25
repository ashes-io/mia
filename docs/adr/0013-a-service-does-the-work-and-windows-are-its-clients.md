# A service does the work, and windows are its clients

The user wants Mia to have a front and a back, so that closing the interface, in whatever way it closes, does not touch what is running. Mia is therefore two processes of the same program. The **service** has the engine with its data, the agents and their terminals, the tools they call, the browser, the automations, the notifications and the icon in the tray. It needs no display and draws nothing. A **window** draws, and has nothing that would be missed: it shows what the service tells it and asks the service for the rest.

This replaces "One process with an optional window". That one kept the work going when the window was closed, but a crash of the interface, of the graphics driver or of the display server took everything with it.

- **Starting.** `mia` starts the service if none runs for this data folder, detached from the window, the terminal and the desktop that started it, in the environment of the login shell, and then opens a window. Closing the window ends the window's process.
- **Ending.** The service ends when the user quits Mia, when the session of the desktop ends, or by itself when there is no window, nothing at work and nothing planned. Starting again is quick and shows everything as it was.
- **The link** (what carries it is replaced by "Windows reach the service over WebSocket, here and from afar") is a Unix socket that belongs to the user alone. What goes over it are the types that window and engine already share. A follower hears first how things are and then what has changed, so a window can come, go and come back at any time, and more than one may be open. What is large, such as the picture of a page, goes over as shared memory.
- **One version.** Both ends are the same program, and say so when they meet. After an update an older service is asked to end as soon as nobody is at work, and the new one takes over its sessions. There is no promise between versions.
- **If the service breaks**, windows say so, start it again, and it recovers as after a power cut.

## Considered options

- **One process with an optional window**, as before: no second protocol, but the work is only as safe as the interface.
- **A service of the system**, installed and started by systemd: starts before anybody logs in, but needs to be installed with rights that Mia does not ask for, and does not have the environment in which the user's agents work.
- **HTTP on a local port**: any page in a browser and any user of the machine could reach it, and it would need a secret to keep them out.

## Consequences

- `mia-ui` does not change: a window implements its `Host` over the link instead of on the engine.
- The service must not depend on GPUI, and the crates say so by what they depend on.
- What a window shows of a terminal and of a page arrives over the link, so typing and scrolling there are measured, not assumed to be fast.
- Secrets stay in the service: a secret goes over the link once, towards the service, and never back.
