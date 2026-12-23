# The browser is an unmodified Chrome on a private display

The built-in browser is a separate Chrome or Chromium program that mia starts and never changes. It draws on a small Wayland display inside mia, which only it can reach. mia paints the finished pictures in its window and passes mouse, keys and input-method text back. Agents and mia drive the same pages over the DevTools protocol, through a pipe that no other program can open.

Lists, menus, cursors, Chinese input and sound are therefore the browser's own, the desktop around mia does not matter to it, and security fixes come from its vendor. mia uses the browser named in the settings, or an installed one, or a copy of Chrome for Testing that the user lets it download from Google. mia ships none, because Google does not permit that.

## Considered options

- **CEF, compiled in**: a little faster, but every user would download 340 MB, a crash would end mia, and each fix for Chromium would need a release of mia.
- **A headless Chrome that sends screenshots**: the usual way. It needs three times the processor time and answers five times later, its pictures lose colour detail, and lists, menus and cursors are missing. It remains the fallback behind the same interface.

## Consequences

- mia maintains a small Wayland server. A test with a current Chrome shows when that stops being enough.
- Without a sandbox the browser does not start. mia says what is missing and never switches the sandbox off.
