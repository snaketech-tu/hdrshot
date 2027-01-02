//! Converting images that come one at a time, screenshots and new files
//! in the watch folder, and the screenshot options.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use hdrshot_core::{ConvertOptions, Outputs};
use hdrshot_platform::capture;

use crate::report::{self, Report};
use crate::{Args, CaptureArea, clipboard};

/// What to say when a screenshot was taken while Windows had HDR off.
const HDR_OFF: &str = "HDR is off on this screen, so the screenshot is saved as SDR. Turn on HDR \
                       in Windows display settings for an HDR screenshot.";

/// The same for a region that was only copied.
const HDR_OFF_COPY: &str = "HDR is off on this screen, so the copy is SDR. Turn on HDR in Windows \
                            display settings for an HDR one.";

/// Where screenshots go and what they are converted to.
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent options, each named as on the command line"
)]
pub struct Shots {
    /// The screenshot folder; `None` off Windows.
    dir: Option<PathBuf>,
    /// The screenshot folder, looked up once.
    folder: Option<capture::Folder>,
    game_folders: bool,
    month_folders: bool,
    keep_originals: bool,
    delay: Duration,
    live_region: bool,
    /// The options for converting screenshots: those for other images,
    /// with the screenshot output, if one is given.
    pub convert: ConvertOptions,
}

impl Shots {
    pub fn new(args: &Args, options: &ConvertOptions) -> Self {
        let output = args.output(
            args.screenshot_output.unwrap_or_else(|| args.kind()),
            args.screenshot_format.unwrap_or(args.format),
            args.screenshot_sdr_format.unwrap_or(args.sdr_format),
        );
        // Screenshots in an originals folder write their images above it,
        // also those kept there by an earlier run.
        let convert = ConvertOptions {
            output,
            originals_folder: true,
            ..options.clone()
        };
        let dir = args.screenshot_dir.clone().or_else(capture::default_folder);
        Self {
            folder: dir.as_deref().map(capture::Folder::new),
            dir,
            game_folders: !args.no_game_folders,
            month_folders: args.month_folders,
            keep_originals: args.keep_originals,
            delay: Duration::from_secs_f64(args.delay),
            live_region: args.live_region,
            convert,
        }
    }

    /// Why the screenshot options can't work, if they can't.
    pub fn check(&self, args: &Args) -> Result<(), String> {
        if !(args.capture || args.shortcuts) {
            return Ok(());
        }
        let option = if args.capture {
            "--capture"
        } else {
            "--shortcuts"
        };
        if !capture::SUPPORTED {
            return Err(format!("{option}: {}", capture::NOT_SUPPORTED));
        }
        if args.clipboard_only && args.area != CaptureArea::Region {
            return Err("--clipboard-only only works with --area region".to_owned());
        }
        if args.live_region && args.area != CaptureArea::Region && !args.shortcuts {
            return Err("--live-region only works with --area region or --shortcuts".to_owned());
        }
        if self.dir.is_none() && (args.shortcuts || !args.clipboard_only) {
            return Err(format!(
                "{option}: no Pictures folder found; choose one with --screenshot-dir"
            ));
        }
        if args.shortcuts {
            if args.area == CaptureArea::Region {
                return Err(
                    "--area region: the screenshot shortcut takes a window, the screen \
                     or all screens; --region-shortcut takes a region"
                        .to_owned(),
                );
            }
            let keys = [
                ("--screenshot-shortcut", args.screenshot_shortcut),
                ("--region-shortcut", args.region_shortcut),
                ("--region-copy-shortcut", args.region_copy_shortcut),
            ];
            if keys.iter().all(|(_, keys)| keys.is_off()) && args.controller_shortcut.is_off() {
                return Err("--shortcuts: all shortcuts are off".to_owned());
            }
            for (i, (option, shortcut)) in keys.iter().enumerate() {
                let same = keys[..i].iter().find(|(_, s)| s == shortcut && !s.is_off());
                if let Some((other, _)) = same {
                    return Err(format!("{option}: same as {other}; choose another"));
                }
            }
        }
        Ok(())
    }

    /// Whether `path` is a screenshot hdrshot took, which gets the
    /// screenshot output and is never moved to the Recycle Bin.
    pub fn contains(&self, path: &Path) -> bool {
        (self.folder.as_ref()).is_some_and(|f| f.holds_screenshot(path))
    }

