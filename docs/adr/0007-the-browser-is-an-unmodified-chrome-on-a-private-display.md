# The browser is an unmodified Chrome on a private display

The built-in browser is a separate Chrome or Chromium program that Mia starts and never changes. It draws on a small Wayland display inside Mia, which only it can reach. Mia paints the finished pictures in its window and passes mouse, keys and input-method text back. Agents and Mia drive the same pages over the DevTools protocol, through a pipe that no other program can open.

Lists, menus, cursors, Chinese input and sound are therefore the browser's own, the desktop around Mia does not matter to it, and security fixes come from its vendor. Mia uses the browser named in the settings, or an installed one, or a copy of Chrome for Testing that the user lets it download from Google. Mia ships none, because Google does not permit that.

## Considered options

- **CEF, compiled in**: a little faster, but every user would download 340 MB, a crash would end Mia, and each fix for Chromium would need a release of Mia.
- **A headless Chrome that sends screenshots**: the usual way. It needs three times the processor time and answers five times later, its pictures lose colour detail, and lists, menus and cursors are missing. Nor is it kept as a fallback: the private display needs nothing of the desktop around Mia, so no machine would use the fallback, and it would be a second way through everything that shows a page.

## Consequences

- Mia maintains a small Wayland server. A test with a current Chrome shows when that stops being enough.
- Keys reach a page through the protocol, past the browser, so its own shortcuts do not exist. Mia offers those that make sense.
- One program serves all sessions. Those with lasting logins share its profile; every other one has a separate part of it that is gone when the program ends or the session does.
- Without a sandbox the browser does not start. Mia says what is missing and never switches the sandbox off.
