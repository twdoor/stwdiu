<h1 align="center">
  <img src="stwdiu_colored.svg" alt="" width="80" height="80"><br>
  Stwdiu <sub>(was Twome)</sub>
</h1>

<p align="center">A Markdown writing app for Linux, Windows, and Android that keeps your work in local files.</p>

<p align="center">
  <a href="https://twdoor.github.io/stwdiu/">Website</a> ·
  <a href="https://twdoor.github.io/stwdiu/guide.html">Documentation</a> ·
  <a href="#install">Downloads</a> ·
  <a href="https://github.com/twdoor/stwdiu/releases">Releases</a>
</p>

[![A wiki entry for Lake Orin open beside a chapter of The Far Shore in Stwdiu](docs/assets/split.webp)](https://twdoor.github.io/stwdiu/#features)

Stwdiu opens a folder of Markdown files as a **vault**. Write chapters, rearrange an outline, and keep notes about characters and places beside your draft. Stwdiu saves edits directly to the files in that folder, so you can open them in any text editor.

The name comes from the Romanian *studiu*. Think of a quiet study with a book open on the desk and a quill close at hand.

**Coming from Twome?** Stwdiu 0.8 keeps your vaults, settings and plugins in place. Leave the hidden `.twome` folder and the `twome` configuration directory as they are.

## Install

| Platform | Intel or AMD (x64) | ARM64 |
| --- | --- | --- |
| Windows | [Portable ZIP](https://github.com/twdoor/stwdiu/releases/latest/download/Stwdiu-Windows-x64.zip) | [Portable ZIP](https://github.com/twdoor/stwdiu/releases/latest/download/Stwdiu-Windows-ARM64.zip) |
| Linux | [AppImage](https://github.com/twdoor/stwdiu/releases/latest/download/Stwdiu-x86_64.AppImage) | [AppImage](https://github.com/twdoor/stwdiu/releases/latest/download/Stwdiu-aarch64.AppImage) |
| Android | — | [ARM64 APK](https://github.com/twdoor/stwdiu/releases/latest/download/Stwdiu-Android-arm64-v8a.apk) |

**Android** — Download and install the ARM64 APK (Android 8.0 or newer). Install over Twome to keep your drafts. For future releases, use **Settings → Updates**.

**Windows** — Extract the ZIP and open `stwdiu.exe`. To update, close Stwdiu and replace the executable with the one from the new ZIP. The vault and settings stay in their own folders.

**Linux** — Make the AppImage executable and run it, or use the installer below for an application menu entry. Run it as your regular user. It detects x86-64 and ARM64 automatically.

```sh
curl -fsSLo install.sh https://github.com/twdoor/stwdiu/releases/latest/download/install.sh && sh install.sh
```

The [installer](install.sh) uses `curl`, `flock`, and `sha256sum`. It verifies the download, installs Stwdiu in `~/.local/bin`, and adds it to your application menu. To install a specific release, pass its tag to the downloaded script with `sh install.sh v0.8.0`.

Both AppImages support Wayland and X11. See [installation and updates](https://twdoor.github.io/stwdiu/guide.html#install) for FUSE troubleshooting and desktop integration.

## Start writing

1. Choose **Add vault → Open folder** to use an existing project, or **New vault** to start one.
2. Select **New text** on the overview, give your draft a title, and press **Enter**.
3. When you need another chapter, create a **New manuscript** and use **Chapters → Attach file** to bring in your draft.

Press **Ctrl+Space** anywhere in the app to find a document or command. If `~/.local/bin` is on your `PATH`, you can open a vault directly with `stwdiu "/path/to/your/vault"`.

## Explore Stwdiu

| Guide | What you can do |
| --- | --- |
| [Manuscripts](https://twdoor.github.io/stwdiu/guide.html#manuscripts) | Read the whole book in one scroll while keeping a separate file for each chapter. |
| [Outlines](https://twdoor.github.io/stwdiu/guide.html#outlines) | Plan scenes, link them to chapters, and try a new order before applying it to the draft. |
| [Wikis and links](https://twdoor.github.io/stwdiu/guide.html#wiki) | Give characters and places their own pages. Follow links back to the scenes where they appear. |
| [Split view](https://twdoor.github.io/stwdiu/guide.html#navigation) | Keep a map, research note, or second draft open beside your manuscript. |
| [Daily goals](https://twdoor.github.io/stwdiu/guide.html#progress) | Track words written, focused time, and writing streaks for each vault. |
| [Plugins & addons](REFERENCE.md#plugins-and-addons) | Build sandboxed Lua plugins with commands, custom views, side panels, live Markdown blocks, rich templates, themes, and export styles. |

The [full reference](REFERENCE.md) covers file formats, shortcuts, v2 Lua plugins and templates, themes, and more. You can also browse the [default settings](config/config.toml), the [Story Studio showcase addon](examples/plugins/story-studio), and the [character sheet template](examples/plugins/character-sheet).

## Build from source

Stwdiu uses Rust 1.100 or later, GPUI, and `gpui-base` (via `stwdiu-ui`).

**Android preview** — Open a vault with the system folder picker and resume writing from the overview. Edit manuscript chapters in place, work with linked outlines and wikis, import desktop templates, and keep a second document open. The [Android guide](android/README.md) covers shared history, storage, recovery and building an ARM64 phone APK.

**Windows** — Install the native Rust MSVC toolchain for x64 or ARM64, Visual Studio Build Tools with Desktop development with C++, and the Windows SDK with `fxc.exe`. Run these commands in PowerShell.

```powershell
cargo test --locked
cargo build --locked --release
.\target\release\stwdiu.exe
```

**Linux** — Install a C compiler, `pkg-config`, and the Fontconfig, FreeType, Wayland, and xkbcommon development libraries. Running the app requires a working graphics driver.

```sh
cargo run --locked
cargo run --locked -- "/path/to/writing folder"
cargo test --locked
```

For X11 support, install the XCB and xkbcommon-x11 development libraries and enable the `x11` Cargo feature. To build a release binary with X11 support and register it in your application menu, run the following commands.

```sh
cargo build --locked --release --features x11
install -Dm755 target/release/stwdiu "$HOME/.local/bin/stwdiu"
"$HOME/.local/bin/stwdiu" --install-desktop
```

### Preview the website

GitHub Pages publishes [docs/](docs/) from `main`. The site uses static HTML, CSS, and JavaScript. To preview changes at [localhost:8000](http://localhost:8000/), run this command from the repository root.

```sh
python3 -m http.server 8000 --bind 127.0.0.1 --directory docs
```

### Publish a release

Update both Cargo manifests and `Cargo.lock`, then push a matching tag such as `v0.8.0`. Tags such as `v0.8.0-rc.1` publish prereleases.

To try the packages first, run [Release builds](.github/workflows/release.yml) manually on `main`. This runs desktop tests and release builds in parallel, caches compiled dependencies for later runs, and makes the packages available to download without publishing. Once the run succeeds, tag that exact commit to publish the tested packages without rebuilding. If there is no matching successful run with all five packages, including the signed Android APK, the tag triggers a full build and test run.

The workflow publishes the AppImages, portable ZIPs, signed ARM64 APK, `SHA256SUMS`, and the Linux installer. The copies named `Twome-*.AppImage` let older installations discover the update.

To package locally, run `scripts/build-appimage.sh target/release/stwdiu APPIMAGETOOL RUNTIME dist` on Linux with the matching appimagetool and runtime pinned in the workflow. Packaging uses `patchelf` and `desktop-file-validate`. On Windows, use `./scripts/build-windows.ps1 -Binary target/release/stwdiu.exe -Arch x64` or substitute `ARM64`. The workflow links the MSVC runtime statically for portable builds.
