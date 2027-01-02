# Which toolkit draws one app for Android now and iOS later?

Read on 2027-01-02. Nothing was built or run for this document: statements come from the sources they link to, and the table of candidates sums up the sections below it. What we conclude ourselves is marked as ours.

## Answer

**Compose Multiplatform for the interface, over a Rust core that is reached through a very small interface of our own: JSON in bytes, over JNI on Android and over a C header on iOS.**

- It is the only candidate that is written once, is called stable on both systems by its maker, and has working Chinese input, text selection and screen readers on both.
- On Android it is Jetpack Compose itself, so the app that comes first carries little risk from the toolkit.
- The risk sits in the iPhone app. Version 1.13.0 has a fresh bug with Pinyin on iOS. It doesn't touch Android, and it has to be fixed and tested before the iPhone app starts.
- We found no candidate that can select text across a whole long conversation. Selection has to be designed per message.

## Candidates side by side

| | Compose Multiplatform 1.13 | Compose now, SwiftUI later | Slint 1.19 | GPUI | `gpui-android` 0.9.5 |
| --- | --- | --- | --- | --- | --- |
| Written once | yes | no, two interfaces | yes | once there are backends | Android only |
| Chinese input, Android | yes | yes | yes, with an [open Enter bug](https://github.com/slint-ui/slint/issues/15659) | only in unmerged or third-party code | native fields |
| Chinese input, iOS | yes, with a bug in 1.13.0 | native | **reported not to work** | experimental backend | none |
| Selection across paragraphs | yes | Android yes; iOS through `UITextView` | no | we would write it | not examined |
| Screen readers | both | both | not confirmed on either | iOS: open draft | TalkBack |
| Tests without a device | yes | Android yes, iOS needs a Mac | not examined | not examined | headless, per its readme |
| Maintainer | JetBrains, on Google's Compose | Google, Apple | SixtyFPS | Zed; the mobile parts by volunteers | one person |
| Licence | Apache-2.0 | Apache-2.0, system | GPL, paid, or free with attribution | Apache-2.0 | Apache-2.0 |

Flutter and React Native both draw natively and can call Rust ([flutter_rust_bridge](https://github.com/fzyzcjy/flutter_rust_bridge/releases), [uniffi-bindgen-react-native](https://github.com/jhugman/uniffi-bindgen-react-native/releases)). Each adds a language and a runtime and we saw no advantage over Compose, so we did not look further.

## Compose Multiplatform against the criteria

JetBrains lists Android and iOS as [Stable](https://kotlinlang.org/docs/multiplatform/supported-platforms.html). `CMP-…` are entries in [JetBrains' tracker](https://youtrack.jetbrains.com/issues/CMP).

### 1. Chinese input and selecting text

**Android.** The text field is Google's own. From Compose 1.13 the fields that take a value are [deprecated in favour of `TextFieldState`](https://developer.android.com/develop/ui/compose/text/user-input), so Mia should use only that one. We found no open report about Pinyin on Android, but Google's tracker can't be searched well from outside, so this needs a try with real keyboards.

**iOS.** There are two kinds of text field.

- The default one is drawn by Compose. The other, *native text input*, lets UIKit do the editing through `UITextInput` and is [opt-in and experimental](https://kotlinlang.org/docs/multiplatform/compose-ios-text-input.html). It came [with 1.11.0](https://github.com/JetBrains/compose-multiplatform/releases/tag/v1.11.0). In 1.14.0-alpha01 it is the default, but [only in alpha builds](https://github.com/JetBrains/compose-multiplatform/blob/master/CHANGELOG.md).
- **1.13.0 breaks Pinyin** in the `TextFieldState` kind, the one Mia should use. If a field loses the focus while `ni` is still being composed, the text becomes `nini`, or the app crashes. One production app saw the crash for 3 of about 290 users. The code is new in 1.13.0 and absent from 1.12.2. A fix is in review for 1.13.1 ([CMP-11242](https://youtrack.jetbrains.com/issue/CMP-11242)).
- A second 1.13.0 crash, when the app comes back to the foreground, hits both kinds of field ([CMP-11241](https://youtrack.jetbrains.com/issue/CMP-11241)). Its target is 1.14.0.
- 1.13 also made things better: the system now learns where the composed text is, which 1.11 did not tell it ([comment in CMP-8025](https://youtrack.jetbrains.com/issue/CMP-8025)).
- A long press on Chinese text selects one character instead of a word ([CMP-10584](https://youtrack.jetbrains.com/issue/CMP-10584), planned for 1.14.0-alpha02).
- **A way out exists.** A UIKit text field can be [embedded with `UIKitView`](https://kotlinlang.org/docs/multiplatform/compose-uikit-integration.html), so the one field that matters most, the composer, could be native on iOS without giving up the rest.

**Selecting in a long conversation.**

- `SelectionContainer` lets a selection run over several texts. Around a lazy list its [documentation](https://github.com/JetBrains/compose-multiplatform-core/blob/v1.13.0/compose/foundation/foundation/src/commonMain/kotlin/androidx/compose/foundation/text/selection/SelectionContainer.kt) calls the behaviour undefined: texts that aren't composed are missing from the copy and from "select all". Items that are selected stay alive when they scroll away.
- Selecting beyond the visible part of a lazy list can crash. The entry is open, with a note that it is "possibly fixed" ([CMP-9053](https://youtrack.jetbrains.com/issue/CMP-9053)).
- On iOS, "Select All" over 200 texts makes scrolling lag badly ([CMP-11288](https://youtrack.jetbrains.com/issue/CMP-11288), critical, open).

Our conclusion: one `SelectionContainer` per message, never one around the list. Add "Copy message" and a page "Select text" that shows a single message outside the list. Copying a whole conversation is a command for the Rust core, not a selection.

### 2. Written once

Layout, lists, text, navigation and insets are common code. Apart for each system: the start of the app, the way to Rust, notifications, the camera for the pairing code, the key store, and the options of native text input on iOS.

### 3. Screen readers, font scale, insets, back

| | Android | iOS |
| --- | --- | --- |
| Screen reader | Jetpack Compose semantics | [VoiceOver, AssistiveTouch, Full Keyboard Access](https://kotlinlang.org/docs/multiplatform/compose-ios-accessibility.html) |
| Font scale | system setting | Dynamic Type [since 1.13.0](https://github.com/JetBrains/compose-multiplatform/releases/tag/v1.13.0) |
| Safe area, keyboard | `WindowInsets` | the same calls, [implemented for iOS](https://github.com/JetBrains/compose-multiplatform-core/blob/v1.13.0/compose/foundation/foundation-layout/src/skikoMain/kotlin/androidx/compose/foundation/layout/WindowInsets.skiko.kt) |
| Back | [predictive back](https://developer.android.com/develop/ui/compose/system/predictive-back-setup), on by default from Android 15 | swipe from the edge; Navigation 3 [moves as UIKit does](https://github.com/JetBrains/compose-multiplatform/releases/tag/v1.13.0) |

Open on iOS: VoiceOver is silent when a field is [chosen by a tap](https://youtrack.jetbrains.com/issue/CMP-10207), and jumps to the top of the screen [when a dialog closes](https://youtrack.jetbrains.com/issue/CMP-9333). An app [has no public way to put it back](https://youtrack.jetbrains.com/issue/CMP-11226).

### 4. Long lists that grow

`LazyColumn` composes only what is near the screen. With a stable key for each item it [keeps the first visible item in place](https://github.com/JetBrains/compose-multiplatform-core/blob/v1.13.0/compose/foundation/foundation/src/commonMain/kotlin/androidx/compose/foundation/lazy/LazyDsl.kt) when others are added or removed before it. Growth at the end lies below the reader and moves nothing. "Follow the end unless the reader has scrolled up" is ours to write.

One trap: an item that changes its height after it was first laid out makes the list jump while scrolling up, on iOS and desktop ([CMP-9779](https://youtrack.jetbrains.com/issue/CMP-9779)). A Markdown library that parses in the background ran into it. So Rust should hand over Markdown that is already parsed.

### 5. Rich text and a terminal

- Markdown, coloured code and diffs are `AnnotatedString`s in a list. Our advice: parse and colour in Rust and send blocks with styled ranges. Then both systems and the desktop agree, and no Kotlin Markdown library is needed.
- A terminal grid can be drawn with [`drawText` on a canvas](https://developer.android.com/develop/ui/compose/graphics/draw/overview).
- Two open-source terminals for Compose Multiplatform exist. [Composetty](https://github.com/befrvnk/composetty) draws on Android and iOS, but is an alpha from August 2026 with one star and doesn't show text while it is composed. [kmp-terminal-emulator](https://github.com/JohNan/kmp-terminal-emulator) is active and equally small. Both are worth reading, neither is worth depending on.

### 6. Tests and builds in a container

- **The same interface tests** run on a JVM in two ways, [as Android code under Robolectric and as a desktop program](https://kotlinlang.org/docs/multiplatform/compose-test.html). The test interface is still marked experimental.
- **Screenshots.** [Roborazzi](https://github.com/takahirom/roborazzi) takes them in both, and on iOS. Robolectric draws with Android's framework, the desktop with Skia, so each needs its own reference pictures. The desktop ones run 4–6 times faster. Since 1.85.0 a test can also [fail on an element without a label](https://github.com/takahirom/roborazzi/releases/tag/1.85.0) for screen readers.
- Compose on iOS [also draws with Skia](https://github.com/JetBrains/compose-multiplatform/blob/master/CHANGELOG.md), so we take the desktop pictures for the nearest thing to an iPhone without a Mac. They say nothing about its keyboard.
- **No network.** Gradle has [`--offline` and a cache that can be copied or mounted read-only](https://docs.gradle.org/current/userguide/dependency_caching.html). Robolectric has [`robolectric.offline` and `robolectric.dependency.dir`](https://robolectric.org/configuring/) for its Android jars, which it otherwise fetches during the test.
- **iOS needs a Mac.** Kotlin can compile for Apple on any system, [except where C interop is used, and for the finished program](https://kotlinlang.org/docs/multiplatform/multiplatform-publish-lib-setup.html). Rust's iOS targets need [Apple's SDK from Xcode](https://github.com/rust-lang/rust/blob/master/src/doc/rustc/src/platform-support/apple-ios.md).

### 7. Size

- **iOS.** JetBrains says [about 9 MB more than SwiftUI](https://blog.jetbrains.com/kotlin/2025/05/compose-multiplatform-1-8-0-released-compose-multiplatform-for-ios-is-stable-and-production-ready/) (May 2025). A user measured [21 MB more in the stripped binary](https://youtrack.jetbrains.com/issue/CMP-3632) with 1.12.0, before the store's compression.
- **Android.** A small news app with Jetpack Compose is [2.68 MB](https://github.com/namecallfilter/gpui-android#benchmarks), measured by another project. Our Rust library comes on top, and we have no number for it.

## Why not the others

**Compose now, SwiftUI later.** The best input and selection an iPhone can have, for the price of a second interface that is written, tested and kept equal for ever, and can't be built in the container. SwiftUI doesn't give selection for free either: `Text` is reported to select only [whole, one at a time](https://nilcoalescing.com/blog/EnableTextSelectionForNonEditableText) (2021; [Apple's page](https://developer.apple.com/documentation/swiftui/view/textselection%28_:%29) promises nothing more), so a conversation would need `UITextView`. This is the fallback, and it costs nothing now: the Android app and the Rust core would stay as they are.

**Slint.** Rust only, and one interface. It fails the first criterion:

- Chinese input on an iPhone [shows no candidates at all](https://github.com/slint-ui/slint/issues/14032). Reported in October 2026 with 1.18.1, still open, and no iOS fix for it in the [1.19 changelog](https://github.com/slint-ui/slint/blob/master/CHANGELOG.md).
- `StyledText` can be selected since 1.19, but [only inside one element](https://github.com/slint-ui/slint/issues/14936).
- The free licence asks for [attribution and forbids an app to expose Slint's interfaces](https://github.com/slint-ui/slint/blob/master/LICENSES/LicenseRef-Slint-Royalty-free-2.0.md). An MIT app could live with that, but it is one more condition for whoever builds on Mia.

**GPUI.** It would share the widgets of the desktop app, but not yet:

- GPUI calls its iOS support [experimental](https://github.com/zed-industries/gpui#readme). VoiceOver sees nothing there; the change for it is [an open draft](https://github.com/zed-industries/gpui/pull/855).
- For Android there are **three** open pull requests. The newest, [#861](https://github.com/zed-industries/gpui/pull/861), has text composition, insets and the clipboard, but no accessibility. None had a review when we looked.
- `gpui-mobile` has moved on since its 0.1.0 of March 2026: [its main branch](https://github.com/itsbalamurali/gpui-mobile#readme) now describes composition and TalkBack on Android. No release contains it.
- Selecting text, handles, the magnifier and the menu would be ours to write, twice.

**`gpui-android`.** Real Android views and a careful design, but it has [no iOS, covers a subset of GPUI, may change its interface until 1.0](https://crates.io/crates/gpui-android), and is one month old.

## How Rust is called

| | Android | iOS from Kotlin | State |
| --- | --- | --- | --- |
| **Own interface** | JNI with the [`jni`](https://crates.io/crates/jni/0.22.5) crate | C header through [cinterop](https://kotlinlang.org/docs/native-c-interop.html) | ours, about five functions |
| UniFFI 0.33 | JNA; [JNI generator "very fresh"](https://github.com/mozilla/uniffi-rs/blob/v0.33.0/CHANGELOG.md) | none of its own, [points to the two below](https://github.com/mozilla/uniffi-rs#readme) | active, MPL-2.0 |
| Gobley 0.3.7 | JNA | yes | stale, see below |
| OxiKT 1.5.0 | [JNA](https://docs.oxikt.dev/guide/targets/) | yes | active, small, MPL-2.0 |
| BoltFFI 0.33 | JNI | [no; multiplatform is experimental and for JVM and Android](https://github.com/boltffi/boltffi#readme) | young, fast-moving |

- **Gobley is out.** It [fails with Cargo 1.100](https://github.com/gobley/gobley/issues/298), which is the version Mia's workspace requires. It lacks [AGP 9](https://github.com/gobley/gobley/issues/288) and is [pinned to UniFFI 0.29.5](https://github.com/gobley/gobley/blob/main/Cargo.toml).
- **There is a living successor.** [OxiKT](https://github.com/UbiqueInnovation/oxikt), until November 2026 "UniFFI Kotlin Multiplatform Bindings" by Ubique, released 1.5.0 on 2026-12-04. It wants UniFFI 0.32.0 exactly, Kotlin 2.4, Gradle 9.6.1 and AGP 9, so it fits the versions below. It has 36 stars and one company behind it.
- **Crux shows the shape of the small one.** Its core is [three functions that take and return bytes](https://github.com/redbadger/crux/blob/master/examples/counter/shared/src/ffi.rs): `update`, `resolve`, `view`. The binding generator only carries those; Crux [moved from UniFFI to BoltFFI](https://github.com/redbadger/crux/blob/master/crux_core/CHANGELOG.md) without changing the idea.
- **Composetty shows the mechanics:** JNI on Android, and [cinterop with the static library inside the Kotlin library](https://klibs.io/project/befrvnk/composetty) on iOS.

**We recommend our own interface.** Mia's state already has serde types, and the link already speaks JSON, so a generator would describe everything a second time. What crosses over is `start(config, callback)`, `send(bytes)`, `stop()` and a function to free memory on iOS.

What it costs:

- Nothing checks at compile time that Kotlin's types match Rust's. A test has to: Rust writes an example of every message, Kotlin reads them all, in the container.
- cinterop is in [Beta](https://kotlinlang.org/docs/native-c-interop.html), and packing a static library into the Kotlin library is [Experimental](https://kotlinlang.org/docs/native-definition-file.html).
- The whole state must not cross on every change. Send the screen once, then what changed, as the link does.

Start with JSON, which can be read in a log. `kotlinx-serialization-cbor` is there if measuring ever asks for it.

## Versions that fit together

| Piece | Version | Why this one |
| --- | --- | --- |
| Kotlin | **2.5.0** | [table](https://kotlinlang.org/docs/multiplatform/multiplatform-compatibility-guide.html): Gradle 8.14–9.8.1, AGP 8.8.2–9.4.1, Xcode 27.0 |
| Compose Multiplatform | **1.13.0** | [release](https://github.com/JetBrains/compose-multiplatform/releases/tag/v1.13.0): Kotlin 2.4.0 or newer for iOS; [works with the latest Kotlin](https://kotlinlang.org/docs/multiplatform/compose-compatibility-and-versioning.html) |
| `org.jetbrains.kotlin.plugin.compose` | **2.5.0** | [always the version of Kotlin](https://kotlinlang.org/docs/multiplatform/compose-compatibility-and-versioning.html) |
| Android Gradle plugin | **9.4.1** | newest that Kotlin 2.5.0 supports; [9.3.1 is the least for API 37.1](https://developer.android.com/build/releases/about-agp) |
| Gradle | **9.8.1** | [9.6.0 is the least for AGP 9.4](https://developer.android.com/build/releases/about-agp), 9.8.1 the most for Kotlin 2.5.0. Not 9.9.4, the newest |
| JDK | **21** | AGP 9.4 needs [17](https://developer.android.com/build/releases/agp-9-4-0-release-notes), Robolectric needs [21 for API 37](https://github.com/robolectric/robolectric/blob/robolectric-4.18.1/robolectric/src/main/java/org/robolectric/plugins/DefaultSdkProvider.java) |
| compileSdk | **37.1** | [required by Compose 1.13](https://github.com/JetBrains/compose-multiplatform/releases/tag/v1.13.0); package `platforms;android-37.1` |
| minSdk | **24** or higher | [the least for Compose 1.13](https://github.com/JetBrains/compose-multiplatform/releases/tag/v1.13.0) |
| Build tools | **36.0.0** | [default of AGP 9.4](https://developer.android.com/build/releases/agp-9-4-0-release-notes) |
| NDK | **30.0.16248370** (r30, LTS) | Rust supports [the most recent LTS](https://github.com/rust-lang/rust/blob/master/src/doc/rustc/src/platform-support/android.md). AGP's default is 28.2.13676358, so set `ndkVersion`. From r28 on, [16 KB pages are the default](https://developer.android.com/guide/practices/page-sizes) |
| `jni` crate | **0.22.5** | [crates.io](https://crates.io/crates/jni/0.22.5), needs Rust 1.85 |
| kotlinx-serialization-json | **1.13.0** | [Maven](https://repo1.maven.org/maven2/org/jetbrains/kotlinx/kotlinx-serialization-json/maven-metadata.xml) |
| kotlinx-coroutines-core | **1.11.0** | [Maven](https://repo1.maven.org/maven2/org/jetbrains/kotlinx/kotlinx-coroutines-core/maven-metadata.xml), newest stable |
| Navigation 3, Lifecycle | **1.2.0**, **2.11.0** | [belong to Compose 1.13.0](https://github.com/JetBrains/compose-multiplatform/releases/tag/v1.13.0) |
| Roborazzi | **1.85.0** | [release](https://github.com/takahirom/roborazzi/releases/tag/1.85.0); itself built with Kotlin 2.3.21 and AGP 9.5.1 |
| Robolectric | **4.18.1** | 4.19 appeared on [2027-01-01](https://github.com/robolectric/robolectric/releases/tag/robolectric-4.19); wait a little |
| Xcode, later | **27.0** | for Kotlin 2.5.0, on a Mac with Apple silicon ([Kotlin 2.5](https://kotlinlang.org/docs/whatsnew25.html)) |

If Kotlin 2.5.0 makes trouble, the older set is Kotlin 2.4.21, AGP 9.3.1 (the only one that fits both tables) and Gradle 9.7.0. We prefer the newer set because Compose 1.14 will [require AGP 9.4 and Gradle 9.6](https://github.com/JetBrains/compose-multiplatform/blob/master/CHANGELOG.md).

With AGP 9 the app needs [two modules](https://kotlinlang.org/docs/multiplatform/multiplatform-project-agp-9-migration.html): the shared one with `com.android.kotlin.multiplatform.library`, and a thin Android app.

## What to watch

- **1.13.0 on Android** can freeze when a picture from Compose's own resources is loaded [at a certain moment of the start](https://youtrack.jetbrains.com/issue/CMP-11210). It is fixed for 1.13.1, which was not out yet.
- **The link isn't a client library yet.** `mia-link` holds both ends and depends on the engine, agents, browser, terminal and keyring crates, and so on all they need. The phone needs the client's end alone. This is the largest piece of work that this research found, and it is the same for every toolkit.
- **Both ends must be the same version today** ([ADR 0015](../adr/0015-windows-reach-the-service-over-websocket-here-and-from-afar.md)). An app from a store updates at its own pace, so the two need a protocol version or a range. The same ADR says that a telephone cannot be a window; a new one has to replace that sentence.
- **Keys.** `mia-keyring` knows Linux and Windows. Android's Keystore and iOS's Keychain have to be added, or reached through the shell of the app.
- **TLS.** Mia uses rustls with aws-lc-rs, which [supports both systems](https://github.com/aws/aws-lc-rs/blob/main/book/src/platform_support.md) and needs only the NDK's C compiler.

## What would change the recommendation

- **Before the iPhone app starts:** try Pinyin, a handwriting keyboard and dictation on a real iPhone with the Compose version of that day. If the composer fails, embed a UIKit field. If that fails too, write the iPhone app in SwiftUI over the same core.
- **GPUI** comes back into question once it has released an Android backend with composition and accessibility, and iOS is no longer experimental. Sharing the desktop's widgets would then be worth a comparison.
- **OxiKT instead of our own interface** if it grows beyond a handful of functions, or needs typed asynchronous calls.
- **No iPhone app after all:** use Jetpack Compose alone. The code would be nearly the same, so nothing is lost by starting with Compose Multiplatform.

## Not found out

- How Gboard, Sogou and the makers' own keyboards behave with Compose 1.13 on Android. Nothing open was found; only trying tells.
- Whether the lazy list crash in CMP-9053 is fixed in Compose 1.13.
- Whether TalkBack and VoiceOver work in Slint on phones. Its mobile guide and changelog don't say.
- How fast Compose draws a full terminal grid on a phone, and how large Mia's Rust library is there. Both need a prototype.
- Whether Roborazzi 1.85.0 runs with Kotlin 2.5.0 and Compose 1.13.0. Its own build uses older ones.
