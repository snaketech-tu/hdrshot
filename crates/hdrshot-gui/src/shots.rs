//! The app's side of HDR screenshots: the shortcut, the tray menu item and
//! the camera button take them (see `screenshot`), and each one saved is
//! converted right away like a new file in the watch folder. A second
//! shortcut and a tray menu item take a region instead (see `region`).
//! Ctrl+V without copied files adds the screenshot just taken instead.

use std::time::Duration;

use hdrshot_core::share;
use hdrshot_platform::capture;
#[cfg(windows)]
use hdrshot_platform::capture::HotkeyKind;
use screenshot::{Area, Shortcut, Taken, Target};

use super::{
    AfterShot, App, BLACK_IMAGE, Copied, CopyKind, OutputFor, Outputs, OverLimit, Page, Path,
    PathBuf, Receiver, RichText, Sender, channel, gallery, icons, output_kind, output_rows, region,
    reveal, screenshot, settings_grid, sound, theme, watching, window,
};

/// How recent a screenshot Ctrl+V adds when no files were copied.
const RECENT_CAPTURE: Duration = Duration::from_mins(5);

/// What to say when a screenshot was taken while Windows had HDR off.
const HDR_OFF: &str = "HDR is off on this screen, so the screenshot is saved as SDR. Turn on HDR \
                       in Windows display settings for an HDR screenshot.";

/// How long the toast saying a screenshot was saved stays up.
const SAVED_TOAST_SECONDS: f64 = 2.5;

/// How long the toast naming the files made from a screenshot stays up,
/// long enough to read the names.
const FILES_TOAST_SECONDS: f64 = 5.0;

/// How long a toast explaining what Ctrl+V did stays up.
const PASTE_TOAST_SECONDS: f64 = 7.0;

/// The screenshot state the app keeps.
pub(crate) struct Shots {
    /// The keyboard shortcuts, in the order of [`KEY_LABELS`].
    #[cfg(windows)]
    hotkeys: [Option<screenshot::Hotkey>; 3],
    /// The keys last registered or tried, `None` before the first try.
    #[cfg(windows)]
    registered: Option<[Shortcut; 3]>,
    /// Why each shortcut couldn't be registered.
    errors: [Option<String>; 3],
    /// Learning new keys for one of them, on the Settings page.
    keys: Option<(usize, screenshot::Recording<Result<Shortcut, String>>)>,
    /// Why the keys last pressed for each can't be used.
    key_notes: [Option<String>; 3],
    /// What to say about regions that were only copied, from the threads
    /// that copy them.
    copies: (Sender<Note>, Receiver<Note>),
    /// The user's sound file last loaded or tried.
    loaded_sound: Option<PathBuf>,
    /// Why it can't be used.
    sound_error: Option<String>,
    /// The controller shortcut's listener, for the buttons last started.
    #[cfg_attr(not(windows), allow(dead_code, reason = "only used on Windows"))]
    controller: Option<screenshot::Controller>,
    #[cfg_attr(not(windows), allow(dead_code, reason = "only used on Windows"))]
    controller_started: Option<screenshot::Buttons>,
    /// Learning new buttons for it, on the Settings page.
    recording: Option<screenshot::Recording<screenshot::Buttons>>,
    /// What recording last said, such as that no buttons were pressed.
    record_note: Option<String>,
    /// Where and how the shortcut saves, shared with its thread.
    #[cfg_attr(not(windows), allow(dead_code, reason = "only used on Windows"))]
    options: std::sync::Arc<std::sync::Mutex<screenshot::Options>>,
    pub(crate) taken: (Sender<Taken>, Receiver<Taken>),
    /// Whether the window was minimized for a screenshot and comes back
    /// once it's taken.
    restore: bool,
    /// What to call each screenshot waiting to be converted, such as
    /// "Saved a screenshot of Elden Ring", for the note naming its files.
    titles: std::collections::HashMap<PathBuf, String>,
    /// The JPEG XR files of screenshots taken since hdrshot started that
    /// no batch has converted yet: the only originals it deletes.
    /// By their [`lexical`] path: another spelling isn't sure to be the
    /// same file, and its original stays.
    captured: std::collections::HashSet<PathBuf>,
    /// The screenshot taken last since hdrshot started, for Ctrl+V.
    last: Option<LastShot>,
    /// The screenshot folder, as chosen and looked up once.
    folder: std::cell::RefCell<Option<(PathBuf, Folder)>>,
    /// For Ctrl+V after a restart: the newest image made of a screenshot,
    /// by the time in its name, when that second starts.
    newest_made: Option<Made>,
    /// The folder `newest_made` is of, and the scan finding it.
    newest_scan: (Option<PathBuf>, Option<Receiver<Option<Made>>>),
}

/// An image made of a screenshot, and when the second its name holds
/// starts.
type Made = (std::time::SystemTime, PathBuf);

/// Keeps in `newest` the newer of it and `found`, by time.
fn newer(newest: &mut Option<Made>, found: Made) {
    if newest.as_ref().is_none_or(|(time, _)| found.0 > *time) {
        *newest = Some(found);
    }
}

/// The screenshot hdrshot took last since it started.
struct LastShot {
    /// When its JPEG XR was saved, as a copy kept in an originals folder
    /// says too.
    saved: std::time::SystemTime,
    /// Its JPEG XR, by its [`lexical`] path.
    jxr: PathBuf,
    /// The image made of it, once converted.
    made: Option<PathBuf>,
}

impl LastShot {
    /// The file at `path` was converted to `made`; if it is this one, it
    /// is converted.
    fn converted(&mut self, path: &Path, made: &Path) {
        if self.jxr == lexical(path) {
            self.made = Some(made.to_path_buf());
        }
    }

    /// When it was saved and the image made of it, once converted, while
    /// that is there.
    fn converted_to(&self) -> Option<(watching::Taken, PathBuf)> {
        let made = self.made.clone().filter(|made| made.exists())?;
        Some((watching::Taken::At(self.saved), made))
    }
}

impl Default for Shots {
    fn default() -> Self {
        Self {
            #[cfg(windows)]
            hotkeys: Default::default(),
            #[cfg(windows)]
            registered: None,
            errors: Default::default(),
            keys: None,
            key_notes: Default::default(),
            copies: channel(),
            loaded_sound: None,
            sound_error: None,
            controller: None,
            controller_started: None,
            recording: None,
            record_note: None,
            options: Default::default(),
            taken: channel(),
            restore: false,
            titles: Default::default(),
            captured: Default::default(),
            last: None,
            folder: Default::default(),
            newest_made: None,
            newest_scan: (None, None),
        }
    }
}

