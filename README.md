# mia

A native desktop workbench where lasting bots put your coding agents to work.

mia is under construction. What it will be is written down in [docs/requirements.md](docs/requirements.md).

## Development

Everything is built and tested in a container without a network. You need Docker and nothing else.

```sh
scripts/setup                 # once: build the image, fetch dependencies
scripts/check                 # formatting, lints and all tests
scripts/box <command>         # any command in the image, e.g. cargo test -p mia-ui

# pictures of every control in both themes and languages
scripts/box cargo run -p mia-ui --example gallery -- out/gallery
# pictures of the window in every state, at four sizes
scripts/box cargo run -p mia-ui --example window -- out/window
```

### Letting an agent use mia

`mia --debug` opens a mia that other programs can see and use, and says so in its window. `mia mcp` is an MCP server with the tools for that, for example in Claude Code:

```sh
mia --debug --data /tmp/mia-to-debug
claude mcp add mia -- mia mcp --data /tmp/mia-to-debug
```

With `--debug` everything that runs as your user can do in mia what you can do there, and so answer what an agent asks you. mia refuses this to the agents it starts and does not tell them of it, but they run as your user too and could get around that. So use it with data of its own, and only while you debug.

[docs/testing.md](docs/testing.md) shows how to try out a change with it.

## Licence

MIT
