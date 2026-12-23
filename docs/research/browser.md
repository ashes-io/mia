# Which engine can power a built-in browser in a native Rust app?

Researched and tested on 2026-12-23. The user ruled out WebKitGTK, WPE and Servo: the engine is Chromium-based. What was open is how Chromium comes in: a Chrome or Chromium program driven from outside, or CEF compiled into mia.

**[ran]** marks what was run for this document, always in containers without internet or GPU. **[read]** marks what comes from the linked source. **[proposal]** marks design that was not built.

## Answer

**Run the user's own, unmodified Chrome or Chromium as a separate process. Let it draw on a small private Wayland display inside mia, and drive it over a DevTools pipe.**

```
 agent CLI ── MCP or Pi extension ──► mia's tools ──┐
                                                    ├─ DevTools protocol, pipe ──► Chrome, own profile
 user ── mouse, keys, input method ──► browser pane ┤                               │
                                          ▲         └─ private Wayland socket ──────┤ input
                                          └────────── finished pictures ◄───────────┘
```

- **The browser thinks it is on an ordinary desktop.** mia is that desktop: it takes each finished picture from shared memory, paints it in a GPUI view, and passes mouse, keys and input-method text back. Selection lists, menus, cursors, Chinese input and sound are the browser's own and need no rebuilding.
- **Agents use the same page at the same time** through the pipe. Because mia alone holds the pipe and the display, it can decide at any moment whether the agent or the user is in control.
- **It works the same on X11 and Wayland**, because the desktop only ever sees mia's window.
- **Security fixes arrive from the browser's vendor**, not from a mia release.

It is not the obvious way to do it. The obvious way, a headless Chrome that sends screenshots (a screencast), works too and is the fallback. But it costs about three times the processor time and five times the delay, and it leaves out lists, menus and cursors.

| Page that changes on every frame, 1280×800 | Pictures a second | Press to picture | Processor cores | Picture |
| --- | --- | --- | --- | --- |
| **Chrome on the private display** | 60 | 5 ms | 0.4 | exact |
| Headless Chrome, screencast | 56 | 26 ms | 1.1 | JPEG |
| CEF, off-screen | 60 | 3 ms | 0.4 | exact |
| **The same at double density:** private display | 60 | 11 ms | 0.9 | exact |
| screencast | 42 | 57 ms | 3.0 | JPEG |
| CEF | 60 | 4 ms | 0.9 | exact |

**It was proven to the last step, in a GPUI window.** [`pane/`](browser/pane/src/main.rs) shows a live page beside native controls, with the same `gpui-kit` 1.1.0 and `gpui-fast` that mia uses. Pressing, scrolling, Chrome's own menu and typing Pinyin through fcitx5 all work.

