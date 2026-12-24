# The look after Orca and Mira

PROTOTYPE, throwaway: a drawing of mia's main views, made to settle how they look. The rules that came out of it are in `docs/design.md` on `main`; nothing here is part of the product.

- `look/pictures`: every scene, light and dark. `work` is a bot with its panel, `split` shows several agents at once, `overview` all of them; `inbox`, `settings` and `start` the pages.
- `look/style.css`: the exact colours, sizes, radii and shadows.
- `look/build.py`: draws the scenes into `look/out`. `sh(k)` has the shapes of the emblems as paths, `em` their ground and light, `gl` the signs for states, `ti` the icons for kinds of work, `tt` the tiles in the settings.
- `look/contrast.py`: measures text against every surface.

To draw them again: `mkdir look/out look/fonts`, put `figtree-latin-wght-normal.woff2` (npm `@fontsource-variable/figtree`) and `JetBrainsMono-Regular.ttf` into `look/fonts`, unpack npm `@fluentui/svg-icons` into `look/fluent`, have Playwright's headless Chromium, and run `python3 look/build.py [scene…]`.
