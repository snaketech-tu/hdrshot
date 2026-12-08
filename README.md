<div align="center">

<img src="https://raw.githubusercontent.com/snaketech-tu/hdrshot/main/crates/hdrshot-gui/assets/icon.png" width="128" alt="hdrshot icon">

# hdrshot

**HDR screenshots that look right everywhere. Also converts the HDR images
you already have, and shows them in true HDR.**

[![Release](https://img.shields.io/github/v/release/snaketech-tu/hdrshot?style=flat-square&color=0e7fc0)](https://github.com/snaketech-tu/hdrshot/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/snaketech-tu/hdrshot/total?style=flat-square&color=0e7fc0&cacheSeconds=3600)](https://github.com/snaketech-tu/hdrshot/releases)
[![CI](https://img.shields.io/github/actions/workflow/status/snaketech-tu/hdrshot/ci.yml?branch=main&style=flat-square&label=CI)](https://github.com/snaketech-tu/hdrshot/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/hdrshot?style=flat-square&color=0e7fc0)](https://crates.io/crates/hdrshot)
[![License](https://img.shields.io/github/license/snaketech-tu/hdrshot?style=flat-square&cacheSeconds=3600)](https://github.com/snaketech-tu/hdrshot/blob/main/LICENSE)
![Platforms](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-555?style=flat-square)

[**Download**](https://github.com/snaketech-tu/hdrshot/releases/latest) ·
[HDR screenshots](#hdr-screenshots) ·
[HDR viewer](#hdr-viewer) ·
[Try it in your browser](https://snaketech-tu.github.io/hdrshot/) ·
[Desktop app](#desktop-app) ·
[Command line](#command-line) ·
[How it works](#how-it-works)

<img src="https://raw.githubusercontent.com/snaketech-tu/hdrshot/main/docs/images/app.png" width="560" alt="The hdrshot desktop app after converting a batch of screenshots">

</div>

Press **Ctrl+Shift+PrtScn** in a game and hdrshot saves an HDR screenshot
of its window on Windows, as HDR PNG, AVIF, Ultra HDR JPEG or JPEG XL with
an SDR copy, ready to paste into Discord. Game Bar and the NVIDIA app save HDR
screenshots as JPEG XR, which few apps can open, and most screenshot tools
capture only SDR. hdrshot keeps the brightness of the game and writes
formats that browsers, Discord and phones show correctly.

It also converts the HDR images you already have, such as Game Bar and
NVIDIA app screenshots, phone HDR photos, OpenEXR and JPEG XL, on Windows,
macOS and Linux, and on Windows shows any of them full screen in true HDR.

<p align="center">
<img src="https://raw.githubusercontent.com/snaketech-tu/hdrshot/main/docs/images/before-after.jpg" width="100%" alt="One screenshot split in two: on the left, dark and gray, as an app without HDR support shows the HDR file; on the right, with warm torchlight and clear detail, as hdrshot converts it.">
<br><sub>Left: an HDR screenshot in an app without HDR support. Right: converted by hdrshot.</sub>
</p>

<p align="center">
<img src="https://raw.githubusercontent.com/snaketech-tu/hdrshot/main/docs/images/conversions.svg" width="100%" alt="hdrshot reads JPEG XR, gain map JPEG, HEIC, OpenEXR, Radiance, HDR PNG, HDR AVIF and JPEG XL, and writes HDR PNG, HDR AVIF, Ultra HDR JPEG, HDR JPEG XL and SDR PNG or JPEG. Use it as a desktop app, on the command line, in the browser, from the right-click menu or as a watch folder.">
</p>

## HDR screenshots

On Windows 10 and 11, the desktop app takes the screenshots itself, in the
16-bit float data the screen shows, so nothing is lost before converting.

- **One key, or a controller.** **Ctrl+Shift+PrtScn** saves the game's
  window; Settings can switch it to the whole screen or all screens. On a
  controller, hold **View** and press **RB**. A second shortcut,
  **Ctrl+Alt+PrtScn**, freezes your screens so you can drag a box around
  the part you want, also across monitors.
- **Ready to share.** Each screenshot is saved in a folder per game (and,
  if you like, per month) under `Pictures\hdrshot`, converted to the formats you choose for screenshots
  (for example HDR AVIF and SDR JPEG), and copied for Discord. A
  notification names every file written. The JPEG XR file Windows
  captures is deleted once converted, unless you choose to keep it.
- **Gallery.** The **Screenshots** view lists your screenshots by date and
  game, with a large preview, Copy for Discord and Convert.
- **Always ready.** The shortcut works while hdrshot runs, so on first
  start the app offers to stay in the tray and start with Windows.

| | Captures HDR | Saves HDR as | Region capture |
| --- | --- | --- | --- |
| Windows Game Bar | Yes | JPEG XR | No |
| NVIDIA app | Yes, with an NVIDIA graphics card | JPEG XR | No |
| Steam | Depends on the Steam version and settings | Depends on the Steam version and settings | No |
| ShareX, Snipping Tool | No, SDR only | No | Yes |
| hdrshot | Yes | HDR PNG, AVIF, Ultra HDR JPEG, JPEG XL, plus an SDR copy | Yes |

## HDR viewer

Most image viewers show HDR files in SDR, or not at all. On Windows 10 and
11 with HDR on, and on Macs with an XDR or HDR display, hdrshot shows
every image it reads, from JPEG XR screenshots to phone photos and OpenEXR
renders, in true HDR, with the brightness the file holds. Click any image in the app, or run `hdrshot
--view` on the command line. It opens in a window; **F** or a
double-click switches to full screen. Step through images with the arrow
keys, zoom with the mouse wheel, and press **T** to fit highlights
brighter than your display to it. More in
[the desktop app guide](https://github.com/snaketech-tu/hdrshot/blob/main/docs/desktop-app.md#hdr-viewer-windows-and-macos).

## Features

- **HDR PNG.** Rec.2020 PQ with the brightness of the original
  screenshot, shown in HDR by Windows Photos, Chrome, Edge and HDR image
  viewers.
- **HDR AVIF.** The same HDR picture as a 10-bit AVIF, about a
  twentieth of the PNG's size, shown in HDR by Chrome, Edge and Firefox.
- **Ultra HDR JPEG.** Or as a JPEG with a gain map: every app shows the
  SDR picture, and Chrome, Edge, Android and Instagram brighten it to HDR.
- **HDR JPEG XL.** The same HDR picture as the PNG in a lossless JPEG XL,
  shown in HDR by Chrome and viewers with JPEG XL support. Smaller than the
  PNG for game screenshots and photos; desktop screenshots can come out
  larger.
- **SDR PNG or JPEG.** Tone-mapped the way Windows shows the
  screenshot on an SDR screen, with highlights that roll off smoothly and
  colors that keep their hue.
- **No settings needed.** Brightness, peak and white level come from the
  image itself. Drop files or folders, pick HDR, SDR or both, press Convert.
  On first start, a short setup asks what Copy gives (a PNG for Discord or
  the saved file) and which screenshot folder to watch, if any.
- **No surprises.** Settings show the exact files an image becomes, and
  only the settings of the formats made. The large preview (and `hdrshot
  --info`) says whether a file is HDR and how bright it gets, and where
  each format shows in HDR is listed in
  [the guide](https://github.com/snaketech-tu/hdrshot/blob/main/docs/desktop-app.md#where-each-hdr-format-shows-in-hdr).
- **Copy for Discord.** One click puts the image on the clipboard in a
  form Discord shows with correct colors. On Windows you can also drag it
  straight from the list into Discord.
- **Phone HDR photos.** Reads the HDR photos phones take: Ultra HDR JPEGs
  from Android phones (Pixel, Samsung, OnePlus and others), iPhone HEIC
  photos and iPhone JPEGs. They come out as bright as the phone shows them
  on an HDR screen.
- **Other HDR inputs.** Also reads OpenEXR (`.exr`), Radiance (`.hdr`),
  HDR PNG, HDR AVIF (including AVIFs with a gain map) and JPEG XL (`.jxl`)
  files, for game photo modes, renders, photo exports and re-tone-mapping.
- **Watch folder.** Converts each new screenshot saved to a
  folder, such as the Game Bar or NVIDIA app captures folder, as soon as it
  is written. On Windows it can keep doing so from the tray, starting with
  Windows if you like.
- **Double-click or right-click to convert.** Can open `.jxr`, `.exr`
  and `.hdr` files with hdrshot on Windows and Linux, is listed under
  **Open with** for the
  other formats it reads, and on Windows adds **Convert with hdrshot** to
  their right-click menu.
- **Pure Rust.** Converts on all CPU cores, and the image code needs no C
  libraries.

## Download

The desktop app and the `hdrshot` command-line tool are separate downloads.
These links always point to the
[latest release](https://github.com/snaketech-tu/hdrshot/releases/latest).

| Platform | Desktop app | Command line |
| --- | --- | --- |
| Windows 10/11 (x64) | [`hdrshot.exe`](https://github.com/snaketech-tu/hdrshot/releases/latest/download/hdrshot.exe) | [`hdrshot-cli.exe`](https://github.com/snaketech-tu/hdrshot/releases/latest/download/hdrshot-cli.exe) |
| macOS 11+ (Apple silicon and Intel) | [`hdrshot-gui-macos.dmg`](https://github.com/snaketech-tu/hdrshot/releases/latest/download/hdrshot-gui-macos.dmg) | [`hdrshot-cli-macos.tar.gz`](https://github.com/snaketech-tu/hdrshot/releases/latest/download/hdrshot-cli-macos.tar.gz) |
| Linux (x64) | [`hdrshot-gui-linux-x64.tar.gz`](https://github.com/snaketech-tu/hdrshot/releases/latest/download/hdrshot-gui-linux-x64.tar.gz) | [`hdrshot-cli-linux-x64.tar.gz`](https://github.com/snaketech-tu/hdrshot/releases/latest/download/hdrshot-cli-linux-x64.tar.gz) |

`SHA256SUMS.txt` in each release lists the checksums of all downloads. The
app's **Update** button checks its download against this list.

No installer is needed. On Windows, run the `.exe` directly. The
command-line examples below call the tool `hdrshot`; with the Windows
download, type `hdrshot-cli` instead, or rename the file. On macOS, open
the disk image and drag hdrshot to Applications. On Linux and for the macOS
command line, unpack the archive. The builds aren't signed
with a paid certificate, so the first launch needs one extra step:

- **Windows**: if SmartScreen says "Windows protected your PC", choose
  **More info**, then **Run anyway**.
- **macOS**: if the app "can't be opened", open **System Settings → Privacy
  & Security** and choose **Open Anyway** next to hdrshot (on older macOS,
  right-click the app and choose **Open**). Or remove the download
  quarantine in Terminal:
  `xattr -dr com.apple.quarantine /Applications/hdrshot.app`,
  or `xattr -d com.apple.quarantine hdrshot` for the command-line tool.

On Linux, to list the app in your application menu and open `.jxr` files
with it, install the files from the unpacked folder (and copy `hdrshot`
from the command-line archive to `~/.local/bin` as well, if you want it):

```sh
install -Dm755 hdrshot-gui -t ~/.local/bin
install -Dm644 hdrshot.desktop -t ~/.local/share/applications
cp -r icons/hicolor ~/.local/share/icons/
```

### With Scoop

On Windows, [Scoop](https://scoop.sh) installs both tools and keeps them up
to date:

```sh
scoop bucket add snaketech https://github.com/snaketech-tu/scoop-bucket
scoop install hdrshot
```

This adds the `hdrshot` command (the command-line tool), the `hdrshot-gui`
command (the desktop app) and a Start menu shortcut. `scoop update hdrshot`
updates both; the app's **Check for updates** shows that command instead of
replacing the files itself.

### With Cargo

With [Rust](https://rustup.rs) 1.99 or newer installed, both tools can also be built from
[crates.io](https://crates.io/crates/hdrshot):

```sh
cargo install hdrshot        # command-line tool
cargo install hdrshot-gui    # desktop app
```

### In the browser

To convert a few images without installing anything, open
[snaketech-tu.github.io/hdrshot](https://snaketech-tu.github.io/hdrshot/). It
runs the same conversion as the desktop app, with the same defaults, on your
computer: images are never uploaded. It works in current versions of Chrome,
Edge, Firefox and Safari.

The desktop app is faster and does more:

| | Desktop app | Browser version |
| --- | --- | --- |
| Inputs and outputs | All formats | All formats, except AVIF input |
| Speed | All CPU cores for each image | One core per image; AVIF takes about four times as long |
| Saving | Next to the originals or into a folder, keeping the capture date | Downloads (one file or a .zip that keeps the capture date), or into a folder in Chrome and Edge |
| Copy for Discord | Clipboard, and drag out on Windows | Download, then drop the file into Discord; browsers can't copy HDR images |
| HDR screenshots, watch folder, tray, right-click convert, Recycle Bin | Yes | No |

## Desktop app

1. Drop `.jxr` files or folders on the window, click the drop area or
   **Add files**, or paste files copied in Explorer or Finder with Ctrl+V.
   With no files copied, Ctrl+V adds the HDR screenshot you just took.
2. The row of buttons under the list shows the current settings: what to
   create (for example **HDR PNG + SDR PNG**), where to save, the largest
   size and what happens after converting. Click one to change it, for
   example to **HDR only**, **AVIF** or another folder.
3. Press **Convert**. The app shows the progress and the time left, then a
   summary of what was saved and what failed, with **Open folder** and
   **Retry failed**.

All settings are also on the **Settings** page, opened with the button at
the top right; Esc or the back button returns to the list.

The app can also take HDR screenshots (see [above](#hdr-screenshots)),
copy images for Discord, watch a folder for new screenshots, run in the
tray, convert from the right-click menu, replace originals with the
converted files and more. All options are described in
[the desktop app guide](https://github.com/snaketech-tu/hdrshot/blob/main/docs/desktop-app.md).

## Command line

```
hdrshot [OPTIONS] <INPUTS>...
hdrshot [OPTIONS] --watch <FOLDER> [INPUTS]...
```

Inputs are image files or folders. Files that already exist are skipped,
and the exit code is non-zero if any file failed.

```sh
hdrshot shot.jxr                         # writes shot_hdr.png (HDR only)
hdrshot --both -o out/ a.jxr b.jxr       # HDR and SDR, into out/
hdrshot *.jxr                            # wildcards work in cmd and PowerShell too
hdrshot -r Captures/                     # a folder, including its subfolders
hdrshot --sdr --sdr-white 203 shot.jxr   # darker SDR result
hdrshot --format avif shot.jxr           # HDR as AVIF instead of PNG
hdrshot --sdr --sdr-format jpeg --jpeg-quality 85 shot.jxr
hdrshot --max-height 1440 --subfolders -o out/ Captures/
hdrshot --name "{name}-{type}" shot.jxr  # writes shot-hdr.png
hdrshot --copy-small shot.jxr            # convert, then copy for Discord
hdrshot --watch Captures/ --copy         # convert each new screenshot, copy it
hdrshot --json Captures/ > results.jsonl # one JSON line per input, for scripts
hdrshot --dry-run Captures/              # list the files it would write, write nothing
hdrshot --info shot_hdr.png              # is this file HDR?
```

All options, the JSON output, exit codes and shell completions are in
[the command-line reference](https://github.com/snaketech-tu/hdrshot/blob/main/docs/cli.md).

## Sharing on Discord

Discord shows some HDR files wrong, so **Copy for Discord**, dragging an
image out of the desktop app's list and `--copy` can give Discord a
different file than the one saved. The saved files are never changed.

| Saved HDR format | What Discord does with it | What gets copied |
| --- | --- | --- |
| PNG | Its image service converts PNGs that carry a `cICP` chunk to SDR with swapped colors, so warm scenes turn yellow. Without the chunk, it shows the image in HDR. | The same PNG without the `cICP` and `mDCV` chunks. The ICC profile, which also marks the image as BT.2020 PQ, stays and is kept under 32 KB, since Discord drops larger profiles. |
| AVIF | Ignores the PQ transfer, so the image looks far too bright. | An HDR PNG made for Discord and kept in a temporary folder. The desktop app makes it while converting the last image of a batch, and for the others when Copy for Discord is clicked or the image is first dragged out. |
| Ultra HDR JPEG | Drops the gain map and shows only the SDR base image. | The same HDR PNG made for Discord. |
| JPEG XL | Can't show it. | The same HDR PNG made for Discord. |

The saved PNG keeps `cICP` because Windows Photos and most HDR viewers need
it to show HDR. To save PNGs in the Discord form, turn on
**Discord-compatible PNG** in the app or use `--for-discord`.

HDR in Discord works in the desktop app and in Chromium-based browsers on an
HDR display. The mobile apps do not reliably show HDR images, at least in
the inline preview. Discord's upload limit for free accounts is 10 MB, so the
app offers a smaller copy when the PNG is larger.

## How it works

Windows HDR screenshots store linear scRGB: BT.709 primaries, where 1.0 is
80 nits, values above 1.0 are highlights and negative values are colors
outside BT.709. Decoding uses [`jxr`](https://crates.io/crates/jxr), a pure
Rust JPEG XR decoder, so no C toolchain is needed.

The details, including AVIF, Ultra HDR JPEG and every input format, are in
[How hdrshot works](https://github.com/snaketech-tu/hdrshot/blob/main/docs/how-it-works.md).

## Building from source

See [CONTRIBUTING.md](https://github.com/snaketech-tu/hdrshot/blob/main/CONTRIBUTING.md).

## Feedback

To report a problem or ask for a feature,
[open an issue](https://github.com/snaketech-tu/hdrshot/issues/new/choose).
In the desktop app, **Report a problem** in Settings opens one and copies
the details it needs; on the command line, `hdrshot --diagnostics` prints
them. Questions and ideas are welcome in
[Discussions](https://github.com/snaketech-tu/hdrshot/discussions). To report a
security problem privately, see
[SECURITY.md](https://github.com/snaketech-tu/hdrshot/blob/main/SECURITY.md).

## Credits

hdrshot uses these open source projects, among others. Thanks to their
authors and contributors.

**Image formats**

- [jxr](https://github.com/frames-sg/jxr): JPEG XR decoding
- [exrs](https://github.com/johannesvollmer/exrs): OpenEXR decoding
- [jxl-oxide](https://github.com/tirr-c/jxl-oxide): JPEG XL decoding
- [heic-decoder](https://github.com/Multipad-cyber/heic-decoder-rust): HEIC decoding
- [rav1d](https://github.com/memorysafety/rav1d), the Rust port of
  [dav1d](https://code.videolan.org/videolan/dav1d): AV1 decoding for AVIF input
- [rav1e](https://github.com/xiph/rav1e): AV1 encoding for AVIF output
- [zune-jpegxl](https://github.com/etemesi254/zune-image): JPEG XL encoding
- [avif-serialize](https://github.com/kornelski/avif-serialize): AVIF container writing
- [png](https://github.com/image-rs/image-png) and
  [image](https://github.com/image-rs/image): PNG and Radiance HDR files
- [zune-jpeg](https://github.com/etemesi254/zune-image) and
  [jpeg-encoder](https://github.com/vstroebel/jpeg-encoder): JPEG decoding and encoding
- [moxcms](https://github.com/awxkee/moxcms): color management for JPEG XL

**Desktop app**

- [egui](https://github.com/emilk/egui): user interface
- [egui_software_backend](https://github.com/DGriffin91/egui_software_backend)
  by DGriffin91: the CPU renderer, included in this repository in adapted form
- [winit](https://github.com/rust-windowing/winit) and
  [softbuffer](https://github.com/rust-windowing/softbuffer): window and drawing
- [rfd](https://github.com/PolyMeilex/rfd): file dialogs
- [arboard](https://github.com/1Password/arboard): clipboard
- [notify](https://github.com/notify-rs/notify): watch folder
- [trash](https://github.com/ArturKovacs/trash): Recycle Bin support
- [ureq](https://github.com/algesten/ureq) and
  [rustls](https://github.com/rustls/rustls): update check
- [interprocess](https://github.com/kotauskas/interprocess): single instance
- [serde](https://github.com/serde-rs/serde) and
  [ron](https://github.com/ron-rs/ron): settings
- The [Inter](https://rsms.me/inter/) typeface by Rasmus Andersson, under the
  [SIL Open Font License 1.1](https://github.com/snaketech-tu/hdrshot/blob/main/crates/hdrshot-gui/assets/fonts/Inter-LICENSE.txt)

**Command line and browser version**

- [clap](https://github.com/clap-rs/clap): command-line options
- [rayon](https://github.com/rayon-rs/rayon): parallel conversion
- [wasm-bindgen](https://github.com/wasm-bindgen/wasm-bindgen) and
  [Binaryen](https://github.com/WebAssembly/binaryen): the WebAssembly build

The full list of dependencies is in
[Cargo.lock](https://github.com/snaketech-tu/hdrshot/blob/main/Cargo.lock).

## License

[Apache-2.0](https://github.com/snaketech-tu/hdrshot/blob/main/LICENSE)

Made by snake.tech. If hdrshot is useful to you, you can support it on
[Ko-fi](https://ko-fi.com/snake_tech).
