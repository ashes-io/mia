# Testing

- Every test runs in a Docker container. Nothing is tested on a host.
- Test containers have no route to the internet: they sit on a Docker `internal` network with only the mock API server and each other. Downloads happen while the image is built.
- The agent CLIs under test are the real ones, installed in the image. Whether they exist on any developer's machine is irrelevant.
- Agents talk to a mock API server that speaks their providers' protocols, using dummy keys. Real keys, and host config directories that may hold them, stay out of images, containers, fixtures and logs.
- Each agent is covered beyond the happy path: streaming, tool calls, approvals, multi-turn and resumed sessions, cancellation, API errors, rate limits, timeouts, truncated or malformed streams, and a crashed or missing CLI.
