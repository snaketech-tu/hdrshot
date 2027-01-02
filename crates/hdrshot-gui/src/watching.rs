//! The watch folder: new images saved there or in its subfolders, such as
//! Game Bar and NVIDIA app screenshots, are added to the list and converted
//! with the current settings. Files from Explorer's "Convert with hdrshot"
//! take the same way.

use std::sync::OnceLock;
use std::time::SystemTime;

use hdrshot_platform::watch::{FolderWatch, watch_folder};

use super::{
    App, AppEvent, Color32, Path, PathBuf, Sense, Settings, Vec2, folder_name, gallery, ok_color,
    theme, tray,
};

/// The narrowest the watch folder box gets: room for "Choose a folder…".
const MIN_BOX: f32 = 150.0;

/// How long to wait for more files after one arrives before converting.
const GATHER_SECONDS: f64 = 0.4;

/// The watch folder's state.
#[derive(Default)]
pub(crate) enum Watch {
    #[default]
    Off,
    /// Boxed: `Watching` is large, and `Off` and `Paused` hold nothing.
    On(Box<Watching>),
    /// Paused from the header or the tray, until resumed or hdrshot
    /// restarts.
    Paused,
}

impl Watch {
    pub(crate) const fn watching(&self) -> Option<&Watching> {
        match self {
            Self::On(watching) => Some(watching),
            Self::Off | Self::Paused => None,
        }
    }

    pub(crate) const fn is_paused(&self) -> bool {
        matches!(self, Self::Paused)
    }

    /// Pauses watching, or resumes it on the next `sync_watch`.
    pub(crate) fn toggle_pause(&mut self) {
        *self = if self.is_paused() {
            Self::Off
        } else {
            Self::Paused
        };
    }
}

/// The folder being watched and its watch.
pub(crate) struct Watching {
    pub(crate) dir: PathBuf,
    /// `dir`, looked up once.
    pub(crate) folder: hdrshot_platform::capture::Folder,
    _watch: FolderWatch,
}

impl App {
    /// Starts or stops watching to match the settings and the pause.
    pub(crate) fn sync_watch(&mut self, ctx: &egui::Context) {
        if !self.settings.watch && self.watch.is_paused() {
            self.watch = Watch::Off;
        }
        let wanted = (self.settings.watch && !self.watch.is_paused())
            .then(|| self.settings.watch_dir.clone())
            .flatten();
        if self.watch.watching().map(|w| &w.dir) == wanted.as_ref() {
            return;
        }
        if !self.watch.is_paused() {
            self.watch = Watch::Off;
        }
        let Some(dir) = wanted else { return };
        let events = self.events.clone();
        match watch_folder(&dir, move |path| {
            events.send(AppEvent::Convert(path));
        }) {
            Ok(watch) => {
                let folder = hdrshot_platform::capture::Folder::new(&dir);
                self.watch = Watch::On(Box::new(Watching {
                    dir,
                    folder,
                    _watch: watch,
                }));
            }
            Err(e) => {
                self.settings.watch = false;
                self.show_toast(format!("Can't watch {}: {e}", dir.display()), ctx);
            }
        }
    }

    /// Converts `path` once no batch runs, with others arriving close by.
    pub(crate) fn queue_convert(&mut self, path: PathBuf, ctx: &egui::Context) {
        self.waiting.push(path);
        self.last_arrival = ctx.input(|i| i.time);
    }

    /// Converts the screenshot hdrshot just saved at `path` once no batch
    /// runs, without waiting for others: none come with it. Files still
    /// gathering from Explorer keep their wait, so they stay one batch.
    pub(crate) fn queue_shot(&mut self, path: PathBuf, ctx: &egui::Context) {
        if self.waiting.is_empty() {
            self.last_arrival = f64::NEG_INFINITY;
        }
        self.waiting.push(path);
        ctx.request_repaint();
    }