/// The keyboard shortcuts as the Settings page calls them.
const KEY_LABELS: [&str; 3] = ["Shortcut", "Region shortcut", "Copy region"];
/// Why the shortcut at `index` of `keys` can't be used next to those
/// before it, which keep their keys.
#[cfg(any(windows, test))]
fn conflict(keys: &[Shortcut; 3], index: usize) -> Option<String> {
    let key = keys[index];
    if key.is_off() {
        return None;
    }
    let other = keys[..index].iter().position(|k| *k == key)?;
    Some(format!(
        "{key} is already used by {}. Choose different keys.",
        KEY_LABELS[other]
    ))
}

impl App {
    fn shortcuts_mut(&mut self) -> [&mut Shortcut; 3] {
        let s = &mut self.settings;
        [
            &mut s.screenshot_shortcut,
            &mut s.region_shortcut,
            &mut s.region_copy_shortcut,
        ]
    }

    fn sync_sound(&mut self) {
        let path = &self.settings.shutter_sound_file;
        if &self.shots.loaded_sound != path {
            self.shots.sound_error = sound::set_file(path.as_deref())
                .err()
                .map(|e| format!("{e}. Using the built-in click."));
            self.shots.loaded_sound.clone_from(path);
        }
    }

    /// Where screenshots are saved.
    pub(crate) fn screenshot_dir(&self) -> Option<PathBuf> {
        self.settings
            .screenshot_dir
            .clone()
            .or_else(screenshot::default_folder)
    }

    /// Whether `path` is a screenshot hdrshot took, which is converted with
    /// the screenshot output. The folder is looked up once for each folder
    /// chosen, the path not at all, so it suits each frame and each file of
    /// a batch, and the settings and the batch agree.
    pub(crate) fn is_screenshot(&self, path: &Path) -> bool {
        let dir = self.screenshot_dir();
        let stale = self.shots.folder.borrow().as_ref().map(|(d, _)| d) != dir.as_ref();
        if stale {
            *self.shots.folder.borrow_mut() = dir.map(|d| {
                let folder = Folder::new(&d);
                (d, folder)
            });
        }
        let folder = self.shots.folder.borrow();
        folder
            .as_ref()
            .is_some_and(|(_, f)| f.holds_screenshot(path))
    }

    /// Notes that the file at `path` was converted to `made`: if it is the
    /// screenshot taken last, or the newest, Ctrl+V says so.
    pub(crate) fn shot_converted(&mut self, path: &Path, made: &Path) {
        if let Some(last) = &mut self.shots.last {
            last.converted(path, made);
        }
        if self.is_screenshot(path)
            && let Some(start) = gallery::taken_from_name(made)
        {
            newer(&mut self.shots.newest_made, (start, made.to_path_buf()));
        }
    }

    /// Finds the newest image made of a screenshot in the background, when
    /// hdrshot starts and when the screenshot folder changes.
    pub(crate) fn sync_newest_made(&mut self) {
        let dir = self.screenshot_dir();
        if let Some(scan) = &self.shots.newest_scan.1
            && let Ok(found) = scan.try_recv()
        {
            self.shots.newest_scan.1 = None;
            if let Some(found) = found {
                newer(&mut self.shots.newest_made, found);
            }
        }
        if self.shots.newest_scan.0 == dir {
            return;
        }
        self.shots.newest_made = None;
        self.shots.newest_scan = (dir.clone(), None);
        let Some(dir) = dir else { return };
        let options = self.shot_options();
        let (sender, receiver) = channel();
        self.shots.newest_scan.1 = Some(receiver);
        std::thread::spawn(move || {
            let _ = sender.send(gallery::newest_made_in(&dir, &options));
        });
    }

    /// The screenshots taken since hdrshot started that no batch has had
    /// yet.
    pub(crate) fn captured_shots(&mut self) -> &mut std::collections::HashSet<PathBuf> {
        &mut self.shots.captured
    }

    /// An empty folder allows clipboard-only shots. Core checks it before saving.
    pub(crate) fn screenshot_options(&self) -> screenshot::Options {
        screenshot::Options {
            folder: self.screenshot_dir().unwrap_or_default(),
            area: self.settings.screenshot_area,
            game_folders: self.settings.screenshot_game_folders,
            month_folders: self.settings.screenshot_month_folders,
            keep_originals: self.settings.keep_originals,
            delay: Duration::try_from_secs_f64(self.settings.screenshot_delay.clamp(0.0, 60.0))
                .unwrap_or_default(),
            live_region: self.settings.live_region,
            clipboard_only: false,
        }
    }

    /// Registers the shortcut to match the settings and converts the
    /// screenshots taken.
    pub(crate) fn sync_screenshots(&mut self, ctx: &egui::Context) {
        if !screenshot::SUPPORTED {
            return;
        }
        if !self.settings_shown() {
            self.shots.keys = None;
            self.shots.recording = None;
        }
        self.receive_recording();
        self.sync_sound();
        #[cfg(windows)]
        self.sync_shortcuts(ctx);
        while let Ok(note) = self.shots.copies.1.try_recv() {
            self.screenshot_note(note, !self.in_tray() && ctx.input(|i| i.focused), ctx);
        }
        sound::set_shutter(self.settings.shutter_sound);
        let taken: Vec<_> = self.shots.taken.1.try_iter().collect();
        for outcome in taken {
            let outcome = match outcome {
                Ok(shot) if shot.clipboard_only => {
                    self.copy_region(shot, ctx.clone());
                    continue;
                }
                other => other,
            };
            // The window comes back after the camera button's screenshot.
            let restored = std::mem::take(&mut self.shots.restore);
            if restored {
                self.show_window(ctx);
            }
            if outcome.is_ok() {
                self.rescan_gallery(ctx);
            }
            let in_front = restored || (!self.in_tray() && ctx.input(|i| i.focused));
            match outcome {
                Ok(shot) => self.on_shot(shot, in_front, ctx),
                Err(e) => {
                    let note = Note {
                        title: "Screenshot not taken".to_owned(),
                        toast: e.clone(),
                        text: e,
                        warning: true,
                    };
                    self.screenshot_note(note, in_front, ctx);
                }
            }
        }
    }

