# Which native Rust GUI framework can carry mia?

Researched and tested on 2026-12-23. Everything under "What we ran" was run for this document. Everything else was read, and links to its source.

## Answer

**GPUI, through `gpui-kit` 1.1.0 with its `gpui-fast` engine, and `alacritty_terminal` 0.26.0 behind a terminal pane mia writes itself.**

Both session modes work today in a container with no network and no GPU:

- **Embedded terminal.** bash, vim, htop, Claude Code and Codex ran on real PTYs, several at once. Colour, wide Chinese text, emoji, selection, paste, mouse, resize, scrollback and Chinese input all work. While `yes` flooded one terminal, the window kept 62 frames a second and never stalled for more than 12 ms.
- **Chat view.** A 2,000-turn Markdown transcript opened at once, a long reply streamed into it at 42–50 frames a second, and nothing moved for a reader scrolled further up.

**One bug must be patched.** On X11, both GPUI engines can lose the input method for the whole session if a text field is focused at startup. Our fix is five lines ([patch](gui-framework/patches/gpui-fast-linux-0.1.24-xim-caret.patch)). Without it, an app that opened with the cursor in a text field could not take Chinese input in any of our starts.

| Embedded terminals, composing Chinese | Long chat, streaming |
| --- | --- |
| ![Three embedded terminals](gui-framework/terminals.png) | ![A streaming reply in a long transcript](gui-framework/chat.png) |

Also captured: [dark theme](gui-framework/chat-dark.png), and [Claude Code beside Codex](gui-framework/agents.png).

## Versions to pin

| Piece | Version | Licence |
| --- | --- | --- |
| `gpui-kit` (pulls in `gpui-component`, `gpui-base`) | 1.1.0 | Apache-2.0 |
| `gpui-fast` and its platform crates | 0.1.24 | Apache-2.0 |
| `alacritty_terminal` | 0.26.0 | Apache-2.0 |
| Rust | 1.100.1 | |

```toml
gpui-kit = { version = "=1.1.0", default-features = false, features = ["gpui-fast", "component", "assets", "x11"] }
alacritty_terminal = "=0.26.0"

[patch.crates-io]
gpui-fast-linux = { path = "vendor/gpui-fast-linux-0.1.24" }
```

**Licences are clean for an MIT app.** The Linux build compiles 534 crates and none requires the GPL. The only copyleft crate is `option-ext` (MPL-2.0, which covers its own files only). `self_cell` offers Apache-2.0 or GPL-2.0; take Apache-2.0. Counted with `cargo tree` on the spike's lock file.

## How the GPUI crates relate

The leads in the ticket were out of date.

