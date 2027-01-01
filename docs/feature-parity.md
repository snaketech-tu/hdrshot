# Desktop app and command line

Every feature and setting of the desktop app is also in the command-line
tool, and the other way round, wherever it makes sense there. This table
pairs them up. A change that adds a feature to one side adds it to the
other in the same pull request, and adds a row here; tests in both crates
fail when a command-line option or a saved app setting is missing from it.

The app column names the field in the app's saved settings (`Settings` in
`crates/hdrshot-gui/src/settings.rs`) or, in plain words, where the
feature lives when it isn't a saved setting.

## Converting

| Feature | Command line | Desktop app |
| --- | --- | --- |
| Images and folders to convert | `<INPUTS>...` | Drop, Add files, Ctrl+V |
| Subfolders of given folders | `--recursive` | Always included when a folder is dropped |
| HDR, SDR or both (default HDR) | `--hdr`, `--sdr`, `--both` | `output` (`Output::Hdr`, `Sdr` or `Both`) |
| HDR format | `--format` | `output`, its `HdrFormat` |
| AVIF quality | `--avif-quality` | `HdrFormat::Avif` quality |
| AVIF encoder speed | `--avif-speed` | `HdrFormat::Avif` speed |
| AVIF 4:2:0 color | `--avif-420` | `HdrFormat::Avif` color |
| HDR PNG for Discord's Electron client | `--for-discord` | `HdrFormat::Png` `for_discord` |
| Full 16-bit HDR PNG | `--png-16bit` | `Precision` of `HdrFormat::Png` |
| 10-bit HDR JPEG XL (16-bit by default) | `--jxl-10bit` | `Precision` of `HdrFormat::Jxl` |
| SDR format | `--sdr-format` | `output`, its `SdrFormat` |
| SDR JPEG quality | `--jpeg-quality` | `SdrFormat::Jpeg` quality |
| Output folder | `--output` | `save_to_folder`, `output_dir`, `recent_dirs` |
| File names | `--name` | `type_suffix`, `custom_names`, `name_pattern` |
| HDR and SDR subfolders | `--subfolders` | `subfolders` |
| What gets saved for an image, without converting | `--dry-run` | "What gets saved" under Output and under Screenshots in Settings |
| Format settings no output uses | A warning, e.g. for `--jpeg-quality` without an SDR JPEG | Shown only under the formats made |
| Images that are only black | A warning, and `"black"` in `--json` | The row and the screenshot note say so |
| Details for a bug report | `--diagnostics` | Copy diagnostics (also copied by Report a problem), Settings > General |
| Whether a file is HDR, how, and its peak | `--info` | The line under the large preview |
| Where each HDR format shows in HDR | `docs/desktop-app.md` table | Under the HDR format choice |
| Crop: keep part of an image, still HDR, saved with `_crop` | `--crop` | Crop in the right-click menu of a row or a screenshot |
| Crop in true HDR, in the HDR viewer (Windows and macOS) | `--crop view` | Crop in the right-click menu opens it there |
| Largest output height | `--max-height` | Size, above the Convert button (for the session) |
| Limit HDR peak | `--hdr-peak` | Fine-tuning (for the session) |
| SDR white | `--sdr-white` | Fine-tuning (for the session) |
| Fixed SDR peak | `--sdr-peak` | Fine-tuning (for the session) |
| Render white | `--input-white` | Fine-tuning (for the session) |
| Existing files: skip | default | Asked when files exist |
| Existing files: replace | `--overwrite` | Asked when files exist |
| Existing files: keep both | `--keep-both` | Asked when files exist |
| Keep the capture date | `--no-keep-date` | `keep_date` |
| Replace originals (Recycle Bin) | `--trash-originals` | `trash_originals` |
| Copy for Discord | `--copy` | `copy_to_clipboard`, Copy for Discord button |
| Copy a smaller version | `--copy-small` | Copy a smaller version button, `over_limit` (Over 10 MB: Copy smaller; Keep full size is plain `--copy`) |
| Copy the saved file as it is | `--copy-file` | `copy_kind` (Copy gives), the arrow next to a Copy button, Copy HDR image and Copy SDR image (right-click menu) |
| Show the result in its folder | `--reveal` | Show in folder (row menu), `after_shot` |
| Watch folder | `--watch` | `watch`, `watch_dir` |

