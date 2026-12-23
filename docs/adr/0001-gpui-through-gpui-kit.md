# GPUI through gpui-kit, with our own terminal pane

mia needs a native interface with embedded terminals, long streaming chats and Chinese input on X11. We use GPUI through `gpui-kit` with its `gpui-fast` engine, and draw terminals ourselves on top of `alacritty_terminal`. This combination ran both session modes in a container without network or GPU, and its licences suit an MIT app.

## Considered options

- **The official `gpui` engine**: loses the X11 input method whenever a text field has focus at startup. `gpui-fast` has one of the two causes fixed; we patch the other. Going back is one feature switch.
- **Zed's terminal crates**: GPL-3.0-or-later.
- **`libghostty-vt`**: needs Zig to build on Linux. Second choice if inline images become important.
- **Freya**: the runner-up, with a far smaller user base and no display of text being composed.

## Consequences

- Versions are pinned exactly, because GPUI is pre-1.0 and `gpui-kit` releases weekly.
- We carry a small patch to `gpui-fast-linux` until upstream fixes the caret report that arrives before the input method is ready.