- **`gpui` 0.3.0** (2026-12-09) is Zed's official release. It now lives in [its own repository](https://github.com/zed-industries/gpui), separate from Zed. It is pre-1.0 and [releases can break APIs](https://github.com/zed-industries/gpui/blob/main/docs/src/reference/versioning.md). The previous release, 0.2.2, was 14 months earlier ([crates.io](https://crates.io/crates/gpui/versions)).
- **`gpui-kit` 1.1.0** (2026-12-21) is the renamed longbridge/gpui-component. It pins a matching GPUI and re-exports it with 75+ components ([README](https://github.com/longbridge/gpui-kit#readme)). It released weekly through November and December.
- **`gpui-fast` 0.1.24** is Longbridge's fork of GPUI, which `gpui-kit` supports as an alternative engine behind the same API. Our spike compiles against either engine by switching one feature.
- **Others.** `gpui-ce` 0.3.0 is a community fork that is [deliberately diverging](https://github.com/gpui-ce/gpui-ce#readme). `gpui-box` and `gpui-standalone` are small third-party copies (354 and 51 downloads in 90 days). We see no reason to use them.

**Why Fast and not the official engine:** Fast already fixes one of the two input-method bugs below. If Fast is ever abandoned, moving back means changing one feature and patching both.

## The Chinese input bug

GPUI talks to fcitx5 and IBus on X11 through a protocol called XIM, which starts with a handshake. If GPUI sends anything about an input context before the handshake ends, fcitx5 answers with an error, and GPUI then [drops the input method until the app restarts](https://github.com/zed-industries/gpui/issues/124). There are two such places:

| Trigger | `gpui` 0.3.0 | `gpui-fast` 0.1.24 |
| --- | --- | --- |
| The window gets focus | broken | [fixed](https://github.com/longbridge/gpui-fast) (`src/fast/xim.rs`) |
| A focused field reports its caret position | same code | broken, **fixed by our patch** |

What we measured with fcitx5 5.1.12 and Pinyin:

| Build | Result |
| --- | --- |
| Official engine | Input method dead. The Enter meant to confirm the pinyin sent the message instead |
| Official engine, window opened 1.5 s late | Works, but only hides the race |
| Fast, text field focused at startup | Dead in 3 of 3 starts |
| Fast with our patch | Works in 3 of 3 starts, and 6 of 6 times in the terminal |

Mixed commits such as `中文ABC` and `𠮷野abc` arrive whole. Two related upstream bugs are still open and worth watching: [a crash on malformed input-method text](https://github.com/zed-industries/gpui/issues/831), and [reconnecting after an error](https://github.com/zed-industries/gpui/pull/895).

## Terminal emulator cores

| Core | Version | Licence | Verdict |
| --- | --- | --- | --- |
| **`alacritty_terminal`** | 0.26.0 | Apache-2.0 | **Ran it.** Pure Rust; includes the PTY, its read loop, selection, scrollback, mouse modes and the Kitty keyboard protocol. No inline images |
| `libghostty-vt`, `ghostty-vt` | 0.2.2, 0.9.0 | MIT or Apache-2.0; Apache-2.0 | Best second choice; adds Kitty images. On Linux it [builds with Zig 0.17](https://crates.io/crates/ghostty-vt), and you bring your own PTY. Two competing bindings |
| `rio-vt` | 0.5.32 | MIT | [Terminal core from Rio](https://crates.io/crates/rio-vt), used by Freya. Younger; not tried |
| `wezterm-term` | 0.1.0 | MIT | Not on crates.io; only a third-party fork is (`tattoy-wezterm-term`, July 2025) |
| `vt100` | 0.18.1 | MIT | [A parser and screen model](https://crates.io/crates/vt100), with no PTY or selection. Useful for asserting on CLI output in tests |

Ready-made GPUI terminals do not fit:

- `gpui-libghostty` 0.4.2-rc.1 (MIT) [calls itself alpha and supports only macOS and Wayland](https://github.com/behzade/gpui-libghostty#readme), and mia's user is on X11.
- `gpui-terminal` 0.1.0 and `sigmadock-terminal` 0.1.2 are built for GPUI 0.2.
- Zed's [`terminal`](https://github.com/zed-industries/zed/blob/main/crates/terminal/Cargo.toml) and [`terminal_view`](https://github.com/zed-industries/zed/blob/main/crates/terminal_view/Cargo.toml) are **GPL-3.0-or-later**, so mia cannot use them. We read only their licence lines, not their code.

So mia owns its terminal pane. Ours is about 950 lines with tests ([`terminal.rs`](gui-framework/src/terminal.rs)), written from the public APIs.

## Other frameworks

| Framework | Latest release | Licence | Why not first |
| --- | --- | --- | --- |
| **Freya** (runner-up) | 0.5.4, 2026-11-22 | MIT | [Has](https://github.com/freya-rs/freya#readme) Markdown, a code editor, a terminal, virtual lists and headless screenshots. Its code editor [does not show composing text](https://github.com/freya-rs/freya/issues/2248). Far smaller user base |
| Iced | 0.14.0, 2025-12-07 | MIT | Good text, input-method and [test support](https://github.com/iced-rs/iced/blob/master/CHANGELOG.md), but [no virtualised list widget](https://github.com/iced-rs/iced/issues/3429). Calls itself experimental |
| egui | 0.38.1, 2026-12-15 | MIT or Apache-2.0 | Healthy and testable. Immediate mode, and the app must [supply Chinese fonts or add a font provider](https://github.com/emilk/egui/blob/main/examples/custom_font/src/main.rs) |
| Slint | 1.19.1, 2026-11-24 | [GPL-3.0, royalty-free or commercial](https://github.com/slint-ui/slint/blob/master/LICENSE.md) | Every option adds terms on top of MIT. Rich text is a [subset of Markdown](https://github.com/slint-ui/slint/blob/master/internal/compiler/builtin_elements.rs) |
| Xilem | 0.5.0, 2026-12-03 | Apache-2.0 | [Describes itself as experimental](https://github.com/linebender/xilem#readme) |
| Floem | 0.2.0, 2024-11-14 | MIT | No release for two years |
| Makepad | 1.0.0, 2025-05-13 | MIT or Apache-2.0 | No release for 19 months, though the repository is active |

We did not build any of these, because the front-runner passed. Versions are from crates.io.

## What we ran

The app, scripts and Dockerfile are in [`gui-framework/`](gui-framework). The container had 8 CPUs, `--network none`, no GPU device, Xvfb at 1440×900, and Mesa's software Vulkan driver (lavapipe, LLVM 19.1.7).

### Terminal checks

[`drive-terminals.sh`](gui-framework/drive-terminals.sh) sends real X11 mouse and keyboard events. The programs inside the terminals write down what they received, and the script compares that.

| Check | Result |
| --- | --- |
| Chinese through fcitx5, candidate window at the cursor | pass |
| Bracketed paste: pasted lines wait for Enter | pass |
| Drag selection to the primary selection; Ctrl+Shift+C to the clipboard | pass |
| Mouse press, release and wheel reports | pass |
| Resize reaches the program (69×45 to 57×36 cells) | pass |
| Ctrl+C stops `yes`; the next command runs 0.2 s later | pass |
| 24-bit, 256 and 16 colours, text styles, wide characters, emoji, box drawing | looks right |
| Block, underline and hollow cursors, scrollback, vim's alternate screen and return | looks right |
| Claude Code 2.1.357 and Codex 0.180.0 start screens | look right; Codex reacts to keys |

The bar cursor, Kitty keyboard keys beyond Enter, Escape and modified letters, and mouse dragging inside a program are written but were not driven.

The agents got no further than their first screens. Offline, Claude Code's first run exits and Codex asks for a sign-in. Going further needs the mock API server.

### Speed, with software rendering

| Case | Frames per second | Drawing a frame (median) | Longest stall |
| --- | --- | --- | --- |
| `yes` flooding one of three terminals | 62 | 1.8 ms | 12 ms |
| `cat` of a 106 MB file (3.4 s) | 62 | 1.8 ms | 15 ms |
| Reply streaming at the end of 2,000 turns | 42–50 | 3 to 8 ms | 14 ms |
| Scrolling back through that transcript | follows the wheel | 3.6 ms | 14 ms |

- "Stall" is how late a 5 ms timer fired on the interface thread. Startup is excluded; the first second stalls for about 0.9 s while fonts load.
- A command typed into another terminal during the flood finished in 18–108 ms.
- Memory was 234 MB at start and 283 MB after streaming and scrolling. That includes the software GPU driver.
- Drawing slows as **one** streamed message grows: 3 ms when short, 8 ms at about 14,600 characters. Split very long replies into several rows.

### Build times

Eight jobs, no network, everything already downloaded.

| Build | Debug | Release |
| --- | --- | --- |
| From nothing | 99 s | 167 s |
| After changing the terminal pane | 9.9 s | 4.3 s |
| After changing only the chat app | 2.2 s | 4.0 s |

### Container recipe

The [Dockerfile](gui-framework/Dockerfile) lists every system package. Run from `docs/research/gui-framework`; the container user has uid 1000 and must be able to write there.

```sh
docker build -t gui-spike - < Dockerfile
run="docker run --rm -v $PWD:/work -v gui-cargo:/usr/local/cargo/registry -v gui-target:/cargo-target"

$run gui-spike bash -c './vendor.sh && cargo fetch --locked'      # the only step that needs the network
$run --network none gui-spike cargo test --offline --locked
$run --network none gui-spike cargo build --offline --locked --release
$run --network none gui-spike ./drive-terminals.sh /cargo-target/release/terminals out
$run --network none gui-spike ./drive-transcript.sh /cargo-target/release/gui-spike out
```

No GPU variables are needed: GPUI looks for a hardware adapter, finds none, and accepts the software one. `XMODIFIERS=@im=fcitx` turns on the input method. `RUST_LOG=gpui_renderer_wgpu=info` prints the adapter it chose.

## Testing support

Three levels work in a container. Use the first two for most tests.

1. **Simulated window**: `#[gpui_kit::test]` with `TestAppContext`. Types, clicks and scrolls on real components and checks their state. Fast, with no display or renderer. [Guide](https://github.com/longbridge/gpui-kit/blob/main/website/docs/test.md).
2. **Offscreen pixels**: `HeadlessAppContext` with `current_headless_renderer`. Real text and a real PNG, still with no display server. Both this and level 1 are in the spike's tests. The next GPUI release [replaces it with `TestAppContext::builder()`](https://github.com/zed-industries/gpui/blob/main/release_notes/breaking/headless-test-context.md).
3. **The real app under Xvfb**, driven by `xdotool`. Needed for the input method, the clipboard and window focus.

`gpui-kit` also has a [`driver` feature](https://github.com/longbridge/gpui-kit/blob/main/website/docs/driver.md) that controls the running app through text commands. Finding, clicking and typing worked, even with no display. Its `screenshot` command failed on X11: "not implemented for this platform". Use ImageMagick's `import`, or level 2.

GPUI's own CI [drives real X11 windows under Xvfb and Mesa](https://github.com/zed-industries/gpui/blob/main/.github/workflows/platform.yml) too.

### Traps we hit

- Debug builds read icons from the cargo registry at run time. Mount the registry volume, or icons vanish.
- `use gpui_kit::*` replaces Rust's `#[test]` with GPUI's. Import `core::prelude::v1::test` in test modules.
- Install `fonts-dejavu-core`, or offscreen code renders in a proportional font.
- fcitx5 notices an app only at its first key press, so tests must type something before switching to Pinyin.
- `xdotool type` can drop Chinese characters. Use the input method or shell escapes.

## Risks

1. **We depend on a patched crate** until the caret fix is released. It should be offered to `longbridge/gpui-fast`; we have not contacted them.
2. **The framework moves fast.** Pin exact versions and upgrade on purpose. GPUI makes no stability promise before 1.0.
3. **mia owns the terminal.** Still to build: box characters drawn as shapes (font glyphs leave faint seams), clickable links, search, cursor blinking, the rest of the Kitty keyboard protocol, and possibly inline images.
4. **Older Mesa drivers can show a blank window.** [Reported with Mesa 22 and 23](https://github.com/zed-industries/gpui/issues/192). Mesa in Debian 13 works.

**Not tested:** a real GPU, a real desktop session, Wayland, IBus, high-DPI scaling, macOS, Windows, and sessions lasting hours.