    /// The options to convert `input` with.
    pub fn options_for<'a>(
        &'a self,
        input: &Path,
        options: &'a ConvertOptions,
    ) -> &'a ConvertOptions {
        if self.contains(input) {
            &self.convert
        } else {
            options
        }
    }

    /// Where and how a screenshot of `area` is saved.
    fn capture(&self, area: capture::Area) -> capture::Options {
        capture::Options {
            folder: self.dir.clone().unwrap_or_default(),
            area,
            game_folders: self.game_folders,
            month_folders: self.month_folders,
            keep_originals: self.keep_originals,
            delay: self.delay,
            live_region: self.live_region,
            clipboard_only: false,
        }
    }

    /// How a region that is only copied is taken.
    fn capture_copy(&self) -> capture::Options {
        capture::Options {
            clipboard_only: true,
            ..self.capture(capture::Area::Region)
        }
    }
}

/// What a run converts with, for images that come one at a time.
pub struct Run<'a> {
    pub args: &'a Args,
    pub options: &'a ConvertOptions,
    pub shots: &'a Shots,
    /// Screenshots this run took, whose JPEG XR files go to the Recycle
    /// Bin once converted, and screenshots it converted.
    captures: RefCell<Captures>,
}

/// Something that came while running: a new image in the watch folder or
/// a screenshot a shortcut took.
enum Event {
    File(PathBuf),
    Shot(capture::Taken),
}

/// The image `outputs` show best: the HDR one if made.
pub fn best_output(outputs: &Outputs) -> Option<PathBuf> {
    outputs.hdr.clone().or_else(|| outputs.sdr.clone())
}

impl<'a> Run<'a> {
    pub fn new(args: &'a Args, options: &'a ConvertOptions, shots: &'a Shots) -> Self {
        Self {
            args,
            options,
            shots,
            captures: RefCell::default(),
        }
    }

    /// Says that `shot` was saved, and warns when it is SDR.
    fn saved(&self, shot: &capture::Shot) {
        if self.args.json {
            report::json_line(&serde_json::json!({
                "screenshot": shot.path,
                "game": shot.game,
                "hdr": shot.hdr,
            }));
        } else if !self.args.quiet {
            println!("Saved screenshot {}", shot.path.display());
            if !shot.hdr {
                eprintln!("{HDR_OFF}");
            }
        }
    }

    /// Copies the image of `input` as the copy options ask; whether it
    /// worked.
    fn copy(&self, input: &Path, outputs: &Outputs, options: &ConvertOptions) -> bool {
        let copied = match clipboard::pick(input, outputs, options) {
            Some(saved) if self.args.copy_file => clipboard::copy_saved(saved.path()),
            Some(picked) => clipboard::copy(input, &picked, options, self.args.copy_small),
            None => Err("nothing to copy".into()),
        };
        match copied {
            Ok(message) => {
                if self.args.chatty() {
                    eprintln!("{message}");
                }
                true
            }
            Err(e) => {
                let flag = if self.args.copy_file {
                    "--copy-file"
                } else {
                    "--copy"
                };
                eprintln!("{flag}: {e}");
                false
            }
        }
    }

    /// Copies `shot`, taken only for copying; whether it worked.
    fn copy_only(&self, shot: &capture::Shot) -> bool {
        match clipboard::copy_only(shot, &self.shots.convert, self.args) {
            Ok((copy, message)) => {
                if self.args.json {
                    report::json_line(&serde_json::json!({
                        "copied": copy.file,
                        "game": shot.game,
                        "hdr": copy.hdr,
                        "width": copy.width,
                        "height": copy.height,
                    }));
                } else if self.args.chatty() {
                    eprintln!("{message}");
                }
                if !shot.hdr && !self.args.json && !self.args.quiet {
                    eprintln!("{HDR_OFF_COPY}");
                }
                true
            }
            Err(e) => {
                eprintln!("Region not copied: {e}");
                false
            }
        }
    }

    /// Copies the last of `converted` that has an image to copy; whether
    /// it worked.
    pub fn copy_last(&self, converted: &[(&PathBuf, &Option<Outputs>)]) -> bool {
        let last = converted.iter().rev().find_map(|(input, outputs)| {
            let options = self.shots.options_for(input, self.options);
            let outputs = outputs.as_ref()?;
            clipboard::pick(input, outputs, options).map(|_| (input, outputs, options))
        });
        if let Some((input, outputs, options)) = last {
            self.copy(input, outputs, options)
        } else {
            let flag = if self.args.copy_file {
                "--copy-file"
            } else {
                "--copy"
            };
            eprintln!("{flag}: nothing to copy");
            false
        }
    }

