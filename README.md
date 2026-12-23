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

## Licence

MIT
