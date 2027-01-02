# Coding agents on a phone

What comparable products do on a phone, what the phone systems allow, and what follows for a Mia app that is a pure client of the user's own service. Android first, iOS later. Checked on 2027-01-02.

How to read it: every claim has its source beside it. **Inference** marks what is concluded here and stands in no source. Source code is cited at a fixed commit: Orca `c858322d`, Paseo `cf1601ed`, Happy `ffea0300`. "r87" behind an issue means 87 reactions. Nobody publishes how often each thing is used on a phone, so the ranking of jobs is a judgement from vendors' own descriptions, the most wanted issues and store reviews.

## The products in short

| Product | Runs where | How the phone gets through | Alerts |
| --- | --- | --- | --- |
| [Orca mobile](https://github.com/stablyai/orca/blob/c858322de659b2762ca36a598fed9c888168eda7/docs/site/content/docs/mobile.mdx) (beta) | user's computer or server | directly over LAN or Tailscale, or Orca Relay (needs sign-in) | Orca's push gateway, then APNs or FCM |
| [Claude app, Code tab](https://code.claude.com/docs/en/mobile) | cloud, or user's computer by [Remote Control](https://code.claude.com/docs/en/remote-control) | Anthropic's servers; the computer opens no port | push, with [two switches](https://code.claude.com/docs/en/remote-control#mobile-push-notifications) to turn on in the CLI |
| [Codex in ChatGPT](https://learn.chatgpt.com/docs/remote-connections) | cloud, or a Mac or Windows host | OpenAI's relay, same account on both | push when done or needed |
| [Cursor, now Grok Build](https://cursor.com/docs/cloud-agent/mobile.md) | cloud; with Remote Control tools run on the computer and the loop in the cloud | Cursor's cloud | push; Live Activities on iPhone |
| [Copilot CLI in GitHub Mobile](https://docs.github.com/en/copilot/concepts/agents/copilot-cli/about-remote-control) | user's computer | GitHub's servers | [live notification](https://github.blog/changelog/2026-07-08-github-mobile-live-notifications-for-copilot-cli-sessions): at work, waiting, idle, finished |
| [Paseo](https://github.com/getpaseo/paseo) (open source) | user's computer | direct, SSH, Tailscale or optional encrypted relay | Expo push |
| [Happy](https://github.com/slopus/happy) (open source) | user's computer | encrypted relay, or direct | own push server, then APNs or FCM |
| [HAPI](https://github.com/tiann/hapi/blob/main/docs/guide/native-apps.md) (open source, paid apps) | user's own hub | the user's HTTPS address or a relay | encrypted push relay |
| [Moshi](https://getmoshi.app/llms.txt) (terminal) | tmux or Herdr on the user's machine | SSH, Mosh or ET, no relay for the terminal | push through Moshi's servers, can be end-to-end encrypted |
| [Omnara](https://github.com/omnara-ai/omnara) | user's computer | Omnara's servers | push. Among the first of its kind; its repository is now a platform for managed agents, so it counts here only for what its users said |

Mia's nearest relatives are Paseo, HAPI and Orca without its relay. None of these three has alerts that work in the background without somebody's server; see section 7.

How they are built: Orca is React Native, and [nearly every screen about a computer is a web page served by that computer](https://github.com/stablyai/orca/blob/c858322de659b2762ca36a598fed9c888168eda7/mobile/README.md#two-kinds-of-screen). Happy and HAPI are native today, [Kotlin with Compose on Android and Swift on iOS](https://github.com/slopus/happy/blob/ffea0300aceb4a1ebd21469874e1f9fae6a22f2b/README.md).

## 1. What people do from a phone

Ranked, most important first.

1. **Unblock an agent**: approve, or answer a question. This is GitHub's first example of [when remote control helps](https://docs.github.com/en/copilot/concepts/agents/copilot-cli/about-remote-control), and the reason Omnara was built: ["progress would stall whenever they needed follow-up input"](https://news.ycombinator.com/item?id=46991591).
2. **Learn that something is done or stuck**, without looking. Without it the app is ["a remote viewer, not a companion — you can never leave it"](https://github.com/stablyai/orca/issues/8129). Claude's users asked for it in the first week ([r69](https://github.com/anthropics/claude-code/issues/29438), [r44](https://github.com/anthropics/claude-code/issues/28765)).
3. **Say the next thing, steer or stop.** Slash commands from the phone ([r138](https://github.com/anthropics/claude-code/issues/28351)) and a stop button ([r23](https://github.com/anthropics/claude-code/issues/47127)) were missing in Claude's first version and were asked for at once.
4. **Start something while the idea is fresh**: [OpenAI](https://openai.com/index/work-with-codex-from-anywhere/) and [Cursor](https://cursor.com/blog/ios-mobile-app) both describe it, Cursor also for incidents while on call. A reviewer moved to Orca because with Claude they ["could never start a new terminal from my phone"](https://play.google.com/store/apps/details?id=dev.orca.app); only six folders to start from brought Claude [r50](https://github.com/anthropics/claude-code/issues/100284).
5. **Plan and think aloud**: ["I just do the tasks that work well enough on the phone. Brainstorming, planning"](https://news.ycombinator.com/item?id=47150681), or tasks that the agent can check by itself.
6. **Look over the result**: the last words, pictures, test results, then the diff. Light review, not line by line: ["Reviewing code is tedious though"](https://news.ycombinator.com/item?id=44885203).
7. **Show the agent something**: a screenshot or a photo of a screen or whiteboard ([Cursor](https://cursor.com/blog/ios-mobile-app), [Orca r12](https://github.com/stablyai/orca/issues/38851)).
8. **Finish**: commit, merge, close. Offered by Orca, Cursor and Paseo; few ask for more of it.
9. **A terminal for the rare case** that nothing else covers.

Speaking instead of typing runs through 3 to 5 and is the most wanted single thing at Claude ([r127](https://github.com/anthropics/claude-code/issues/42700), [r37](https://github.com/anthropics/claude-code/issues/104372)) and high at Orca.

What they do **not** do:

- Write or edit code. ["Nobody wants to type code on a phone screen"](https://flaviocopes.com/coding-agents-from-phone/).
- Set things up. Cursor leaves the editor, terminal, file browser, secrets, environments, MCP, rules and administration [to the web](https://cursor.com/docs/cloud-agent/mobile.md).
- Live in a bare terminal by choice: ["SSHing into a terminal with your phone is terrible UX"](https://news.ycombinator.com/item?id=47160844). Those who do it praise Moshi for the keys, dictation and a connection that does not drop, not for the terminal ([quotes](https://getmoshi.app/)).

## 2. First screen, arrangement, way from alert to answer

- **Orca** has a bar at the bottom: [Feed, Bots, Threads, Workspaces, More](https://github.com/stablyai/orca/blob/c858322de659b2762ca36a598fed9c888168eda7/docs/site/content/docs/mobile.mdx). Threads lists agents of all paired computers, "questions on top, then recent work"; a swipe snoozes or marks done. Inside a session a sidebar groups what needs you, works, or is idle. A new task is a floating button. Home alone has [seven pages](https://github.com/stablyai/orca/blob/c858322de659b2762ca36a598fed9c888168eda7/mobile/src/home/tabs/home-tabs.ts).
- **Claude** puts it into a tab of the chat app: a [session list and a list of devices](https://code.claude.com/docs/en/remote-control#start-a-new-session-from-your-phone-or-browser), then the session as a stack.
- **Codex** opens with a [task list over cloud and computers](https://learn.chatgpt.com/docs/mobile) that says where input is needed.
- **Cursor** has an [inbox read from local data first](https://cursor.com/docs/cloud-agent/mobile.md), so it opens at once and then catches up.
- **Paseo** has [three panels side by side](https://github.com/getpaseo/paseo/blob/cf1601ed0e261b94f0155cc3a6bf9d0d9f395986/docs/mobile-panels.md): agents left, the conversation in the middle, files right, changed by swiping.
- **Loop** shows a [feed of results instead of chats](https://news.ycombinator.com/item?id=50413968), made for one hand.

All agree on a list of work that needs somebody, ordered by need and across computers, and a conversation one tap below. They differ only in tabs or drawer.

From alert to answer: in Claude, Codex and Happy a tap opens the app and the answer is given there ([comparison by a competitor](https://getmoshi.app/articles/best-apps-claude-code-codex-phone)). HAPI and Moshi answer on the notification itself. In Orca it is open work: [issue 42627, r13](https://github.com/stablyai/orca/issues/42627) and [PR 69989](https://github.com/stablyai/orca/pull/69989). Users with 15 to 20 sessions also want to answer [in the list, without opening each one](https://github.com/stablyai/orca/issues/100454).

## 3. Approvals and questions

**What is shown.** Orca's card has the command before the reason, and Deny and Allow [side by side](https://github.com/stablyai/orca/blob/c858322de659b2762ca36a598fed9c888168eda7/mobile/src/session/native-chat/input/prompts/MobileNativeChatPermission.tsx). It also offers ["Allow for session", "Deny and stop", and "Deny and tell … what to do instead"](https://github.com/stablyai/orca/blob/c858322de659b2762ca36a598fed9c888168eda7/mobile/src/i18n/locales/en.json), and "1 of 3 waiting" when there are several. It can be folded to one line, which keeps the stop button.

**On the notification.** HAPI ships [Allow and Deny for approvals, and a reply field when a turn has ended](https://github.com/tiann/hapi/blob/main/android/app/src/main/kotlin/app/hapi/companion/fcm/PushNotifications.kt). Moshi puts [up to 256 characters of the command](https://getmoshi.app/docs/hooks) into it "so you can decide from the notification". The rules worked out in Orca's [PR 69989](https://github.com/stablyai/orca/pull/69989) and [issue 100454](https://github.com/stablyai/orca/issues/100454) are good ones:

- Allow means once, never always.
- Only a plain yes or no can be answered there. Several choices or free text open the app.
- Each tap has an identity, so a retry never answers twice.
- If the question has changed or was answered elsewhere, nothing is sent and the alert goes.
- If the computer cannot be reached, the alert says so. It is never silent.

**What the systems offer.** Android can demand an unlocked device for a single action ([`setAuthenticationRequired`](https://developer.android.com/reference/android/app/Notification.Action.Builder), from Android 12), and so can iOS ([`authenticationRequired`](https://developer.apple.com/documentation/usernotifications/unnotificationactionoptions/authenticationrequired)). Android has a [reply field in the notification](https://developer.android.com/develop/ui/views/notifications/build-notification). On iOS a key that is readable only while unlocked makes [an answer from a locked phone fail](https://github.com/stablyai/orca/issues/42627).

**What breaks trust.** Prompts that show up on the phone [although the session may do everything](https://github.com/anthropics/claude-code/issues/29214) (r87). Prompts that [do not appear](https://github.com/anthropics/claude-code/issues/35637) (r36). Answers that [never reach the agent](https://github.com/anthropics/claude-code/issues/28508) (r27). A banner "approval waiting" [with nothing to press](https://github.com/openai/codex/issues/39346), for hours. Questions shown as [raw JSON](https://github.com/getpaseo/paseo/issues/2612). A session that [loses its full access because the phone touched it](https://github.com/openai/codex/issues/30485).

## 4. Conversation

- **Streaming and tool calls.** All stream. Claude's app replaced what the agent said between tool calls with a summary line that was not its words, and [users could not tell](https://github.com/anthropics/claude-code/issues/97418). So tool calls may be folded, words may not.
- **While the agent works.** Orca names two ways under the send button: [Queue, "Runs after the current turn", and Steer, "Goes into what the agent is doing now"](https://github.com/stablyai/orca/blob/c858322de659b2762ca36a598fed9c888168eda7/mobile/src/i18n/locales/en.json). Queued messages can be edited, moved, deleted, or sent at once. The queue has to live on the computer: Paseo's stood still [until the app was opened again](https://github.com/getpaseo/paseo/issues/3464), its most wanted phone issue.
- **Without a connection.** Orca keeps what was written, sends it in order when the computer is back, and [says so on the message](https://github.com/stablyai/orca/blob/c858322de659b2762ca36a598fed9c888168eda7/docs/site/content/docs/mobile.mdx). Drafts survive the end of the app.
- **Pictures.** Cursor takes [photos, camera and files, and lets one draw on them](https://cursor.com/docs/cloud-agent/mobile.md). Orca has only library and files, and a [direct camera](https://github.com/stablyai/orca/issues/38851) is among its most wanted. Sharing into the app from elsewhere works in [HAPI on Android](https://github.com/tiann/hapi/blob/main/docs/guide/native-apps.md#share-to-an-android-session). iPhone photos labelled with the wrong type [spoiled whole conversations](https://github.com/getpaseo/paseo/issues/700).
- **Dictation.** Orca transcribes [on the phone, with the computer as fallback](https://github.com/stablyai/orca/blob/c858322de659b2762ca36a598fed9c888168eda7/docs/site/content/docs/mobile.mdx); [Moshi](https://getmoshi.app/) on the phone too. Orca's terminal and [HAPI](https://github.com/tiann/hapi/blob/main/docs/guide/native-apps.md#sessions-and-everyday-use) insert the text and do not send it. The keyboard's own dictation works in an ordinary text field without any of this, but often [not in a terminal](https://news.ycombinator.com/item?id=47151587).
- **Commands.** Orca suggests what stands behind [`/` and `@`](https://github.com/stablyai/orca/blob/c858322de659b2762ca36a598fed9c888168eda7/docs/site/content/docs/mobile.mdx#chat-ui), HAPI on Android what stands behind [`/` and `$`](https://github.com/tiann/hapi/blob/main/docs/guide/native-apps.md#sessions-and-everyday-use). Claude lets [a list of commands](https://code.claude.com/docs/en/remote-control#limitations) through, with the value as an argument instead of a picker. Copilot has [none from afar](https://docs.github.com/en/copilot/concepts/agents/copilot-cli/about-remote-control).
- **Selecting text** was the most wanted phone issue at Orca, closed in the meantime: [long-press should select first, then offer copy, quote, reply](https://github.com/stablyai/orca/issues/72150) (r21).

## 5. Diffs, merging, terminals

**Diffs.** Orca's review is the furthest. [One file at a time](https://github.com/stablyai/orca/blob/c858322de659b2762ca36a598fed9c888168eda7/mobile/src/source-control/review/diff-screen/MobileDiffReviewFooter.tsx) with previous, "Viewed · next file" and next in reach of the thumb. Unchanged lines are folded. Picking lines turns the same bar into "Comment on lines", and the notes go to the agent or to the pull request together. Lines [do not wrap; the file scrolls sideways](https://github.com/stablyai/orca/blob/c858322de659b2762ca36a598fed9c888168eda7/mobile/src/source-control/review/diff-screen/MobileDiffReviewLine.tsx) under fixed line numbers. Too large, binary and deleted files say so. Claude's app shows a [diff of the changes since the branch began](https://code.claude.com/docs/en/remote-control#what-connected-devices-see).

**Merging.** Cursor merges pull requests [with squash, auto-merge, reviewers and checks](https://cursor.com/docs/cloud-agent/mobile.md). Orca stages, commits, [resolves conflicts and merges](https://github.com/stablyai/orca/blob/c858322de659b2762ca36a598fed9c888168eda7/docs/site/content/docs/mobile.mdx) and asks before it discards a file. Nobody was found who praises resolving conflicts by hand on a phone; Cursor hands that to an agent.

**Terminals.**

- *Keys.* Orca's row by default: [Ctrl, Esc, Tab, a pad for the arrows, shortcuts, paste, Enter](https://github.com/stablyai/orca/blob/c858322de659b2762ca36a598fed9c888168eda7/mobile/src/terminal/key-input/terminal-toolbar-items.ts). A tap holds Ctrl for the next key, a double tap locks it. Moshi's row is [nearly the same](https://getmoshi.app/docs/keyboard), and both can be rearranged.
- *Size.* Orca fits the grid to the phone, [not below 20 columns](https://github.com/stablyai/orca/blob/c858322de659b2762ca36a598fed9c888168eda7/src/shared/terminal/viewport/terminal-viewport.ts), with letters of 8 to 26 points and pinching. Because one terminal has one size, it needs a setting for when it goes back to the computer's size, and [still gets complaints](https://github.com/stablyai/orca/issues/51887).
- *Typing* is where they fail: lost letters [on a slow line](https://github.com/stablyai/orca/issues/7094), letters [in reverse order](https://github.com/stablyai/orca/issues/58497), [doubled first letters](https://github.com/getpaseo/paseo/issues/5176), passwords [learned by the keyboard](https://github.com/getpaseo/paseo/issues/6858), Chinese input [that drops the chosen text](https://github.com/getpaseo/paseo/issues/13852).

## 6. Pairing, several computers, versions, a lost phone

- **Pairing** is a QR code everywhere, with pasting a code as the second way. Orca's holds [address, token and the computer's public key](https://github.com/stablyai/orca/blob/c858322de659b2762ca36a598fed9c888168eda7/src/shared/remote-runtime/pairing/mobile-relay-pairing-offer.ts) and runs out after ten minutes. That is what Mia's code holds already (`docs/adr/0015`). Codex adds [the same account and a second factor](https://learn.chatgpt.com/docs/remote-connections), and its pairing on Android [fails](https://github.com/openai/codex/issues/48774) (r33) or [loops](https://github.com/openai/codex/issues/48555) (r30). It also refuses [phones without Google's approval of the system](https://github.com/openai/codex/issues/38128).
- **Links.** A scheme such as `paseo://` belongs to nobody on Android; [another app can catch the pairing link](https://github.com/getpaseo/paseo/issues/385). Scanning inside the app avoids this.
- **Several addresses.** The same computer is reached at home by LAN and outside by VPN. Orca lets one edit the address; users want it [to hold several and take the one that answers](https://github.com/stablyai/orca/issues/36419).
- **Several computers.** Orca and Codex show the work of all in one list. HAPI has [one at a time](https://github.com/tiann/hapi/blob/main/docs/guide/native-apps.md#multiple-hubs-and-sign-out), but alerts from all.
- **Versions.** The store is behind the computer by [24 to 48 hours](https://github.com/stablyai/orca/blob/c858322de659b2762ca36a598fed9c888168eda7/mobile/README.md#protocol-version-compatibility). Orca exchanges numbers, allows additions, and blocks only what really cannot work, with a screen that says which side to update. Paseo's rule: [old apps read new services and the other way round; a new feature is asked for once by name](https://github.com/getpaseo/paseo/blob/cf1601ed0e261b94f0155cc3a6bf9d0d9f395986/docs/protocol-compatibility.md). HAPI demands equal versions.
- **A lost phone** is turned away on the computer. Orca closes its connections and says honestly that [this deletes nothing on the phone](https://github.com/stablyai/orca/blob/c858322de659b2762ca36a598fed9c888168eda7/docs/site/content/docs/mobile.mdx#revoke-a-phone-or-respond-to-a-lost-device). Its list does not show [when a phone was last there](https://github.com/stablyai/orca/issues/94783); Mia's does. Common faults: alerts go on [after unpairing](https://github.com/getpaseo/paseo/issues/3142), and a phone that was turned away [cannot be paired again](https://github.com/openai/codex/issues/22700) (r37).
- **App lock.** Claude has [Trusted Devices](https://code.claude.com/docs/en/remote-control#trusted-devices): an enrolled device and a sign-in no older than 18 hours, renewed by face or finger. Orca has none; [issue 17960](https://github.com/stablyai/orca/issues/17960) asks for it with a delay, hidden contents in the app switcher, and confirmation of what destroys. Android's [BiometricPrompt](https://developer.android.com/identity/sign-in/biometric-auth) does it, with the PIN of the phone as fallback.

## 7. Alerts without a server in between

### Android: possible, with a service that holds the connection

An app in the background is frozen or loses its network. What keeps a connection is a *foreground service* with a notification of its own. Its type decides what is allowed.

| Type | Limit | Fits Mia? |
| --- | --- | --- |
| [`dataSync`](https://developer.android.com/develop/background-work/services/fgs/timeout) | 6 hours in 24 when the app targets Android 15 or later, reset when the user opens the app; [may not start at boot](https://developer.android.com/about/versions/15/behavior-changes-15) | No |
| [`connectedDevice`](https://developer.android.com/develop/background-work/services/fgs/service-types#connected-device) | none stated; needs one of several permissions, of which `CHANGE_NETWORK_STATE` only has to be declared | Best: "interactions with external devices that require a … network connection" |
| [`specialUse`](https://developer.android.com/develop/background-work/services/fgs/service-types#special-use) | none stated; a reason in free words, which Google reviews | Second |
| [`remoteMessaging`](https://developer.android.com/develop/background-work/services/fgs/service-types#remote-messaging) | none stated | No: it is for text messages from one device to another |
| `shortService` | about 3 minutes | only to send an answer |

- **Who does this already.** ntfy holds a connection to the user's server as [`specialUse`](https://github.com/binwiederhier/ntfy-android/blob/main/app/src/main/AndroidManifest.xml) and is on Google Play; so does the messenger [Conversations](https://codeberg.org/iNPUTmice/Conversations/src/branch/master/src/main/AndroidManifest.xml). Signal holds its own WebSocket with [`remoteMessaging`](https://github.com/signalapp/Signal-Android/blob/main/app/src/main/AndroidManifest.xml). In Orca it is proposed with [`connectedDevice`](https://github.com/stablyai/orca/issues/97826).
- **What Google Play demands.** A declaration for each type with [a description, the effect of an interruption and a video](https://support.google.com/googleplay/android-developer/answer/13392821); for `connectedDevice` the video must show pairing and connecting inside the app, which Mia's pairing does. The [policy](https://support.google.com/googleplay/android-developer/answer/16559646): part of the core of the app, begun by the user or visible to them, stoppable by them, and no longer than needed. Whether Google accepts a computer as the "external device" is known only after a review (**inference**: likely, with `specialUse` as the way back).
- **Starting.** Only [from a visible app, after boot or an update, or after a tap on a notification](https://developer.android.com/develop/background-work/services/fgs/restrictions-bg-start), or at any time if the user has lifted battery optimisation. `connectedDevice` and `specialUse` are not among the types [forbidden at boot](https://developer.android.com/about/versions/15/behavior-changes-15).
- **Stopping.** Since Android 13 the user can [stop the whole app in the list of active apps](https://developer.android.com/develop/background-work/services/fgs/handle-user-stopping), and the app is not told. Since Android 14 the [notification can be swiped away](https://developer.android.com/about/versions/14/behavior-changes-all) while the service goes on.
- **Doze.** The guide says that Doze [suspends the network and ignores wake locks](https://developer.android.com/training/monitoring-device-state/doze-standby). The source exempts apps with a foreground service from both ([network](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/core/java/android/net/NetworkPolicyManager.java), [wake locks](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/services/core/java/com/android/server/power/PowerManagerService.java)), and ntfy states that it [delivers in Doze](https://docs.ntfy.sh/subscribe/phone/) this way. Phone makers add rules of their own, so it has to be tried on real phones.
- **Lifting battery optimisation.** Any app may open the system's list. Asking directly is [allowed by Play only if Doze breaks the core of the app or Google's push cannot be used for a technical reason](https://developer.android.com/training/monitoring-device-state/doze-standby). ntfy, Signal and Conversations declare the permission for it. For Mia: explain, open the list, and ask only if alerts were late.
- **Battery.** ntfy's author measured [0 to 1 % in 17 hours](https://docs.ntfy.sh/faq/) for a connection that is mostly silent. Since March 2026 Play shows apps less prominently if [more than 5 % of sessions hold wake locks for over 2 hours a day](https://developer.android.com/blog/posts/raising-the-bar-on-battery-performance-excessive-partial-wake-locks-metric-is-now-out-of-beta), and [locks held by a foreground service count](https://developer.android.com/blog/posts/optimize-your-app-battery-using-android-vitals-wake-lock-metric). So: no lasting wake lock, rare signs of life, and in the background only what makes an alert, never the streams (**inference**).
- **Live Updates.** From Android 16 an ongoing notification can be [a chip in the status bar](https://developer.android.com/develop/ui/views/notifications/live-update). It is meant for something the user began that has an end, and explicitly not for alerts. GitHub uses it. One running mission would fit.
- **The local network.** An app that targets Android 17 needs the user's leave, [`ACCESS_LOCAL_NETWORK`](https://developer.android.com/privacy-and-security/local-network-permission), for any connection in the LAN. Play demands only [Android 16 as target](https://developer.android.com/google/play/requirements/target-sdk) since August 2026. The app should ask right after the code was scanned and explain a refusal. The same target turns on [certificate transparency](https://developer.android.com/about/versions/17/behavior-changes-17) by default; whether that touches Mia's own pinned certificate has to be tried if the TLS of the system is used.
- **Outside of Play.** Google is making [verified developers](https://developer.android.com/developer-verification) a condition for installing apps: since September 2026 for some stores in four countries, in 2027 everywhere and for all apps, with a longer way around it for experts. An APK on GitHub will need that too.

### A push service that the user brings

- **UnifiedPush.** The phone has a distributor such as ntfy; Mia's service sends an encrypted message of Web Push to [the address the phone was given](https://unifiedpush.org/developers/spec/android/). No server of Mia's is involved, the content is [encrypted from end to end](https://unifiedpush.org/kdoc/embedded_fcm_distributor/), the app needs no service of its own, and the user can [run the push server](https://unifiedpush.org/users/distributors/). It is asked for at [Paseo](https://github.com/getpaseo/paseo/issues/1292) and [Orca](https://github.com/stablyai/orca/issues/72255), whose user wants exactly what Mia plans, alerts over LAN or VPN that touch no third party. Neither has it.
- **The same through Google.** Google's push servers accept Web Push directly [if the sender signs with a key of its own (VAPID)](https://unifiedpush.org/kdoc/embedded_fcm_distributor/); UnifiedPush has a library for it. So the service could alert a phone through Google without any server of Mia's and without Google reading the content. Not tried here.
- **ntfy alone.** The service posts to a topic of the user's, and a tap opens [a link into the app](https://docs.ntfy.sh/publish/#click-action). Cheapest to build, and the only one that also reaches an iPhone. The text lies readable on that server (**inference** from its plain HTTP interface), so it should say only that somebody waits.

### iOS: not possible in general

- An app in the background is [suspended after about five seconds](https://developer.apple.com/documentation/uikit/extending-your-app-s-background-execution-time), or a little later on request, and the [modes for running on](https://developer.apple.com/documentation/xcode/configuring-background-execution-modes) (sound, location, calls, Bluetooth and so on) do not include holding a connection. [Background refresh](https://developer.apple.com/documentation/backgroundtasks/bgapprefreshtask) is for small bits of news, at a time the system picks.
- [Local Push Connectivity](https://developer.apple.com/documentation/networkextension/local-push-connectivity) does hold one, but only in Wi-Fi networks named beforehand, and for networks without access to Apple's push. Apple has to grant it on request.
- A [Live Activity](https://developer.apple.com/documentation/activitykit/displaying-live-data-with-live-activities) cannot use the network. It changes only while the app runs or by Apple's push, and ends after eight hours.
- Apple's push needs the key of the app's developer, which cannot be handed to every user's service. HAPI therefore has [a relay, or self-built apps with one's own credentials](https://github.com/tiann/hapi/blob/main/docs/guide/native-apps.md#notifications). ntfy says it is ["impossible to implement instant push notifications without a central server"](https://docs.ntfy.sh/config/#ios-instant-notifications) and sends its iPhone alerts through ntfy.sh, and UnifiedPush [does not work on iOS](https://unifiedpush.org/users/faq/).

So on an iPhone, without a server, Mia can alert while it is open and for moments after; beyond that only through an app such as ntfy that the user has. This has to be said plainly in the app, or the decision against a server has to be looked at again for iOS alone.

### What a server in between costs the others

Orca first had what Mia plans, alerts over the open connection but without a foreground service, and [lost them as soon as the app was left](https://github.com/stablyai/orca/issues/14116). With push it has late alerts ([7 to 10 minutes](https://github.com/stablyai/orca/issues/54143), [5 minutes](https://github.com/stablyai/orca/issues/56662)), [lost ones when the gateway is overloaded](https://github.com/stablyai/orca/issues/72470), and [the agent's words at Google and Apple](https://github.com/stablyai/orca/blob/c858322de659b2762ca36a598fed9c888168eda7/docs/site/content/docs/notifications.mdx#disable-mobile-push-from-a-host).

## 8. What users complain about

1. **The connection dies quietly.** Claude: [no recovery](https://github.com/anthropics/claude-code/issues/34255) (r112), [dead after 20 idle minutes](https://github.com/anthropics/claude-code/issues/32982) (r89), and both ends still say "connected".
2. **Somebody else's server is down.** Happy's relay answered [404 to everybody](https://github.com/slopus/happy/issues/1866), and [not for the first time](https://github.com/slopus/happy/issues/418). Orca's relay [failed to connect](https://github.com/stablyai/orca/issues/16238).
3. **Alerts come late, twice or never.** Paseo takes a phone that was used in the last 180 seconds for present and [sends it nothing](https://github.com/getpaseo/paseo/issues/2622). Orca left read alerts [on the other devices](https://github.com/stablyai/orca/issues/88631).
4. **Approvals that are missing, wrong or without effect** (section 3).
5. **No way to stop or free a stuck session** from the phone ([r23](https://github.com/anthropics/claude-code/issues/47127), [r19](https://github.com/anthropics/claude-code/issues/51267)).
6. **Half of it is missing on the phone**: commands, new sessions, projects, and agents other than the vendor's own. HAPI's guide lists what [only the web has](https://github.com/tiann/hapi/blob/main/docs/guide/native-apps.md#features-available-through-the-web).
7. **The phone has to ask the computer for room**: a session opened on the PC [cannot even be read on the phone](https://github.com/openai/codex/issues/49243).
8. **Typing**, above all in terminals (section 5), and text that cannot be selected.
9. **Pairing that loops or cannot be repeated** (section 6).

What they praise: that it is their own machine with everything on it ([Orca](https://play.google.com/store/apps/details?id=dev.orca.app), [Grok Build](https://play.google.com/store/apps/details?id=ai.x.grok.build)), that no time is lost waiting, and dictation.

## What Mia on a phone needs

### Must

1. **"Waits for you" as the first screen**, over all paired computers, answerable in the list. It is job number one, and Mia has the place already.
2. **Alerts that arrive**, by a foreground service of the type `connectedDevice`, switched on by the user after pairing with the reason given. The quiet notification says what it is connected to and has Stop. What was missed comes after a reconnect.
3. **Allow once and Deny on the notification**, by the rules in section 3. Allow needs an unlocked phone. Everything else opens the right session at the question.
4. **The conversation**: streaming, folded tool calls, unaltered words, queue, steer and stop, `/`, `$` and `@`, drafts and unsent messages that survive, text that can be selected.
5. **An honest state of the connection**: live, reconnecting or gone, with the time of the last news. What was loaded before is shown at once and marked as old.
6. **Starting a task**: project, agent, words. Without it the app is half a tool.
7. **Pairing by a scan inside the app or by pasting the code, several computers, and a lost phone turned away** from the computer, with its alerts. Mia has most of this.
8. **A protocol that stands different versions.** Today both ends must be equal (`docs/adr/0015`); with a store in between that cannot hold. Additions are ignored by old ends, features are asked for by name, and one screen says which side to update.

### Should

9. **App lock** with finger, face or PIN and a delay, and contents hidden in the app switcher. A paired phone can do what the user can.
10. **Camera, pictures, and sharing into Mia** from other apps.
11. **Dictation.** The keyboard's own is enough at first if the field is an ordinary one; recognition on the phone comes later.
12. **Changes to look over**: a file at a time, unchanged lines folded, a note on lines that goes to the agent. Landing with a clear confirmation; conflicts go to a bot.
13. **Several addresses for one computer**, tried side by side.
14. **UnifiedPush** as the choice for those who want no lasting connection, and the plain ntfy topic for iPhones.

### Later

15. Live Update for one running mission, a widget, a watch (it shows the actions of the phone's notification by itself).
16. A terminal with a row of keys. Few need it where Chat covers the agent, and it is the part where all others have the most faults. A view to read comes first.
17. Reading answers aloud and talking. Much wanted, and large.
18. Web Push through Google without a server of Mia's, if the service and UnifiedPush leave gaps.
19. iOS, once it is decided what alerts there may cost.

Left to the computer: arranging panes, editing files, the browser, templates, settings of agents, memory, workflows.

### What Mia should do differently

- **No account and nobody's server, and alerts all the same.** None of the products looked at does this on Android.
- **Answer where the question is seen**: notification, list, conversation. The first answer counts, and all other places, also the other devices, show that it was given.
- **Alert by what is on a screen, not by who was there lately.** A device counts as present only while it shows the session.
- **Few alerts.** By default only what needs the user; what has finished comes together and silently. Teams of bots would otherwise ring all day.
- **Never change what a session may do** because a phone looks at it, and never ask whether phone or computer may have it.
- **Show it by people.** Bots with portraits, and a room that is a conversation already: this fits a phone better than worktrees and tabs.
- **Small by intent.** Orca's home has seven pages. Mia needs three: what waits, the work, and something new.
- **Say what does not work**: an iPhone that cannot be alerted, a maker's battery saver that stops the service, a computer that sleeps.