    /// Converts `input`, then copies, shows and moves it to the Recycle Bin
    /// as asked. Returns whether all went well.
    fn handle(&self, input: &Path) -> bool {
        let options = self.shots.options_for(input, self.options);
        let result = hdrshot_core::convert_file(input, options).map_err(|e| e.to_string());
        let outputs = result.as_ref().ok().cloned();
        Report::new(self.args, 1).file(input, result);
        let Some(outputs) = outputs else {
            self.captures.borrow_mut().failed(input);
            return false;
        };
        let mut ok = true;
        if self.args.copies() && clipboard::pick(input, &outputs, options).is_some() {
            ok &= self.copy(input, &outputs, options);
        }
        if self.args.reveal
            && let Some(output) = best_output(&outputs)
        {
            show_in_folder(&output);
        }
        if !outputs.complete() {
            self.captures.borrow_mut().failed(input);
            return ok;
        }
        // The JPEG XR of a screenshot just taken goes once converted,
        // unless kept; other originals with --trash-originals, except
        // screenshots converted again.
        let taken = self.captures.borrow_mut().converted(input, Instant::now());
        let goes = if taken {
            !self.shots.keep_originals
        } else {
            self.args.trash_originals && !self.shots.contains(input)
        };
        if goes {
            ok &= trash_original(input);
        }
        ok
    }

    /// `--capture`: takes a screenshot and converts it; whether all went
    /// well.
    pub fn capture_now(&self) -> bool {
        let taken = match self.args.area {
            CaptureArea::Region => {
                let options = if self.args.clipboard_only {
                    self.shots.capture_copy()
                } else {
                    self.shots.capture(capture::Area::Region)
                };
                capture::region::take(&options).unwrap_or_else(|| Err("cancelled".to_owned()))
            }
            area @ (CaptureArea::Window | CaptureArea::Screen | CaptureArea::All) => capture::take(
                capture::Target::Foreground,
                &self.shots.capture(area.shot()),
            ),
        };
        match taken {
            Ok(shot) if shot.clipboard_only => self.copy_only(&shot),
            Ok(shot) => {
                self.saved(&shot);
                self.captures.borrow_mut().taken(&shot.path, Instant::now());
                self.handle(&shot.path)
            }
            Err(e) => {
                eprintln!("--capture: {e}");
                false
            }
        }
    }

    /// `--watch` and `--shortcuts`: converts each new image saved in the
    /// watch folder and each screenshot taken, one at a time, until Ctrl+C.
    pub fn keep_running(&self) -> ExitCode {
        let (tx, rx) = std::sync::mpsc::channel();
        let _listening = match self.listen(&tx) {
            Ok(listening) => listening,
            Err(e) => {
                eprintln!("{e}");
                return ExitCode::FAILURE;
            }
        };
        drop(tx);
        if self.args.chatty() {
            self.print_listening();
        }
        // Looked up once: `--watch .` holds screenshots too.
        let watched = self.args.watch.as_deref().map(capture::Folder::new);
        for event in rx {
            match event {
                Event::File(input) => {
                    self.handle(&input);
                }
                Event::Shot(Ok(shot)) if shot.clipboard_only => {
                    self.copy_only(&shot);
                }
                Event::Shot(Ok(shot)) => {
                    self.saved(&shot);
                    // The watch folder may have reported and converted it
                    // already: its original goes now.
                    let converted = self.captures.borrow_mut().taken(&shot.path, Instant::now());
                    if converted && !self.shots.keep_originals {
                        trash_original(&shot.path);
                    }
                    // The watch folder reports it too, as it includes
                    // subfolders, such as a game's.
                    if !watched.as_ref().is_some_and(|dir| dir.holds(&shot.path)) {
                        self.handle(&shot.path);
                    }
                }
                Event::Shot(Err(e)) => eprintln!("Screenshot not taken: {e}"),
            }
        }
        ExitCode::SUCCESS
    }

