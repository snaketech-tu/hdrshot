# Changelog

## [Unreleased]

### Changed

- Screenshots, the HDR viewer with its crop view, and folder watching
  moved out of the `hdrshot-core` library into a new one,
  `hdrshot-platform`, so the conversion library has no Windows- or
  macOS-specific parts. The app and the command line work as before. For
  users of the `hdrshot-core` crate: `capture`, `view`, `watch`,
  `diagnostics` and `crop_frame` are now in `hdrshot-platform`;
  `capture::lexical` is now `hdrshot_core::lexical`, and
  `capture::fresh` is now `hdrshot_core::fresh`.

## [2.12.0] - 2027-01-02

### Added

- **Copy a region** without saving it: a third shortcut, off at first, puts
  the part of the screen you pick on the clipboard and nothing in the
  screenshot folder (`--region-copy-shortcut`, and `--clipboard-only` with
  `--capture --area region`).
- Shortcuts can be almost any keys, not only four with PrtScn: press the
  ones you want in the app, or name them on the command line, such as
  `--screenshot-shortcut ctrl-alt-f9`.
- PlayStation controllers take screenshots without Steam Input: DualShock 4,
  DualSense and DualSense Edge, by cable or Bluetooth, including the PS and
  touchpad buttons and the Edge's Fn buttons and paddles.
- **Live region**: pick a region while the screen goes on instead of on a
  frozen picture (`--live-region`).
- The wait before a screenshot can be set in milliseconds in the app, as
  `--delay` already could with fractions of a second.
- The shutter sound can be a WAV file of your own (`--shutter-sound-file`).
- A link to hdrshot on GitHub in the desktop app's footer. Point at it to see
  how many stars the project has. The browser version's link shows the count
  too.

### Changed

- The Screenshots tab keeps the thumbnails of about the last 500 screenshots
  you looked at on disk, so they show faster when you come back to it or
  restart hdrshot.
- The desktop app's drop area has a **Choose files** button. The browser
  version has a larger one, and names its output, resolution and destination
  menus.
- A larger, clearer camera icon on the screenshot button.

### Fixed

- The browser version works in browsers that can't save to a folder,
  such as Firefox. It stopped while loading, so nothing could be converted.
- `hdrshot --capture` moves the screenshot's JPEG XR file to the Recycle Bin
  once converted again, instead of leaving it and exiting with code 1.
