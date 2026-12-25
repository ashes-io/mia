# Whoever debugs Mia uses it as a user does

An agent that works on Mia has to see what it has made and to try it out. `mia --debug` lets it: `mia mcp`, started outside of any session, offers the tools that agents have for the pages of the browser, and Mia's own window is one more page.

What is in the window is what it tells a screen reader, read through the support that gpui-kit has for tests, and the mouse and the keys go in as events of the window. So neither the window nor the engine has code for debugging, and what an agent cannot find there, a blind user cannot find either. This support is in every Mia that is built and does nothing until somebody looks. Pictures come from the X server, because GPUI cannot draw into memory on Linux.

It has a socket of its own, which exists only with `--debug`. Mia refuses every program that descends from it, because an agent could otherwise answer its own questions. That is no wall, since agents run as the user too; `--help` and the README say so.

What no window shows comes from the service alone: what Mia knows, its log, and what Mia and an agent's program say to each other, which is kept only with `--debug`. Secrets are left out where these are made, and not looked for afterwards. Of the settings only those parts are told that are known to hold none, and the message that gives an agent the key to Mia is kept without it.

## Considered options

- **The driver that gpui-kit has for this**: an environment variable turns it on in any Mia, and it knows elements only by their names in the code.
- **AT-SPI, as screen readers use it**: needs a session bus and a Mia that believes in a screen reader, and has no pictures.
- **Pictures and `xdotool` alone**: whoever uses them guesses places from pixels.
