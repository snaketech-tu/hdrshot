# hdrshot desktop app

All options of the desktop app. The basics are in the
[README](../README.md#desktop-app).

## HDR screenshots (Windows)

The desktop app takes HDR screenshots on Windows 10 and 11. The picture
comes straight from Windows in 16-bit float, the same data a Game Bar
screenshot holds, without the mouse pointer. It is saved as a lossless
JPEG XR file, the format Game Bar uses, and then converted right away like a
new file in the watch folder.

- **The shortcut.** Press **Ctrl+Shift+PrtScn** in a game to save its
  window, or on a game controller, hold **View** and press **RB**. The shortcut works while hdrshot is open or running in the tray,
  not while it is closed. The first time the window opens, a card in the
  empty window explains this and offers **Keep in tray and start with
  Windows**, which turns on both settings under Background; **Not now**
  hides it for good.
- **Capture**, under **Screenshots** in Settings, picks what the shortcut
  saves: **Game window** (the default) saves the window in front, usually
  the game, **Whole screen** saves the screen that window is on, and **All
  screens** saves every screen in one picture, placed as in Windows'
  display settings. The camera button at the top of the window takes what
  is behind it, after the window gets out of the way, and **Take an HDR
  screenshot** in the tray icon's menu takes the whole screen the mouse
  pointer is on (or all screens with **All screens**).
  Under **Settings > Screenshots**, each keyboard shortcut has presets
  and an **Off** option. To use other keys, choose **Record** and press
  the combination within 10 seconds. Escape cancels. Choose different
  keys for each action.
- **Controller.** Xbox and PlayStation controllers work directly. The
  default is **View + RB** on Xbox or **Create + R1** on PlayStation.
  Choose **Change**, hold two or three buttons together and let go.
  **Turn off** disables the shortcut. Windows reserves the Xbox button
  for Game Bar. A DualSense Edge on Bluetooth sends longer reports once
  **Change** was used, until it is turned off; see
  [PlayStation controllers](cli.md#playstation-controllers).
- **Wait.** Pick a preset or enter a delay from 0 to 60,000 milliseconds,
  for example to open a menu before capture.
- **Region.** A second shortcut, **Ctrl+Alt+PrtScn** by default, freezes
  all screens. Drag a box around the part you want to save just that part
  in HDR, also across two screens, or click a window to save that window,
  or the desktop to save that screen.
  Escape or a right click cancels. **Take a region screenshot** in the tray
  icon's menu does the same. **Pick on the live screen** keeps the
  screen moving and captures it right after you finish selecting. Leave
  this off for games in exclusive full screen, which may minimize.
- **Copy a region without saving.** Choose this in the tray menu or set
  **Copy region** in Settings (off by default). This puts a temporary PNG
  file on the clipboard without adding a screenshot to your folder or
  gallery. It uses the screenshot output's HDR or SDR choice and the
  **Copy gives** setting. For Discord, choose the smaller copy option to
  reduce large files automatically. Otherwise the app copies the full
  file and warns when it exceeds 10 MB.
- **Where they go.** Screenshots are saved in `Pictures\hdrshot`, in a
  folder per game (**Save in a folder per game**, on by default), named
  after the game and the time. **Save in a folder per month** adds a
  folder per month, such as `2026-12`, inside the game's folder. **Save in** chooses another folder.
  Windows captures each screenshot as a JPEG XR file, which goes to the
  Recycle Bin once all its images are written (it stays when converting
  fails), so only your chosen formats take space. **Keep the JPEG XR originals** (off
  by default) keeps it instead, in an `originals` subfolder next to the
  images, to convert it again later to another format without losing
  quality. The Screenshots view shows a screenshot whose JPEG XR is gone
  by its image (the HDR one if made), found by name whatever format or
  naming made it; it can't be converted again, and its row in the file
  list stands for that image. Only screenshots hdrshot just took lose
  their JPEG XR: one taken before, by another app or converted again
  later keeps it.
- **Thumbnail cache.** The Screenshots tab keeps small SDR previews of about
  the last 500 screenshots you looked at in
  `%LOCALAPPDATA%\hdrshot\thumbnails` on Windows: about 170 MB for 16:9
  screenshots, at most about 300 MB. The Microsoft Store version's folder is
  `LocalCache\Local\hdrshot\thumbnails` in its own folder under
  `%LOCALAPPDATA%\Packages`. The first visit builds previews as you scroll;
  later visits reuse them, also after a restart. Deleting a screenshot in the
  tab removes its preview. The preview of one deleted elsewhere stays until
  newer ones take its place. To clear them, quit hdrshot and delete the
  thumbnails folder; your screenshots stay as they are.
- **Screenshot output.** **Output** under Screenshots in Settings is
  either **Same as converting files**, with a line under it saying what
  that makes (such as "Saves HDR PNG"), or **Own output**, which gives
  screenshots their own choice of what to create and of formats, with
  each format's settings under it. So
  screenshots can always
  become, for example, HDR AVIF and SDR JPEG, whatever you pick for the
  files you convert by hand. Where they are saved and fine-tuning stay as
  for converting, and so do the names, except that an HDR and an SDR file
  saved in the same folder always end in `_hdr` and `_sdr` to tell them
  apart. Every JPEG XR file in the screenshot folder counts as a
  screenshot, also when you convert it again later; converted together
  with other files, the screenshots follow as a batch of their own once
  the others are done. **Move the original to the Recycle Bin** leaves
  these JPEG XR files where they are, as the gallery and converting again
  need them.
- **What gets saved**, under the screenshot settings, shows the exact
  files a screenshot becomes and where its JPEG XR goes. After each
  screenshot is converted, its note names every file written, with type
  and size, and where the JPEG XR original is kept. An image that is only
  black is flagged there and in its row.
- **Afterwards**, what happens after a screenshot: **Copy to the clipboard** (the default) puts the
  converted image on the clipboard, as **Copy gives** says, **Open the folder**
  shows it in Explorer, and **Nothing** does neither. For screenshots this
  takes the place of **Copy the last converted image**; after an update
  from 2.4.0 with that turned off, it starts out as **Nothing**. When
  screenshots follow other files in one batch and that batch copied its
  image, theirs isn't copied over it. A notification
  confirms each capture: in the window when it is in front, otherwise as a
  Windows notification from the tray icon. Without the tray icon, the
  taskbar button flashes instead. **Shutter sound** is off by default.
  Turn it on to hear a click after each capture. **Choose WAV** selects
  another sound, **Play** previews it and **Built-in click** restores
  the default. If the file cannot be used, hdrshot plays the click.
- **HDR off.** When HDR is off on the screen the game is on, Windows only
  has an SDR picture to give, and the app says the screenshot is SDR. It
  is saved as what it is, an SDR image named `_sdr` instead of `_hdr`. Turn on HDR in Windows' display settings to get
  HDR screenshots.
- **The Screenshots gallery.** A **Screenshots** view next to the file
  list shows the screenshots hdrshot took, newest first and grouped by
  date, with a filter by game. Click one for a large preview. From there
  you can copy it for Discord, open it, show it in its folder, move it to
  the Recycle Bin or convert it again with the current settings.
- Video protected against copying comes out black, and a few older games
  in exclusive full screen may too. Should a whole screen come out
  completely black, hdrshot tries again for up to about two seconds and,
  if it stays black, saves nothing and says so. A window that is black on
  a screen that isn't is saved as usual.

## HDR viewer (Windows and macOS)

On Windows and macOS, clicking an image, in the file list or the Screenshots view,
shows it in true HDR, with the brightness the file holds: press Space
with a file selected, or pick **View** from the right-click menu, to do
the same. It opens in a window you can move, resize and maximize; **F**,
**F11**, **Alt+Enter** or a double-click switches to full screen and
back. **Settings > Viewing > Open images full screen** makes it open full
screen, and switching in the viewer changes that setting too. The command
line's `hdrshot --view` (with `--full-screen`) opens the same viewer.

It draws in scRGB, the format Windows composes HDR in, so nothing is
tone-mapped on the way: an image as bright as your display can show looks
as it does in a game or in Windows Photos. SDR images show with their
white at the brightness set by Windows' **SDR content brightness**
slider. With HDR off, or on an SDR screen, it shows the same tone-mapped
picture as the SDR outputs. Moving the window to another screen reads
that screen's HDR state and brightness.

| Key | Does |
| --- | --- |
| Left, Right (also Up, Down, Page Up, Page Down) | Previous or next image |
| Home, End | First or last image |
| Mouse wheel | Zoom in or out at the pointer |
| +, - | Zoom in or out at the center |
| Drag | Move the zoomed image |
| 0 | Fit the image to the window (never enlarged) |
| 1 | 100%, pixel for pixel |
| F, F11, Alt+Enter, double-click | Full screen or a window |
| T | Fit highlights brighter than the display to it, or show them as in the file (the default) |
| I | Keep the info line shown: file, size, peak brightness, the display's HDR state and peak, zoom |
| Esc | Back to the window when full screen was switched on in the viewer; otherwise close |
| Space, Enter | Close |

### On a Mac

The viewer draws with Metal in extended dynamic range (EDR), so on a Mac
with an XDR display, or an external HDR display, highlights show brighter
than white, up to what the display can show at its current brightness.
macOS places SDR white where the brightness slider puts it, and HDR images
show with 100 nits there, as macOS shows HDR video. Displays with little
or no headroom above white show the tone-mapped SDR picture. Full screen is
the Mac's own: the viewer gets a Space of its own.

The keys are the same, with these additions: **Control-Command-F**
switches full screen and **Command-W** closes. On a trackpad, pinch to
zoom, double-tap with two fingers to switch between fit and 100%, and
move a zoomed image with two fingers.

The info line shows for a moment after each step. A file brighter than
your display shows as is by default, as Windows Photos shows it: the
display clips or rolls off what it can't show. **T** rolls those
highlights off smoothly to the display's peak instead.

On Linux, and should the viewer fail to open, clicking an image shows
the large SDR preview instead; on Windows and macOS its **View in HDR**
button tries the HDR viewer again.

## Cropping

**Crop** in the right-click menu of an image in the list, or of a
screenshot, opens the image with a frame over it. On Windows and macOS it
opens in the [HDR viewer](#hdr-viewer-windows-and-macos), in true HDR on
an HDR display, in a window or full screen as the viewer last was; on
Linux, or if the viewer can't open, it opens in hdrshot's window,
tone-mapped to SDR. Drag inside the
frame to move it, drag its corners or edges to resize it, or drag outside
it to draw a new one. **Free**, **Original**, **16:9**, **4:3** and **1:1**
set the frame's shape; with a fixed shape the corners resize it. The size
of the part kept shows in pixels, above the buttons in the HDR viewer and
below the picture on Linux. In the HDR viewer the
wheel zooms, the right button drags a zoomed picture, F switches full
screen and T fits highlights brighter than the display to it.

**Save** (or Enter) saves that part as a new image, in the output format
chosen for converting (for screenshots, the screenshot output), next to
the original or in the output folder. It is cut from the decoded image as
it is, so an HDR image stays HDR and as bright as the original; only its
peak brightness metadata describes the part kept. The file is named with
`_crop`, such as `shot_crop_hdr.png`, and a new one gets a number rather
than replacing an earlier crop. A screenshot is cropped from its JPEG XR
original when it was kept, and with the default file names its crops show
in the Screenshots tab with the screenshot's date. The Size choice for
converting doesn't apply: a crop keeps the pixels in the frame. SDR PNG
and JPEG files, such as screenshots taken with HDR off, can be cropped
too: their crop is an SDR image with the same pixels, such as
`shot_crop_sdr.png`. Esc, **Cancel** or the close button closes the view
without saving, also in full screen.

## Where each HDR format shows in HDR

The app shows the same sentence under the HDR format choice. A viewer not
listed may show a file in SDR even though the file is HDR; the large
preview's file details say whether a file carries HDR.

| HDR format | Where it shows in HDR |
|---|---|
| PNG | Shown in HDR by Windows Photos, Chrome, Edge and most HDR viewers. For Discord, use Copy for Discord. |
| AVIF | Shown in HDR by Chrome, Edge and Firefox. Discord shows it too bright, so Copy for Discord gives a PNG. |
| Ultra HDR JPEG | Shown in HDR by Chrome, Edge and Android, and in SDR by every other app. |
| JPEG XL | Shown in HDR by Chrome and viewers with JPEG XL HDR support. Discord can't show it. |

## Converting and other options

- **Copy for Discord.** After converting, the last PNG (the HDR one if made)
  is copied to the clipboard as a file, so pasting it into Discord, a
  browser upload or a folder gives the full file. Each converted image also
  has its own **Copy for Discord** button. The copy leaves out the `cICP`
  chunk, which makes Discord's Electron client turn HDR images yellow, and
  is named like `shot_hdr_discord.png`, so a copy pasted or dropped into a
  folder can't be mistaken for the saved HDR file, which most HDR viewers need (see
  [Sharing on Discord](../README.md#sharing-on-discord)). When the copy is larger than
  Discord's 10 MB upload limit, the app offers **Copy a smaller version**,
  which copies it at 1440p, or 1080p or 720p if needed, so it fits. The
  saved PNGs stay at full size. Tick **Remember my choice** on that card,
  and later copies over the limit are made smaller, or kept at full size
  (with Nitro), without asking. **Over 10 MB** under Settings changes it:
  **Ask**, **Copy smaller** or **Keep full size**. The button shows when you hover a row, and
  stays on the image converted last. With AVIF, Ultra HDR JPEG or JPEG XL as
  the HDR format, the copy is an HDR PNG made for Discord. For the last image of a
  batch the app makes it while converting; for the others, **Copy for
  Discord** makes it, which takes a second or two.
- **Copy the saved file.** The arrow next to a Copy button opens a menu:
  **Copy for Discord** or **Copy the saved file**, which copies the file
  as it is, to paste into an HDR viewer, Windows Photos or a folder. The
  **Copy** button then keeps that choice (its tooltip says which), as
  do Ctrl+C, copying after converting and Afterwards for screenshots; it is
  also under Settings as **Copy gives**. The right-click menu of a file or
  a screenshot has **Copy HDR image** and **Copy SDR image** too.
- **Drag out** (Windows). Drag a converted image from the list into
  Discord, a browser upload or a folder to drop the same file that **Copy
  for Discord** gives; with several rows selected, all of them go. When an
  AVIF, Ultra HDR or JPEG XL image's PNG for Discord isn't made yet, the first drag
  makes it and the app says when it is ready to drag.
- **Settings** are ordered by job: **Screenshots** (Windows), **Converting
  files** (output, saving, after converting), **Watch folder**, **App**
  (theme, updates, feedback, background) and **Advanced** (file names,
  fine-tuning).
- **The format choices.** Under the HDR format, a line says where that
  format shows in HDR (see the table above). Each format's own settings
  sit right under it and show only when that format is made: AVIF quality
  and speed with AVIF, **SDR JPEG quality** when an SDR JPEG is made,
  **PNG for Discord's Electron client** with PNG, and **Full 16-bit** with
  PNG and JPEG XL, which are lossless. A format not made has no row: with
  HDR only, there is no SDR format to pick, and the other way round.
- **What gets saved**, under the output choices, shows the exact names
  and types of the files an image becomes with the current settings (using
  the first listed image, or a sample name), and what happens to the
  original.
- **PNG for Discord's Electron client**, below the HDR format, saves HDR
  PNGs without the `cICP` and `mDCV` chunks, like the Discord copy, for
  uploading the saved files to Discord's Electron client yourself, which
  turns PNGs with `cICP` yellow. The new Phoenix client
  (Rust) shows them correctly and doesn't need it anymore. Windows Photos
  and most HDR viewers show these PNGs in SDR only, so it is off by
  default; when on, a warning under it says so.
- **Full 16-bit HDR PNG** (or **JPEG XL**), under the HDR format, keeps
  all 16 bits of brightness steps. For HDR PNG it is off by default:
  hdrshot keeps 10, the precision HDR screens show, which makes the files
  about half the size with no visible difference. For JPEG XL it is on by
  default, as BandiView shows 10-bit JPEG XL files washed out, in SDR;
  turn it off for files about half the size if your viewers show them in
  HDR, as Chrome does. A JPEG XL choice saved by an earlier version keeps
  its setting.
- **Create**, under **Output** in Settings, chooses **HDR only** (the
  default), **HDR + SDR** or **SDR only**. Earlier versions started new
  installs with HDR + SDR; a choice saved by them stays as it is.
- **SDR format** **JPEG** saves the SDR image as a JPEG, a fraction of
  the PNG's size, for chats and forums that don't show HDR. JPEG has no
  transparency, so transparent areas are shown over black.
- **Quality**, under the format it applies to: **AVIF quality** (90 by
  default; higher is closer to the original and larger), **AVIF speed** (8
  by default; 0 is slowest with the smallest file), **Smaller AVIF color
  (4:2:0)** (off by default; smaller files, softer colored text and edges)
  and **SDR JPEG quality** (90 by default, for SDR JPEGs only). They apply
  to screenshots too and are remembered. HDR PNG and JPEG XL are lossless,
  so they have no quality setting; Ultra HDR JPEG has a fixed quality
  tuned for screenshots.
- **Originals: Move the original to the Recycle Bin** moves each original
  there (to the Trash on macOS and Linux) once all of its files are saved, so
  only the converted files are left in the folder and the original can
  still be restored. Images that fail, or whose files already existed, are
  kept, and so is everything when you stop a batch. hdrshot's own
  screenshots are always kept (see Screenshot output). It is off by default;
  the button for the steps after converting, under the file list, shows
  whether originals are kept or replaced.
- **Watch folder**, in Settings, converts each image saved to
  the chosen folder or its subfolders from then on, with the current
  settings, as soon as it is completely written. On Windows its menu offers
  the Game Bar captures folder (`Videos\Captures`) and the NVIDIA app's
  (`Videos\NVIDIA`, with a subfolder per game) when they exist. Images
  already in the folder are left alone, and PNGs are ignored, since hdrshot
  writes its own there. It works while
  the app is open, and resumes when the app starts again. While it is on, a
  pill at the top of the window names the folder; click it to pause
  watching until you click it again or restart the app. With **Copy the
  last converted image** on, each new screenshot is on the clipboard, ready
  to paste into Discord. While the list is empty (on Windows, once the
  screenshot card is dismissed), the app offers to turn it on for the Game
  Bar or NVIDIA app folder, whichever holds the newest HDR screenshot.
- **Background** (Windows), in Settings: with **Keep running in the tray
  when the window is closed** on, closing the window leaves hdrshot in the
  notification area, where it keeps watching. Click its icon to open the
  window again; right-click it to pause or resume watching, or to quit.
  **Start with Windows, in the tray** starts it there when you sign in
  (it is listed in Task Manager's Startup apps), and **Notify when images
  are converted in the background** shows a Windows notification when
  images were converted while the window was closed or behind other
  windows; click it to open hdrshot. All of these are off by default,
  except the notifications once the tray is on. Keep the tray on to have
  the screenshot shortcuts ready at all times.
- **First start.** On a new install, a dialog walks through a two-step
  setup, over whichever view opens. Step 1, what Copy gives: **PNG for
  Discord** or **The saved file** (the same as **Copy gives** in
  Settings). Step 2, which folder to watch for new screenshots: the **Game
  Bar** or **NVIDIA app** screenshot folder, offered only when it exists
  on the computer, **Another folder…**, or **Don't watch a folder**.
  **Back** returns to step 1; **Skip setup** keeps the defaults. Both can
  be changed in Settings later. To see the setup again, start the app
  with `--setup` (for example `hdrshot.exe --setup`) while it isn't
  already running.
- **Is my file HDR?** The line under the large preview says what the file
  made from the image is, for example `shot_hdr.png: HDR · PNG · PQ
  (BT.2100), 16-bit · peak 913 nits` (before converting, the original's).
  When it says HDR but a viewer shows SDR, the viewer is the cause; see
  the table above. A PNG without `cICP` (**PNG for Discord's Electron
  client**) gets a warning, as most viewers show it in SDR. The command
  line's `--info` says the same about any file.
- **Previews.** Each file gets a thumbnail; hover it for a larger SDR
  preview. When the fine-tuning settings are changed, the preview shows the
  automatic result and the result with your settings, so you can compare.
  Click a thumbnail, or select a row and press Space, to see the image as
  large as the window; the arrow keys and the buttons at the sides show the
  previous and next image, and Escape, Space or a click beside the image
  closes it. It is made when you open it and freed when you close it.
- **The file list.** Each row shows a thumbnail, the image's size and type,
  and once converted the files made and their sizes, or why it failed.
  Hovering a row shows buttons to open the image, show it in its folder and
  remove it. Double-click a converted image to open it. Right-click a row to
  open the HDR or SDR image, show it in its folder, convert it again or
  remove it. **Clear**, above the list, removes all files or only the
  converted ones. After removing, **Undo** puts the files back for a few
  seconds. Once every file is converted, the button turns into
  **Convert again**, which converts them all again, for example after
  changing the settings.
- **Selecting rows.** Click a row to select it, Ctrl-click to add or take
  out more, Shift-click to select a range, and press Ctrl+A to select all
  (Cmd on macOS). Right-click a selection to convert or remove all of it.
  The keyboard shortcuts:

  | Key | Does |
  |---|---|
  | Delete | Removes the selected rows |
  | Ctrl+Z | Puts removed rows back |
  | Enter | Converts the files not converted yet |
  | Space | Shows the selected image as large as the window |
  | Ctrl+C | Copies the selected image for Discord |
  | Ctrl+O | Adds files |
  | Ctrl+V | Adds files copied in Explorer or Finder; with none copied, the HDR screenshot taken in the last five minutes (hdrshot's, Game Bar's or the NVIDIA app's) |
  | Arrow keys | Move the selection |
  | Escape | Clears the selection, or closes Settings and the large preview |
- **PNGs that already exist.** When some of the PNGs a batch would make
  are already there, the app asks once per batch whether to replace them,
  keep both (the new ones get a number, e.g. `shot_hdr (2).png`) or skip
  them.
- **Resolution** scales the output down to 2160p, 1440p, 1080p or 720p,
  keeping the aspect ratio and never scaling up. It starts at Source every
  time.
- **Open HDR images with hdrshot** (Windows and Linux), in Settings, makes
  a double-click on a JPEG XR (`.jxr`, `.wdp`), OpenEXR (`.exr`) or
  Radiance HDR (`.hdr`) file open it in the app. Windows asks you to
  confirm the choice for each type in Settings. It also lists hdrshot
  under **Open with** for every other format it reads (`.jxl`, `.avif`,
  `.heic`, `.heif`, `.png`, `.jpg`), without making it their default:
  those are everyday formats, mostly SDR, that your other apps keep
  opening.
  On Windows it also adds **Convert with hdrshot** to the right-click menu
  of these files except PNG and JPEG (on Windows 11 under **Show more
  options**), which opens
  the app and converts them right away with your saved settings. Selecting
  several files converts them as one batch.
  On macOS, hdrshot is listed under **Open With** for all of these; to make
  it the default for a type, choose it in a file's **Get Info** window and
  click **Change All**.
- **Settings** also has, under Saving, **Keep the capture date** (on by default), which gives
  each PNG the date of its screenshot so folders sorted by date stay in
  capture order. Under **Advanced**, **File names**: **Save HDR and SDR images in subfolders** writes them
  to `hdr` and `sdr` subfolders, and with that on, **End file names in _hdr
  and _sdr** can be turned off. **Custom file names** names files by a
  pattern instead, as the command line's `--name`: `{name}` is the
  original's name and `{type}` is `hdr` or `sdr`. The pattern needs
  `{name}`, and `{type}` when both images go to one folder; until it works,
  the usual names are used and the page says why; **What gets saved**
  under the output choices shows the result.
  **Theme**, under App, picks light or dark, or follows the system (the default).
  Under **Advanced**, **Fine-tuning** holds the tuning
  options from the command line. They are off by default and reset every
  time the app starts, so results always match the original screenshot
  unless you change them; while they are changed, a **Custom tuning**
  button shows under the list.
- **Report a problem**, under App in Settings, copies the diagnostics and
  opens a bug report on GitHub; paste them there and attach the file with
  the problem. **Copy diagnostics** copies them alone: the version, the
  Windows version and build, each screen's HDR state and peak, the
  settings and how the last 20 screenshots went (kept in memory only).
  They hold no images or folder names.
- **Check for updates**, at the bottom right, looks for a newer release on
  GitHub and shows its release notes. **Update** downloads it and checks it
  against the release's `SHA256SUMS.txt`: on Windows and Linux it replaces
  the app and restarts it, on macOS it opens the new disk image to drag to
  Applications. **Skip** keeps the current version.
  The app also checks by itself when it starts, at most once a week; when
  there is a newer version, the button becomes **Update to** and the
  version, and nothing else happens until you click it. Turn this off with
  **Check for updates once a week** in Settings.
- The GitHub logo at the bottom left opens hdrshot's page on GitHub. Point at
  it to see how many stars the project has. With **Check for updates once a
  week** on, the app asks GitHub for that number when it starts, about once a
  day; the Microsoft Store version doesn't ask.
- The app connects only to GitHub, only for these checks, updates and the
  star count.
- While converting, the Windows taskbar button shows the progress, and the
  button flashes (the Dock icon bounces on macOS) when a batch finishes
  while you're in another window.
- The window is drawn on the CPU and only redraws when something changes,
  so it uses almost no CPU or GPU while idle and doesn't flicker on variable
  refresh rate monitors (G-Sync, FreeSync).