    /// Adds new images from the watch folder or from "Convert with hdrshot"
    /// and converts them once no batch is running, as a batch of their
    /// own. Files arriving close together, as Explorer starts one launch
    /// per selected file, become one batch.
    pub(crate) fn receive_watched(&mut self, ctx: &egui::Context) {
        if self.waiting.is_empty() || self.running() || self.asking.is_some() {
            return;
        }
        let quiet = ctx.input(|i| i.time) - self.last_arrival;
        if quiet < GATHER_SECONDS {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(GATHER_SECONDS - quiet));
            return;
        }
        // A screenshot can come both from hdrshot and from a watch folder
        // that holds it: it is added and converted once.
        let paths = std::mem::take(&mut self.waiting);
        let rows = self.add_files(paths);
        if !self.can_convert() {
            // Saving to a folder that isn't chosen yet; they wait in the list.
            return;
        }
        self.start_some(rows, ctx);
    }

    /// The pill in the header while the watch folder is on: a green dot
    /// and the folder's name. Clicking it pauses watching until clicked
    /// again or hdrshot restarts.
    pub(crate) fn watch_pill(&mut self, ui: &mut egui::Ui) {
        let Some(dir) = self
            .settings
            .watch_dir
            .as_ref()
            .filter(|_| self.settings.watch)
        else {
            return;
        };
        let paused = self.watch.is_paused();
        let mut name = folder_name(dir);
        if name.chars().count() > 18 {
            name = name.chars().take(17).collect::<String>() + "…";
        }
        let text = if paused {
            "Watching paused".to_owned()
        } else {
            format!("Watching {name}")
        };
        let font = egui::FontId::proportional(12.5);
        let galley = ui
            .painter()
            .layout_no_wrap(text, font, Color32::PLACEHOLDER);
        let size = Vec2::new(galley.size().x + 34.0, theme::ROW_HEIGHT);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let visuals = ui.visuals();
        let ok = ok_color(ui);
        let (fill, dot) = if paused {
            (visuals.widgets.inactive.bg_fill, visuals.weak_text_color())
        } else {
            (ok.gamma_multiply(0.14), ok)
        };
        let fill = if response.hovered() {
            visuals.widgets.hovered.bg_fill
        } else {
            fill
        };
        let painter = ui.painter();
        painter.rect_filled(rect, size.y / 2.0, fill);
        painter.circle_filled(egui::pos2(rect.left() + 14.0, rect.center().y), 3.5, dot);
        let text_pos = egui::pos2(rect.left() + 24.0, rect.center().y - galley.size().y / 2.0);
        painter.galley_with_override_text_color(text_pos, galley, visuals.text_color());
        theme::focus_ring(ui, &response, size.y / 2.0);
        let hint = if paused {
            format!(
                "Not watching {} now. Click to watch it again.",
                dir.display()
            )
        } else {
            format!(
                "Converting new images saved in {}. Click to pause.",
                dir.display()
            )
        };
        if response
            .on_hover_text(hint)
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            self.watch.toggle_pause();
        }
    }

    /// The watch folder setting, on the Settings page: a menu of the
    /// screenshot folders found and any other folder.
    pub(crate) fn watch_ui(&mut self, ui: &mut egui::Ui) {
        let s = &mut self.settings;
        let hint = format!(
            "Convert each image saved to this folder or its subfolders from now \
             on, such as a new Game Bar or NVIDIA app screenshot, with these \
             settings. Images already in it are left alone. Works while hdrshot \
             is open{}.",
            if tray::SUPPORTED {
                ", or running in the tray (see Background)"
            } else {
                ""
            }
        );
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled(
                s.watch_dir.is_some(),
                theme::checkbox_widget(&mut s.watch, "Convert new images saved in"),
            )
            .on_disabled_hover_text("Choose a folder to watch first");
            let label = match &s.watch_dir {
                Some(dir) => dir.display().to_string(),
                None => "Choose a folder…".to_owned(),
            };
            // The box goes on the next line when it doesn't fit after the
            // checkbox with the explanation's icon, and leaves room for it.
            let icon = theme::info_icon_size(ui) + ui.spacing().item_spacing.x;
            // The room left on this line, where available_width() would
            // count the whole next line.
            if ui.available_size_before_wrap().x < MIN_BOX + icon {
                ui.end_row();
            }
            ui.scope(|ui| {
                let room = ui.available_size_before_wrap().x - icon;
                ui.set_max_width(room);
                egui::ComboBox::from_id_salt("watch folder")
                    .selected_text(label)
                    .width(room.clamp(MIN_BOX, 300.0))
                    .truncate()
                    .show_ui(ui, |ui| watch_folder_menu(ui, s));
            });
            theme::info_icon(ui, &hint);
        });
    }
}

