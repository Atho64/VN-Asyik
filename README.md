# VN Asyik

Keep your visual novels in one library and track how long you read. Available for
Windows, Android and Linux (Beta). Your collection stays on your device and works offline.

**English** · [Bahasa Indonesia](README.id.md)

## Download

Get the latest release from [GitHub Releases](https://github.com/Atho64/VN-Asyik/releases).

- Windows: `.exe` or `.msi` installer. Both are unsigned, so SmartScreen may show a warning.
- Android: the signed `VN.Asyik_1.0.5_arm64-v8a-release.apk`.
- Linux (Beta): `.AppImage`. Make it executable, then run it.

## Quick start

1. Install the app from [GitHub Releases](https://github.com/Atho64/VN-Asyik/releases).
2. Click **Add a game**. Search VNDB for the title, or add it by hand if it isn't there.

   ![Add a game dialog](assets/quickstart-add-game.png)

3. Open the game page, point it at the game's executable (or pick a runner like Wine on Linux if it's a Windows game), then press **Play**.

   ![Game page with the Play button](assets/quickstart-play.png)

4. Just read. The timer runs while the game window is in front, and stops when you switch away or go idle. Close the game when you're done — the session saves itself.
5. Click a session on the game page to see how long you actually read, and how much of it was away time.

   ![Reading session detail](assets/quickstart-session.png)

## Features

- Import games from VNDB with covers, tags, ratings and screenshots.
- The app opens on **Home**: continue reading, today's daily goal, a few summary figures, recent achievements and wishlist picks, all loaded in one bounded local call.
- Browse VNDB recommendations in **Discover**, matched against games you have played and rated — by tags, studios, writers, artists and voice actors. It fetches directly from VNDB, no AI model or API key.
  - Search the tags cached from your library's VNDB details and narrow the recommendations to one tag; the filter combines with every existing filter and sort.
- Group games into your own **Collections** (favorites, rereads, a studio you love). Create, rename, pin, reorder and delete collections from the library, a game card's menu or the game page without touching the games themselves. Collections and their memberships sync with folder sync and travel in backups and library exports.
- Launch games and record reading time, with breaks counted separately.
  - Closing the window hides it in the system tray on desktop, so tracking keeps going.
  - On Windows, **Choose a window** links the program behind an open game window (the file chooser still works).
- Keep session notes, save-slot reminders, routes and endings so you know where you left off.
  - Alternate titles fold under **Also known as** to keep game details compact.
- Follow Seiya-Saiga walkthroughs with route choices and translation options.
  - Character names come from the cached VNDB cast before Google translation, and **Refresh Google translation** re-translates from the Japanese guide while keeping your checked choices.
  - **Edit translation** lets you correct route titles and steps next to the Japanese source and save them as **My translation**, leaving the Google translation alone.
- View your reading timeline, daily activity and streaks. Share yearly or all-time recap cards.
  - On the activity calendar, a hollow dot marks the first counted session, a filled dot a completion.
- Earn achievements automatically from your reading history: 65 milestones across playtime, streaks, finishes, routes, endings, notes and screenshots, with live progress for the ones still locked.
- Set custom reading goals (playtime or finished VNs) per day, week, month or year, or as a one-time all-time target, plus manual targets and cross-game notes.
- Save screenshots of your game on Windows or Android, grouped by game.
  - Right-click a screenshot to **Copy image** on desktop or **Save image** as a PNG (`Shift+F10` works too when one is focused). Exports keep the displayed blur — open the screenshot first for full size.
- Browse in grid, list or shelf view, or use Big Picture with a keyboard or controller.
  - The sidebar collapses without reloading the screen.
- Keyboard shortcuts: `Ctrl+K` quick commands, `Ctrl+Shift+B` Big Picture, `Shift+S` screenshots while the game is focused on Windows — the game still receives the keys.
- Choose a theme, adjust colours and control whether explicit artwork is hidden or blurred.
- Show what you are reading on Discord with optional Rich Presence, off by default.
  - Discord settings support large and small images, tooltips, and up to two custom buttons. Remote assets show a placeholder in the preview; Discord loads the real image.
  - On Windows, a blank small-image field uses the linked executable's icon unless you pick an Image Host or turn off **Use executable icon when blank**. Extracted icons stay local while Image Host is None.
- Sync through a shared folder, or export a `.vn-asyik-library` backup. Backups include
  reading notes and screenshots; folder sync does not include screenshots.

There is no telemetry or analytics. Online features connect only to the services you choose
to use, such as VNDB, Discord and Seiya-Saiga walkthroughs.

## Tracking notes

Desktop playtime counts while the game is focused, excluding long idle breaks. Automatic
chapter detection works when a game puts progress in its window title, as some Siglus games
do. **Settings > Tracking** lets you choose Siglus detection or test a custom pattern.
Without a chapter match, the app still records time for the game.

In focus-aware mode, route and chapter timers freeze with **Window not focused** when you
switch windows, then continue when you return. **Paused** means you pressed Pause.

Android needs **Usage Access** permission to track native games or emulators; chapters and
routes are manual. Linux tracking works with X11 and XWayland, but cannot track native
Wayland windows. Windows screenshots capture the game window. On Android, start a
screenshot from the selected game's page, approve screen sharing, return to the game,
then tap **Capture (3s)** in the notification and close the drawer within three seconds.
Android 14+ offers sharing one app; older versions share the whole display. Sharing
stops after one image, Cancel, OS revocation, or two minutes. Notifications must be
enabled, and protected content may appear blank. This Android path is implemented
and compile-tested; live device capture remains unverified.

Save-slot notes are reminders. VN Asyik does not load saves, modify game files or read game
memory.

## Development

Built with Rust, Tauri v2, SQLite, React and TypeScript. Install Rust, Node.js, pnpm and
Tauri's system dependencies, then run:

```sh
pnpm install --frozen-lockfile
pnpm tauri dev
```

Build a desktop installer with `pnpm tauri build`. Android builds also need JDK 21, the
Android SDK/NDK and the Android Rust target:

```sh
pnpm tauri android build --apk --target aarch64
```

Desktop bundles go to `target/release/bundle/` unless you configured another Cargo target
directory. Start reading the code in `crates/vn-core` for core logic, `src-tauri/src` for the
backend, and `src/` for the interface.

<details>
<summary>Development checks</summary>

```sh
pnpm lint && pnpm typecheck && pnpm test
cargo fmt --check && cargo clippy --all-targets -- -D warnings
cargo test --workspace
cargo check --target aarch64-linux-android -p vn-tracker
```

Live tracking tests use real windows and idle time, so run them separately:

```sh
cargo test --test tracking_live -- --ignored --nocapture
```

</details>

## Credits

- [EwE](https://github.com/VaternID/EwE) (GPL-3.0): ported Discord presence text transforms
  and per-field rotation, with provenance recorded in `crates/vn-core/src/presence.rs`.
- [Kizzy](https://github.com/dead8309/Kizzy) (GPL-3.0): inspiration for Android Discord presence.
- [KireiBox](https://github.com/Yukin0a/KireiBox) (GPL-3.0): inspiration for launching
  separately installed Android engines.
- [meikiocr](https://github.com/rtr46/meikiocr) by rtr46: OCR models for Screen Translate
  (LGPL-3.0), downloaded separately on first use.

## License

GPL-3.0-only. See [LICENSE](LICENSE).

### Inter Tight license

The bundled Inter Tight font uses the SIL Open Font License 1.1.

<details>
<summary>Full font copyright notice and license</summary>

```text
Copyright 2022 The Inter Project Authors (https://github.com/rsms/inter-tight)

This Font Software is licensed under the SIL Open Font License, Version 1.1.
This license is copied below, and is also available with a FAQ at:
https://scripts.sil.org/OFL


-----------------------------------------------------------
SIL OPEN FONT LICENSE Version 1.1 - 26 February 2007
-----------------------------------------------------------

PREAMBLE
The goals of the Open Font License (OFL) are to stimulate worldwide
development of collaborative font projects, to support the font creation
efforts of academic and linguistic communities, and to provide a free and
open framework in which fonts may be shared and improved in partnership
with others.

The OFL allows the licensed fonts to be used, studied, modified and
redistributed freely as long as they are not sold by themselves. The
fonts, including any derivative works, can be bundled, embedded,
redistributed and/or sold with any software provided that any reserved
names are not used by derivative works. The fonts and derivatives,
however, cannot be released under any other type of license. The
requirement for fonts to remain under this license does not apply
to any document created using the fonts or their derivatives.

DEFINITIONS
"Font Software" refers to the set of files released by the Copyright
Holder(s) under this license and clearly marked as such. This may
include source files, build scripts and documentation.

"Reserved Font Name" refers to any names specified as such after the
copyright statement(s).

"Original Version" refers to the collection of Font Software components as
distributed by the Copyright Holder(s).

"Modified Version" refers to any derivative made by adding to, deleting,
or substituting -- in part or in whole -- any of the components of the
Original Version, by changing formats or by porting the Font Software to a
new environment.

"Author" refers to any designer, engineer, programmer, technical
writer or other person who contributed to the Font Software.

PERMISSION & CONDITIONS
Permission is hereby granted, free of charge, to any person obtaining
a copy of the Font Software, to use, study, copy, merge, embed, modify,
redistribute, and sell modified and unmodified copies of the Font
Software, subject to the following conditions:

1) Neither the Font Software nor any of its individual components,
in Original or Modified Versions, may be sold by itself.

2) Original or Modified Versions of the Font Software may be bundled,
redistributed and/or sold with any software, provided that each copy
contains the above copyright notice and this license. These can be
included either as stand-alone text files, human-readable headers or
in the appropriate machine-readable metadata fields within text or
binary files as long as those fields can be easily viewed by the user.

3) No Modified Version of the Font Software may use the Reserved Font
Name(s) unless explicit written permission is granted by the corresponding
Copyright Holder. This restriction only applies to the primary font name as
presented to the users.

4) The name(s) of the Copyright Holder(s) or the Author(s) of the Font
Software shall not be used to promote, endorse or advertise any
Modified Version, except to acknowledge the contribution(s) of the
Copyright Holder(s) and the Author(s) or with their explicit written
permission.

5) The Font Software, modified or unmodified, in part or in whole,
must be distributed entirely under this license, and must not be
distributed under any other license. The requirement for fonts to
remain under this license does not apply to any document created
using the Font Software.

TERMINATION
This license becomes null and void if any of the above conditions are
not met.

DISCLAIMER
THE FONT SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO ANY WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT
OF COPYRIGHT, PATENT, TRADEMARK, OR OTHER RIGHT. IN NO EVENT SHALL THE
COPYRIGHT HOLDER BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY,
INCLUDING ANY GENERAL, SPECIAL, INDIRECT, INCIDENTAL, OR CONSEQUENTIAL
DAMAGES, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
FROM, OUT OF THE USE OR INABILITY TO USE THE FONT SOFTWARE OR FROM
OTHER DEALINGS IN THE FONT SOFTWARE.
```

</details>