## Viewing in HDR (Windows and macOS)

| Feature | Command line | Desktop app |
| --- | --- | --- |
| Show images in true HDR | `--view` | Clicking an image, Space, or View in its right-click menu (the large SDR preview where the HDR viewer can't open; its View in HDR button retries) |
| Open the viewer full screen (F or a double-click switch while open; also F11 and Alt+Enter on Windows, Control-Command-F on a Mac) | `--full-screen` | `view_full_screen` |
| Fit highlights brighter than the display to it | T in the viewer | T in the viewer |
| SDR picture when HDR is off | `--sdr-white`, `--sdr-peak` | Fine-tuning (for the session) |

## Screenshots (Windows)

| Feature | Command line | Desktop app |
| --- | --- | --- |
| Take a screenshot now | `--capture` | Camera button, tray menu |
| Window, whole screen, all screens or region | `--area` | `screenshot_area`, region shortcut |
| Wait before taking it | `--delay` | `screenshot_delay` |
| Shortcuts that work in games | `--shortcuts` | Registered while the app runs |
| Screenshot shortcut | `--screenshot-shortcut` | `screenshot_shortcut` |
| Region shortcut | `--region-shortcut` | `region_shortcut` |
| Copy a region without saving it | `--clipboard-only`, `--region-copy-shortcut` | `region_copy_shortcut` |
| Pick regions on the live screen | `--live-region` | `live_region` |
| Controller shortcut | `--controller-shortcut` | `controller_shortcut` |
| Screenshot folder | `--screenshot-dir` | `screenshot_dir` |
| A folder per game | `--no-game-folders` | `screenshot_game_folders` |
| A folder per month | `--month-folders` | `screenshot_month_folders` |
| Keep screenshots' JPEG XR originals, in an "originals" subfolder (otherwise moved to the Recycle Bin once converted) | `--keep-originals` | `keep_originals` |
| Screenshot output | `--screenshot-output` | `screenshot_output` |
| Screenshot HDR format | `--screenshot-format` | `screenshot_output`, its `HdrFormat` |
| Screenshot SDR format | `--screenshot-sdr-format` | `screenshot_output`, its `SdrFormat` |
| Afterwards: copy, open the folder, nothing | `--copy`, `--copy-small`, `--reveal` | `after_shot` |
| Shutter sound | `--shutter-sound` | `shutter_sound` |
| Own sound file | `--shutter-sound-file` | `shutter_sound_file` |
| HDR off warning | Printed | Toast or notification |
| HDR off: saved as SDR (`_sdr`, no `_hdr`) | Same core capture | Same core capture |

## Only on one side

These exist on one side only, because they belong to a window or to a
terminal.

| Feature | Command line | Desktop app | Why |
| --- | --- | --- | --- |
| Messages for scripts | `--quiet`, `--json` | None | The window shows results itself |
| Help and version | `--help`, `--version` | Version in the title bar | |
| Shell completions and man page | `--generate` | None | Only shells use them |
| Light or dark theme | None | `theme` | No window on the command line |
| Check for updates | None | `update_check`, `last_update_check` | Package managers update the CLI |
| Window place and size | None | `window` | No window on the command line |
| Screenshots gallery | None | `view` | The screenshot folder holds the files |
| Tips and welcome card | None | `hidden_tips` | No window on the command line |
| First-run setup (what Copy gives, which folder to watch) | None: `--copy`, `--copy-file` and `--watch` set the same | `setup` | No window on the command line |
| Keep running in the tray | `--watch`, `--shortcuts` keep running | `tray`, `tray_note_shown` | |
| Start with Windows | None | `start_with_windows` | Start the CLI from Task Scheduler instead |
| Notifications in the background | None | `notify` | The CLI prints instead |
| Drag out, previews, undo, row selection | None | Window only | No window on the command line |
| Default app and right-click Convert | None | Settings, General | Opening files is the app's job |
