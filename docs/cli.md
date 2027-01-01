# hdrshot command line

The `hdrshot` command-line tool converts the same images as the desktop
app, with the same defaults, and on Windows takes the same HDR screenshots.
Every app setting has an option here; [feature-parity.md](feature-parity.md)
pairs them up. Download it from the
[latest release](https://github.com/snaketech-tu/hdrshot/releases/latest)
(`hdrshot-cli.exe` on Windows, `hdrshot-cli-arm64.exe` on Windows on Arm), or install it with Scoop or Cargo as
described in the [README](../README.md#download).

## Usage

```
hdrshot [OPTIONS] <INPUTS>...
hdrshot [OPTIONS] --watch <FOLDER> [INPUTS]...
hdrshot [OPTIONS] --capture
hdrshot [OPTIONS] --shortcuts
```

Inputs are image files or folders. Wildcards such as `*.jxr` work in cmd
and PowerShell too. Folders are searched for `.jxr`, `.exr`, `.hdr`,
`.jxl` and `.heic` files, and for JPEGs and AVIFs that carry a gain map
(phone HDR photos). HDR PNGs and other HDR AVIFs have to be given by name,
since a folder of converted images also holds the PNGs and AVIFs made from
them; for the same reason, folder scans skip the JPEGs hdrshot writes.

## Examples

```sh
hdrshot shot.jxr                         # writes shot_hdr.png (HDR only)
hdrshot --both -o out/ a.jxr b.jxr       # HDR and SDR, into out/
hdrshot *.jxr                            # wildcards work in cmd and PowerShell too
hdrshot -r Captures/                     # a folder, including its subfolders
hdrshot --sdr --sdr-white 203 shot.jxr   # SDR white at 203 nits
hdrshot --format avif shot.jxr           # HDR as AVIF instead of PNG
hdrshot --sdr --sdr-format jpeg --jpeg-quality 85 shot.jxr
hdrshot --max-height 1440 --subfolders -o out/ Captures/
hdrshot --crop 760,180,1920,1080 shot.jxr # keep that part, still HDR: shot_crop_hdr.png
hdrshot --name "{name}-{type}" shot.jxr  # writes shot-hdr.png
hdrshot --copy-small shot.jxr            # convert, then copy for Discord
hdrshot --watch Captures/ --copy         # convert each new screenshot, copy it
hdrshot --json Captures/ > results.jsonl # one JSON line per input, for scripts
hdrshot --dry-run --both Captures/       # list the files it would write, write nothing
hdrshot --info shot_hdr.png              # is this file HDR? how bright? where does it show HDR?
hdrshot --view Captures/                 # show the images in true HDR (Windows, macOS)
hdrshot --view --full-screen shot.jxr    # the same, full screen
hdrshot --diagnostics                    # details for a bug report
hdrshot --capture --delay 3 --copy       # HDR screenshot of the window in front in 3 s
hdrshot --capture --area region          # drag a box on the frozen screen
hdrshot --capture --area region --clipboard-only   # only copy it
hdrshot --shortcuts --copy               # Ctrl+Shift+PrtScn in a game, until Ctrl+C
```

## Behavior

Several files are converted at once, up to eight at a time. Each line of
output names a written or skipped file, a summary follows, and the exit code
is non-zero if any file failed.

Files that already exist are skipped, so converting a folder again only
adds the new screenshots. Each output gets the input's modified date, so
folders sorted by date stay in capture order. A failed conversion never
leaves a half-written file behind, and neither does Ctrl+C. If two inputs
would make the same file, for example `a.jxr` and `a.exr`, or two `shot.jxr`
from different folders with `-o`, the second is not converted and the error
says why. An SDR input only gets an SDR output. An image that is only
black is still converted, with a warning. A format option that no output
uses, such as `--jpeg-quality` without an SDR JPEG, gets a warning too.

Everything is automatic; the options below are only for tuning. Brightness
values are in nits and must be above 0.

## Inputs

| Option | Effect |
| --- | --- |
| `<INPUTS>...` | Image files or folders to convert. Required unless `--watch`, `--capture` or `--shortcuts` is given |
| `-r, --recursive` | Also convert images in subfolders of the given folders |
| `--input-white <NITS>` | Brightness of 1.0 in OpenEXR, Radiance and float JPEG XL files (default: the file's own value, or 80), and of SDR white in phone photos (default: 203) |

## Outputs

| Option | Effect |
| --- | --- |
| `--hdr` | Write only the HDR image, in the `--format` chosen (the default) |
| `--sdr` | Write only the tone-mapped SDR image |
| `--both` | Write both the HDR and the SDR image (as does giving `--hdr` and `--sdr`) |
| `-o, --output <DIR>` | Save into this folder instead of next to each input |
| `--name <PATTERN>` | Output file name without extension: `{name}` is the input's name, `{type}` is `hdr` or `sdr` (default `{name}_{type}`). The pattern needs `{name}` and can't contain folders; when both images go to one folder, it also needs `{type}` |
| `--subfolders` | Put the images in `hdr` and `sdr` subfolders of the output folder |
| `--max-height <PIXELS>` | Scale images taller than this down to this height, keeping the aspect ratio and averaging in linear light (default: keep the source resolution) |
| `--crop <X,Y,W,H>`, `--crop view` | Keep only this part of each image, in pixels from the top left corner (`--info` gives the size). An area reaching past an edge stops at it. The result keeps the original's brightness and is named with `_crop`, e.g. `shot_crop_hdr.png` (an `_hdr` or `_sdr` already in the input's name is dropped), so the full image is never replaced. SDR PNG and JPEG files can be cropped too, into an SDR image with the same pixels, e.g. `photo_crop_sdr.png`. `--crop view` opens each image in the HDR viewer instead (Windows and macOS), with a frame to drag: Enter or **Save** saves the part in it, Esc skips the image (not an error). It can't be used with `--dry-run`, the copy options or `--reveal`. A crop keeps the pixels in the frame, so `--crop` can't be used with `--max-height`. An earlier crop is kept and the new one numbered, e.g. `shot_crop_hdr (2).png`, unless `--overwrite` is given. Can't be used with `--watch`, `--capture`, `--shortcuts`, `--trash-originals`, `--view` or `--info` |
| `--overwrite` | Replace files that already exist; by default they are skipped |
| `--keep-both` | Keep files that already exist and save the new ones next to them with a number, e.g. `shot_hdr (2).png` |
| `--no-keep-date` | Give the files the current time instead of the input's modified date |
| `--dry-run` | List the files each input would get, with their type and whether they exist already, and what happens to the original, without writing anything. Screenshots, `--watch` and `--copy` are skipped |

## HDR image

| Option | Effect |
| --- | --- |
| `--format <png\|avif\|ultrahdr\|jxl>` | File format of the HDR output (default `png`): 16-bit lossless PNG, 10-bit AVIF at about a twentieth of the size, an Ultra HDR JPEG with a gain map, which is SDR in every viewer and HDR in those that read gain maps, or a lossless 16-bit JPEG XL, which BandiView needs to show it in HDR, larger than the PNG (with `--jxl-10bit`, smaller than the PNG for game screenshots and photos) |
| `--hdr-peak <NITS>` | Limit the brightest highlight to this level, rolling off anything brighter smoothly (default: keep the original brightness) |
| `--avif-quality <1-100>` | AVIF quality (default 90); higher is closer to the original and larger |
| `--avif-speed <0-10>` | AVIF encoder speed (default 8); 0 is slowest with the smallest file, 10 is fastest |
| `--avif-420` | Store AVIF color at half resolution (4:2:0): smaller, but colored text and thin colored edges get softer |
| `--for-discord` | Leave `cICP` and `mDCV` out of HDR PNGs so Discord's Electron client shows them correctly; the new Phoenix client (Rust) doesn't need this anymore. Windows Photos and most HDR viewers then show them in SDR |
| `--png-16bit` | Keep all 16 bits of brightness steps in HDR PNG files instead of 10, the precision HDR screens show. The files get about twice as large |
| `--jxl-10bit` | Keep 10 bits of brightness steps in HDR JPEG XL files instead of 16, for files about half the size. BandiView shows such files washed out, in SDR |

## SDR image

| Option | Effect |
| --- | --- |
| `--sdr-format <png\|jpeg>` | File format of the SDR output (default `png`). JPEG is a fraction of the size, but transparency is lost |
| `--jpeg-quality <1-100>` | JPEG quality of the SDR output with `--sdr-format jpeg` (default 90); HDR PNG and JPEG XL are lossless |
| `--sdr-white <NITS>` | HDR brightness that becomes SDR white; lower is brighter. Default: 80, or the brightness of SDR content on the screen for [screenshots taken with hdrshot](how-it-works.md#details), and their own SDR white for phone photos |
| `--sdr-peak <NITS>` | HDR brightness that maps to the SDR maximum (default: the image's 99.9th percentile) |

## Clipboard

| Option | Effect |
| --- | --- |
| `--copy` | Copy the last file's PNG (the HDR one if made) to the clipboard, to paste into Discord or a folder. The copy leaves out the `cICP` chunk and is named like `shot_hdr_discord.png`, so it isn't mistaken for the saved HDR file; AVIF, Ultra HDR and JPEG XL results are copied as an HDR PNG made for Discord. See [Sharing on Discord](../README.md#sharing-on-discord) |
| `--copy-small` | Like `--copy`, but if the PNG is over Discord's 10 MB limit, copy it at 1440p or lower so it fits. The saved files stay as they are |
| `--copy-file` | Copy the last file's saved image (the HDR one if made) to the clipboard as it is, to paste into an HDR viewer, Photos or a folder. For Discord, use `--copy` |
| `--reveal` | Show the last image made in its folder, in Explorer, Finder or the file manager. With `--watch` or `--shortcuts`, after each image |

## Watch folder and originals

| Option | Effect |
| --- | --- |
| `--watch <FOLDER>` | Watch this folder and its subfolders, such as the Game Bar captures folder or the NVIDIA app's (`Videos\NVIDIA`), and convert each new image saved there until Ctrl+C. Images already in it are left alone; any inputs given are converted first. With `--copy`, each new result is copied |
| `--trash-originals` | Move each input to the Recycle Bin (Trash on macOS and Linux) once all of its outputs are written. Inputs that failed, or whose outputs already existed, are kept |

## HDR screenshots (Windows)

Screenshots are taken as in the desktop app (see
[HDR screenshots](desktop-app.md#hdr-screenshots-windows)): straight from
Windows in 16-bit float, saved as a lossless JPEG XR file like Game Bar's,
then converted with the options given. They are saved in `Pictures\hdrshot`,
in a folder per game. Every JPEG XR file in that folder counts as a
screenshot: it gets the screenshot output, if one is given, and
`--trash-originals` never moves it. When HDR is off on the screen, the
screenshot is SDR and hdrshot says so: it is saved as an SDR image named
`_sdr` instead of `_hdr`.

| Option | Effect |
| --- | --- |
| `--capture` | Take an HDR screenshot now and convert it. Run from a terminal, the window in front is the terminal, so give `--delay` or `--area screen`. If the screen comes out completely black even after about two seconds of tries, nothing is saved and the exit code is 1 |
| `--area <window\|screen\|all\|region>` | What `--capture` and the screenshot shortcut take (default `window`): the window in front, the whole screen it is on, all screens in one picture, or a region: all screens freeze (unless `--live-region`), drag a box (also across screens) or click a window, Escape cancels |
| `--delay <SECONDS>` | Wait this long before `--capture`, and with `--shortcuts` after each press (default 0, up to 3600). Fractions work: `0.25` is 250 milliseconds |
| `--live-region` | Pick regions on the screen as it goes on, only dimmed, instead of on a frozen picture. The screenshot is taken right after the region is picked, within about a tenth of a second. A game in exclusive full screen can minimize when the overlay opens; leave this off for those |
| `--clipboard-only` | With `--capture --area region`: only copy the region to the clipboard, as a PNG, and save nothing in the screenshot folder. HDR regions are copied for Discord, as with `--copy`; `--copy-small` scales down copies over 10 MB, and `--copy-file` keeps the HDR tag other apps need |
| `--shortcuts` | Keep running and take a screenshot whenever a shortcut is pressed, also in games, until Ctrl+C. Each is converted, copied and shown as asked |
| `--screenshot-shortcut <KEYS>` | The screenshot shortcut with `--shortcuts` (default `ctrl-shift-prtscn`): one key with any of `ctrl`, `alt`, `shift` and `win`, joined with `-` or `+`, such as `ctrl-alt-f9`, or `off`. See [Shortcut keys](#shortcut-keys) |
| `--region-shortcut <KEYS>` | The region shortcut with `--shortcuts` (default `ctrl-alt-prtscn`). Each shortcut must be different |
| `--region-copy-shortcut <KEYS>` | The shortcut that copies a region to the clipboard with `--shortcuts` without saving it, as `--clipboard-only` does (default `off`) |
| `--controller-shortcut <BUTTONS>` | The buttons on a game controller that take a screenshot with `--shortcuts` (default `view+rb`): two or three of `a`, `b`, `x`, `y`, `lb`, `rb`, `lt`, `rt`, `view`, `menu`, `ls`, `rs`, `up`, `down`, `left`, `right` joined with `+`, or `off`. See [PlayStation controllers](#playstation-controllers) for theirs |
| `--screenshot-dir <FOLDER>` | Save screenshots in this folder (default `Pictures\hdrshot`) |
| `--no-game-folders` | Save screenshots in the folder itself, not in a subfolder per game |
| `--month-folders` | Save screenshots in a subfolder per month, such as `2026-12`, inside the game's subfolder |
| `--keep-originals` | Keep screenshots' JPEG XR files once converted, in an `originals` subfolder; their converted images go to the folder above it. By default the JPEG XR of each screenshot the run takes (`--capture`, `--shortcuts`) goes to the Recycle Bin once all its images are written, and stays when converting fails; screenshots converted again, or only watched with `--watch`, keep theirs. Screenshots already in an `originals` folder always write their images above it |
| `--screenshot-output <both\|hdr\|sdr>` | What screenshots become (default: as for other images) |
| `--screenshot-format <png\|avif\|ultrahdr\|jxl>` | HDR format of screenshots (default: `--format`) |
| `--screenshot-sdr-format <png\|jpeg>` | SDR format of screenshots (default: `--sdr-format`) |
| `--shutter-sound` | Play a soft click when a screenshot is taken |
| `--shutter-sound-file <FILE>` | Play this WAV file, up to 10 MB, instead of the click. `--capture` doesn't wait for a long one to end |

#### Shortcut keys

Letters, digits, `f1` to `f24`, `prtscn`, `pause`, `scrolllock`, `insert`,
`delete`, `home`, `end`, `pageup`, `pagedown`, `up`, `down`, `left`, `right`,
`space`, `tab`, `enter`, `backspace`, `plus`, `minus`, `comma`, `period`,
`num0` to `num9`, `nummultiply`, `numadd`, `numsubtract`, `numdecimal` and
`numdivide`. Keys used for typing need `ctrl`, `alt` or `win`. A shortcut is
taken away from all other apps while hdrshot runs, so a few that nearly every
app uses, such as Ctrl+C, are refused. On keyboards with an AltGr key,
Ctrl+Alt with a letter or digit is the same as AltGr with it.

#### PlayStation controllers

DualShock 4, DualSense and DualSense Edge controllers work by cable,
Bluetooth and Sony's wireless adapter, without Steam Input. Their buttons go by
the names of the Xbox ones in the same place, or by their own: `cross`,
`circle`, `square`, `triangle`, `l1`, `r1`, `l2`, `r2`, `l3`, `r3`, `create`
(or `share`) and `options`. They also have `ps` and `touchpad`, and an Edge
`fnleft`, `fnright`, `paddleleft` and `paddleright`.

Over Bluetooth, an Edge only reports its Fn buttons and paddles in full
reports. hdrshot asks for those when the shortcut uses such a button, and the
app also while you record one with **Change**; the controller then sends them
until it is turned off, which a few older games can't read.

`--watch` and `--shortcuts` can run together; a screenshot saved inside the
watch folder is converted once. With `--json`, each screenshot also prints a
line before its conversion:

```json
{"screenshot":"C:\\Users\\you\\Pictures\\hdrshot\\Game\\Game 2026-11-29 20-15-02.jxr","game":"Game","hdr":true}
```

A region that is only copied prints this line instead, and no conversion:

```json
{"copied":"C:\\Users\\you\\AppData\\Local\\Temp\\hdrshot-clipboard\\Game 2026-11-29 20-15-02_hdr_discord.png","game":"Game","hdr":true,"width":800,"height":600}
```

## Messages and scripting

| Option | Effect |
| --- | --- |
| `-q, --quiet` | Print only errors. Cannot be combined with `--json` |
| `--json` | Print one JSON object per input file instead of text |
| `--info` | Say what each input is instead of converting it: format, size, whether it is HDR and how (PQ, HLG, gain map), its peak brightness, where its format shows in HDR, and anything that makes viewers show it in SDR, such as a PNG without `cICP`. Works on any image hdrshot reads or writes; with `--json`, one object per file |
| `--view` | Show the inputs in a window in true HDR on an HDR display instead of converting them (Windows and macOS). Folders show every image in them, converted ones too. Keys as in the [desktop app's viewer](desktop-app.md#hdr-viewer-windows-and-macos); with HDR off, the picture is tone-mapped as `--sdr-white` and `--sdr-peak` say |
| `--full-screen` | With `--view` or `--crop view`, open full screen rather than in a window |
| `--diagnostics` | Print the details a bug report needs and exit: the version, the system, each screen's HDR state and the options given |
| `-h, --help` | Print the help |
| `-V, --version` | Print the version |
| `--generate <SHELL\|man>` | Print a shell completion script (`bash`, `zsh`, `fish`, `powershell` or `elvish`) or the man page (`man`) and exit. It must be the only argument besides its value |

With `--json`, each line is one object. A converted input looks like this,
where `sdr_input` is `true` for SDR inputs and `black` for images that are
only black:

```json
{"input":"shot.jxr","written":["shot_hdr.png","shot_sdr.png"],"skipped":[],"sdr_input":false,"black":false}
```

With `--info`:

```json
{"input":"shot_hdr.png","format":"PNG","width":3840,"height":2160,"hdr":true,"encoding":"PQ (BT.2100), 16-bit","peak_nits":913,"stated_peak_nits":913,"warnings":[]}
```

With `--crop view`, an image closed without saving writes nothing and
says why in `skipped_because`:

```json
{"input":"shot.jxr","written":[],"skipped":[],"sdr_input":false,"black":false,"skipped_because":"closed without saving, so nothing was cropped"}
```

An input that failed or was not found has an `error` instead:

```json
{"input":"broken.jxr","error":"..."}
```

## Exit codes

| Code | Meaning |
| --- | --- |
| 0 | All files converted (or skipped because they already existed, or closed without saving with `--crop view`) |
| 1 | At least one file failed or was not found, the copy or the move to the Recycle Bin failed, or `--capture` took no screenshot (also when a region was cancelled), or another app has a shortcut for `--shortcuts` already |
| 2 | Invalid arguments, such as an unknown option, a value out of range, an unusable `--name` pattern or screenshot options off Windows |
| 130 | Stopped with Ctrl+C |

## Shell completions and man page

The macOS and Linux command-line archives include shell completions for
bash, zsh and fish in `completions/`, and a man page in `man/hdrshot.1`. On
Windows, create the PowerShell completion script with
`hdrshot --generate powershell > _hdrshot.ps1`, then add
`. path\to\_hdrshot.ps1` to your PowerShell profile to load it.