/// The watch folder box's menu: the screenshot folders found, and any
/// other folder.
fn watch_folder_menu(ui: &mut egui::Ui, s: &mut Settings) {
    for folder in capture_folders() {
        let selected = s.watch_dir.as_ref() == Some(&folder.dir);
        if ui
            .selectable_label(selected, format!("{} screenshots", folder.app))
            .on_hover_text(folder.dir.display().to_string())
            .clicked()
        {
            s.watch_dir = Some(folder.dir.clone());
            s.watch = true;
        }
    }
    if !capture_folders().is_empty() {
        ui.separator();
    }
    if ui.button("Choose a folder…").clicked() {
        let mut dialog = rfd::FileDialog::new().set_title("Watch folder");
        if let Some(dir) = s.watch_dir.clone().or_else(default_watch_dir) {
            dialog = dialog.set_directory(dir);
        }
        if let Some(dir) = dialog.pick_folder() {
            s.watch_dir = Some(dir);
            s.watch = true;
        }
    }
}

/// A folder where an app saves HDR screenshots.
pub(crate) struct CaptureFolder {
    /// The app's name, e.g. "Game Bar".
    pub(crate) app: &'static str,
    pub(crate) dir: PathBuf,
    /// How many levels of subfolders hold screenshots too.
    depth: usize,
}

/// The screenshot folders on this computer (Windows only), the one holding
/// the newest JPEG XR screenshot first. Looked up once.
pub(crate) fn capture_folders() -> &'static [CaptureFolder] {
    static FOLDERS: OnceLock<Vec<CaptureFolder>> = OnceLock::new();
    FOLDERS.get_or_init(|| {
        let videos = std::env::var_os("USERPROFILE")
            .filter(|_| cfg!(windows))
            .map(|home| PathBuf::from(home).join("Videos"));
        videos.map_or_else(Vec::new, |videos| capture_folders_in(&videos))
    })
}

/// The screenshot folder suggested to watch.
pub(crate) fn default_watch_dir() -> Option<PathBuf> {
    capture_folders().first().map(|f| f.dir.clone())
}

/// The screenshot folders in the user's `videos` folder: Game Bar's
/// `Captures` and the NVIDIA app's `NVIDIA`, which has a subfolder per
/// game. The one with the newest `.jxr` file comes first, then Game Bar's.
fn capture_folders_in(videos: &Path) -> Vec<CaptureFolder> {
    let mut found: Vec<_> = [("Game Bar", "Captures", 0), ("NVIDIA app", "NVIDIA", 1)]
        .into_iter()
        .map(|(app, name, depth)| (app, videos.join(name), depth))
        .filter(|(_, dir, _)| dir.is_dir())
        .map(|(app, dir, depth)| {
            let newest = newest_jxr(&dir, depth).map(|(time, _)| time);
            (newest, CaptureFolder { app, dir, depth })
        })
        .collect();
    // Stable, so folders without screenshots keep their order.
    found.sort_by(|(a, _), (b, _)| b.cmp(a));
    found.into_iter().map(|(_, folder)| folder).collect()
}

/// The screenshot saved last, for Ctrl+V.
#[derive(Debug, PartialEq)]
pub(crate) enum Recent {
    /// Its JPEG XR, to add.
    Jxr(PathBuf),
    /// The image made of hdrshot's own, converted already: nothing to add.
    Converted(PathBuf),
}