    /// Registers the shortcuts and starts the controller listener to
    /// match the settings.
    #[cfg(windows)]
    fn sync_shortcuts(&mut self, ctx: &egui::Context) {
        let wanted = self.screenshot_options();
        if let Ok(mut options) = self.shots.options.lock()
            && *options != wanted
        {
            *options = wanted;
        }
        let keys = self.shortcuts_mut().map(|key| *key);
        if self.shots.registered != Some(keys) {
            let before = self.shots.registered.replace(keys);
            let errors = [0, 1, 2].map(|i| conflict(&keys, i));
            // Only those that changed, as one waiting to take a screenshot
            // takes that long to stop. All of them before registering any,
            // so that one can take the keys of another.
            for i in 0..3 {
                if before.is_none_or(|before| before[i] != keys[i]) || errors[i].is_some() {
                    self.shots.hotkeys[i] = None;
                }
            }
            self.shots.errors = errors;
            let kinds = [
                HotkeyKind::Screenshot,
                HotkeyKind::Region,
                HotkeyKind::RegionCopy,
            ];
            for (i, kind) in kinds.into_iter().enumerate() {
                if keys[i].is_off()
                    || self.shots.errors[i].is_some()
                    || self.shots.hotkeys[i].is_some()
                {
                    continue;
                }
                match screenshot::Hotkey::register(
                    keys[i],
                    kind,
                    self.shots.options.clone(),
                    self.shots.taken.0.clone(),
                    ctx.clone(),
                ) {
                    Ok(hotkey) => self.shots.hotkeys[i] = Some(hotkey),
                    Err(e) => self.shots.errors[i] = Some(e),
                }
            }
        }
        // Not while learning new buttons, which would take one.
        let buttons = if self.shots.recording.is_some() {
            screenshot::Buttons::OFF
        } else {
            self.settings.controller_shortcut
        };
        if self.shots.controller_started != Some(buttons) {
            self.shots.controller = None;
            self.shots.controller_started = Some(buttons);
            if !buttons.is_off() {
                self.shots.controller = screenshot::Controller::start(
                    buttons,
                    self.shots.options.clone(),
                    self.shots.taken.0.clone(),
                    ctx.clone(),
                )
                .ok();
            }
        }
    }

    /// Applies completed keyboard and controller recordings.
    fn receive_recording(&mut self) {
        if let Some((index, recording)) = &self.shots.keys
            && let Ok(result) = recording.done()
        {
            let index = *index;
            self.shots.keys = None;
            self.shots.key_notes[index] = match result {
                Some(Ok(key)) => {
                    *self.shortcuts_mut()[index] = key;
                    None
                }
                Some(Err(e)) => Some(e),
                // Cancelled, or nothing pressed: the keys stay as they were.
                None => None,
            };
        }
        let Some(recording) = &self.shots.recording else {
            return;
        };
        let Ok(done) = recording.done() else {
            return;
        };
        self.shots.recording = None;
        match done {
            Some(buttons) => {
                self.settings.controller_shortcut = buttons;
                self.shots.record_note = None;
            }
            None => {
                self.shots.record_note = Some(format!(
                    "No buttons came in time. Check that the controller is connected, \
                     then hold {} or {} buttons together and let go.",
                    screenshot::Buttons::MIN,
                    screenshot::Buttons::MAX
                ));
            }
        }
    }

    /// A screenshot was saved: notes it, says so unless the note waits
    /// for its conversion, and converts it.
    fn on_shot(&mut self, shot: screenshot::Shot, in_front: bool, ctx: &egui::Context) {
        let convert = !self.settings.save_folder_missing();
        let note = saved_note(
            &shot,
            self.settings.after_shot,
            self.settings.copy_kind,
            convert,
        );
        self.shots
            .titles
            .insert(shot.path.clone(), note.title.clone());
        let jxr = lexical(&shot.path);
        self.shots.captured.insert(jxr.clone());
        let saved = std::fs::metadata(&shot.path).and_then(|m| m.modified());
        self.shots.last = Some(LastShot {
            saved: saved.unwrap_or_else(|_| std::time::SystemTime::now()),
            jxr,
            made: None,
        });
        // Once converted, a note names the files made. In the
        // background, one notification then says it all; in
        // front, the toast says it's saved right away.
        let later = convert && !note.warning && !in_front && self.tray.get().is_some();
        if !later {
            self.screenshot_note(note, in_front, ctx);
        }
        // A watch folder that holds it reports it already: the
        // watch includes subfolders, such as a game's.
        let watched = self
            .watch
            .watching()
            .is_some_and(|w| w.folder.holds(&shot.path));
        if !watched {
            self.queue_shot(shot.path, ctx);
        }
    }

    /// Converts and copies a region that is not saved, on a thread of its
    /// own, which then says how it went.
    fn copy_region(&self, shot: screenshot::Shot, ctx: egui::Context) {
        let options = self.shot_options();
        let copy = share::CopyShot {
            hdr: options.output.hdr().is_some(),
            for_discord: self.settings.copy_kind == CopyKind::Discord,
            small: self.settings.over_limit == OverLimit::Smaller,
        };
        let clipboard = self.clipboard.clone();
        let tx = self.shots.copies.0.clone();
        std::thread::spawn(move || {
            let result = share::copy_shot(&shot.path, &options, copy)
                .map_err(|e| e.to_string())
                .and_then(|image| {
                    super::convert::set_file(&clipboard, image.file.clone())?;
                    Ok(image)
                });
            if tx.send(copy_note(result, shot.hdr)).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    /// Lets the user drag a box on the screen with the pointer, once the
    /// tray menu has closed, and saves that part, or only copies it.
    pub(crate) fn region_from_tray(&mut self, clipboard_only: bool, ctx: &egui::Context) {
        let mut options = self.screenshot_options();
        options.clipboard_only = clipboard_only;
        if let Err(e) = capture::check_folder(&options) {
            self.show_toast(e, ctx);
            return;
        }
        region::take_later(
            Duration::from_millis(300),
            options,
            self.shots.taken.0.clone(),
            ctx.clone(),
        );
    }

    /// Tells the user about a screenshot: with a toast when the window is
    /// in front, else with a notification from the tray icon. Without
    /// one, the toast waits in the window and its taskbar button flashes.
    fn screenshot_note(&mut self, note: Note, in_front: bool, ctx: &egui::Context) {
        match self.tray.get() {
            Some(tray) if !in_front => tray.notify(&note.title, &note.text),
            _ => {
                let seconds = if note.warning {
                    PASTE_TOAST_SECONDS
                } else if note.toast.contains('\n') {
                    FILES_TOAST_SECONDS
                } else {
                    SAVED_TOAST_SECONDS
                };
                self.show_toast_for(note.toast, seconds, note.warning, ctx);
                if !in_front && !self.in_tray() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                        egui::UserAttentionType::Informational,
                    ));
                }
            }
        }
    }

