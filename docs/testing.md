# Testing

- Every test runs in a Docker container. Nothing is tested on a host.
- Test containers run with `--network none`. The mock API server (`crates/mock-api`, whose documentation shows how to script it) runs in the same container and is reached over loopback. Downloads happen only while the image is built or dependencies are fetched.
- The agent CLIs under test are the real ones, installed in the image. Whether they exist on any developer's machine is irrelevant.
- The browser under test is a real one too: a pinned Chrome for Testing in the image, on the same private display as in mia. Its pages come from a small site on loopback inside the test program. Tests of pages share one browser, each in a session of its own.
- Agents talk to a mock API server that speaks their providers' protocols, using dummy keys. Real keys, and host config directories that may hold them, stay out of images, containers, fixtures and logs. No request goes to a provider's real API while mia is developed, not even with a dummy key.
- Each agent is covered beyond the happy path: streaming, tool calls, approvals, multi-turn and resumed sessions, cancellation, API errors, rate limits, timeouts, truncated or malformed streams, and a crashed or missing CLI.
- What all agents must do alike is written once, as scenarios in `crates/mia/tests/adapters` that go through the interface of `mia-agents`. A new adapter describes its CLI there and runs all of them; only what is peculiar to it gets tests of its own.
- mia itself is tested as people start, close, kill and quit it in `crates/mia/tests/app`: the real program on desktops that the tests make, with a display, a window manager, a session bus, a tray, messages and a login of their own.
- `git` and `gh` are the real programs too. Repositories are made in temporary folders, and `gh` talks to a server that the tests start (`crates/git/tests/common/github.rs`). Only the engine's own tests have a stand-in for `gh`, which plays what a test has written for it (`crates/engine/tests/stand-in`).
- The package that users get is tested by `scripts/check-package`: installed, started from the menu, put through the same tests and removed, in the image of a computer that has nothing to build with and is about as old as mia allows. It is not a part of `scripts/check`, because the release build before it (`scripts/box scripts/package`) takes many minutes. Run it when `packaging/`, the release profile or a library of the system changes.

## Trying out a change

Tests do not see that something looks wrong or is awkward to use. For that, open mia and use it. It says over MCP what is in its window, takes pictures of it and does there what a user does; `scripts/live` keeps one running in a container of its own, with a project in a new repository and with agents that talk to the mock API:

```sh
scripts/live start                                                       # build it and open it, with new data
scripts/live browser_snapshot '{"page": "mia"}'                          # what is in the window, line by line
scripts/live browser_click '{"page": "mia", "element": 12}'              # 12 is the number at the end of a line
scripts/live browser_fill '{"page": "mia", "element": 14, "text": "阿青"}'
scripts/live browser_press '{"page": "mia", "key": "Control+k"}'
scripts/live browser_wait '{"page": "mia", "present": "button \"Stop\""}'
scripts/live browser_screenshot '{"page": "mia"}' out/live/before.png    # `element` takes a picture of one thing only
scripts/live mia_resize '{"width": 800, "height": 600}'
scripts/live mia_mouse '{"at": 12, "button": "none"}'                    # point at it, click with another button, drag
scripts/live mia_state '{"at": "/sessions"}'                             # what mia knows, as JSON
scripts/live mia_wait '{"at": "/sessions/ID/state", "present": "Idle"}'
scripts/live mia_log                                                     # what has changed in it lately, and complaints
scripts/live mia_transcript '{"session": "ID"}'                          # what was said in a session
scripts/live mia_protocol '{"session": "ID"}'                            # how mia and the agent's program said it
scripts/live mia_command '{"command": {"Session": {"Interrupt": "ID"}}}' # a `Command` of `mia-domain`
scripts/live mia_frames                                                  # how long the window takes to draw
scripts/live mock '{"agent": {"steps": [{"text": "All tests pass."}]}}'  # what an agent gets to hear next
scripts/live stop
```

- `box` is where something is: left, top, width and height, in the pixels of a picture of the whole window. `mia_mouse` takes such places too, as `{"x": 200, "y": 90}`.
- What `mia_state`, `mia_wait`, `mia_log`, `mia_transcript`, `mia_protocol` and `mia_command` do needs no window. Long answers are cut, and say how much there is: ask for a part, or for more with `limit`.
- A tool answers when the window has come to rest. For what an agent does, wait with `browser_wait`: `present` and `absent` take a part of a line.
- `out/live/requests.jsonl` has what the agents have asked the mock API, and `docker logs` of the container what mia has written to its standard error.
- An MCP client uses the same tools through `mia mcp`, which describes them. In a session of mia that command has the tools of the session instead. `mia mcp --data FOLDER` means the mia that was started with `--debug --data FOLDER`.
