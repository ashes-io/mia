# Testing

- Every test runs in a Docker container. Nothing is tested on a host.
- Test containers run with `--network none`. The mock API server (`crates/mock-api`, whose documentation shows how to script it) runs in the same container and is reached over loopback. Downloads happen only while the image is built or dependencies are fetched.
- The agent CLIs under test are the real ones, installed in the image. Whether they exist on any developer's machine is irrelevant.
- The browser under test is a real one too: a pinned Chrome for Testing in the image, on the same private display as in mia. Its pages come from a small site on loopback inside the test program. Tests of pages share one browser, each in a session of its own.
- Agents talk to a mock API server that speaks their providers' protocols, using dummy keys. Real keys, and host config directories that may hold them, stay out of images, containers, fixtures and logs. No request goes to a provider's real API while mia is developed, not even with a dummy key.
- Each agent is covered beyond the happy path: streaming, tool calls, approvals, multi-turn and resumed sessions, cancellation, API errors, rate limits, timeouts, truncated or malformed streams, and a crashed or missing CLI.
- What all agents must do alike is written once, as scenarios in `crates/mia/tests/adapters` that go through the interface of `mia-agents`. A new adapter describes its CLI there and runs all of them; only what is peculiar to it gets tests of its own.
- `git` and `gh` are the real programs too. Repositories are made in temporary folders, and `gh` talks to a server that the tests start (`crates/git/tests/common/github.rs`). Only the engine's own tests have a stand-in for `gh`, which plays what a test has written for it (`crates/engine/tests/stand-in`).