    /// Once screenshots are converted, names every file written for them
    /// (and the JPEG XR original kept), so nobody is surprised by the files
    /// in the folder; with `copied`, says what went on the clipboard too.
    pub(crate) fn screenshot_files_note(&mut self, copied: Option<String>, ctx: &egui::Context) {
        let results = std::mem::take(&mut self.batch.results);
        if results.is_empty() {
            return;
        }
        let title = match results.as_slice() {
            [(path, _)] => self.shots.titles.remove(path),
            _ => None,
        };
        for (path, _) in &results {
            self.shots.titles.remove(path);
        }
        let title = title.unwrap_or_else(|| match results.len() {
            1 => "Saved a screenshot".to_owned(),
            n => format!("Saved {n} screenshots"),
        });
        let (files, warning) = files_note(&results);
        let mut text = files;
        if let Some(copied) = copied {
            text = format!("{text}\n{copied}");
        }
        let in_front = !self.in_tray() && ctx.input(|i| i.focused);
        let note = Note {
            toast: format!("{title}\n{text}"),
            title,
            text,
            warning,
        };
        self.screenshot_note(note, in_front, ctx);
    }

    /// Drops the titles kept for screenshots whose batch went wrong, which
    /// the batch's own note reports.
    pub(crate) fn forget_screenshot_notes(&mut self) {
        for (path, _) in &self.batch.results {
            self.shots.titles.remove(path);
        }
    }

    /// After a screenshot batch in the background, says with a
    /// notification when its copy is too large for Discord, which the
    /// window offers to make smaller, unless the user had a choice for
    /// that remembered.
    pub(crate) fn shot_copied_note(&self, copied: &Copied, ctx: &egui::Context) {
        let background = self.in_tray() || !ctx.input(|i| i.focused);
        if let Some(tray) = self.tray.get()
            && self.batch.screenshots
            && background
            && copied.too_big.is_some()
            && self.settings.over_limit == OverLimit::Ask
        {
            tray.notify(
                "Screenshot copied, too large for Discord",
                &format!("{}. Open hdrshot to copy a smaller one.", copied.message),
            );
        }
    }

    /// Takes a screenshot of the screen with the pointer, once the tray
    /// menu has closed.
    pub(crate) fn screenshot_from_tray(&mut self, ctx: &egui::Context) {
        // It would capture the region overlay, dimmed.
        if region::showing() {
            return;
        }
        let _ = self.take_screenshot(Duration::from_millis(300), Target::Pointer, ctx);
    }