    /// Starts the watch folder and the shortcuts asked for, sending what
    /// they find to `tx`. The error names the option that failed.
    fn listen(&self, tx: &Sender<Event>) -> Result<Listening, String> {
        let watching = match &self.args.watch {
            Some(dir) => {
                let tx = tx.clone();
                let watching = hdrshot_platform::watch::watch_folder(dir, move |path| {
                    let _ = tx.send(Event::File(path));
                });
                Some(watching.map_err(|e| format!("--watch: {}: {e}", dir.display()))?)
            }
            None => None,
        };
        if !self.args.shortcuts {
            return Ok(Listening {
                _watching: watching,
                _hotkeys: Vec::new(),
                _controller: None,
            });
        }
        let area = self.args.area.shot();
        let controller = self.listen_to_controller(area, tx)?;
        let keys = [
            (
                "--screenshot-shortcut",
                self.args.screenshot_shortcut,
                capture::HotkeyKind::Screenshot,
                self.shots.capture(area),
            ),
            (
                "--region-shortcut",
                self.args.region_shortcut,
                capture::HotkeyKind::Region,
                self.shots.capture(capture::Area::Region),
            ),
            (
                "--region-copy-shortcut",
                self.args.region_copy_shortcut,
                capture::HotkeyKind::RegionCopy,
                self.shots.capture_copy(),
            ),
        ];
        let mut hotkeys = Vec::new();
        for (option, keys, kind, options) in keys {
            if keys.is_off() {
                continue;
            }
            let tx = tx.clone();
            let press = move || {
                let taken = match kind {
                    // Not over the region overlay, which it would capture.
                    capture::HotkeyKind::Screenshot if capture::region::showing() => None,
                    capture::HotkeyKind::Screenshot => {
                        Some(capture::take(capture::Target::Foreground, &options))
                    }
                    // Nothing when the user cancelled.
                    capture::HotkeyKind::Region | capture::HotkeyKind::RegionCopy => {
                        capture::region::take(&options)
                    }
                };
                if let Some(taken) = taken {
                    let _ = tx.send(Event::Shot(taken));
                }
            };
            let hotkey = capture::Hotkey::register(keys, kind, press)
                .map_err(|e| format!("{option}: {e}"))?;
            hotkeys.push(hotkey);
        }
        Ok(Listening {
            _watching: watching,
            _hotkeys: hotkeys,
            _controller: controller,
        })
    }

    /// Starts the controller shortcut, unless it is off.
    fn listen_to_controller(
        &self,
        area: capture::Area,
        tx: &Sender<Event>,
    ) -> Result<Option<capture::controller::Listener>, String> {
        let buttons = self.args.controller_shortcut;
        if buttons.is_off() {
            return Ok(None);
        }
        let tx = tx.clone();
        let options = self.shots.capture(area);
        let press = move || {
            // It would capture the region overlay, dimmed.
            if !capture::region::showing() {
                let taken = capture::take(capture::Target::Foreground, &options);
                let _ = tx.send(Event::Shot(taken));
            }
        };
        capture::controller::Listener::start(buttons, press)
            .map(Some)
            .map_err(|e| format!("--controller-shortcut: {e}"))
    }

    /// Says what hdrshot listens for and how to stop it.
    fn print_listening(&self) {
        if let Some(dir) = &self.args.watch {
            eprintln!("Watching {} for new images.", dir.display());
        }
        if self.args.shortcuts {
            let mut presses = Vec::new();
            for (keys, what) in [
                (self.args.screenshot_shortcut, "for a screenshot"),
                (self.args.region_shortcut, "for a region"),
                (self.args.region_copy_shortcut, "to copy a region"),
            ] {
                if !keys.is_off() {
                    presses.push(format!("{keys} {what}"));
                }
            }
            let buttons = self.args.controller_shortcut;
            if !buttons.is_off() {
                presses.push(format!("{buttons} on a controller for a screenshot"));
            }
            eprintln!("Press {}.", presses.join(", "));
        }
        eprintln!("Press Ctrl+C to stop.");
    }
}

/// What `--watch` and `--shortcuts` listen with; dropping it stops them.
struct Listening {
    _watching: Option<hdrshot_platform::watch::FolderWatch>,
    _hotkeys: Vec<capture::Hotkey>,
    _controller: Option<capture::controller::Listener>,
}

/// Moves `input` to the Recycle Bin, or says why it couldn't; whether it
/// went.
pub fn trash_original(input: &Path) -> bool {
    // On a thread of its own: taking a screenshot sets this one up for COM in
    // a way the Recycle Bin can't be used from.
    let deleted = std::thread::scope(|scope| {
        let delete = scope.spawn(|| trash::delete(input).map_err(|e| e.to_string()));
        delete
            .join()
            .unwrap_or_else(|_| Err("it failed".to_owned()))
    });
    match deleted {
        Ok(()) => true,
        Err(e) => {
            eprintln!(
                "{}: could not move to the Recycle Bin: {e}",
                input.display()
            );
            false
        }
    }
}

/// Screenshots a run took and files it converted, by their exact
/// [`hdrshot_core::lexical`] path: another spelling isn't sure to be the same
/// file, and its original stays. A watch folder that holds screenshots may
/// report one before the screenshot's own event comes, or after: whichever
/// comes second says it goes.
#[derive(Default)]
struct Captures {
    /// Taken and not converted yet, and when, while there.
    taken: std::collections::HashMap<PathBuf, Instant>,
    /// Files converted, not known to be taken by this run yet, and when.
    converted: std::collections::HashMap<PathBuf, Instant>,
}