| Typing Pinyin into a web page in a GPUI window | The browser's own list, at double density |
| --- | --- |
| ![A GPUI window with a web page; the candidate list opens under the caret](browser/pane-chinese.png) | ![A GPUI window at double density with the page's selection list open](browser/pane-list-2x.png) |

## The two ways to bring Chromium in

| | Chrome as a program | CEF with off-screen rendering |
| --- | --- | --- |
| What mia links | nothing; it starts a process | `libcef.so`, 1.49 GB with symbols, 285 MB stripped [ran] |
| Download | none if a browser is installed; else 209 MB [ran] | 340 MB for every user [ran] |
| Who delivers security fixes | the browser's vendor, for an installed one | mia, by shipping a new build each time |
| Fixes on the day of this test | Chrome 159.0.8154.112, released 2026-12-17 ([release history](https://versionhistory.googleapis.com/v1/chrome/platforms/linux/channels/stable/versions/all/releases)) | 158.0.7, from 2026-12-03 ([builds](https://cef-builds.spotifycdn.com/index.html)); the `cef` crate 158.1.1 is tied to it |
| Video | H.264, AAC, MP3, VP9, AV1 [ran, Chrome for Testing] | MP3, VP9, AV1, but **no H.264 or AAC** in the ready-made builds [ran] |
| Crash of the browser | mia notices in 11–23 ms and goes on [ran] | the browser process **is** mia and its crash ends mia, unless mia moves CEF to a helper process and builds its own channel for pictures and input |
| Sandbox | the browser's own setup | mia's own program needs the same permission ([CEF sandbox notes](https://github.com/chromiumembedded/cef/blob/master/docs/sandbox_setup.md)) |
| Selection lists, menus | appear by themselves as extra pictures [ran] | list arrives as a second picture [ran]; menus are the app's job ([render handler](https://github.com/chromiumembedded/cef/blob/master/include/cef_render_handler.h)) |
| Agent tools | DevTools protocol over a private pipe [ran] | the same protocol through CEF's API |
| Rust side | own pipe client (170 lines) and `smithay` | [`cef`](https://github.com/tauri-apps/cef-rs) 158.1.1, unsafe callbacks |
| Licence | nothing redistributed | CEF is BSD; fine to ship |

**CEF is the fastest and still loses.** It paints at 60 frames a second with the least processor time of all. But it puts a browser engine inside mia's own process, makes every user download it, and turns each Chromium security fix into a mia release. CEF follows [only every second Chromium version, with about two weeks of full fixes each](https://github.com/chromiumembedded/cef/blob/master/docs/branches_and_building.md) and a slower long-term branch, while Chrome ships a new major version [every two weeks](https://developer.chrome.com/blog/chrome-two-week-release) and fixes in between. mia would open arbitrary pages for agents, which is the last place to be weeks behind.

CEF's one unique advantage, handing over frames as GPU buffers, has no use here today: on Linux, GPUI can only paint images from memory. Its surface element [exists for macOS only](https://github.com/longbridge/gpui-fast) (`src/elements/surface.rs`) [read].

## What we measured

All on one shared virtual machine (12 threads of an AMD Ryzen 7 8845HS), page of 1280×800 CSS pixels, everything drawn in software. "Motion" is a page that changes on every frame; "photo-like" fills it with a moving, grainy picture. "Cores" is processor time per second.

| Way | Density | Content | Pictures/s | Delay, median and 95 % | Cores, browser + viewer | Size of a picture |
| --- | --- | --- | --- | --- | --- | --- |
| **Private display** | 1× | motion | 60 | 4.5 / 5.5 ms | 0.34 + 0.07 | 4 MB in shared memory |
| | 1× | photo-like | 60 | | 0.44 + 0.08 | |
| | 2× | motion | 60 | 10.6 / 12.4 ms | 0.77 + 0.14 | 16 MB in shared memory |
| | 2× | photo-like | 60 | | 1.00 + 0.20 | |
| **Screencast**, JPEG 80 | 1× | motion | 56 | 26 / 36 ms | 1.00 + 0.12 | 104 kB |
| | 1× | photo-like | 61 | 25 / 35 ms | 1.12 + 0.13 | 94 kB |
| | 2× | motion | 42 | 57 / 63 ms | 2.65 + 0.31 | 278 kB |
| | 2× | photo-like | 41 | 57 / 65 ms | 2.78 + 0.34 | 369 kB |
| **Screencast**, PNG | 1× | motion | 56 | 25 / 34 ms | 1.18 + 0.17 | 338 kB |
| | 1× | photo-like | 60 | 25 / 34 ms | 2.72 + 0.60 | 1.6 MB |
| | 2× | motion | 42 | 55 / 61 ms | 2.99 + 0.40 | 1.0 MB |
| | 2× | photo-like | 23 | 54 / 60 ms | 4.39 + 0.93 | 5.3 MB |
| **CEF off-screen** | 1× | motion | 60 | 3 / 4 ms | 0.30 + 0.06 | 4 MB |
| | 1× | photo-like | 60 | | 0.36 + 0.06 | |
| | 2× | motion | 60 | 4 / 5 ms | 0.74 + 0.12 | 16 MB |
| | 2× | photo-like | 60 | | 0.89 + 0.13 | |

The display and CEF rows ran while the machine was at least 75 % idle, and a second round agreed. The screencast rows ran once at a load of 2 to 4, and `chrome-headless-shell` gave nearly the same numbers. The motion page shows only 54–56 different pictures a second in every way of capturing. Under heavy load from other work the private display still gave 60 pictures a second at 1×, with 18–24 ms delay, and 32–34 at 2×.

- **Delay** is from sending a mouse press until a picture with the page's answer is in mia's memory. Drawing mia's own window comes on top.
- **In the GPUI window** (page of 1040×766) all 60 pictures a second were painted, and about 20 ms passed from the mouse event to painting the answer, while other work loaded the machine. GPUI itself took 1.3 cores, because it also drew in software. At double density that software drawing was the limit: 31 a second. A machine with a GPU was not available; there GPUI's share should shrink to copying the picture to the GPU, 1 GB a second at 2× [estimate].
- **The screencast has a quality problem as well.** Its JPEG halves the colour resolution at every quality setting ([`page_handler.cc`](https://source.chromium.org/chromium/chromium/src/+/main:content/browser/devtools/protocol/page_handler.cc)) [read], which blurs coloured text. Its PNG is exact but reaches 5.3 MB a frame.
- **`beginFrame`, where the viewer asks for each frame**, reached only 38 frames a second in `chrome-headless-shell` and was dropped.
- **Double density costs about twice as much**, not four times. One and a half times works too, at 58–60 frames a second.
- **An unseen page should be minimised.** That stops drawing: 0.01 cores instead of 0.4. Telling the window it is suspended does not. Tools still work on a minimised page but slowly (3.2 s for a click and a screenshot), so mia restores the window while an agent acts.

## Which browser, and how mia gets it

| Build | Use it? | Why |
| --- | --- | --- |
| **Installed Chrome, Chromium, Edge, Brave or Vivaldi** | **first choice** | Updated by the system, and installed where its sandbox is permitted |
| **Chrome for Testing** | **second choice**, downloaded by the user's machine from Google after a click | Fixed versions, 209 MB, x86-64 and arm64 ([index](https://googlechromelabs.github.io/chrome-for-testing/)). No automatic updates |
| `chrome-headless-shell` | tests and the fallback only | 132 MB, but it has [no window system code](https://developer.chrome.com/docs/automation-and-testing/headless-chrome-shell), so it cannot draw on the private display |
| Chromium snapshots | no | Every build of the development branch, [no updates](https://www.chromium.org/getting-involved/download-chromium/) |

**What may be redistributed.** Chromium is BSD-licensed and may be. Google's own builds are not: the [terms](https://policies.google.com/terms) say "You may not copy, modify, distribute, sell, or lease any part of our services or software". No separate licence for Chrome for Testing was found. So mia ships no browser; the user's machine fetches it from Google.

**Chrome for Testing is the weaker choice, and mia should say so.** Google says it is ["created purely for browser automation and testing purposes"](https://developer.chrome.com/blog/chrome-for-testing), has no auto-update, and should only open trusted content. mia has to check the index and update it itself. The index gives [addresses but no checksums](https://googlechromelabs.github.io/chrome-for-testing/last-known-good-versions-with-downloads.json); the download server sends an MD5 in a header, so trust rests on HTTPS.

**Order of search** (built and tested in [`engine.rs`](browser/src/engine.rs)): the path in mia's settings, then installed browsers on `PATH`, then mia's downloaded copy. A path the user chose is never silently replaced. If nothing is found, the error names every place searched, and the pane offers "Download Chrome for Testing (209 MB)" and "Choose a browser". Snap and Flatpak browsers were not tested; their confinement may block the private socket or the profile folder.

**The sandbox decides the order** [ran, and read where linked]:

| Where | Result |
| --- | --- |
| Container, root | Chrome refuses to start without `--no-sandbox` |
| Container, normal user, Docker's default rules | "No usable sandbox!", stops |
| Container, normal user, two system calls allowed (`clone`, `unshare`) | **works**: every page process has its own process namespace and system-call filter |
| Ubuntu 23.10 and later, Google Chrome at its normal path | works, Ubuntu ships the permission for it ([Chromium notes](https://chromium.googlesource.com/chromium/src/+/main/docs/security/apparmor-userns-restrictions.md)) |
| Ubuntu 23.10 and later, **downloaded** browser | blocked until an administrator adds a profile for its path (same source) |

So tests need [one seccomp file](browser/seccomp-userns.json), 512 MB of `/dev/shm`, and never `--no-sandbox`. **No browser flag is for tests only**; the full list is in [`engine.rs`](browser/src/engine.rs), and the ones that matter are `--remote-debugging-pipe`, `--user-data-dir`, `--ozone-platform=wayland` and `--disable-gpu`. In the product, a missing sandbox is an error the user sees, not a flag mia adds.

## The picture and input path

1. mia opens a Wayland socket in a private folder and starts the browser with it (about 0.15–0.6 s to a ready browser).
2. mia offers only what the browser needs: surfaces, shared memory, windows, one seat, fractional scale, cursor names and text input. No screen contents, clipboard or other programs of the real desktop are reachable through it.
3. Every window is told it is full screen, so Chrome hides its tabs and address bar. No warning bar appears, and pages see a normal `Chrome/159` instead of `HeadlessChrome`.
4. Each finished picture ([one at 2×](browser/frame-2x.png)) is copied once and its buffer returned. mia answers at most 60 times a second, which is what paces the browser.
5. Popups arrive as separate pictures with a position, and are painted over the page. mia tells the browser how much room there is, so a long menu shrinks to fit the pane. Popup colours are premultiplied; GPUI wants them plain.
6. In GPUI each picture becomes a `RenderImage`, and the one before it must be freed with `drop_image`. Zed shows [remote video on Linux](https://github.com/zed-industries/zed/blob/7fc0876349576444bde0d3f09c4a342e5f3832b8/crates/livekit_client/src/remote_video_track_view.rs) the same way [read].
7. A window is matched to its page by giving the empty page a unique title before the first address is opened.

**Chinese input** [ran]: composing text shows in the field while typing, in single-line, multi-line and rich-text fields, and the finished text arrives once. `composition` events reach the page as on a desktop. The candidate list opens under the caret, with one trick: Chrome reports the caret of a newly focused field only after something is composed there, so mia sends an empty composition when the browser enters a field. The page notices nothing.

**Sound** goes from the browser straight to PulseAudio or PipeWire. A stream appeared there in this mode, and in neither headless mode [ran].

**Other findings worth keeping**

- **Links to other programs can block a page.** `tel:` or an unknown scheme opens an "Open xdg-open?" prompt. In headless mode nobody sees it, and it swallows every later click, even after moving to another page. On the private display it is visible. The protocol names the address, so mia can ask the user itself and refuse the prompt with Escape.
- **Core dumps must be off.** With them on, a crashed page went unreported for over 40 s, and what the user typed would land in a dump. With the limit set to one byte the report comes in 24 ms.
- **The first moments of a page are fragile.** Commands sent before it was ready once crashed it, so pages start paused and run only when mia is listening. Clicks before the first picture were dropped until `--allow-pre-commit-input` was set; a wheel turn right after loading still is.
- `target=_blank` opens a second page in the same window, and only the front one is drawn. mia brings a page to the front when the user picks it.
- **The browser's own shortcuts work, and mia must choose which to pass on.** Ctrl+T opened a tab, F12 a DevTools window, and Ctrl+W closed one. Ctrl+O and Ctrl+P showed nothing within a second. The right-click menu is Chrome's as well, with "Save as", "Print" and "View page source".

## How agents drive the page

All of this ran against a [test site](browser/site) in a second container. The [54 checks](browser/src/bin/scenario.rs) pass with headless Chrome, `chrome-headless-shell` and Chrome on the private display.

A snapshot is the browser's accessibility tree as text:

```
- RootWebArea "Order form" focused
  - heading "订单 Order form"
  - form
    - textbox "Name" required [ref=1]
    - textbox "Password" value="(hidden)" [ref=2]
    - combobox "City" expanded=false value="上海" [ref=3]
    - textbox "Locked" readonly value="fixed" [ref=10]
    - button "Send" [ref=11]
    - button "Archive" disabled [ref=12]
```

(Shortened.)

**References are stable and honest.** A number belongs to one element of one loaded document. The same element keeps its number in later snapshots. If the element or its document is gone, the tool says so; it never guesses a similar one. This works inside frames from other sites too.

### Tools [proposal, all but the marked parts ran]

| Tool | Arguments | Result |
| --- | --- | --- |
| `browser_tabs` | – | pages of this session: id, address, title, HTTP status, loading, who is in control, opener, open dialog |
| `browser_open` | `url`, `page?` | the page once loaded, or the reason it failed |
| `browser_close` | `page` | |
| `browser_snapshot` | `page`, `within?` ref, `limit?` *(both not built)* | outline with refs |
| `browser_click` | `page`, `ref` | where it clicked, the page's new state, pages it opened |
| `browser_fill` | `page`, `ref`, `text` | the field's value; never a password |
| `browser_press` | `page`, `key` | page state |
| `browser_select` | `page`, `ref`, `values` | selected values, or the list of valid ones |
| `browser_scroll` | `page`, `ref?`, `down` | position and height |
| `browser_wait` | `page`, `until`: `loaded`, `url`, `present`, `absent` or `script`; `timeout_ms` | page state, or "did not come true in time" |
| `browser_screenshot` | `page`, `ref?` | PNG |
| `browser_logs` | `page` | console lines, uncaught errors, failed requests |
| `browser_evaluate` | `page`, `script` | the value, or the page's exception |
| `browser_upload` | `page`, `ref`, `files` | |
| `browser_downloads` | – | name, address, state, size, path |
| `browser_dialog` | `page`, `accept`, `text?` | the dialog that was answered |

- **Every action waits for its consequence**, using what the browser declares: it lets the page handle the event, then waits while a navigation is loading. Nothing is matched against page text. `browser_wait` takes conditions on the address, elements or attributes, not "wait for this text".
- **An action ends at once** if a dialog opens (12 ms), the page crashes, or the user takes over (0.8 ms), with an error that says which.
- **Errors are distinct**: `no_such_page`, `stale_ref`, `covered_by`, `not_usable`, `user_in_control`, `dialog_open`, `navigation_failed`, `page_crashed`, `unresponsive`, `wait_timeout`, `script_failed`.
- **Large pages need a limit.** The form's snapshot is 740 characters and takes 7 ms, but a long page gives 71,000 in 81 ms. That is what `within` and `limit` are for.

This is close to what agents already know. [Playwright MCP](https://github.com/microsoft/playwright-mcp) and [Chrome DevTools MCP](https://github.com/ChromeDevTools/chrome-devtools-mcp/blob/main/docs/tool-reference.md) use the same snapshot-and-reference idea. mia leaves out their performance, emulation and test-writing tools, and names the page in every call, as DevTools MCP does, instead of keeping a hidden "current tab". Shipping either of them was rejected: they need Node.js, start or attach to a browser on their own, and know nothing of a user who takes over.

### User and agent on one page

Each page is in one of two states, and mia holds it, not the browser.

- **Agent in control**: tools work. The user watches.
- **User in control**: the first press or key in the pane switches to this. Acting tools answer `user_in_control`; looking (snapshot, screenshot, logs) still works.
- **Handing back** is a button. mia then sends the agent a message, in line with the decision that tools return at once [proposal; the spike has a wait condition instead].
- To ask for help with a login or a captcha, an agent needs one more tool, `browser_hand_over(page, reason)`, which marks the session as needing the user [proposal].

### Failures [ran]

| Case | What happens |
| --- | --- |
| No browser found | an error that lists the places searched |
| Browser killed | noticed in 11–23 ms; all calls fail with "the browser process has ended" |
| Page crashes | reported; opening an address revives the same page id |
| Page hangs in a script | that page answers "does not respond" after 5 s, others go on; the script can be stopped in 2 ms |
| Name not found, blocked port, failed TLS | the browser's own error code in 7–20 ms |
| Element removed or page changed | `stale_ref` |
| Element under a banner | `covered_by`, with the covering element's tag |

## Isolation and security

| Point | How it is handled |
| --- | --- |
| **Page text is data** | It arrives in a field called `untrusted_page_content`, quoted, so a page cannot forge outline lines [ran]. This does not stop a model from believing it. Real protection is approval at the point of harm: uploads, downloads and leaving the site |
| **Sessions** | Each gets its own [browser context](https://chromedevtools.github.io/devtools-protocol/tot/Target/#method-createBrowserContext): separate cookies, storage and downloads, and tools cannot see other sessions' pages [ran]. They share one browser process, so a browser crash takes all of them; a page crash takes only that page |
| **Logins do not last** | A context is like an incognito profile. Keeping a login across restarts takes a second kind of profile, with its own folder and browser process |
| **The user's own browser** | Never touched. mia always uses its own profile folder, and Chrome 136 and later [refuses debugging on the default one](https://developer.chrome.com/blog/remote-debugging-port) |
| **Other programs** | The protocol runs over a pipe, not a port, so no other program can connect. Orca needs a proxy with a token for this |
| **Local files** | `browser_open` takes only `http` and `https`. Upload should be limited to the session's folder [proposal] |
| **Passwords** | Shown as `(hidden)`, never echoed. `browser_evaluate` can still read a field, so typing a secret is the user's job while in control |
| **Private addresses** | Agents need `localhost` to test their work. Pages from the internet are kept from it by Chrome's [permission prompt](https://developer.chrome.com/blog/local-network-access) [read]; mia should answer it with no. An agent opening another private address should need approval [proposal] |

## How Orca does it [read]

[Orca](https://github.com/stablyai/orca/tree/5df6ef08e37ff634f99ea3c99030336b4df2b04b) at commit `5df6ef0` is an Electron app, so its browser is a `<webview>`, which mia cannot have. Agents drive it with the bundled [`agent-browser`](https://github.com/vercel-labs/agent-browser) command over a guarded local proxy.

- **Its remote mode is our fallback, and shows the price.** Pages on another machine are streamed as a screencast. Orca must then rebuild selection lists by hand, because the list ["is a browser widget outside the page's compositor surface, so the screencast never shows it"](https://github.com/stablyai/orca/blob/5df6ef08e37ff634f99ea3c99030336b4df2b04b/src/renderer/src/components/browser-pane/stream-remote/remote-browser-select-popup-model.ts), and lower the quality during motion.
- **Worth copying:** the page shows where the agent is about to click, an agent never interrupts a user who is composing Chinese, and permissions are off by default.
- **Not worth copying:** after a stale reference it looks for an element with the same role and name. That can click the wrong thing.

## Rust pieces

| Piece | Version | Licence | Note |
| --- | --- | --- | --- |
| [`smithay`](https://github.com/Smithay/smithay) | `=0.7.1`, `wayland_frontend` only | MIT | the Wayland server side; maintained, latest release 2026-12-16 |
| Protocol client | our own, 170 lines | MIT | [`cdp.rs`](browser/src/cdp.rs) |
| `tokio`, `serde_json` | 1 | MIT | |

**No protocol crate fits.** [`chromiumoxide`](https://github.com/mattsse/chromiumoxide) 0.9.1 has not been touched since April and [cannot use a pipe](https://github.com/mattsse/chromiumoxide/issues/294). `headless_chrome` is synchronous. The whole spike needs 34 commands and 22 events, sent as plain JSON.

**mia forbids unsafe code; two places need it.** Reading the shared memory (one line, in the display module) and passing the pipe as descriptors 3 and 4. A small crate such as [`command-fds`](https://crates.io/crates/command-fds) covers the second [proposal]. The display belongs in its own crate that allows this one line.

## Risks

1. **mia carries a small Wayland server**, about 800 lines. Chrome could start to need a protocol it lacks. The headless screencast stays as a fallback behind the same interface, and one test with the newest Chrome shows a break early.
2. **Nobody else ships this combination that we know of.** Each part is ordinary, but expect surprises in clipboard, drag and drop, touch, printing and file dialogs, which were not tested.
3. **No GPU.** Pages are drawn on the processor, and WebGL is slow. A GPU path needs GPUI to accept GPU buffers on Linux.
4. **Downloaded browsers on Ubuntu** have no sandbox without an administrator's help.
5. **Not tested:** a desktop with a real GPU, arm64, Snap and Flatpak browsers, mia on a Wayland desktop, browsers other than Chrome for Testing, screen readers.

## Testing in mia's container

The image needs a pinned Chrome for Testing (209 MB to download, 414 MB unpacked), and `scripts/box` needs the seccomp file. No GPU, host display or network is needed: the browser draws on mia's own socket and test pages come from the container's loopback address [proposal; the spike used an internal network].

## Run it again

Everything is in [`browser/`](browser). Images are built with internet access; every run happens on an internal network.

```sh
docker build -t mia-spike-br-dev:chrome159 - < Dockerfile
./run.sh build build --release --bins
./run.sh up
./run.sh exec $OPTIONS -- /cargo-target/release/scenario   # the 54 checks; VIEW=private for the private display
./run.sh exec $OPTIONS -- /cargo-target/release/private    # viewer checks and measurements
./run.sh down
```

For the GPUI window, build `Dockerfile.pane` as `mia-spike-br-pane:gpui`, then:

```sh
export IMAGE=mia-spike-br-pane:gpui
./run.sh build build --release --manifest-path pane/Cargo.toml --target-dir /cargo-target/pane
./run.sh exec $OPTIONS -- bash /work/pane.sh /work/out   # GPUI_X11_SCALE_FACTOR=2 doubles the density
```

`OPTIONS="-u 1000 -e HOME=/tmp -e LANG=C.UTF-8 --shm-size 512m --security-opt seccomp=seccomp-userns.json"`. `SCALE=2` doubles the density. [`measure.sh`](browser/measure.sh) runs every measurement.