    /// Minimizes the window, takes a screenshot of what's behind it, then
    /// brings the window back.
    pub(crate) fn screenshot_from_window(&mut self, ctx: &egui::Context) {
        // Long enough for the minimize animation.
        if self.take_screenshot(Duration::from_millis(700), Target::Foreground, ctx) {
            self.shots.restore = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
    }

    /// Starts taking a screenshot; `false` if there's no folder for it.
    fn take_screenshot(&mut self, delay: Duration, target: Target, ctx: &egui::Context) -> bool {
        let options = self.screenshot_options();
        if options.folder.as_os_str().is_empty() {
            self.show_toast("Choose a folder for screenshots in Settings".into(), ctx);
            return false;
        }
        screenshot::take_later(
            delay,
            target,
            options,
            self.shots.taken.0.clone(),
            ctx.clone(),
        );
        true
    }

    /// The shortcut's name for messages, if one is on.
    pub(crate) fn shortcut_name(&self) -> Option<String> {
        let shortcut = self.settings.screenshot_shortcut;
        (screenshot::SUPPORTED && shortcut != Shortcut::OFF && self.shots.errors[0].is_none())
            .then(|| shortcut.to_string())
    }

    /// The camera button in the header: takes a screenshot of what's
    /// behind the window.
    pub(crate) fn camera_button(&mut self, ui: &mut egui::Ui) {
        if !screenshot::SUPPORTED {
            return;
        }
        let hint = match self.shortcut_name() {
            Some(keys) => format!(
                "Take an HDR screenshot of what's behind this window. In a game, press \
                 {keys} instead."
            ),
            None => "Take an HDR screenshot of what's behind this window".to_owned(),
        };
        if theme::capture_button(ui, icons::camera)
            .on_hover_text(hint)
            .clicked()
        {
            let ctx = ui.ctx().clone();
            self.screenshot_from_window(&ctx);
        }
    }

    /// Ctrl+V: adds copied files, or else the screenshot just taken, or
    /// says why there's nothing to add.
    pub(crate) fn paste_clipboard(&mut self, pasted: window::Pasted, ctx: &egui::Context) {
        // Pasting into a text field.
        if ctx.memory(|m| m.focused().is_some()) && !matches!(pasted, window::Pasted::Files(_)) {
            return;
        }
        let picture = match pasted {
            window::Pasted::Files(files) => {
                self.add_paths(files);
                self.page = Page::Main;
                return;
            }
            window::Pasted::Picture => true,
            window::Pasted::Nothing => false,
        };
        let own = self.screenshot_dir();
        let name = |path: &Path| {
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        };
        // hdrshot's own latest screenshot, if converted: the one it took
        // last, else, since it started, the newest image by its name.
        let converted = match &self.shots.last {
            Some(last) => last.converted_to(),
            None => (self.shots.newest_made.clone())
                .filter(|(_, image)| image.exists())
                .map(|(start, image)| (watching::Taken::InSecond(start), image)),
        };
        let text = match watching::recent_capture(own.as_deref(), converted, RECENT_CAPTURE) {
            Some(watching::Recent::Jxr(path)) => {
                let text = format!("Added your latest HDR screenshot, {}", name(&path));
                self.add_paths([path]);
                Some(text)
            }
            // A picture copied is likelier meant than a screenshot.
            Some(watching::Recent::Converted(path)) if !picture => Some(format!(
                "Your latest HDR screenshot is converted already: {}",
                name(&path)
            )),
            _ => None,
        };
        if let Some(text) = text {
            self.page = Page::Main;
            self.long_toast(text, ctx);
            return;
        }
        let take = match self.shortcut_name() {
            Some(keys) => format!("press {keys} or Win+Alt+PrtScn (Game Bar)"),
            None if cfg!(windows) => "press Win+Alt+PrtScn (Game Bar)".to_owned(),
            None => String::new(),
        };
        let text = if picture {
            format!(
                "The clipboard holds a picture, not a file. Windows makes pictures it \
                 copies SDR, so there's no HDR left in it. For an HDR screenshot, {take}, \
                 then press Ctrl+V here."
            )
        } else if cfg!(windows) {
            format!(
                "Nothing to paste. Copy images in Explorer, or for an HDR screenshot, \
                 {take}, then press Ctrl+V here."
            )
        } else if cfg!(target_os = "macos") {
            "Nothing to paste. Copy images in Finder first.".to_owned()
        } else {
            "Nothing to paste. Copy images in your file manager first.".to_owned()
        };
        self.long_toast(text, ctx);
    }

    fn long_toast(&mut self, text: String, ctx: &egui::Context) {
        self.show_toast_for(text, PASTE_TOAST_SECONDS, false, ctx);
    }

    /// The shortcut and the folder, on the Settings page.
    pub(crate) fn screenshot_ui(&mut self, ui: &mut egui::Ui) {
        ui.label(
            RichText::new(
                "Press the shortcut in a game to save an HDR screenshot of its window, or of \
                 the whole screen, as a JPEG XR file like Game Bar's. hdrshot then converts \
                 it with the output below. It works while hdrshot is open, or running in \
                 the tray (see Background).",
            )
            .weak(),
        );
        ui.add_space(6.0);
        settings_grid(ui, "screenshots", |ui| {
            for (i, label) in KEY_LABELS.iter().enumerate() {
                theme::row_label(ui, label);
                self.keyboard_row(ui, i);
                ui.end_row();
            }
            theme::row_label(ui, "Region");
            theme::explained(
                ui,
                "The screen keeps moving while you pick. The screenshot is taken right after you finish picking. Games in exclusive full screen can minimize, so leave this off for those games.",
                |ui| {
                    theme::checkbox(
                        ui,
                        &mut self.settings.live_region,
                        "Pick on the live screen",
                    )
                },
            );
            ui.end_row();

            theme::row_label(ui, "Controller");
            self.controller_row(ui);
            ui.end_row();

            theme::row_label(ui, "Capture");
            let area = &mut self.settings.screenshot_area;
            theme::explained(
                ui,
                "Game window takes only the window in front, without the taskbar or \
                 other windows. A game in full screen fills the screen either way. \
                 All screens takes every screen in one picture. The tray menu takes \
                 the whole screen it is on, or all screens.",
                |ui| {
                    theme::dropdown(ui, "screenshot area", area, Area::ALL, |a| {
                        a.label().to_owned()
                    })
                },
            );
            ui.end_row();

            theme::row_label(ui, "Wait");
            let delay = &mut self.settings.screenshot_delay;
            theme::explained(
                ui,
                "Wait before capture, for example to open a menu. Pick a preset or enter up to 60000 milliseconds.",
                |ui| {
                    theme::dropdown(ui, "screenshot delay", delay, DELAYS, |s| {
                        if s == 0.0 {
                            "No wait".into()
                        } else {
                            format!("{s} s")
                        }
                    });
                    let mut ms = (*delay * 1000.0).round();
                    if ui
                        .add(
                            egui::DragValue::new(&mut ms)
                                .range(0.0..=60000.0)
                                .fixed_decimals(0)
                                .suffix(" ms"),
                        )
                        .changed()
                    {
                        *delay = ms.round() / 1000.0;
                    }
                },
            );
            ui.end_row();
            theme::row_label(ui, "Sound");
            self.sound_row(ui);
            ui.end_row();
        });
    }

    fn sound_row(&mut self, ui: &mut egui::Ui) {
        ui.vertical(|ui| {
            theme::explained(
                ui,
                "Play a click or a WAV file when a screenshot is taken.",
                |ui| {
                    theme::checkbox(ui, &mut self.settings.shutter_sound, "Shutter sound");
                },
            );
            if self.settings.shutter_sound {
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Choose WAV").clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .add_filter("WAV", &["wav"])
                            .pick_file()
                    {
                        self.settings.shutter_sound_file = Some(path);
                        self.shots.loaded_sound = None;
                        self.sync_sound();
                    }
                    if self.settings.shutter_sound_file.is_some()
                        && ui.button("Built-in click").clicked()
                    {
                        self.settings.shutter_sound_file = None;
                        self.sync_sound();
                    }
                    if ui.button("Play").clicked() {
                        sound::play();
                    }
                });
            }
            if self.settings.shutter_sound
                && let Some(path) = &self.settings.shutter_sound_file
            {
                ui.add(
                    egui::Label::new(path.file_name().unwrap_or_default().to_string_lossy())
                        .truncate(),
                );
            }
            if let Some(error) = &self.shots.sound_error {
                ui.label(RichText::new(error).color(ui.visuals().error_fg_color));
            }
        });
    }

    fn keyboard_row(&mut self, ui: &mut egui::Ui, i: usize) {
        let help = [
            "Save a screenshot. Choose a preset or press Record, then press the keys together within 10 seconds. Escape cancels.",
            "Drag a box or click a window to save it. Escape cancels.",
            "Drag a box or click a window to copy a PNG without saving a screenshot. Uses the copy settings. Escape cancels.",
        ];
        ui.vertical(|ui| {
            if self
                .shots
                .keys
                .as_ref()
                .is_some_and(|(index, _)| *index == i)
            {
                ui.horizontal(|ui| {
                    ui.label("Press keys within 10 seconds...");
                    if ui.button("Cancel").clicked() {
                        self.shots.keys = None;
                    }
                });
                return;
            }
            theme::explained(ui, help[i], |ui| {
                let mut key = *self.shortcuts_mut()[i];
                let mut record = false;
                egui::ComboBox::from_id_salt(KEY_LABELS[i])
                    .selected_text(key.to_string())
                    .show_ui(ui, |ui| {
                        if ui
                            .add_enabled(self.shots.keys.is_none(), egui::Button::new("Record"))
                            .clicked()
                        {
                            record = true;
                            ui.close();
                        }
                        for choice in Shortcut::PRESETS.into_iter().chain([Shortcut::OFF]) {
                            ui.selectable_value(&mut key, choice, choice.to_string());
                        }
                    });
                if key != *self.shortcuts_mut()[i] || record {
                    self.shots.key_notes[i] = None;
                    *self.shortcuts_mut()[i] = key;
                }
                if record {
                    self.shots.keys = Some((
                        i,
                        screenshot::Recording::start(ui.ctx().clone(), capture::shortcut::record),
                    ));
                }
            });
            if let Some(error) = self.shots.key_notes[i]
                .as_ref()
                .or(self.shots.errors[i].as_ref())
            {
                ui.label(RichText::new(error).color(ui.visuals().error_fg_color));
            }
        });
    }

    /// Where screenshots are saved, in which folders and as what, with
    /// what one becomes: the Saving screenshots card on the Settings page.
    pub(crate) fn screenshot_saving_ui(&mut self, ui: &mut egui::Ui) {
        settings_grid(ui, "screenshot saving", |ui| {
            theme::row_label(ui, "Save in");
            ui.horizontal(|ui| {
                let dir = self.screenshot_dir();
                let label = dir.as_ref().map_or_else(
                    || "Choose a folder…".to_owned(),
                    |d| d.display().to_string(),
                );
                if ui
                    .add(egui::Button::new(label).truncate())
                    .on_hover_text("Choose the folder screenshots are saved in")
                    .clicked()
                {
                    let mut dialog = rfd::FileDialog::new().set_title("Save screenshots in");
                    if let Some(dir) = dir.as_ref().filter(|d| d.is_dir()) {
                        dialog = dialog.set_directory(dir);
                    }
                    if let Some(dir) = dialog.pick_folder() {
                        self.settings.screenshot_dir = Some(dir);
                    }
                }
                if let Some(dir) = dir.filter(|d| d.is_dir())
                    && theme::small_icon_button(ui, icons::folder)
                        .on_hover_text("Open the folder")
                        .clicked()
                {
                    reveal(&dir);
                }
            });
            ui.end_row();

            theme::row_label(ui, "Folders");
            theme::explained(
                ui,
                "Put each game's screenshots in a folder named after the game",
                |ui| {
                    theme::checkbox(
                        ui,
                        &mut self.settings.screenshot_game_folders,
                        "Save in a folder per game",
                    )
                },
            );
            ui.end_row();

            ui.label("");
            theme::explained(
                ui,
                "Put screenshots in a folder per month, such as 2026-12, inside the game's \
                 folder when there is one",
                |ui| {
                    theme::checkbox(
                        ui,
                        &mut self.settings.screenshot_month_folders,
                        "Save in a folder per month",
                    )
                },
            );
            ui.end_row();

            theme::row_label(ui, "Originals");
            theme::explained(
                ui,
                "Windows captures each screenshot as a JPEG XR (.jxr) file, which \
                 hdrshot converts. Off: once converted, it goes to the Recycle Bin, \
                 to save space; the images made stay. On: it is kept in a folder \
                 named originals next to the images, to convert it again later, to \
                 another format, without losing quality.",
                |ui| {
                    theme::checkbox(
                        ui,
                        &mut self.settings.keep_originals,
                        "Keep the JPEG XR originals",
                    )
                },
            );
            ui.end_row();

            self.screenshot_output_rows(ui);
        });
        self.what_gets_saved_ui(ui, OutputFor::Screenshots);
    }

    /// What screenshots become: rows of the Saving screenshots grid.
    fn screenshot_output_rows(&mut self, ui: &mut egui::Ui) {
        let summary = self.settings.screenshot_summary();
        let s = &mut self.settings;
        theme::row_label(ui, "Output");
        let mut own = s.screenshot_output.is_some();
        let changed = theme::explained(
            ui,
            "Same as converting files: screenshots are saved like other images, as \
             set under Converting files below. Own output: choose what \
             screenshots become here, such as HDR AVIF for screenshots and HDR \
             PNG for everything else.",
            |ui| {
                theme::segmented(
                    ui,
                    &mut own,
                    &[
                        (false, "Same as converting files", ""),
                        (true, "Own output", ""),
                    ],
                )
            },
        );
        if changed {
            // Starts from the output chosen for converting.
            s.screenshot_output = own.then_some(s.output);
        }
        ui.end_row();
        // With its own output, the rows under this one show it.
        if s.screenshot_output.is_none() {
            ui.label("");
            ui.label(RichText::new(format!("Saves {summary}")).weak().size(12.0));
            ui.end_row();
        }

        if let Some(output) = &mut s.screenshot_output {
            output_rows(ui, output);
        }
    }

    /// What happens once a screenshot is converted: the rows of the After a
    /// screenshot card.
    pub(crate) fn screenshot_after_rows(&mut self, ui: &mut egui::Ui) {
        let s = &mut self.settings;
        theme::row_label(ui, "Afterwards");
        let mut after = s.after_shot;
        theme::explained(
            ui,
            "Once converted: copy it (for Discord or the saved file, as Copy gives \
             under Settings says), show it in Explorer, or neither",
            |ui| {
                egui::ComboBox::from_id_salt("after screenshot")
                    .selected_text(after.label())
                    .show_ui(ui, |ui| {
                        for choice in AfterShot::ALL {
                            ui.selectable_value(&mut after, choice, choice.label());
                        }
                    })
                    .response
            },
        );
        s.after_shot = after;
        ui.end_row();
    }
}

