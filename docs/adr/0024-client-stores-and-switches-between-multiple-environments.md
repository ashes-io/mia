# The client stores and switches live between multiple environments

Users work across more than one Mia service: their own computer's local service and one or more remote services paired over TLS or a local proxy. Previously, a client could pair only from a brand-new Start screen, kept a single remote target in `device.json`, restarted the window process via `exec()` on connect or disconnect, and terminated the local service with `End::Now` when switching to a remote. That prevented pairing from an already-used local install, made switching between multiple remote computers impossible, and interrupted local background agents.

- **Multi-environment client registry (`device.json`).** The client stores `{ active: EnvironmentTarget, remotes: Vec<StoredTarget> }` directly in `<data>/device.json` (`0o600`, written atomically), where `EnvironmentTarget` is either `Local` ("This computer", always present and non-deletable) or `Remote(DeviceId)`. Re-pairing the same `(address, fingerprint)` replaces the superseded entry and deletes its old keyring key so dead duplicates do not accumulate. When `remotes` is empty and `active == Local`, `device.json` is removed.
- **Per-remote keyring isolation.** Each paired remote keeps its Ed25519 key in the system keyring under `Place::device_key(device_id, service_name)`. Because keyring ownership is keyed strictly by the remote-issued `DeviceId` (UUIDv4), any number of remotes coexist without collision and renaming a saved environment locally never invalidates its key.
- **Live in-window reconnection (`MainWindow::reconnect`).** Switching environments keeps the OS window open in place instead of spawning a new process:
  1. The current `Desk` flushes any dirty window memory (panes, drafts, layout) to its service before disconnecting.
  2. `ActiveConnection` deterministically closes the old `Service` (`Service::close()`), cancels all async follower tasks and window activation subscriptions, and releases its noticeboard and debug socket.
  3. `MainWindow::reconnect` closes open dialogs, resets custom keybindings from the previous environment, rebinds the global picture loader, updates the window title, and replaces `Host` and `Parts` so old watchers, browser views, and agents drop cleanly.
- **Local background work continues uninterrupted.** Switching away from `Local` never stops the local service with `End::Now`. Instead, closing the local window connection lets the local service decide via its normal lifecycle rules: an idle local service exits immediately once no window is attached, while a local service with active sessions, waiting items, planned automations, or incoming remote access keeps running in the background and reattaches instantaneously when the user switches back.
- **In-GUI pairing and always-available recovery.** Users can pair a new remote computer at any time from the side column's environment switcher, `Settings -> Other computers`, or `Ctrl K` (whether currently on `This computer` or another remote), and rename or remove saved remotes in `Settings -> Other computers` or via `mia env`. Unreachable, turned-away, or version-mismatched remotes always keep the environment switcher interactive and offer a one-click return to `This computer` in the warning band and trouble screen without deleting the saved pairing.

## Considered options

- **Process restart (`exec()` / `spawn()`) on every switch:** Simple teardown, but flashes and repositions the OS window on every switch, breaks tiling/compositor placement, and risks killing or racing with a running local service.
- **A separate `environments.json` alongside `device.json`:** Keeps two files for the same concern; using a single clean `EnvironmentRegistry` JSON schema in `device.json` keeps one `0o600` file on disk.
- **Multiple simultaneous windows, one per environment:** Higher complexity across single-instance routing, trays, and debug sockets; live single-window switching satisfies multi-environment work with far less surface area.

## Consequences

- Each environment preserves its own window layout, open panes, and drafts on its own service without cross-contamination.
- CLI `mia connect`, `mia disconnect [--all | NAME]`, and `mia env [use|rename|remove]` operate on the same registry as the GUI.
- Switching to a remote while `--debug` is active degrades gracefully if a busy local background service still holds `debug.sock`.