/// A JPEG XR screenshot: when it was saved, and where.
pub(crate) type Capture = (SystemTime, PathBuf);

/// When hdrshot's own screenshot was taken.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Taken {
    /// As its JPEG XR's time says.
    At(SystemTime),
    /// In the second its name holds, starting then.
    InSecond(SystemTime),
}

impl Taken {
    /// The latest it may have been.
    fn latest(self) -> SystemTime {
        match self {
            Self::At(time) => time,
            Self::InSecond(start) => start + std::time::Duration::from_secs(1),
        }
    }
}

/// The screenshot saved last, in the last `max_age`: the newest `.jxr` in
/// the screenshot folders on this computer or in `own`, hdrshot's, as deep
/// as it saves them (game, month and originals folders), unless hdrshot's
/// own latest, `converted` to the image given, is newer.
pub(crate) fn recent_capture(
    own: Option<&Path>,
    converted: Option<(Taken, PathBuf)>,
    max_age: std::time::Duration,
) -> Option<Recent> {
    let jxr = capture_folders()
        .iter()
        .filter_map(|f| newest_jxr(&f.dir, f.depth))
        .chain(own.and_then(|dir| newest_jxr(dir, gallery::MAX_DEPTH)))
        .max();
    latest(jxr, converted, SystemTime::now(), max_age)
}

/// [`recent_capture`] of the newest JPEG XR `jxr` and hdrshot's latest
/// screenshot `converted`, at `now`.
fn latest(
    jxr: Option<Capture>,
    converted: Option<(Taken, PathBuf)>,
    now: SystemTime,
    max_age: std::time::Duration,
) -> Option<Recent> {
    let recent = |time: SystemTime| now.duration_since(time).unwrap_or_default() <= max_age;
    // A JPEG XR kept of hdrshot's own: its name is the image's, less its
    // type.
    let same = |jxr: &Path, made: &Path| {
        let stem = |p: &Path| p.file_stem().map(|s| s.to_string_lossy().into_owned());
        let made = stem(made).map(|s| gallery::split_type(&s).0.to_owned());
        made.is_some() && stem(jxr) == made
    };
    let jxr = jxr.filter(|(saved, _)| recent(*saved));
    let converted = converted.filter(|(taken, _)| recent(taken.latest()));
    match (jxr, converted) {
        (Some((saved, jxr)), Some((taken, made)))
            if taken.latest() > saved && !same(&jxr, &made) =>
        {
            Some(Recent::Converted(made))
        }
        (Some((_, path)), _) => Some(Recent::Jxr(path)),
        (None, Some((_, made))) => Some(Recent::Converted(made)),
        (None, None) => None,
    }
}