/// The waits offered before a screenshot, in seconds.
const DELAYS: [f64; 5] = [0.0, 1.0, 3.0, 5.0, 10.0];

impl App {
    /// The controller shortcut, and a button that learns new buttons.
    fn controller_row(&mut self, ui: &mut egui::Ui) {
        ui.vertical(|ui| {
            let buttons = self.settings.controller_shortcut;
                if self.shots.recording.is_some() {
                    ui.label(RichText::new("Press the buttons on your controller…").strong());
                    if ui.button("Cancel").clicked() {
                        self.shots.recording = None;
                    }
                    return;
                }
                let label = if buttons.is_off() {
                    "Off".to_owned()
                } else {
                    format!("{buttons} / {}", buttons.playstation_name())
                };
                theme::explained(ui, "Hold two or three controller buttons together and let go. Xbox and PlayStation controllers work directly. Windows reserves the Xbox button for Game Bar.", |ui| ui.label(label));
            ui.horizontal(|ui| {
                if ui.button("Change").clicked() {
                    self.shots.record_note = None;
                    self.shots.recording = Some(screenshot::Recording::start(
                        ui.ctx().clone(),
                        capture::controller::record,
                    ));
                }
                if !buttons.is_off() && ui.button("Turn off").clicked() {
                    self.settings.controller_shortcut = screenshot::Buttons::OFF;
                }
                if buttons.is_off() && ui.button("Default").clicked() {
                    self.settings.controller_shortcut = screenshot::Buttons::DEFAULT;
                }
            });
            if let Some(note) = &self.shots.record_note {
                ui.label(RichText::new(note).color(ui.visuals().warn_fg_color));
            }
        });
    }
}