- SDR pictures of screenshots taken with HDR on are no longer too bright
  (#113). Windows shows the desktop brighter than 80 nits in HDR, as
  **SDR content brightness** in its display settings says, but hdrshot
  took 80 nits as white. Screenshots now record that brightness, and it
  becomes white in the SDR picture, so the desktop comes out in its own
  colors, also from HDR PNG, AVIF, JPEG XL and Ultra HDR files made from
  the screenshot. HDR games come out darker than before in SDR when the
  setting is above 80 nits. Screenshots taken before this version don't
  say how bright the desktop was: set **SDR white** to fix one.
- Screenshots across an SDR and an HDR screen no longer show the desktop
  darker on the SDR screen's part.

## [2.11.0] - 2026-12-26

### Added

- Native ARM64 builds for Windows on Arm and Linux on Arm, of both the
  desktop app and the command line: `hdrshot-arm64.exe`,
  `hdrshot-cli-arm64.exe`, `hdrshot-gui-linux-arm64.tar.gz` and
  `hdrshot-cli-linux-arm64.tar.gz`. **Check for updates** in an ARM64 build
  installs the ARM64 download; x64 builds keep getting the x64 one, also
  when Windows 11 on Arm runs them under emulation: download the ARM64
  build once to switch.
- **Crop**: keep part of an image and save it as a new image that stays
  HDR. **Crop** in the right-click menu of an image or a screenshot opens
  it in the HDR viewer, in true HDR on an HDR display, with a frame to
  drag and **Free**, **Original**, **16:9**, **4:3** and **1:1** shapes;
  **Save** writes the part in the frame, in the output format, with
  `_crop` in its name (`shot_crop_hdr.png`), as bright as the original.
  On Linux, where there is no HDR viewer, the crop view opens in the
  window, tone-mapped to SDR. On the command line:
  `--crop X,Y,WIDTH,HEIGHT`, or `--crop view` to pick the part in the HDR
  viewer (`--full-screen` opens it full screen). Like the app, a crop
  keeps the pixels in the frame, so `--crop` can't be combined with
  `--max-height`. SDR PNG and
  JPEG files, such as screenshots taken with HDR off, can be cropped too:
  their crop is an SDR image with the same pixels (`shot_crop_sdr.png`).
- A Microsoft Store package (MSIX) for x64 and ARM64, built by the release
  workflow. Store copies are updated by the Store: they skip hdrshot's own
  update check, and **Check for updates** opens the Store's downloads page.
  Start with Windows uses the package's startup task, and the file types
  and **Convert with hdrshot** come from the package, so they are set up
  as soon as it is installed. Settings stay in `%APPDATA%\hdrshot`; the
  command line is available as `hdrshot-cli` in any terminal.

### Changed

- The browser version no longer shows the desktop app notice on phones,
  so the converter is the first thing on the page. The header and the end
  of the page still link to the desktop app.
- Dependencies updated: jxr 0.5.3, zune-jpegxl 0.5.5 (JPEG XL output),
  zune-jpeg 0.5.19, serde 1.0.230 (1.0.229 was yanked), ureq 3.6, notify
  9.0.1, trash 5.4.2, wasm-bindgen 0.2.131 and others. Update checks
  keep using ring for HTTPS, where ureq 3.6 would switch to aws-lc-rs.
- The GitHub Actions in hdrshot's own workflows are pinned to commit
  hashes.
- The desktop app uses egui 0.38, and its renderer, hdrshot-egui-backend,
  is 0.3.0.
- When all of a day's screenshots in the gallery are from one game, the
  day heading names the game and the tiles show only the time.
- The Settings checkbox **Replace the original** is now **Move the
  original to the Recycle Bin** (the Trash on macOS and Linux).

### Fixed

- SDR JPEG XR files, such as Game Bar screenshots taken with HDR off,
  keep their pixels as they are: **SDR white** and **SDR peak** are for
  turning HDR into SDR, and no longer make them darker.
- The empty window's drop area listed only the input formats that fit on
  one line, so at the default window size JPEG XL and HDR PNG were
  missing. The formats now wrap onto a second line.
- On the Settings page, the scroll bar no longer draws over the right
  edge of the cards.
- At the smallest window size, Settings no longer sticks out past the
  right edge: long checkbox labels, such as those under **Background**,
  wrap, and the HDR format choice, the screenshot output choice, the watch
  folder row, the feedback links and the info icons after them fit.
- A long game name in a gallery day heading ends in an ellipsis instead of
  running off the side.
- Under **Fine-tuning**, **SDR white** lines up with the checkbox labels
  around it.

## [2.10.1] - 2026-12-11

### Added

- **Remember my choice** on the card for a copy over Discord's 10 MB
  limit: with it ticked, **Copy a smaller version** or **Keep this one**
  is done from then on without asking, as a Discord account with or
  without Nitro needs. Settings has it as **Over 10 MB** under **After
  converting**: **Ask**, **Copy smaller** or **Keep full size**.

### Changed

- **Discord-compatible PNG** is now called **PNG for Discord's Electron
  client**, in the desktop app and the browser version, and the format it
  makes is called **HDR PNG for Discord's Electron client** everywhere,
  including the command line's output (`--dry-run`, `--diagnostics`).
  Discord's new Phoenix client (Rust) shows HDR PNGs with `cICP` correctly
  and doesn't need it anymore. `--for-discord` works as before.

### Fixed

- **Copy a smaller version** failed right after a screenshot, or after
  converting with **Replace the original** on: it read the original, which
  was already gone. It now uses the saved file once the original is gone.
- Closing the window to the tray right after moving the mouse over it, or
  while something in it moved, could leave hdrshot unable to open or quit:
  **Open hdrshot** and **Quit hdrshot** in the tray menu, clicking the
  icon and starting hdrshot again did nothing, and new images in the
  watch folder weren't converted, until hdrshot was ended in Task Manager.

## [2.10.0] - 2026-12-08

### Upgrading

- A JPEG XL choice saved by 2.9.0 or earlier keeps its 10-bit setting.
  Turn on **Full 16-bit JPEG XL** in Settings, under **Converting files**
  (and under **Screenshots** for their own output), for files BandiView
  shows in HDR.

### Added

- **Browser version:** the settings now include AVIF quality, encoder
  speed and 4:2:0 color, JPEG quality, SDR peak, render white and full
  16-bit precision for HDR PNG and JPEG XL, as in the desktop app: off for
  PNG and on for JPEG XL by default. Each format's settings show only
  while that format is chosen.

### Security

- **Updates** are only downloaded over HTTPS from GitHub, also after
  redirects, are refused when the release has no `SHA256SUMS.txt` to check
  them against, and stop at 150 MB. On Linux they are unpacked in a
  private folder instead of a shared one in `/tmp`. Without permission to
  replace itself (e.g. in Program Files), the app says so.
- On Linux and macOS, the socket that hands files to the running app is
  only open to your own account, and so are the temporary copies made for
  Discord and the clipboard on Linux. A starting app can no longer hold up
  the one already running, and checking whether the old version has quit
  after an update no longer brings its window up.

### Changed

- HDR JPEG XL files are 16-bit by default, as BandiView shows 10-bit JPEG
  XL files washed out, in SDR (#74). They are about twice as large;
  turning off **Full 16-bit JPEG XL** (on the command line,
  `--jxl-10bit`) gives the smaller 10-bit files. `--png-16bit` now
  applies to HDR PNG only. The PNG copied for Discord stays 10-bit.

### Fixed

- With **Theme** set to Dark or Light, the window's title bar flickered
  between active and inactive while it had focus, and after closing the
  window to the tray, **Quit hdrshot** in the tray menu left hdrshot
  running (#74).
- A tray Quit could be undone, showing the window again instead, when a
  question about existing files was open or files were opened at the same
  moment.
- HDR JPEG XL files give their `intensity_target` as 10,000 nits, the PQ
  maximum, as libjxl writes it, instead of the image's brightest pixel,
  which libjxl-based decoders read as the brightness of PQ's top value.
- 16-bit JPEG XL files carry the `jxll` box that the JPEG XL standard
  requires for more than 12 bits per sample.
- **Browser version:** settings stored by an older or edited page no
  longer stop the page from starting; each one falls back to its default
  on its own. "Download all" makes the .zip without freezing the tab, and
  refuses more than 65,535 files instead of making a broken one. The
  Discord note describes the files as they were made, not the current
  setting. Images are no longer read twice for their thumbnail, and a few
  leaks of memory and download links are fixed. The PNG format is no
  longer labeled 16-bit, which it is only with full 16-bit precision on.
- Settings are saved to a temporary file first, so a crash while saving
  can no longer leave them empty.
- The Discord copies made while converting keep the last 32 outputs
  instead of growing for as long as the app runs in the tray.
- On Linux, an app path containing `%` no longer breaks the menu entry.

### Library

- `hdrshot_core::decode` and `hdrshot_core::dimensions` at the crate root
  are deprecated: they read JPEG XR only. Use `input::decode` and
  `input::dimensions` for every format, or `decode::decode` for JPEG XR.

## [2.9.0] - 2026-12-08

### Upgrading

- Settings from 2.8.0 are kept as they are. New: clicking an image opens
  it in the HDR viewer instead of the large preview (Windows and macOS).
- Screenshots taken with Windows HDR off are now named `_sdr` instead of
  `_hdr` (see Changed below).

### Added

- **HDR viewer** (Windows and macOS): clicking an image now shows it in
  true HDR on an HDR display, with the brightness the file holds, instead
  of the SDR large preview. It opens in a window; F or a double-click
  (also F11 and Alt+Enter on Windows, Control-Command-F on a Mac)
  switches to full screen, and **Settings > Viewing > Open images full
  screen** makes that the default. Arrow keys step through the images,
  the wheel zooms, 0 fits, 1 shows 100%, T fits highlights brighter than
  the display to it, Esc closes. On a Mac, pinch zooms and two fingers
  move a zoomed image. With HDR off it shows the tone-mapped SDR picture.
  On the command line: `--view` and `--full-screen`.

### Changed

- Screenshots are ready sooner. HDR PNGs are compressed on every CPU core
  instead of one, about six times faster for a game screenshot on a
  4-core PC and more on PCs with more cores; the files come out about the
  same size. A screenshot is converted from the picture in memory instead
  of reading back its JPEG XR file, and conversion starts right away
  instead of after a 0.4 s wait.
- Screenshots taken with HDR off are saved as what the screen showed: an
  8-bit SDR JPEG XR file, converted to the SDR image only, named `_sdr`
  instead of `_hdr`, with the screen's exact pixels. Before, they were
  saved as half floats and converted to an HDR file.
- The browser version's page has better search and share details and
  links to GitHub.
- Dependencies updated, including `windows` 0.101 and `serde_json` for
  RUSTSEC-2026-0649 and RUSTSEC-2026-0650.

## [2.8.0] - 2026-12-07

### Upgrading

- The output choices start from their defaults once (see Changed below).
  New: a screenshot's JPEG XR file goes to the Recycle Bin once converted,
  unless **Keep the JPEG XR originals** is on.
- On 2.1.0 and older, the Update button can't find this version: download
  it from the release page by hand.

### Added

- The Settings page slides in from the right as it fades in, and out the
  same way when closed. With Windows' **Animation effects** off, it and
  the other animations switch at once.
- **Copy the saved file** as it is, for HDR viewers, Photos or a folder,
  besides Copy for Discord's PNG: the arrow next to a Copy button picks
  either, and the button then keeps that choice, as does Ctrl+C and the
  copy after converting (Settings: **Copy gives**). The right-click menu
  of a file and of a screenshot also has **Copy HDR image** and **Copy SDR
  image**. On the command line: `--copy-file`.
- Every setting with an explanation now has an (i) after it: hover it to
  read it, click it to keep it open. Before, most explanations were
  tooltips on the setting itself, with nothing showing they were there.
- Opening, showing in its folder or copying an image that was moved,
  renamed or deleted now says so, instead of Explorer opening another
  folder.

- After a screenshot is converted, its notification names every file
  written, with its type and size, and says that the JPEG XR original is
  kept to convert it again later. In the background this is one
  notification instead of two.
- An image whose pixels are all black is now flagged instead of reported
  as a plain success: its row says "the image is only black" (app and
  browser version), the screenshot note warns, and the command line prints
  a warning and adds `"black"` to `--json` output.

- Under the HDR format choice, the app now says where that format shows in
  HDR (for example, JPEG XL in Chrome and in viewers with JPEG XL HDR
  support); the same list is in the docs.
- The command line warns about format options no output uses, such as
  `--jpeg-quality` without an SDR JPEG or `--avif-speed` with PNG.

- **What gets saved**: right under Output in Settings, the exact files an
  image becomes with the current settings, with each file's type and what
  happens to the original; under Screenshots, the same for a screenshot.
  On the command line, `--dry-run` lists the files each input would get,
  and whether they exist already, without writing anything.
- **Is my file HDR?** The large preview now says what the file made from
  an image is, for example "shot_hdr.png: HDR · PNG · PQ (BT.2100), 16-bit
  · peak 913 nits", and warns when some viewers will show it in SDR (a PNG
  without cICP). When a viewer shows SDR, this tells whether the viewer or
  the file is the cause. On the command line, `--info` says the same about
  any image, including hdrshot's own outputs, also as `--json`.
- **Copy diagnostics**, next to Report a problem in Settings, copies what
  a bug report needs: the version, the Windows version and build, each
  screen's HDR state and peak, the settings, and how the last 20
  screenshots went (including black captures taken again). Report a
  problem copies them too, and the bug form asks for them and for the file
  with the problem. On the command line, `--diagnostics` prints the same.
- **Keep the JPEG XR originals**, under Screenshots in Settings (off by
  default): keeps each screenshot's JPEG XR file once converted, in an
  `originals` subfolder next to its images, to convert it again later. On
  the command line, `--keep-originals` with `--capture` or `--shortcuts`.
- A first-run setup, a dialog a new install shows on start in either
  view: step 1, what Copy gives (the PNG for Discord or the saved file);
  step 2, which folder to watch for new screenshots: a Game Bar or NVIDIA
  app folder found on the computer, another folder, or none. **Back**
  returns to step 1 and **Skip setup** keeps the defaults. Existing
  installs aren't asked; starting the app with `--setup` shows it again.
  On the command line, `--copy`, `--copy-file` and `--watch` do the same.
- The Screenshots view says what new screenshots are saved as, with a link
  to change it.

### Changed

- The output choices are saved in a new, simpler form, and settings from
  older versions aren't converted, so these start from their defaults once
  after updating: what files and screenshots are converted to (now HDR
  only), each format's options, Discord-compatible PNG and what happens
  after a screenshot. All other settings are kept.
- Switching the HDR or SDR format starts that format's own options (such as
  AVIF quality or PNG precision) from their defaults.
- An SDR input converted with an HDR-only output always gives an SDR PNG;
  before, it used the SDR format picked last time (PNG or JPEG).
- `--diagnostics` lists the options given by their long names.
- Inside, the code is checked by much stricter lint rules (Clippy pedantic
  and nursery, no `unwrap`, length and nesting limits), and the app's
  background work reports to it through one channel. Files made are
  byte-for-byte the same as before.

- A screenshot's JPEG XR file now goes to the Recycle Bin once all its
  images are written, so only the formats you chose take space; it stays
  when converting fails, and with **Keep the JPEG XR originals**. Only
  screenshots hdrshot just took lose it: those taken before, by another
  app, in a watched folder or converted again keep theirs. The command line
  does the same for `--capture` and `--shortcuts`, never for `--watch`
  alone. The Screenshots view shows a screenshot whose JPEG XR is gone by
  its image, which Copy, Open and the Recycle Bin then use, and finds a
  screenshot's images by name, also after changing the format, output or
  naming that made them, or in an output folder elsewhere. Its row in the
  file list then stands for that image.
- **Open HDR images with hdrshot** in Settings (was "Open JPEG XR (.jxr)
  files with hdrshot") now offers to open OpenEXR (`.exr`) and Radiance
  HDR (`.hdr`) files too, and lists hdrshot under Open with for every
  format it reads, now with AVIF, PNG and JPEG, without becoming their
  default. Its explanation is behind an (i).
- The screenshots' **Saves as** row is now **Output**: Same as converting
  files, with what that saves under it, or Own output.
- Only the HDR image is saved by default: in the app (also after updating,
  see above), in the browser version for new visitors (an earlier choice
  is kept there), and on the command line, where running without `--hdr`
  or `--sdr` now writes only the HDR image. The new `--both` writes both, as
  before and as `--hdr --sdr` does (#74).
- Settings show each format's own settings right under it, and only for
  the formats made: AVIF quality and speed only with AVIF, SDR JPEG quality
  only when an SDR JPEG is made, Discord-compatible PNG only with PNG. HDR
  PNG and JPEG XL say they are lossless. A format that isn't made has no
  row, so no choice shows that does nothing. The Output menu under the
  list shows the same rows as Settings.
- Screenshot settings are in three cards: taking them, Saving screenshots
  and After a screenshot. Their output follows Converting files, which
  "Saves as" says, unless **Use a different output for screenshots** is
  on; this replaces the Output menu with "Same as converting".
- Settings are ordered by job: Screenshots first, then Converting files
  (output, saving, after converting), Watch folder, App (theme, updates,
  feedback, background) and Advanced (file names, fine-tuning).
- Settings that change what you get say so in plain sight: Discord-
  compatible PNG warns that Windows Photos shows those PNGs in SDR, and
  Full 16-bit says the files get about twice as large.
- Unticked checkboxes now have a visible edge; before, they were hard to
  see against the cards, in the dark theme above all.
- Rows name the original's format as the format choices do ("JPEG XR"
  instead of "JXR").
- The settings row under the file list keeps its parts the same width, so
  it no longer moves when a setting changes.
- **JPEG quality** in Settings is now **SDR JPEG quality**, as it only
  applies to SDR JPEGs; HDR PNG and JPEG XL are lossless and have no
  quality setting (#74).

### Fixed

- `--dry-run` called Ultra HDR output "HDR Ultra HDR JPEG".
- `--watch` warned that screenshot options such as `--avif-quality` with
  `--screenshot-format avif` had no effect, though watched screenshots
  use them.
- The large preview of an SDR PNG or JPEG, such as an SDR image made,
  failed with "the JPEG has no gain map"; it now shows it. `--info` and
  the preview's details read SDR AVIF and HEIC files as SDR, and the file
  list names a PNG, JPEG or AVIF file without calling it HDR before it is
  read.
- The copy for Discord (Copy for Discord, dragging a row out, `--copy`)
  had the same name as the saved HDR file, such as `shot_hdr.png`, but
  lacks the `cICP` chunk most HDR viewers need, so pasted or dropped into a
  folder it looked like an HDR file that viewers show in SDR. It is now
  named `shot_hdr_discord.png`, and the note after copying says it is the
  version for Discord (#74).
- After saving, each file is checked to be on disk and not empty before
  it is reported as saved.
- Files under 0.1 MB showed as "0.0 MB"; they now show in KB.
- Screenshots could now and then come out completely black: hdrshot could
  keep a frame that Windows hadn't marked as shown on the screen, and such
  a frame can be empty. It now waits up to a second for a frame that was
  shown. Should a screen still come out only black, hdrshot tries again
  for up to about two seconds and then says so instead of saving a black
  file; a window that really is black on a screen that isn't is saved as
  before (#74).
- On laptops with two graphics chips, such as Intel and NVIDIA, every chip
  that lists the screen is tried for screenshots, and if none can capture
  it, the message explains how to set hdrshot to Power saving in Windows'
  graphics settings (#74).
- Messages for some screenshot errors, such as a Windows version without
  HDR capture, were replaced by a general driver message; they now show.
- Screenshots of all screens and region screenshots captured the screens
  one after another instead of at the same time, which made them slower
  with several screens.
- The command line checked screenshots given together with other images
  for output clashes with the other images' options instead of the
  screenshot options, so it could convert two inputs to the same file or
  refuse one that made a different file. `--dry-run` did the same.
- The command line warned that screenshot format options had no effect
  when a folder of screenshots was given.
- Copy for Discord, dragging out a screenshot's row and Make smaller made
  the PNG with the options for other files instead of the screenshot
  output's.
- Copy for Discord of an AVIF, Ultra HDR or JPEG XL screenshot, and Make
  smaller for any screenshot, failed once its JPEG XR had gone to the
  Recycle Bin; they now use the saved image.
- Stopping a screenshot's conversion while hdrshot was in the tray gave
  no notification.
- On laptops with two graphics chips, Copy diagnostics could list a
  screen twice.

### Removed

- Code kept for old versions:
  - Settings are no longer read from jxr2png's folder, and the jxr2png
    file association, registry keys and Linux desktop file are no longer
    cleaned up.
  - Releases no longer carry `hdrshot-gui.exe`, which the Update button of
    2.1.0 and older looked for: on those versions, download the new
    version by hand.
  - Settings saved by 2.4.x and older no longer get their region shortcut
    moved off the screenshot shortcut or their "Afterwards" choice taken
    from the clipboard setting.

## [2.7.0] - 2026-12-05

### Added

- **JPEG XL** as an HDR format, in the app (HDR format in Settings and for
  screenshots), on the command line (`--format jxl`,
  `--screenshot-format jxl`) and in the browser version. The file is
  lossless BT.2100 PQ with the same pixels as the HDR PNG, and is smaller
  than the PNG for game screenshots and photos. Chrome shows it in HDR.
  **Full 16-bit HDR PNG and JPEG XL** (`--png-16bit`) now applies to it
  too. Copy for Discord gives an HDR PNG, since Discord can't show JPEG XL.

## [2.6.0] - 2026-12-03

### Added

- Controller shortcut: on a game controller, hold **View** and press **RB**
  to take a screenshot, also while a game is in front. **Controller** under
  **Screenshots** in Settings learns other buttons (two or three held
  together) or turns it off; on the command line, `--controller-shortcut`
  with `--shortcuts`. Works with Xbox controllers and most others for PC.
- **All screens** under **Capture** saves every screen in one picture
  (`--area all`). Region screenshots now freeze all screens, so a box can
  reach across monitors; clicking the desktop saves the screen clicked.
- **Save in a folder per month** puts screenshots in a folder such as
  `2026-12`, inside the game's folder when there is one
  (`--month-folders`). The Screenshots gallery and Ctrl+V find them there.
- **Wait** under **Screenshots** in Settings waits 1, 3, 5 or 10 seconds
  before each screenshot. `--delay` on the command line now also applies to
  each press with `--shortcuts`.
- **Full 16-bit HDR PNG** under **Output** in Settings (`--png-16bit`)
  keeps all 16 bits of precision in HDR PNGs instead of 10.
- The command line takes HDR screenshots on Windows, like the desktop app:
  `--capture` takes one now (`--area window`, `screen` or `region`, with
  `--delay`), and `--shortcuts` keeps running with the screenshot and region
  shortcuts until Ctrl+C. `--screenshot-dir`, `--no-game-folders`,
  `--screenshot-output`, `--screenshot-format`, `--screenshot-sdr-format`
  and `--shutter-sound` match the app's screenshot settings, and JPEG XR
  files in the screenshot folder get the screenshot output there too.
- Command line: `--keep-both` keeps existing files and saves new ones with a
  number, as the app offers; `--reveal` shows the result in its folder.
- Desktop app: **AVIF quality**, **AVIF speed**, **Smaller AVIF color
  (4:2:0)** and **JPEG quality** under Output in Settings, and **Custom file
  names** with a pattern, as the command line has.
- [docs/feature-parity.md](docs/feature-parity.md) pairs every app setting
  with its command-line option; tests keep it complete.

### Changed

- A refreshed look for the desktop app: a deeper slate background with the
  teal of the icon, file rows and screenshot tiles that sit on the window
  with a fine edge, and hover effects that fade in and out. The four
  settings chips above the Convert button are now one labelled strip
  (Format, Save to, Size, After), and the camera button is filled with the
  yellow of the icon's sun so taking a screenshot stands out.

## [2.5.0] - 2026-11-29

### Added

- Window capture: the screenshot shortcut now saves the game's window by
  default. **Capture** under **Screenshots** in Settings switches it back to
  the whole screen. **Take an HDR screenshot** in the tray icon's menu still
  takes the whole screen the mouse pointer is on.
- Screenshots are saved in a folder per game under `Pictures\hdrshot`
  (**Save in a folder per game**, on by default).
- Screenshots have their own output choice in Settings: an HDR and an SDR
  format, or **Same as converting**. Screenshots can always become, for
  example, HDR AVIF and SDR JPEG, whatever the batch settings are. This
  holds for every JPEG XR file in the screenshot folder, also when
  converted again.
- **Afterwards**, what happens after a screenshot: **Copy for Discord** (the default, or **Nothing**
  when **Copy the last converted image** was turned off), **Open the
  folder** or **Nothing**. A notification confirms each capture, as a
  Windows notification when the window isn't in front, with an optional
  shutter sound (off by default).
- When HDR is off on the screen being captured, the app says the
  screenshot is SDR.
- Region capture: a second shortcut, **Ctrl+Alt+PrtScn** by default, or
  **Take a region screenshot** in the tray icon's menu, freezes the screen;
  drag a box to save just that part in HDR, click a window to save it, or
  press Escape to cancel. If you had picked Ctrl+Alt+PrtScn for screenshots
  in 2.4.0, the region shortcut starts as Ctrl+Shift+PrtScn instead.
- A **Screenshots** gallery next to the file list shows the screenshots
  hdrshot took, by date and with a filter by game. Click one for a large
  preview; copy it for Discord, open it, show it in its folder, move it to
  the Recycle Bin or convert it.
- On first start, a card in the empty window explains the screenshot
  shortcut and offers to keep hdrshot in the tray and start it with
  Windows, so the shortcut is always ready. It comes before the tip about
  watching the Game Bar folder.

### Changed

- The README, the desktop app guide and the browser version's page now
  lead with taking HDR screenshots, with a short comparison to other
  screenshot tools.

## [2.4.0] - 2026-11-28

### Added

- HDR screenshots in the desktop app on Windows. Press **Ctrl+Shift+PrtScn**
  in a game, click the camera button in the window, or pick **Take an HDR
  screenshot** in the tray icon's menu. hdrshot captures the screen in
  16-bit float, saves it as a lossless JPEG XR file and converts it right
  away with the current settings. The shortcut can be changed or turned off
  under **Screenshots** in Settings.
- Ctrl+V with no files copied adds the HDR screenshot taken in the last
  five minutes (hdrshot's own, Game Bar's or the NVIDIA app's). When there
  is none, or the clipboard only holds an SDR picture, the app says why
  nothing was added instead of doing nothing.

### Fixed

- JPEG XR files that store half floats with a separate alpha plane, as
  Windows' own encoder writes them, failed to convert. They are now read
  correctly.
- **Copy for Discord** no longer moves to the left when the mouse points
  at a row in the file list.

### Changed

- Updated the libraries hdrshot is built with to their latest versions,
  among them the JPEG XR decoder (jxr 0.5; converted images are
  byte-identical to before), notify, rfd, ureq and trash, and url 2.5.9 for
  a security advisory (RUSTSEC-2026-0592).
- Shorter, clearer wording in the README, the documentation, the bug
  report form and the browser version's page.

## [2.3.3] - 2026-11-10

### Added

- **Report a problem** and **Ask a question** links on the desktop app's
  Settings page, and **Report a problem** in the browser version's footer.
  The bug report opens with the app version already filled in.
- Forms for bug reports and feature requests on GitHub, a security policy
  (`SECURITY.md`) with a private way to report vulnerabilities, and
  contribution notes (`CONTRIBUTING.md`).
- Every release file now has a signed build attestation, so a download can
  be checked with `gh attestation verify <file> --repo snaketech-tu/hdrshot`.
- The command-line archives for macOS and Linux include the command-line
  reference as `CLI.md`.
- The browser version's page explains what it is for below the converter:
  what `.jxr` files are, why HDR screenshots can look washed out, how to
  share them on Discord, with a before and after picture and download
  links for the desktop app. The README shows the same picture.

### Fixed

- The browser version's note on sharing in Discord said to drop the
  downloaded HDR PNG into the chat, which shows wrong colors unless
  **Discord-compatible PNG** was on. It now says to turn that on first.

### Changed

- The README is about half as long. The complete desktop app options, the
  command-line reference and the technical details moved to
  `docs/desktop-app.md`, `docs/cli.md` and `docs/how-it-works.md`.

## [2.3.2] - 2026-11-06

### Changed

- New app icon, in the desktop app, the Windows, macOS and Linux downloads
  and the browser version.
- The README shows which formats hdrshot reads and writes, and the ways to
  use it, in a banner above the feature list.
- Updated the libraries hdrshot is built with to their latest versions,
  among them the JPEG XR decoder (jxr 0.4; converted images are
  byte-identical to before), ureq, trash and notify, and the tools that
  build the browser version (wasm-bindgen 0.2.130, binaryen 133).

## [2.3.1] - 2026-10-28

### Fixed

- A damaged AVIF no longer closes the desktop app or stops the command
  line: it fails with an error like any other damaged image, and the other
  files are converted. The AV1 decoder could crash the whole program on
  such files, already when the app made the file's thumbnail.
- The browser version no longer remembers the fine-tuning (SDR white, HDR
  peak) and the resolution between visits. As in the desktop app, they start
  at their defaults each time, so results match the original unless they
  are changed for this visit.
- The browser version says why AVIF files it was given are left out
  (reading AVIF needs the desktop app) instead of calling them files hdrshot
  can't convert.
- The `.desktop` file in the Linux app archive lists HEIC and HEIF, as the
  one the app writes itself already did.

### Changed

- The README describes installing with Scoop.

## [2.3.0] - 2026-10-26

### Added

- A browser version at https://snaketech-tu.github.io/hdrshot/ converts
  images without installing anything. It runs the same conversion as the
  desktop app, with the same defaults and formats, on your computer: images
  are never uploaded. Converted files download one by one or as a .zip, or
  go straight into a folder in Chrome and Edge. The desktop app stays faster
  and keeps the features a browser can't offer, such as the watch folder
  and Copy for Discord.
- Phone HDR photos as input: Ultra HDR JPEGs from Android phones, iPhone
  HEIC photos and iPhone JPEGs, read in pure Rust. The whole gain map is
  applied, so the result is as bright as the phone shows the photo on an
  HDR screen, with SDR white at 203 nits; the SDR output keeps that white.
  EXIF orientation is applied. PQ and HLG HEIF files from cameras work too.
  Folder scans and the watch folder pick up HEICs, and JPEGs that carry a
  gain map, but not the JPEGs hdrshot writes. Where Open .jxr files with
  hdrshot is set up, hdrshot is also listed under Open with for `.heic`
  files, and on Windows Convert with hdrshot is in their right-click menu.
- HDR AVIF as input, in the desktop app and on the command line: PQ and HLG
  AVIFs (such as hdrshot's own, and HDR exports from Photoshop and
  Lightroom) keep their brightness, and AVIFs with an ISO 21496-1 gain map
  are read like phone photos. Grids, alpha, rotation and mirroring are
  supported. Decoded with `rav1d`, the Rust port of dav1d. Folder scans and
  the watch folder pick up AVIFs with a gain map, but not hdrshot's own
  AVIFs. The browser version doesn't read AVIFs, since `rav1d` doesn't
  build for it.
- `hdrshot-core` has `convert_bytes` and `convert_image`, which convert an
  image in memory and return the files instead of writing them.
- `ScRgbImage` has `sdr_white`, the source's own SDR white, and
  `SdrOptions::for_image` applies it.

### Fixed

- Clicking the info icon next to Discord-compatible PNG in the output menu
  closed the menu instead of showing the explanation.

## [2.2.0] - 2026-10-24

### Added

- The desktop app shows a summary when a batch finishes: how many images
  were saved, their size, where they went and anything that went wrong,
  with **Open folder** and **Retry failed**.
- While converting, the Convert button fills up as the batch progresses
  and shows the time left.
- Files can be dropped anywhere on the window.
- The window opens where it was last closed, at the same size, and never
  taller than the screen.
- The save menu offers the last three folders used.
- A pill at the top of the window shows the watch folder while it is on;
  clicking it pauses watching.
- While the list is empty, the app offers to watch the Game Bar or NVIDIA
  app screenshot folder, whichever holds the newest HDR screenshot. The
  watch folder menu in Settings lists both when they exist.
- Several rows can be selected with Ctrl-click, Shift-click and Ctrl+A, then
  converted or removed together from the right-click menu or with Delete.
  Ctrl+C copies the selected image for Discord and Ctrl+O adds files.
- **Undo** after removing files or clearing the list, for a few seconds, or
  Ctrl+Z.
- Clicking a thumbnail, or pressing Space, shows the image as large as the
  window, with the previous and next image a click or arrow key away.
- Settings shows the exact names an image gets with the current settings.
- A **Theme** setting: System, Light or Dark.
- The desktop app checks for a newer version by itself once a week; when
  there is one, the button at the bottom right becomes **Update to** and the
  version. **Check for updates once a week** in Settings turns this off.
- On Windows, the desktop app can keep running in the tray when its window
  is closed, so the watch folder keeps working; its icon opens the window,
  pauses or resumes watching and quits. It can also start in the tray when
  you sign in, and shows a notification when images were converted in the
  background. All in Settings, under Background, off by default.
- On Windows, converted images can be dragged from the desktop app's list
  into Discord, a browser upload or a folder, giving the same file as
  **Copy for Discord**. Dragging a selected row takes all selected images.

### Changed

- The Windows downloads are renamed: `hdrshot.exe` is now the desktop app
  and `hdrshot-cli.exe` the command-line tool (before, `hdrshot-gui.exe`
  and `hdrshot.exe`). Releases still include `hdrshot-gui.exe`, so the
  **Update** button of earlier versions keeps working. Installed with
  Scoop, the commands stay `hdrshot` and `hdrshot-gui`.
- The desktop app's option to move originals to the Recycle Bin is now
  called **Replace the original**, and the button for the steps after
  converting shows whether originals are kept or replaced.
- The watch folder, in the desktop app and with `--watch`, includes its
  subfolders, so the NVIDIA app's folder (`Videos\NVIDIA`, with a subfolder
  per game) can be watched as a whole, new game folders included.
- The desktop app's settings moved off the main window: a row of buttons
  under the file list sums them up (what to create, where to save, the
  largest size, what happens after converting) and opens a small menu for
  each, and a Settings page, opened from the top right, holds all of them,
  including the former Advanced section. The file list gets most of the
  window, which opens 640 points tall, so it fits 1080p screens at 150%
  scaling.
- A new look for the desktop app: the Inter typeface, drawn icons, larger
  thumbnails, rows that show each image's size and type and, once
  converted, the files made and their sizes, or why it failed, and buttons
  on each row that show when you hover it. Secondary text has more
  contrast, and keyboard focus is outlined.
- **Convert** converts only the files not converted yet; once all are
  converted, **Convert again** converts them all again.
- Clicking the info icon next to **Discord-compatible PNG** shows its
  explanation too, not only hovering it.

### Fixed

- **Copy for Discord** on an AVIF or Ultra HDR image that was converted
  again, other than the last of its batch, copied the PNG made for the
  earlier conversion.

## [2.1.0] - 2026-10-21

### Added

- Watch folder: the desktop app (under Advanced) and `--watch FOLDER`
  convert each new image saved to a folder, such as the Game Bar captures
  folder, as soon as it is completely written. Existing images and PNGs in
  the folder are left alone.
- Convert with hdrshot in the right-click menu of `.jxr`, `.wdp`, `.exr`,
  `.jxl` and `.hdr` files on Windows, added by Open .jxr files with
  hdrshot. It converts with the saved settings; several selected files
  become one batch.
- Move originals to the Recycle Bin (Trash) after converting, opt-in: the
  Originals setting in the app and `--trash-originals`. Only originals
  whose files were all written are moved.
- JPEG as the SDR format: the SDR format setting in the app and
  `--sdr-format jpeg` with `--jpeg-quality` (default 90).
- Releases publish the crates to crates.io and update the winget packages
  from GitHub Actions. Manifests for winget (`SnakeTech.hdrshot`,
  `SnakeTech.hdrshot.CLI`) and a Scoop bucket are in `packaging/`.
- When winget or Scoop installed the desktop app, Check for updates shows
  the `winget upgrade` or `scoop update` command instead of replacing the
  executable.

### Changed

- Updated the JPEG XR decoder (`jxr`) to 0.3. Output is identical on the
  test images and sample captures.
- Building from source needs Rust 1.99 or newer, now declared in the
  crates, so older toolchains get a clear message.
- `hdrshot-egui-backend` 0.2.0 drops the `rayon`, `log` and `raster_stats`
  features, which the app never used.
- The desktop app's window opens 820 points tall, to fit the new settings.

## [2.0.1] - 2026-10-21

### Added

- Discord-compatible PNG option in the desktop app, and `--for-discord` on
  the command line: HDR PNGs are saved without the `cICP` and `mDCV`
  chunks, the way Copy for Discord copies them, for uploading the saved
  files to Discord. Windows Photos and most HDR viewers show such PNGs in
  SDR only, so it is off by default.
- The desktop app's updater checks each download against the release's
  `SHA256SUMS.txt` and refuses one that doesn't match.
- hdrshot is listed under Open with for `.wdp`, `.exr`, `.jxl` and `.hdr`
  files, on Windows once Open .jxr files with hdrshot was used, on macOS
  and on Linux. It doesn't become their default.

### Changed

- With AVIF or Ultra HDR JPEG output, the desktop app makes the Discord PNG
  only while converting the last image of a batch. For the other images,
  Copy for Discord makes it when clicked, so batches finish sooner and use
  less temporary space.
- The desktop app keeps the previews of listed images in less than half the
  memory, about 0.5 MB per image instead of 1 to 1.3 MB.

### Fixed

- Two inputs that would make the same output file, such as `a.jxr` and
  `a.exr`, or two `shot.jxr` from different folders converted into one, no
  longer overwrite each other. On the command line, converting them at the
  same time could also leave a broken PNG. The second one is now not
  converted, with a message naming the other. The same file given twice on
  the command line is converted once.
- Double-clicking a converted image in the desktop app on Windows opens it
  directly instead of through the command prompt, so file names with `&`
  or `%` open correctly.
- `--sdr-white`, `--sdr-peak`, `--hdr-peak` and `--input-white` only accept
  numbers above 0, instead of writing black images for 0.
- Closing the desktop app during a conversion lets the current file finish,
  so no temporary file is left in the folder.
- Files dropped onto the desktop app or pasted with Ctrl+V during a
  conversion are added to the list instead of being ignored.
- Adding OpenEXR files to the desktop app no longer freezes it while the
  whole file is read just for its size.
- Stopping the command line with Ctrl+C no longer leaves temporary files
  next to the images being written.
- The command line's progress line no longer shows `←[2K` in the classic
  Windows console.
- AVIF chroma uses the exact neutral value, so grey areas have no faint
  tint.
- Folder scans no longer loop forever on a link to a parent folder.

## [2.0.0] - 2026-10-21

### Added

- OpenEXR (`.exr`), Radiance (`.hdr`) and HDR PNG (PQ or HLG) inputs, in
  the desktop app and on the command line. The format is detected from the
  file's contents. Folder scans include `.exr` and `.hdr` files but not
  PNGs.
- `--input-white` and the desktop app's **Render white** setting choose the
  brightness of 1.0 in OpenEXR and Radiance files. By default it is the
  file's `whiteLuminance`, or 80 nits.
- JPEG XL (`.jxl`) input, decoded in pure Rust: PQ and HLG files keep their
  brightness, float files are read like OpenEXR, and SDR files give the SDR
  PNG only.
- `--format avif` writes the HDR output as a 10-bit BT.2020 PQ AVIF with
  `clli` and `mdcv` light levels, about a twentieth of the PNG's size.
  `--avif-quality`, `--avif-speed` and `--avif-420` tune it.
- `--format ultrahdr` writes an Ultra HDR JPEG: an SDR JPEG, the same
  picture as the SDR PNG, with a gain map that Chrome, Edge, Android and
  Instagram use to show it in HDR. It carries both Adobe gain map XMP and
  ISO 21496-1 metadata.
- Copying an AVIF or Ultra HDR result for Discord, in the desktop app or
  with `--copy`, copies an HDR PNG made for Discord instead, because
  Discord shows AVIF too bright and Ultra HDR JPEGs in SDR only. The
  desktop app makes that PNG while converting, in a temporary folder, so
  copying is instant.
- The desktop app has an **HDR format** choice (PNG, AVIF or Ultra HDR
  JPEG), and its window title shows the version.

### Changed

- jxr2png is now **hdrshot**, an HDR image tool, since it reads and writes
  more than JPEG XR and PNG. The command is `hdrshot`, the desktop app is
  `hdrshot-gui`, and the downloads are named `hdrshot-gui.exe`,
  `hdrshot.exe`, `hdrshot-gui-macos.dmg` and so on. Version 1.2 finds and
  installs the update under the new name.
- Settings saved by jxr2png are read on first start. On Windows the `.jxr`
  association made by jxr2png now opens hdrshot, and Settings lists it
  once, as hdrshot. On Linux the `jxr2png.desktop` entry is replaced by
  `hdrshot.desktop`, keeping it as the default app for `.jxr` if it was.
  On macOS, delete the old jxr2png app after installing hdrshot.
- The crates are `hdrshot-core`, `hdrshot` and `hdrshot-gui`, with
  crates.io metadata. The vendored CPU renderer is the
  `hdrshot-egui-backend` package.
- A refreshed desktop app look, in colors taken from the icon: the icon
  and tagline in the header, a dashed drop area, joined choice buttons,
  settings grouped on a card, files on rounded rows with status labels,
  and a highlighted Convert button. Dark and light themes both follow the
  system.
- New app icon: a picture split between flat SDR and bright HDR. It has
  a simplified version for the smallest sizes, a macOS icon on Apple's
  icon grid, and Linux icons from 16 px to 512 px plus a scalable SVG.

### Fixed

- A conversion that would write its PNG over the input file now fails
  instead.
- Copying a file that is not a PNG to the clipboard no longer alters it.

## [1.2.0] - 2026-10-20

### Added

- A **Check for updates** button in the desktop app shows the release
  notes of a newer version and can install it: on Windows and Linux it
  replaces the app and restarts it, on macOS it opens the new disk image.

### Changed

- Releases offer the desktop app and the command-line tool as separate
  downloads for each platform: bare `.exe` files on Windows, a disk image
  for the macOS app, and `.tar.gz` archives for the macOS command line and
  for Linux. File names no longer contain the version, and a
  `SHA256SUMS.txt` lists the checksums.

## [1.1.0] - 2026-10-20

### Added

- The command line takes folders (`-r` for subfolders too) and expands
  wildcards such as `*.jxr` itself, so they work in cmd and PowerShell.
- `--quiet`, `--json`, a progress line on terminals, and a closing summary
  such as "3 of 20 files failed".
- The desktop app's file list: double-click a converted image to open it,
  right-click a row to open either PNG, show it in its folder, convert it
  again or remove it, plus Clear converted files, Retry failed, keyboard
  shortcuts (Delete, Enter, arrow keys) and pasting copied files with
  Ctrl+V.
- The desktop app runs once per user: files opened while it is already
  running, such as several screenshots opened with "Open with", are added
  to the open window instead of each opening a new one.
- On macOS, jxr2png appears in Finder's "Open With" menu for `.jxr` and
  `.wdp` files, can be made their default app in "Get Info", and accepts
  screenshots dropped onto its Dock icon.
- The desktop app shows conversion progress on its Windows taskbar button
  and, when a batch finishes in the background, flashes the taskbar button
  (bounces the Dock icon on macOS).
- Thumbnails in the desktop app's file list. Hovering one shows a larger
  preview; with Advanced settings changed, it shows the automatic result
  and yours one above the other.
- JXR files with transparency keep it: both PNGs get an alpha channel.
  The always-opaque alpha of Game Bar captures is still dropped.
- An SDR (8-bit) JXR gives only the SDR PNG, with a note saying why,
  instead of an HDR PNG that would only hold the SDR picture.
- Output names: `--name` sets a pattern such as `{name}-{type}`, and
  `--subfolders` (and the app's Advanced settings) put HDR and SDR PNGs in
  `hdr` and `sdr` folders, where the `_hdr`/`_sdr` ending can be left off.
- When a copy for Discord is over its 10 MB upload limit, the desktop app
  offers to copy a smaller version (1440p, or lower if needed). On the
  command line, `--copy` copies the last PNG for Discord and
  `--copy-small` also scales it down when it is too large.
- Shell completions (bash, zsh, fish, PowerShell) and a man page in the
  release archives, and a `.desktop` file with an icon in the Linux one.
- A "Made with ♥ by snake.tech" line at the bottom of the desktop app,
  linking to Ko-fi.

### Changed

- The desktop app draws on the CPU instead of the GPU and only redraws when
  something changes. It no longer looks like a game to the Nvidia driver,
  and the G-Sync flicker stays fixed without redrawing every frame.
- The Resolution menu shows the size the listed files come out at, such as
  "1080p (2580×1080)" for ultrawide screenshots.
- The desktop app no longer replaces PNGs that already exist without
  asking. It asks once per batch: Replace, Keep both or Skip.
- The command line no longer replaces PNGs that already exist. It skips
  them and says so; `--overwrite` replaces them as before.
- The command line converts several files at once, about three times as
  fast on a 4-core PC.
- PNGs get the screenshot's modified date, so folders sorted by date stay
  in capture order. `--no-keep-date` or the app's **Keep the capture date**
  setting turns this off.

### Fixed

- Debug builds of the desktop app no longer stop with a "Dropped
  TexturesDelta" error after the first frame.
- A failed conversion no longer leaves a half-written PNG behind. Files are
  written under a temporary name and renamed when complete.

## [1.0.0] - 2026-10-19

The first release: a desktop app and a command-line tool that turn HDR
JPEG XR (`.jxr`) screenshots from Windows Game Bar and Xbox into PNG.

### Highlights

- **HDR PNG** that looks like the original screenshot: 16-bit Rec.2020 PQ
  with `cICP`, `mDCV` and `cLLI`, plus an ICC profile so Windows Photos,
  Chrome and Edge show it in HDR and the Windows Photo Viewer shows a proper
  SDR picture.
- **SDR PNG** for everything else, tone-mapped so it matches how Windows
  shows the screenshot on an SDR screen, keeping hue and saturation.
- **Desktop app** with drag-and-drop for files and folders, HDR, SDR or
  both, optional output folder, scaling to 2160p, 1440p, 1080p or 720p, and
  a "Copy for Discord" button that pastes into Discord with correct colors.
- **Open .jxr files with jxr2png** on Windows and Linux, so double-clicking
  a screenshot converts it.
- **Command line** for batches, converting in parallel, with optional
  tuning of HDR peak, SDR white and SDR peak.

### Downloads

| Platform | File |
| --- | --- |
| Windows 10/11 (x64) | `jxr2png-v1.0.0-windows-x64.zip` |
| macOS 11+ (Apple silicon and Intel) | `jxr2png-v1.0.0-macos-universal.zip` |
| Linux (x64) | `jxr2png-v1.0.0-linux-x64.tar.gz` |

Each archive contains the desktop app and the `jxr2png` command-line tool.
The builds aren't signed with a paid certificate. On Windows, if
SmartScreen appears, choose More info, then Run anyway. On macOS, if the app
can't be opened, choose Open Anyway in System Settings → Privacy & Security,
or run `xattr -dr com.apple.quarantine jxr2png.app jxr2png`.