/// The newest `.jxr` file in `dir`, or in its subfolders down to `depth`
/// levels, and when it was saved.
fn newest_jxr(dir: &Path, depth: usize) -> Option<Capture> {
    let mut newest = None;
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() {
            if depth > 0 {
                newest = newest.max(newest_jxr(&path, depth - 1));
            }
        } else if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("jxr"))
        {
            let modified = entry.metadata().ok().and_then(|m| m.modified().ok());
            newest = newest.max(modified.map(|time| (time, path)));
        }
    }
    newest
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn newest_screenshots_first() {
        let videos = std::env::temp_dir().join(format!("hdrshot-videos-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&videos);
        let game = videos.join("NVIDIA").join("Some Game");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::create_dir_all(videos.join("Captures")).unwrap();
        let apps = |videos: &Path| -> Vec<_> {
            capture_folders_in(videos).iter().map(|f| f.app).collect()
        };
        // No screenshots yet: Game Bar first.
        assert_eq!(apps(&videos), ["Game Bar", "NVIDIA app"]);

        let save = |path: PathBuf, age: u64| {
            let file = std::fs::File::create(path).unwrap();
            let time = SystemTime::now() - Duration::from_secs(age);
            file.set_modified(time).unwrap();
        };
        save(videos.join("Captures").join("old.jxr"), 3600);
        save(game.join("new.jxr"), 60);
        save(game.join("clip.mp4"), 0);
        assert_eq!(apps(&videos), ["NVIDIA app", "Game Bar"]);
        save(videos.join("Captures").join("newer.JXR"), 10);
        assert_eq!(apps(&videos), ["Game Bar", "NVIDIA app"]);

        std::fs::remove_dir_all(videos.join("Captures")).unwrap();
        assert_eq!(apps(&videos), ["NVIDIA app"]);
        let _ = std::fs::remove_dir_all(&videos);
    }

    #[test]
    fn the_latest_screenshot_is_the_newest_jxr_unless_hdrshot_converted_a_newer_one() {
        let now = SystemTime::now();
        let ago = |secs| now - Duration::from_secs(secs);
        let max = Duration::from_secs(300);
        let game_bar = (ago(30), PathBuf::from("Captures/Game Bar.jxr"));
        let image = PathBuf::from("hdrshot/Ours_hdr.png");
        let ours = |taken| Some((taken, image.clone()));
        let jxr = |c: &Capture| Some(Recent::Jxr(c.1.clone()));
        let converted = Some(Recent::Converted(image.clone()));
        // hdrshot's own, newer and converted: not Game Bar's instead.
        let found = latest(Some(game_bar.clone()), ours(Taken::At(ago(5))), now, max);
        assert_eq!(found, converted);
        // Game Bar's, newer than hdrshot's converted one.
        let found = latest(Some(game_bar.clone()), ours(Taken::At(ago(60))), now, max);
        assert_eq!(found, jxr(&game_bar));
        // Only the last minutes count.
        assert_eq!(
            latest(Some((ago(600), game_bar.1.clone())), None, now, max),
            None
        );
        assert_eq!(latest(None, ours(Taken::At(ago(600))), now, max), None);
        // Its JPEG XR kept in an originals folder, saved when it was taken:
        // the kept one is added.
        let kept = (ago(20), PathBuf::from("hdrshot/originals/Ours.jxr"));
        let found = latest(Some(kept.clone()), ours(Taken::At(ago(20))), now, max);
        assert_eq!(found, jxr(&kept));
        // Game Bar's in the same second: by an exact time, it is newer.
        let same_second = (ago(20) + Duration::from_millis(400), game_bar.1);
        let found = latest(
            Some(same_second.clone()),
            ours(Taken::At(ago(20))),
            now,
            max,
        );
        assert_eq!(found, jxr(&same_second));
        // By a name's time, to the second, it may not be: hdrshot's counts.
        let found = latest(Some(same_second), ours(Taken::InSecond(ago(20))), now, max);
        assert_eq!(found, converted);
        // Still, a JPEG XR kept of it is its own, and added.
        let kept = (ago(20) + Duration::from_millis(400), kept.1);
        let found = latest(Some(kept.clone()), ours(Taken::InSecond(ago(20))), now, max);
        assert_eq!(found, jxr(&kept));
    }

    #[test]
    fn recent_capture_in_own_folder() {
        let dir = std::env::temp_dir().join(format!("hdrshot-shots-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let save = |name: &str, age: u64| {
            let path = dir.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let file = std::fs::File::create(&path).unwrap();
            file.set_modified(SystemTime::now() - Duration::from_secs(age))
                .unwrap();
            path
        };
        let newest = || newest_jxr(&dir, gallery::MAX_DEPTH).map(|(_, path)| path);
        let old = save("Game 2026-11-27 10-00-00.jxr", 3600);
        assert_eq!(newest(), Some(old));
        // Kept in a game's folder, a month's and an originals folder.
        let kept = save("Game/2026-11/originals/Game 2026-11-28 09-00-00.jxr", 60);
        assert_eq!(newest(), Some(kept.clone()));
        // Images aren't screenshots to add.
        save("Game/2026-11/Game 2026-11-28 09-00-00_hdr.png", 0);
        save("holiday.png", 0);
        assert_eq!(newest(), Some(kept));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