/// What to say about a region that was only copied.
fn copy_note(result: Result<share::ShotCopy, String>, screen_hdr: bool) -> Note {
    let image = match result {
        Ok(image) => image,
        Err(e) => {
            return Note {
                title: "Region not copied".into(),
                toast: format!("Region not copied: {e}"),
                text: e,
                warning: true,
            };
        }
    };
    let title = "Copied region to the clipboard".to_owned();
    let kind = if image.hdr { "HDR" } else { "SDR" };
    let size = if image.smaller { "Smaller " } else { "" };
    let mut text = format!("{size}{kind} PNG, {} x {}.", image.width, image.height);
    let over = image.bytes > share::DISCORD_LIMIT;
    if over {
        text.push_str(" Over Discord's 10 MB limit.");
    }
    if !screen_hdr {
        text.push_str(" HDR is off on this screen. Turn on HDR in Windows display settings for an HDR screenshot.");
    }
    Note {
        toast: format!("{title}. {text}"),
        title,
        text,
        warning: over || !screen_hdr,
    }
}

/// What to tell the user about a screenshot.
struct Note {
    /// The notification's title and text.
    title: String,
    text: String,
    /// The toast's text.
    toast: String,
    /// Whether it says something went wrong, so it stays up longer and
    /// later toasts don't hide it.
    warning: bool,
}

/// The files written for screenshots, one per line, such as "Elden Ring
/// 2026-12-06 00-45-28_hdr.jxl (HDR JPEG XL, 4.2 MB)", and that the JPEG
/// XR originals are kept. Also whether something needs attention: an image
/// that is only black.
fn files_note(results: &[(PathBuf, Outputs)]) -> (String, bool) {
    let mut lines = Vec::new();
    let mut black = false;
    for (_, outputs) in results {
        black |= outputs.black;
        for (path, hdr) in [(&outputs.hdr, true), (&outputs.sdr, false)] {
            let Some(path) = path else { continue };
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let kind = output_kind(path, hdr);
            match std::fs::metadata(path) {
                Ok(meta) => {
                    lines.push(format!("{name} ({kind}, {})", share::megabytes(meta.len())));
                }
                Err(_) => lines.push(format!("{name} ({kind})")),
            }
        }
    }
    if results.len() > 3 {
        // Only the count, so the note stays short.
        let files = lines.len();
        lines = vec![format!(
            "{files} files made from {} screenshots",
            results.len()
        )];
    }
    // Deleted once converted, unless kept.
    let kept = results.iter().all(|(input, _)| input.is_file());
    let in_originals = results.iter().all(|(input, _)| {
        input
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|n| n == hdrshot_core::ORIGINALS_FOLDER)
    });
    let place = if in_originals {
        format!(" in the {} folder", hdrshot_core::ORIGINALS_FOLDER)
    } else {
        String::new()
    };
    if kept {
        lines.push(if results.len() == 1 {
            format!("The original JPEG XR is kept{place}, to convert it again later.")
        } else {
            format!("The original JPEG XR files are kept{place}, to convert them again later.")
        });
    }
    if black {
        lines.push(format!("Warning: {BLACK_IMAGE}."));
    }
    (lines.join("\n"), black)
}

/// What to say about `shot` once saved; `after` is what happens once it
/// is converted, and `convert` whether it can be converted right away.
fn saved_note(shot: &screenshot::Shot, after: AfterShot, copy: CopyKind, convert: bool) -> Note {
    let desktop = shot.game == "Desktop";
    let title = match shot.area {
        Area::Region if desktop => "Saved a region of the screen".to_owned(),
        Area::Region => format!("Saved a region of {}", shot.game),
        Area::Screen if desktop => "Saved a screenshot of the whole screen".to_owned(),
        Area::All => "Saved a screenshot of all screens".to_owned(),
        _ if desktop => "Saved a screenshot of the desktop".to_owned(),
        Area::Window | Area::Screen => format!("Saved a screenshot of {}", shot.game),
    };
    let next = match after {
        // It waits in the list, as converting needs that folder.
        _ if !convert => "Choose a folder to save converted images in, then click Convert.",
        AfterShot::Copy if copy == CopyKind::File => "Converting it, then copying the file.",
        AfterShot::Copy => "Converting it and copying it for Discord.",
        AfterShot::Reveal => "Converting it, then showing it in its folder.",
        AfterShot::Nothing => "Converting it now.",
    };
    if shot.hdr {
        Note {
            text: next.to_owned(),
            toast: title.clone(),
            title,
            warning: false,
        }
    } else {
        Note {
            text: HDR_OFF.to_owned(),
            toast: format!("{title}. {HDR_OFF}"),
            title,
            warning: true,
        }
    }
}

