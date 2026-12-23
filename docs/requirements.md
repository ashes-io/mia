# Product requirements

What the user has asked mia to be. Changing any of these is the user's decision.

- mia is a desktop workbench for coding agents, in the spirit of Orca and Mira. Their **bot** feature is the core of the product; everything else supports it.
- It is written in Rust with a natively rendered GUI: GPUI or a comparable framework, never a web UI or webview.
- It supports the mainstream agents: Codex, Claude Code, Pi and Antigravity CLI (`agy`), with room to add more.
- Agents keep their own sign-in. mia drives each CLI as the user has already configured it, and has no login or credential screens.
- Visual quality counts as much as function: the workbench has to be beautiful as well as complete.
