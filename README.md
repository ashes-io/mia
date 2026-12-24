# The look after Orca and Mira

PROTOTYPE, throwaway: a drawing of mia's main views, made to settle how they look. The rules that came out of it are in `docs/design.md` on `main`; nothing here is part of the product, except the portraits, which mia takes over.

- `look/pictures`: every scene, light and dark. `work` is a bot with its panel, `panes` several agents at once, `drag` one of them being moved, `overview` all of them, `changes` a session in the terminal with its changes, `messages`, `auto`, `inbox`, `settings` and `start` the pages, `bot` the profile of one, `faces` the choice of a portrait, `search` the search; `portraits` both sets.
- `look/portraits/people` and `look/portraits/animals`: 24 characters each as WebP: `portrait` (288 pixels) from 33 on, `small` (128) below that, `bust` (288) without a ground, for banners. `look/portraits/tones.tsv` has the colours of the banner of each.
- `look/portraits/source`: where they come from. `cast.tsv` describes the characters, `sheet.py` turns twelve of them into one request to an image generator (Google's, through the Antigravity CLI), the four sheets are its answers. `split.py` cuts a sheet into panels, `hat.py` completes three figures cut off at the top, `finish.py` takes each off its ground (with `isnetis.onnx` of `skytnt/anime-seg`, Apache-2.0) and sets it on that of `tones.tsv`.
- `look/teams.py`: the views of teams, how one begins, and lineups.
- `look/logo`: mia's mark without a ground for its own window, and as an icon for the desktop. `geo.py` computes the three pieces.
- `look/style.css`: the exact colours, sizes, radii and shadows. A rule further down replaces one of the same name above.
- `look/build.py` with `look/parts.py`: draws the scenes into `look/out`.
- `look/contrast.py`: measures text against every surface.

To draw them again: `mkdir look/out look/fonts`, put `figtree-latin-wght-normal.woff2` (npm `@fontsource-variable/figtree`) and `JetBrainsMono-Regular.ttf` into `look/fonts`, unpack npm `@fluentui/svg-icons` into `look/fluent`, have Playwright's headless Chromium, and run `python3 look/build.py [scene...]`.