use hdrshot_core::lexical;
use hdrshot_platform::capture::Folder;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_conflicts_keep_the_first_action() {
        let key = Shortcut::CTRL_PRTSCN;
        let off = Shortcut::OFF;
        assert!(conflict(&[off; 3], 2).is_none());
        assert!(conflict(&[key; 3], 0).is_none());
        assert!(conflict(&[key; 3], 1).unwrap().contains("Shortcut"));
        assert!(conflict(&[key, off, key], 2).unwrap().contains("Shortcut"));
        assert!(
            conflict(&[off, key, key], 2)
                .unwrap()
                .contains("Region shortcut")
        );
    }

    #[test]
    fn region_copy_reports_the_result() {
        let image = |bytes| {
            Ok(share::ShotCopy {
                file: PathBuf::new(),
                hdr: true,
                width: 800,
                height: 600,
                bytes,
                smaller: false,
            })
        };
        let note = copy_note(image(share::DISCORD_LIMIT), true);
        assert!(note.toast.contains("Copied") && !note.toast.contains("Saved"));
        assert!(!note.warning);
        let note = copy_note(image(share::DISCORD_LIMIT + 1), false);
        assert!(note.warning && note.text.contains("10 MB") && note.toast.contains("HDR is off"));
        let failed = copy_note(Err("Clipboard busy".into()), true);
        assert!(failed.warning && failed.toast.contains("Clipboard busy"));
    }

    fn shot(game: &str, hdr: bool) -> screenshot::Shot {
        screenshot::Shot {
            path: PathBuf::from("shots").join(game).join("shot.jxr"),
            game: game.to_owned(),
            hdr,
            area: Area::Window,
            clipboard_only: false,
        }
    }

    #[test]
    fn saved_note_names_the_game() {
        let note = saved_note(
            &shot("Cyberpunk 2077", true),
            AfterShot::Copy,
            CopyKind::Discord,
            true,
        );
        assert_eq!(note.title, "Saved a screenshot of Cyberpunk 2077");
        assert_eq!(note.toast, note.title);
        assert_eq!(note.text, "Converting it and copying it for Discord.");
        assert!(!note.warning);
        let desktop = saved_note(
            &shot("Desktop", true),
            AfterShot::Nothing,
            CopyKind::Discord,
            true,
        );
        assert_eq!(desktop.title, "Saved a screenshot of the desktop");
        assert_eq!(desktop.text, "Converting it now.");
    }

    #[test]
    fn saved_note_says_how_much_was_saved() {
        let note = |game: &str, area: Area| {
            let shot = screenshot::Shot {
                area,
                ..shot(game, true)
            };
            saved_note(&shot, AfterShot::Copy, CopyKind::Discord, true).title
        };
        assert_eq!(
            note("Elden Ring", Area::Region),
            "Saved a region of Elden Ring"
        );
        assert_eq!(
            note("Desktop", Area::Region),
            "Saved a region of the screen"
        );
        assert_eq!(
            note("Desktop", Area::Screen),
            "Saved a screenshot of the whole screen"
        );
        // A game in full screen fills it anyway.
        assert_eq!(
            note("Elden Ring", Area::Screen),
            "Saved a screenshot of Elden Ring"
        );
    }

    #[test]
    fn saved_note_says_when_it_cant_be_converted_yet() {
        let note = saved_note(
            &shot("Elden Ring", true),
            AfterShot::Copy,
            CopyKind::Discord,
            false,
        );
        assert_eq!(
            note.text,
            "Choose a folder to save converted images in, then click Convert."
        );
    }

    #[test]
    fn files_note_names_every_file_and_a_kept_original() {
        let dir = std::env::temp_dir().join(format!("hdrshot-files-note-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let hdr = dir.join("Game 2026-12-06 00-45-28_hdr.jxl");
        std::fs::write(&hdr, vec![0; 4_200_000]).unwrap();
        let outputs = Outputs {
            hdr: Some(hdr),
            ..Default::default()
        };
        let input = dir.join("Game 2026-12-06 00-45-28.jxr");
        // Deleted once converted: nothing is said about it.
        let (text, _) = files_note(&[(input.clone(), outputs.clone())]);
        assert_eq!(
            text,
            "Game 2026-12-06 00-45-28_hdr.jxl (HDR JPEG XL, 4.2 MB)"
        );
        // Kept.
        std::fs::write(&input, b"jxr").unwrap();
        let (text, warning) = files_note(&[(input.clone(), outputs.clone())]);
        assert_eq!(
            text,
            "Game 2026-12-06 00-45-28_hdr.jxl (HDR JPEG XL, 4.2 MB)\n\
             The original JPEG XR is kept, to convert it again later."
        );
        assert!(!warning);
        let black = Outputs {
            black: true,
            ..outputs
        };
        let (text, warning) = files_note(&[(input, black)]);
        assert!(
            text.ends_with("Warning: the image is only black."),
            "{text}"
        );
        assert!(warning);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn saved_note_says_when_hdr_is_off() {
        let note = saved_note(
            &shot("Elden Ring", false),
            AfterShot::Copy,
            CopyKind::Discord,
            true,
        );
        assert_eq!(note.title, "Saved a screenshot of Elden Ring");
        assert_eq!(note.text, HDR_OFF);
        assert!(
            note.toast
                .starts_with("Saved a screenshot of Elden Ring. HDR is off")
        );
        assert!(note.warning);
    }

    #[test]
    fn the_newest_image_made_stays_the_newest() {
        let now = std::time::SystemTime::now();
        let old = (now - Duration::from_secs(60), PathBuf::from("old_hdr.png"));
        let new = (now, PathBuf::from("new_hdr.png"));
        let mut newest = None;
        newer(&mut newest, old.clone());
        newer(&mut newest, new.clone());
        // A scan finishing late with an older one doesn't replace it.
        newer(&mut newest, old);
        assert_eq!(newest, Some(new));
    }

    #[test]
    fn the_last_screenshot_is_converted_once_its_batch_makes_its_image() {
        let dir = std::env::temp_dir().join(format!("hdrshot-last-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let jxr = dir.join("Game 2026-11-28 09-05-02.jxr");
        let mut last = LastShot {
            saved: std::time::SystemTime::now(),
            jxr: lexical(&jxr),
            made: None,
        };
        assert_eq!(last.converted_to(), None);
        // Another file converted.
        let png = dir.join("Game 2026-11-28 09-05-02_hdr.png");
        std::fs::write(&png, b"").unwrap();
        last.converted(Path::new("other.jxr"), Path::new("other_hdr.png"));
        assert_eq!(last.converted_to(), None);
        // This one, as the watch folder spelled it: named by its image.
        let watched = dir.join(".").join("Game 2026-11-28 09-05-02.jxr");
        last.converted(&watched, &png);
        let at = watching::Taken::At(last.saved);
        assert_eq!(last.converted_to(), Some((at, png.clone())));
        // The image deleted since: nothing converted to name.
        std::fs::remove_file(&png).unwrap();
        assert_eq!(last.converted_to(), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn screenshots_are_jxr_files_in_the_folder() {
        let dir = Path::new("Pictures").join("hdrshot");
        let is_screenshot_in = |path: &Path, dir: Option<&Path>| {
            dir.is_some_and(|dir| Folder::new(dir).holds_screenshot(path))
        };
        let game = dir.join("Some Game").join("Some Game 2026-11-28.jxr");
        assert!(is_screenshot_in(&game, Some(&dir)));
        assert!(is_screenshot_in(&dir.join("shot.JXR"), Some(&dir)));
        assert!(!is_screenshot_in(&dir.join("shot.png"), Some(&dir)));
        assert!(!is_screenshot_in(
            Path::new("Captures/shot.jxr"),
            Some(&dir)
        ));
        assert!(!is_screenshot_in(&game, None));
        // Only the folder itself, not one whose name starts the same.
        let other = Path::new("Pictures").join("hdrshot-old").join("shot.jxr");
        assert!(!is_screenshot_in(&other, Some(&dir)));
    }
}