impl Captures {
    /// How long a screenshot's own event may still come after the watch
    /// folder's: the events before it in line are converted first.
    /// Converted files are kept that long only, so a long `--watch` holds
    /// few, and a later screenshot of the same name isn't taken for one.
    const RACE: Duration = Duration::from_mins(5);

    /// This run took the screenshot at `path`; whether it was converted
    /// already, so its original goes now.
    fn taken(&mut self, path: &Path, now: Instant) -> bool {
        self.forget(now);
        let path = hdrshot_core::lexical(path);
        self.converted.remove(&path).is_some() || {
            self.taken.insert(path, now);
            false
        }
    }

    /// The file at `path` was converted; whether this run took it as a
    /// screenshot, so its original goes now.
    fn converted(&mut self, path: &Path, now: Instant) -> bool {
        self.forget(now);
        let path = hdrshot_core::lexical(path);
        self.taken.remove(&path).is_some() || {
            self.converted.insert(path, now);
            false
        }
    }

    /// The file at `path` wasn't converted: if this run took it, its
    /// original stays.
    fn failed(&mut self, path: &Path) {
        self.taken.remove(&hdrshot_core::lexical(path));
    }

    /// Forgets files converted long ago, and screenshots taken a while ago
    /// that were deleted before the watch folder converted them.
    fn forget(&mut self, now: Instant) {
        let recent = |at: &Instant| now.saturating_duration_since(*at) < Self::RACE;
        self.converted.retain(|_, at| recent(at));
        self.taken.retain(|path, at| recent(at) || path.exists());
    }
}

/// Shows `file` selected in its folder, in Explorer, Finder or the file
/// manager.
pub fn show_in_folder(file: &Path) {
    use std::process::Command;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Explorer reads its own command line, so the path is quoted by hand.
        let _ = Command::new("explorer")
            .raw_arg(format!("/select,\"{}\"", file.display()))
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("open").arg("-R").arg(file).spawn();
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    if let Some(dir) = file.parent() {
        let _ = Command::new("xdg-open").arg(dir).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_screenshot_goes_whichever_event_comes_first() {
        let dir = std::env::temp_dir().join(format!("hdrshot-captures-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let shot = dir.join("Game 2026-11-29 10-00-00.jxr");
        std::fs::write(&shot, b"").unwrap();
        let now = Instant::now();
        // The screenshot's event, then the watch folder's, however late.
        let mut captures = Captures::default();
        assert!(!captures.taken(&shot, now));
        assert!(captures.converted(&shot, now + Captures::RACE * 20));
        // The watch folder's first.
        let mut captures = Captures::default();
        assert!(!captures.converted(&shot, now));
        assert!(captures.taken(&shot, now));
        // Each only once: converted again, it stays.
        assert!(!captures.converted(&shot, now));
        // Not sure it's the same file: it stays.
        let mut captures = Captures::default();
        assert!(!captures.taken(&shot, now));
        assert!(!captures.converted(&dir.join("other.jxr"), now));
        // Spelled with a `..`, it is the same text once read.
        let spelled = dir
            .join("Game")
            .join("..")
            .join("Game 2026-11-29 10-00-00.jxr");
        assert!(captures.converted(&spelled, now));
        // A screenshot this run didn't take stays.
        let mut captures = Captures::default();
        assert!(!captures.converted(&shot, now));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_long_watch_forgets_files_converted_and_screenshots_gone() {
        let start = Instant::now();
        let mut captures = Captures::default();
        for i in 0..1000 {
            assert!(!captures.converted(Path::new(&format!("watched/{i}.jxr")), start));
        }
        let later = start + Captures::RACE;
        // A screenshot saved later under a name converted long ago is new:
        // it waits for its own conversion.
        let shot = Path::new("watched/0.jxr");
        assert!(!captures.taken(shot, later));
        assert!(
            captures.converted.is_empty(),
            "{}",
            captures.converted.len()
        );
        // Deleted before the watch folder converted it: forgotten after a
        // while, without looking before.
        assert!(!captures.converted(Path::new("watched/x.jxr"), later));
        assert_eq!(captures.taken.len(), 1);
        let after_a_while = later + Captures::RACE;
        assert!(!captures.converted(Path::new("watched/y.jxr"), after_a_while));
        assert!(captures.taken.is_empty(), "{:?}", captures.taken);
        // Not converted: its original stays when the watch folder converts
        // it later.
        let dir = std::env::temp_dir().join(format!("hdrshot-failed-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let failed = dir.join("failed.jxr");
        std::fs::write(&failed, b"").unwrap();
        assert!(!captures.taken(&failed, later));
        captures.failed(&failed);
        assert!(!captures.converted(&failed, later));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
