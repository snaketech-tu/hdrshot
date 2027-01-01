<div align="center">

<img src="https://raw.githubusercontent.com/snaketech-tu/hdrshot/main/crates/hdrshot-gui/assets/icon.png" width="128" alt="hdrshot icon">

# hdrshot

**HDR screenshots that look right everywhere.**

[![Release](https://img.shields.io/github/v/release/snaketech-tu/hdrshot?style=flat-square&color=0e7fc0)](https://github.com/snaketech-tu/hdrshot/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/snaketech-tu/hdrshot/total?style=flat-square&color=0e7fc0&cacheSeconds=3600)](https://github.com/snaketech-tu/hdrshot/releases)
[![License](https://img.shields.io/github/license/snaketech-tu/hdrshot?style=flat-square&cacheSeconds=3600)](https://github.com/snaketech-tu/hdrshot/blob/main/LICENSE)

[**Download**](#download) · [Try it in your browser](https://snaketech-tu.github.io/hdrshot/) · [Documentation](https://github.com/snaketech-tu/hdrshot/tree/main/docs)

<img src="https://raw.githubusercontent.com/snaketech-tu/hdrshot/main/docs/images/app.png" width="560" alt="The hdrshot desktop app after converting a batch of game screenshots">

</div>

Game Bar and the NVIDIA app save HDR screenshots as JPEG XR, which almost
nothing opens. Other screenshot tools only capture SDR. hdrshot takes HDR
screenshots on Windows and saves them as HDR PNG, AVIF, Ultra HDR JPEG or
JPEG XL, plus an SDR copy, so they look right in browsers, on phones and in
Discord.

It also converts HDR images you already have (JPEG XR, phone photos,
OpenEXR, JPEG XL and more) on Windows, macOS and Linux, and shows them in
real HDR on Windows and macOS.

<p align="center">
<img src="https://raw.githubusercontent.com/snaketech-tu/hdrshot/main/docs/images/before-after.jpg" width="100%" alt="One screenshot split in two: on the left, dark and gray, as an app without HDR support shows the HDR file; on the right, with warm torchlight and clear detail, as hdrshot converts it.">
<br><sub>Left: an HDR screenshot in an app without HDR support. Right: converted by hdrshot.</sub>
</p>

<p align="center">
<img src="https://raw.githubusercontent.com/snaketech-tu/hdrshot/main/docs/images/conversions.svg" width="100%" alt="hdrshot reads JPEG XR, gain map JPEG, HEIC, OpenEXR, Radiance, HDR PNG, HDR AVIF and JPEG XL, and writes HDR PNG, HDR AVIF, Ultra HDR JPEG, HDR JPEG XL and SDR PNG or JPEG. Use it as a desktop app, on the command line, in the browser, from the right-click menu or as a watch folder.">
</p>

## Screenshots (Windows)

Press **Ctrl+Shift+PrtScn** to capture the game window, or hold **View** and
press **RB** on an Xbox controller (**Create** and **R1** on a PlayStation
one). **Ctrl+Alt+PrtScn** lets you drag a region, across monitors if needed. Captures are saved under `Pictures\hdrshot` in a
folder per game, converted to the formats you picked, and copied to the
clipboard ready for Discord. The **Screenshots** tab lists them by game and
date.

<p align="center">
<img src="https://raw.githubusercontent.com/snaketech-tu/hdrshot/main/docs/images/screenshots-tab.jpg" width="560" alt="The Screenshots tab of hdrshot, showing nine Phantom Blade Zero screenshots grouped under Tuesday, 8 December and Wednesday, 9 December 2026">
</p>

The shortcut works while hdrshot is running, so it can sit in the tray and
start with Windows.

| | Captures HDR | Saves HDR as | Region capture |
| --- | --- | --- | --- |
| Windows Game Bar | Yes, any GPU | JPEG XR | No |
| NVIDIA app | Yes, NVIDIA GPUs only | JPEG XR | No |
| AMD Adrenalin | No HDR capture documented by AMD | No | Yes |
| Steam | Depends on version and settings | Depends on version and settings | No |
| ShareX, Snipping Tool | No | No | Yes |
| hdrshot | Yes, any GPU | PNG, AVIF, Ultra HDR JPEG, JPEG XL, plus SDR | Yes |

## Converting

Drop files or folders on the app and press **Convert**. Brightness and white
level are read from each image, so there's nothing to tune.

| Output | Shown in HDR by |
| --- | --- |
| HDR PNG (Rec.2020 PQ) | Windows Photos, Chrome, Edge, HDR viewers |
| HDR AVIF (10-bit, about 1/20 the size of the PNG) | Chrome, Edge, Firefox |
| Ultra HDR JPEG (gain map) | Chrome, Edge, Android, Instagram; SDR everywhere else |
| HDR JPEG XL (lossless, 16-bit by default) | Chrome, JPEG XL viewers |
| SDR PNG or JPEG | Everything, tone-mapped the way Windows shows HDR on an SDR screen |

Inputs: JPEG XR, Ultra HDR and iPhone JPEGs, HEIC, OpenEXR, Radiance `.hdr`,
HDR PNG, HDR AVIF and JPEG XL.

Other things it does:

- Watches a folder (such as your Game Bar captures) and converts new files
  as they appear
- Crops an image and keeps it HDR, picking the part in true HDR on
  Windows and macOS (**Crop** in the right-click menu, `--crop`)
- Adds **Convert with hdrshot** to the right-click menu on Windows
- Copies or drags images into Discord in a form Discord displays correctly
- Shows whether a file is actually HDR and how bright it gets (`--info`)
- Written in Rust, uses all CPU cores, no C libraries for image code

## HDR viewer (Windows and macOS)

Most image viewers show HDR files in SDR or not at all. With HDR enabled on
Windows, or on a Mac with an XDR/HDR display, hdrshot shows any image it can
read at its real brightness. Click an image in the app or run
`hdrshot --view`. Arrow keys step through images, the mouse wheel zooms,
**F** toggles full screen and **T** tone-maps highlights your display can't
reach. See [the viewer docs](https://github.com/snaketech-tu/hdrshot/blob/main/docs/desktop-app.md#hdr-viewer-windows-and-macos).

## Download

| Platform | Desktop app | Command line |
| --- | --- | --- |
| Windows 10/11 (x64) | [`hdrshot.exe`](https://github.com/snaketech-tu/hdrshot/releases/latest/download/hdrshot.exe) | [`hdrshot-cli.exe`](https://github.com/snaketech-tu/hdrshot/releases/latest/download/hdrshot-cli.exe) |
| Windows 10/11 (ARM64) | [`hdrshot-arm64.exe`](https://github.com/snaketech-tu/hdrshot/releases/latest/download/hdrshot-arm64.exe) | [`hdrshot-cli-arm64.exe`](https://github.com/snaketech-tu/hdrshot/releases/latest/download/hdrshot-cli-arm64.exe) |
| macOS 11+ (Apple silicon and Intel) | [`hdrshot-gui-macos.dmg`](https://github.com/snaketech-tu/hdrshot/releases/latest/download/hdrshot-gui-macos.dmg) | [`hdrshot-cli-macos.tar.gz`](https://github.com/snaketech-tu/hdrshot/releases/latest/download/hdrshot-cli-macos.tar.gz) |
| Linux (x64) | [`hdrshot-gui-linux-x64.tar.gz`](https://github.com/snaketech-tu/hdrshot/releases/latest/download/hdrshot-gui-linux-x64.tar.gz) | [`hdrshot-cli-linux-x64.tar.gz`](https://github.com/snaketech-tu/hdrshot/releases/latest/download/hdrshot-cli-linux-x64.tar.gz) |
| Linux (ARM64) | [`hdrshot-gui-linux-arm64.tar.gz`](https://github.com/snaketech-tu/hdrshot/releases/latest/download/hdrshot-gui-linux-arm64.tar.gz) | [`hdrshot-cli-linux-arm64.tar.gz`](https://github.com/snaketech-tu/hdrshot/releases/latest/download/hdrshot-cli-linux-arm64.tar.gz) |

No installer. Checksums are in `SHA256SUMS.txt` on each release. The builds
aren't signed with a paid certificate, so the first launch needs an extra
click:

- **Windows:** on the SmartScreen warning, click **More info**, then
  **Run anyway**.
- **macOS:** go to **System Settings → Privacy & Security** and click
  **Open Anyway**, or run
  `xattr -dr com.apple.quarantine /Applications/hdrshot.app`.

On Linux, to add the app to your application menu:

```sh
install -Dm755 hdrshot-gui -t ~/.local/bin
install -Dm644 hdrshot.desktop -t ~/.local/share/applications
cp -r icons/hicolor ~/.local/share/icons/
```

Or install with [Scoop](https://scoop.sh) on Windows (`scoop update hdrshot`
keeps it current):

```sh
scoop bucket add snaketech https://github.com/snaketech-tu/scoop-bucket
scoop install hdrshot
```

Or with Cargo (Rust 1.99+):

```sh
cargo install hdrshot        # command line
cargo install hdrshot-gui    # desktop app
```

Or skip installing and use [the browser version](https://snaketech-tu.github.io/hdrshot/).
It runs locally and never uploads your images, but it's slower, can't read
AVIF and has no screenshots, watch folder or clipboard support.

## Command line

The Windows binary is `hdrshot-cli`; rename it or adjust the examples.

```sh
hdrshot shot.jxr                         # writes shot_hdr.png
hdrshot --both -o out/ *.jxr             # HDR and SDR, into out/
hdrshot -r Captures/                     # a folder and its subfolders
hdrshot --format avif shot.jxr           # AVIF instead of PNG
hdrshot --sdr --sdr-format jpeg shot.jxr # SDR JPEG only
hdrshot --watch Captures/ --copy         # convert new screenshots, copy them
hdrshot --info shot_hdr.png              # is this file HDR?
```

Existing files are skipped, and the exit code is non-zero if anything
failed. Everything else is in [the CLI reference](https://github.com/snaketech-tu/hdrshot/blob/main/docs/cli.md).

## Sharing on Discord

Discord gets several HDR formats wrong, so **Copy for Discord**, drag-out
and `--copy` hand it a fixed-up PNG instead. Your saved files aren't touched.

| Saved as | Discord's problem | What gets copied |
| --- | --- | --- |
| PNG | The Electron client turns PNGs with a `cICP` chunk yellow (the newer Phoenix client is fine) | Same PNG without `cICP`/`mDCV` |
| AVIF | Ignores PQ, looks blown out | HDR PNG |
| Ultra HDR JPEG | Drops the gain map, shows SDR | HDR PNG |
| JPEG XL | Can't open it | HDR PNG |

Saved PNGs keep `cICP` because Windows Photos needs it. To save
Discord-ready PNGs directly, turn on **PNG for Discord's Electron client** or
pass `--for-discord`.

HDR shows in the Discord desktop app and in Chromium browsers on an HDR
display, but not reliably on mobile. Files over the 10 MB free upload limit
get a smaller copy on request.

## More

- [Desktop app guide](https://github.com/snaketech-tu/hdrshot/blob/main/docs/desktop-app.md)
- [How hdrshot works](https://github.com/snaketech-tu/hdrshot/blob/main/docs/how-it-works.md)
- [Credits](https://github.com/snaketech-tu/hdrshot/blob/main/docs/credits.md): built on jxr, rav1e, rav1d, jxl-oxide, egui and others

Found a bug? [Open an issue](https://github.com/snaketech-tu/hdrshot/issues/new/choose).
**Report a problem** in Settings (or `hdrshot --diagnostics`) collects the
details for you. Questions go in
[Discussions](https://github.com/snaketech-tu/hdrshot/discussions), security
reports per `SECURITY.md`.

## License

[Apache-2.0](https://github.com/snaketech-tu/hdrshot/blob/main/LICENSE). Made
by snake.tech. If you find it useful, you can support it on
[Ko-fi](https://ko-fi.com/snake_tech).
