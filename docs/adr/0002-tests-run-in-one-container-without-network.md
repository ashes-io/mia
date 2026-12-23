# Tests run in one container without a network

Tests need real agent CLIs, a mock API server and a display, but no internet. Everything runs in a single container started with `--network none`: the mock server listens on the container's own loopback address, next to the CLIs and mia itself.

This isolates more strictly than an internal Docker network, because no route exists at all, and it lets test runs go side by side without sharing addresses.

## Considered options

- **A Docker `internal` network with one container per part**: closer to a deployment, but mia is a desktop app whose parts share a machine anyway, and each run would need its own network and subnet.
