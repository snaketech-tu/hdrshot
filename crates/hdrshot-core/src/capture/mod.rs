//! HDR screenshots on Windows, for the app and the command line. A
//! screenshot saves what a screen shows as a JPEG XR file, like Game Bar
//! does, which hdrshot then converts. By default only the window in front
//! is kept, and each game's screenshots go in a folder named after it. A
//! region screenshot takes a part of the screen the user picks (see
//! [`region`]). [`Hotkey`] takes them with a keyboard shortcut that works
//! in games.
//!
//! The picture comes from DXGI desktop duplication in 16-bit float
//! (scRGB), the format Windows composes an HDR desktop in, so nothing is
//! lost: it is the same data as in a Game Bar screenshot. The mouse pointer
//! isn't part of it.

use std::path::PathBuf;

use rayon::prelude::*;

pub mod controller;
pub mod fresh;
pub mod history;
pub mod region;
pub mod sound;

/// Whether this platform can take HDR screenshots.
pub const SUPPORTED: bool = cfg!(windows);

/// The keyboard shortcut that takes a screenshot, from any app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Shortcut {
    Off,
    CtrlShiftPrintScreen,
    CtrlPrintScreen,
    ShiftPrintScreen,
    CtrlAltPrintScreen,
}

impl Shortcut {
    /// The choices, in the order the Settings page offers them, for both
    /// shortcuts. When both are the same, the region shortcut says to
    /// choose another.
    pub const ALL: [Self; 5] = [
        Self::CtrlShiftPrintScreen,
        Self::CtrlPrintScreen,
        Self::ShiftPrintScreen,
        Self::CtrlAltPrintScreen,
        Self::Off,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::CtrlShiftPrintScreen => "Ctrl+Shift+PrtScn",
            Self::CtrlPrintScreen => "Ctrl+PrtScn",
            Self::ShiftPrintScreen => "Shift+PrtScn",
            Self::CtrlAltPrintScreen => "Ctrl+Alt+PrtScn",
        }
    }
}

/// Which screen to capture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// The one showing the window in front, e.g. the game.
    Foreground,
    /// The one with the mouse pointer, as after choosing the tray menu.
    /// Always the whole screen: the window in front is then whatever was
    /// behind the menu, not one the user picked.
    Pointer,
}

/// How much of the screen a screenshot shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Area {
    /// Only the window in front, e.g. the game, like Game Bar. A game in
    /// full screen fills the screen anyway.
    #[default]
    Window,
    /// The whole screen the window in front is on.
    Screen,
    /// Every screen, side by side as they are placed in Windows' display
    /// settings, in one picture.
    All,
    /// A part of the screen the user dragged a box around (see `region`).
    /// Not a setting: only region screenshots are this.
    Region,
}

impl Area {
    /// The choices, in the order the Settings page offers them.
    pub const ALL: [Self; 3] = [Self::Window, Self::Screen, Self::All];

    pub fn label(self) -> &'static str {
        match self {
            Self::Window => "Game window",
            Self::Screen => "Whole screen",
            Self::All => "All screens",
            Self::Region => "Region",
        }
    }
}

/// Where and how screenshots are saved, from the settings. The shortcut's
/// thread shares them with the app.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub folder: PathBuf,
    pub area: Area,
    /// Save each game's screenshots in a subfolder named after it.
    pub game_folders: bool,
    /// Save screenshots in a subfolder per month, such as `2026-12`: in
    /// the game's folder when there is one.
    pub month_folders: bool,
    /// How long to wait before taking a screenshot, e.g. to open a menu
    /// first. A region screenshot waits before the screen freezes.
    pub delay: std::time::Duration,
    /// Keep the JPEG XR files once converted, in an `originals` folder
    /// inside the folder the screenshot's images go to (see
    /// [`crate::ConvertOptions::originals_folder`]). Otherwise they are
    /// saved next to the images and deleted once converted.
    pub keep_originals: bool,
}

/// Refuses to take a screenshot without a folder for it, as the
/// shortcut's thread has before the app has passed it one, rather than
/// saving it wherever hdrshot was started.
pub fn check_folder(options: &Options) -> Result<(), String> {
    if options.folder.as_os_str().is_empty() {
        Err("Choose a folder for screenshots in Settings".to_owned())
    } else {
        Ok(())
    }
}

/// A screenshot saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shot {
    pub path: PathBuf,
    /// The game's name, or "Desktop", as in the file name.
    pub game: String,
    /// Whether the screen showed HDR. When Windows has HDR off, the
    /// screenshot only holds SDR. `true` when Windows doesn't say.
    pub hdr: bool,
    /// How much of the screen it shows: [`Area::Screen`] whenever the
    /// whole screen was kept, as for a game in full screen or with no app
    /// window in front, whatever the setting.
    pub area: Area,
}

/// The screenshot saved, or why not.
pub type Taken = Result<Shot, String>;

/// Where screenshots go unless the user picked a folder: `hdrshot` in the
/// Pictures folder.
pub fn default_folder() -> Option<PathBuf> {
    #[cfg(windows)]
    return imp::pictures().map(|p| p.join("hdrshot"));
    #[cfg(not(windows))]
    None
}

/// A keyboard shortcut, registered with the system while this exists.
/// Each press calls a function on the shortcut's own thread.
pub struct Hotkey {
    #[cfg(windows)]
    thread: imp::HotkeyThread,
}

/// Which of the two shortcuts a [`Hotkey`] is, as each needs its own id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HotkeyKind {
    Screenshot,
    Region,
}

impl Hotkey {
    /// Registers `shortcut` and calls `press` on each press; fails when
    /// another app has it already, or off Windows. Windows lets the thread
    /// that gets a hotkey bring its windows to the front, as the region
    /// overlay needs, so `press` should take the screenshot itself.
    #[cfg_attr(not(windows), allow(unused_variables, reason = "only used on Windows"))]
    pub fn register(
        shortcut: Shortcut,
        kind: HotkeyKind,
        press: impl FnMut() + Send + 'static,
    ) -> Result<Self, String> {
        #[cfg(windows)]
        {
            let id = match kind {
                HotkeyKind::Screenshot => imp::HOTKEY_ID,
                HotkeyKind::Region => imp::REGION_HOTKEY_ID,
            };
            imp::HotkeyThread::start_with(shortcut, id, press).map(|thread| Self { thread })
        }
        #[cfg(not(windows))]
        Err(NOT_SUPPORTED.to_owned())
    }
}

#[cfg(windows)]
impl Drop for Hotkey {
    fn drop(&mut self) {
        self.thread.stop();
    }
}

/// The screenshot folder, looked up once: files are then told to be in it
/// from their text alone, as each frame and each file of a batch asks.
/// When their text doesn't say, they aren't: a screenshot only goes to the
/// Recycle Bin when sure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    /// As [`lexical`] spells it.
    lexical: PathBuf,
    /// As the system resolves it, through links, junctions and mapped
    /// drives, if it is there.
    resolved: Option<PathBuf>,
}

impl Folder {
    /// `dir`, looked up once: when it is chosen, not each frame.
    pub fn new(dir: &std::path::Path) -> Self {
        let resolved = std::fs::canonicalize(dir).ok().map(|full| {
            lexical(std::path::Path::new(
                without_verbatim(&full.to_string_lossy()).as_ref(),
            ))
        });
        Self {
            lexical: lexical(dir),
            resolved,
        }
    }

    /// Whether `path` is in it or in a folder in it, as either spelling has
    /// it.
    pub fn holds(&self, path: &std::path::Path) -> bool {
        let path = lexical(path);
        path.starts_with(&self.lexical)
            || self.resolved.as_ref().is_some_and(|r| path.starts_with(r))
    }

    /// Whether `path` is a screenshot hdrshot took, a JPEG XR file in it.
    pub fn holds_screenshot(&self, path: &std::path::Path) -> bool {
        path.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("jxr"))
            && self.holds(path)
    }
}

/// `path` spelled so that two spellings of one file are equal, from its
/// text alone: absolute, without `.` and `..`, and on Windows, where names
/// are the same in any case, in lower case.
pub fn lexical(path: &std::path::Path) -> PathBuf {
    use std::path::{Component, PathBuf};
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut clean = PathBuf::new();
    for part in absolute.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                clean.pop();
            }
            part @ (Component::Prefix(_) | Component::RootDir | Component::Normal(_)) => {
                clean.push(part);
            }
        }
    }
    #[cfg(windows)]
    let clean = PathBuf::from(clean.to_string_lossy().to_lowercase());
    clean
}

/// A path as Windows resolves it, `\\?\C:\…` or `\\?\UNC\server\…`, as
/// it is spelled otherwise: `C:\…`, `\\server\…`. Others stay.
fn without_verbatim(path: &str) -> std::borrow::Cow<'_, str> {
    if let Some(share) = path.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{share}").into();
    }
    match path.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => rest.into(),
        _ => path.into(),
    }
}

/// When the local time `time` (year, month, day, hour, minute, second),
/// as a screenshot's name holds it, was; on Windows, which takes them.
pub fn local_time(time: [u16; 6]) -> Option<std::time::SystemTime> {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
        use windows::Win32::System::Time::{SystemTimeToFileTime, TzSpecificLocalTimeToSystemTime};
        let [year, month, day, hour, minute, second] = time;
        let local = SYSTEMTIME {
            wYear: year,
            wMonth: month,
            wDay: day,
            wHour: hour,
            wMinute: minute,
            wSecond: second,
            ..Default::default()
        };
        let mut utc = SYSTEMTIME::default();
        let mut file = FILETIME::default();
        // SAFETY: plain structs, valid for the calls.
        unsafe {
            TzSpecificLocalTimeToSystemTime(None, &raw const local, &raw mut utc).ok()?;
            SystemTimeToFileTime(&raw const utc, &raw mut file).ok()?;
        }
        // 100 ns steps since 1601.
        let ticks = (u64::from(file.dwHighDateTime) << 32) | u64::from(file.dwLowDateTime);
        let since_1970 = ticks.checked_sub(116_444_736_000_000_000)?;
        Some(std::time::UNIX_EPOCH + std::time::Duration::from_nanos(since_1970 * 100))
    }
    #[cfg(not(windows))]
    {
        let _ = time;
        None
    }
}

#[cfg(test)]
mod tests_paths {
    use super::*;
    use std::path::Path;

    #[test]
    fn resolved_windows_paths_read_as_typed() {
        assert_eq!(without_verbatim(r"\\?\C:\Users\me"), r"C:\Users\me");
        assert_eq!(
            without_verbatim(r"\\?\UNC\server\share\x"),
            r"\\server\share\x"
        );
        assert_eq!(without_verbatim(r"\\?\Volume{1}\x"), r"\\?\Volume{1}\x");
        assert_eq!(without_verbatim(r"C:\Users\me"), r"C:\Users\me");
        assert_eq!(without_verbatim("/home/me"), "/home/me");
    }

    #[test]
    fn screenshots_are_told_by_their_text() {
        let dir = std::env::temp_dir().join(format!("hdrshot-spelled-{}", std::process::id()));
        let folder = Folder::new(&dir);
        // Through a `..`, and on Windows in other case.
        let shot = dir.join("Game").join("..").join("Game").join("Shot.jxr");
        #[cfg(windows)]
        let shot = PathBuf::from(shot.to_string_lossy().to_uppercase());
        assert!(folder.holds_screenshot(&shot));
        assert!(!folder.holds_screenshot(&dir.join("..").join("Shot.jxr")));
        assert!(!folder.holds_screenshot(&dir.join("Shot.png")));
        let other = PathBuf::from(format!("{}-old", dir.display()));
        assert!(!folder.holds_screenshot(&other.join("Shot.jxr")));
        assert_eq!(lexical(Path::new("a/./b/../c")), lexical(Path::new("a/c")));
    }

    /// Through a link to the folder: a symbolic link on Unix, a junction
    /// on Windows, which needs no rights.
    #[test]
    fn a_folder_chosen_through_a_link_holds_its_files() {
        let dir = std::env::temp_dir().join(format!("hdrshot-linked-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("real")).unwrap();
        // The temporary folder itself can be behind a link (macOS's /var
        // is /private/var), so the real folder is taken as resolved.
        let real = PathBuf::from(
            without_verbatim(
                &std::fs::canonicalize(dir.join("real"))
                    .unwrap()
                    .to_string_lossy(),
            )
            .as_ref(),
        );
        let link = dir.join("link");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&real, &link).unwrap();
        #[cfg(windows)]
        {
            let made = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(&link)
                .arg(&real)
                .output()
                .unwrap();
            assert!(made.status.success(), "{made:?}");
        }
        assert!(Folder::new(&link).holds_screenshot(&real.join("Shot.jxr")));
        assert!(Folder::new(&link).holds_screenshot(&link.join("Shot.jxr")));
        // A file through a link the folder wasn't chosen by: not sure, so
        // not a screenshot of hdrshot's.
        assert!(!Folder::new(&real).holds_screenshot(&link.join("Shot.jxr")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn names_tell_when_on_windows() {
        let time = local_time([2026, 11, 28, 13, 45, 2]);
        if cfg!(windows) {
            let time = time.unwrap().duration_since(std::time::UNIX_EPOCH).unwrap();
            // That day, whatever the time zone.
            let day = 1_795_824_000; // 2026-11-28 00:00 UTC
            assert!(time.as_secs().abs_diff(day + 13 * 3600 + 45 * 60 + 2) <= 14 * 3600);
        } else {
            assert_eq!(time, None);
        }
    }
}

/// Why screenshots can't be taken here.
pub const NOT_SUPPORTED: &str = "Screenshots need Windows";

/// Takes a screenshot of `target` as `options` say and saves it as JPEG
/// XR. Callers skip it while [`region::showing`], as it would capture the
/// region overlay, dimmed.
pub fn take(target: Target, options: &Options) -> Taken {
    let taken = take_now(target, options);
    history::add("shortcut", &taken);
    taken
}

fn take_now(target: Target, options: &Options) -> Taken {
    check_folder(options)?;
    if !options.delay.is_zero() {
        std::thread::sleep(options.delay);
        // A region screenshot started meanwhile; this one would show its
        // overlay, dimmed.
        if region::showing() {
            return Err("Not taken while a region is being chosen".to_owned());
        }
    }
    #[cfg(windows)]
    return imp::take(target, options);
    #[cfg(not(windows))]
    {
        let _ = (target, options);
        Err(NOT_SUPPORTED.to_owned())
    }
}

/// Each screen as a line for a bug report, e.g. "\\.\DISPLAY1:
/// 3840×2160, HDR on, 10-bit, up to 1015 nits". Empty where screenshots
/// aren't supported.
pub fn screens_report() -> Vec<String> {
    #[cfg(windows)]
    return imp::screens_report();
    #[cfg(not(windows))]
    Vec::new()
}

/// Whether every pixel of a screen's picture is black: no color in any
/// channel, as half floats of either sign. A desktop always shows
/// something, such as the taskbar.
#[cfg_attr(not(windows), allow(dead_code, reason = "used by the Windows capture"))]
fn is_black(pixels: &[[u16; 4]]) -> bool {
    pixels
        .iter()
        .all(|&[r, g, b, _]| (r | g | b).trailing_zeros() >= 15)
}

/// Refuses to save a screenshot that is only black even after the tries in
/// `imp::capture`, rather than leave a black file behind.
#[cfg_attr(not(windows), allow(dead_code, reason = "used by the Windows capture"))]
fn check_not_black(frame: &Frame) -> Result<(), String> {
    if is_black(&frame.pixels) {
        Err(BLACK.to_owned())
    } else {
        Ok(())
    }
}

/// What to say when a screenshot came out only black.
pub const BLACK: &str = "The screenshot came out completely black, so it wasn't saved. \
                         Please try again.";

/// A rectangle on the desktop in physical pixels, as Windows gives the
/// places of screens and windows. `right` and `bottom` are just outside.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn width(self) -> i32 {
        (self.right - self.left).max(0)
    }

    pub fn height(self) -> i32 {
        (self.bottom - self.top).max(0)
    }

    /// The part inside both, if any.
    pub fn intersect(self, other: Self) -> Option<Self> {
        let part = Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        };
        (part.width() > 0 && part.height() > 0).then_some(part)
    }
}

/// A screen's picture, or part of one: half floats, red, green, blue and
/// alpha, turned the way the screen shows them.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<[u16; 4]>,
    /// Where the top left pixel is on the desktop, so that windows and
    /// regions can be cut out by their desktop coordinates.
    pub left: i32,
    pub top: i32,
    /// Whether the screen showed HDR (see [`Shot::hdr`]).
    pub hdr: bool,
    /// The brightness of SDR white on the HDR screen, in nits, if Windows
    /// said (see [`crate::ScRgbImage::screen_white`]).
    pub sdr_white: Option<f32>,
}

/// A screen that a picture shows, or shows part of.
#[derive(Clone, Copy, Debug)]
pub struct Screen {
    /// Where it is on the desktop.
    pub bounds: Rect,
    /// As [`Frame::hdr`] and [`Frame::sdr_white`].
    pub hdr: bool,
    pub sdr_white: Option<f32>,
}

impl Frame {
    /// The screen whose whole picture this is.
    pub fn screen(&self) -> Screen {
        Screen {
            bounds: self.bounds(),
            hdr: self.hdr,
            sdr_white: self.sdr_white,
        }
    }

    /// Makes a picture stitched together from `screens`, or cut out of
    /// one, a picture of those it shows: HDR when one of them was, with
    /// its SDR white, the brightest should they differ. Windows composes an
    /// SDR screen with white at 1, 80 nits, so next to an HDR screen its
    /// part is made as bright as SDR content is there.
    pub fn match_screens(&mut self, screens: &[Screen]) {
        let bounds = self.bounds();
        let shown = || {
            screens
                .iter()
                .filter_map(|s| Some((s, s.bounds.intersect(bounds)?)))
        };
        self.hdr = shown().any(|(s, _)| s.hdr);
        self.sdr_white = shown()
            .filter(|(s, _)| s.hdr)
            .filter_map(|(s, _)| s.sdr_white)
            .reduce(f32::max);
        let Some(white) = self.sdr_white else { return };
        let scale = white / crate::color::SCRGB_WHITE_NITS;
        for (_, part) in shown().filter(|(s, _)| !s.hdr) {
            let x = (part.left - self.left) as usize;
            let y = (part.top - self.top) as usize;
            self.pixels
                .par_chunks_mut(self.width)
                .skip(y)
                .take(part.height() as usize)
                .flat_map_iter(|row| &mut row[x..x + part.width() as usize])
                .for_each(|[r, g, b, _]| {
                    for c in [r, g, b] {
                        *c = half::f16::from_f32(half::f16::from_bits(*c).to_f32() * scale)
                            .to_bits();
                    }
                });
        }
    }

    /// Where the picture is on the desktop.
    pub fn bounds(&self) -> Rect {
        Rect {
            left: self.left,
            top: self.top,
            right: self.left + self.width as i32,
            bottom: self.top + self.height as i32,
        }
    }

    /// The part of the picture inside `rect`, in desktop coordinates, or
    /// `None` when nothing of it is.
    pub fn crop(&self, rect: Rect) -> Option<Self> {
        let part = rect.intersect(self.bounds())?;
        let x = (part.left - self.left) as usize;
        let y = (part.top - self.top) as usize;
        let (width, height) = (part.width() as usize, part.height() as usize);
        let pixels = (y..y + height)
            .flat_map(|row| {
                let start = row * self.width + x;
                self.pixels[start..start + width].iter().copied()
            })
            .collect();
        Some(Self {
            width,
            height,
            pixels,
            left: part.left,
            top: part.top,
            hdr: self.hdr,
            sdr_white: self.sdr_white,
        })
    }

    /// The picture as 8-bit sRGB, blue, green, red, as an SDR screenshot
    /// is saved: a screen with HDR off shows only 8-bit SDR, so nothing
    /// is lost, and the file then reads as the SDR picture it is.
    pub fn sdr_bgr(&self) -> Vec<u8> {
        self.pixels
            .par_iter()
            .flat_map_iter(|&[r, g, b, _]| [sdr_byte(b), sdr_byte(g), sdr_byte(r)])
            .collect()
    }
}

/// A half float of the screen as an 8-bit sRGB value.
pub(crate) fn sdr_byte(half: u16) -> u8 {
    let linear = half::f16::from_bits(half).to_f32();
    // Clamped to 0..1 first, so the cast can't overflow.
    (crate::color::srgb_encode(linear) * 255.0).round() as u8
}

/// The smallest rectangle that holds all of `rects`; `None` without any.
pub fn union(rects: impl IntoIterator<Item = Rect>) -> Option<Rect> {
    rects.into_iter().reduce(|a, b| Rect {
        left: a.left.min(b.left),
        top: a.top.min(b.top),
        right: a.right.max(b.right),
        bottom: a.bottom.max(b.bottom),
    })
}

/// The screens' pictures put together where the screens are on the
/// desktop, in one picture. Where no screen is, as beside a smaller screen,
/// it is black. The pixels are as each screen gave them;
/// [`Frame::match_screens`] makes one picture of them. `None` without any.
pub fn stitch(frames: Vec<Frame>) -> Option<Frame> {
    if frames.len() <= 1 {
        return frames.into_iter().next();
    }
    let bounds = union(frames.iter().map(Frame::bounds))?;
    let (width, height) = (bounds.width() as usize, bounds.height() as usize);
    let black = [0, 0, 0, HALF_FLOAT_ONE];
    let mut pixels = vec![black; width * height];
    for frame in &frames {
        let x = (frame.left - bounds.left) as usize;
        let y = (frame.top - bounds.top) as usize;
        for (row, line) in frame.pixels.chunks_exact(frame.width).enumerate() {
            let start = (y + row) * width + x;
            pixels[start..start + frame.width].copy_from_slice(line);
        }
    }
    Some(Frame {
        width,
        height,
        pixels,
        left: bounds.left,
        top: bounds.top,
        hdr: frames.iter().any(|f| f.hdr),
        sdr_white: None,
    })
}

/// One in half float.
const HALF_FLOAT_ONE: u16 = 0x3c00;

/// Windows smaller than this either way, such as a tool tip that has the
/// focus, are taken with the whole screen instead.
const MIN_WINDOW: i32 = 64;

/// How far a window may fall short of the screen's edges and still count
/// as filling it, as games in full screen can by a few pixels.
const FULL_SCREEN_SLACK: i32 = 8;

/// The part of `screen` to keep for a screenshot of the window at
/// `window`, or `None` to keep the whole screen: when the window is tiny,
/// off the screen, or (nearly) fills it anyway.
pub fn window_area(window: Rect, screen: Rect) -> Option<Rect> {
    let part = window.intersect(screen)?;
    let tiny = part.width() < MIN_WINDOW || part.height() < MIN_WINDOW;
    let fills = part.width() >= screen.width() - FULL_SCREEN_SLACK
        && part.height() >= screen.height() - FULL_SCREEN_SLACK;
    (!tiny && !fills).then_some(part)
}

/// Whether a window of class `class` is part of the Windows shell, such as
/// the desktop, the taskbar or the Start menu, rather than an app's.
pub fn is_shell_class(class: &str) -> bool {
    matches!(
        class,
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Windows.UI.Core.CoreWindow"
            | "XamlExplorerHostIslandWindow"
            | "MultitaskingViewFrame"
            | "TaskListThumbnailWnd"
            | "NotifyIconOverflowWindow"
            | "TopLevelWindowForOverflowXamlIsland"
    )
}

/// The name a screenshot is filed under: the game's own name from its
/// program file (`description`, else `product`), unless that is missing or
/// says nothing, such as a game engine's name; else the window's `title`;
/// else "Desktop", as for a screenshot of the desktop. Made fit for file
/// names.
pub fn game_name(description: &str, product: &str, title: &str) -> String {
    [description, product]
        .into_iter()
        .map(|name| clean_name(name, MAX_NAME))
        .find(|name| !is_generic(name))
        .or_else(|| Some(clean_name(title, MAX_NAME)).filter(|t| !t.is_empty()))
        .unwrap_or_else(|| "Desktop".to_owned())
}

/// Whether a program's name says nothing about which game it is.
fn is_generic(name: &str) -> bool {
    const GENERIC: [&str; 18] = [
        "",
        "game",
        "application",
        "app",
        "launcher",
        "client",
        "main",
        "player",
        "unity",
        "unity player",
        "unrealgame",
        "ue4game",
        "unreal engine",
        "bootstrappackagedgame",
        "java(tm) platform se binary",
        "openjdk platform binary",
        "microsoft windows operating system",
        // The frame around Windows Store apps.
        "application frame host",
    ];
    let name = name.to_lowercase();
    GENERIC.contains(&name.as_str())
        || name.rsplit_once('.').is_some_and(|(_, ext)| ext == "exe")
        || name.contains("-shipping")
}

/// The longest name a game gets in file and folder names, in characters.
const MAX_NAME: usize = 60;

/// `text` made fit for a Windows file or folder name: without the
/// characters Windows doesn't allow or trademark signs, on one line, at
/// most `max` characters, and not ending in a dot or a space, which
/// Windows doesn't allow either. May be empty.
fn clean_name(text: &str, max: usize) -> String {
    let name = text
        .chars()
        .filter(|c| !matches!(c, '\u{ae}' | '\u{2122}' | '\u{a9}'))
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let name: String = name.chars().take(max).collect();
    name.trim_end_matches(['.', ' ']).to_owned()
}

/// The folder a screenshot of `game` taken in `month` (year, month) goes
/// in: a subfolder named after the game and in it one for the month, such
/// as `2026-12`, as far as the options say so.
pub fn shot_folder(options: &Options, game: &str, (year, month): (u16, u16)) -> PathBuf {
    let mut folder = options.folder.clone();
    if options.game_folders {
        folder.push(game_folder(game));
    }
    if options.month_folders {
        folder.push(month_folder(year, month));
    }
    if options.keep_originals {
        folder.push(crate::ORIGINALS_FOLDER);
    }
    folder
}

/// The name of the folder for a month's screenshots: "2026-12".
pub fn month_folder(year: u16, month: u16) -> String {
    format!("{year:04}-{month:02}")
}

/// Whether `name` is a month's folder name, as [`month_folder`] makes.
pub fn is_month_folder(name: &str) -> bool {
    let b = name.as_bytes();
    b.len() == 7
        && b[4] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || c.is_ascii_digit())
        && matches!(name[5..].parse::<u8>(), Ok(1..=12))
}

/// The name of a game's folder: the game's name made fit for a folder.
fn game_folder(game: &str) -> String {
    let mut name = clean_name(game, MAX_NAME);
    if name.is_empty() {
        "Desktop".clone_into(&mut name);
    }
    // Names Windows keeps for devices, even with an extension.
    let stem = name.split('.').next().unwrap_or_default().to_uppercase();
    let numbered = stem.len() == 4
        && (stem.starts_with("COM") || stem.starts_with("LPT"))
        && stem.ends_with(|c: char| c.is_ascii_digit());
    if numbered || matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        name.push('_');
    }
    name
}

/// A file name for a screenshot of `game` (a game's name, usually) taken
/// at `time` (year, month, day, hour, minute, second), like Game Bar's:
/// "Game 2026-11-28 13-45-02".
pub fn file_stem(game: &str, time: [u16; 6]) -> String {
    let name = clean_name(game, MAX_NAME);
    let name = if name.is_empty() { "Screenshot" } else { &name };
    let [y, mo, d, h, mi, s] = time;
    format!("{name} {y:04}-{mo:02}-{d:02} {h:02}-{mi:02}-{s:02}")
}

/// How the desktop image is turned relative to the screen, as DXGI
/// reports for a monitor in portrait or upside down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rotation {
    None,
    /// The screen shows the image turned 90 degrees clockwise.
    Cw90,
    Cw180,
    Cw270,
}

/// Turns `pixels`, `width` by `height`, the way the screen shows them.
/// Returns the new width and height.
pub fn rotate<T: Copy>(
    pixels: &mut Vec<T>,
    width: usize,
    height: usize,
    rotation: Rotation,
) -> (usize, usize) {
    let (w, h) = match rotation {
        Rotation::None => return (width, height),
        Rotation::Cw180 => (width, height),
        Rotation::Cw90 | Rotation::Cw270 => (height, width),
    };
    // Where the pixel shown at `x`, `y` is in `pixels`.
    let source = |x: usize, y: usize| {
        let (sx, sy) = match rotation {
            Rotation::Cw90 => (y, height - 1 - x),
            Rotation::Cw180 => (width - 1 - x, height - 1 - y),
            Rotation::None | Rotation::Cw270 => (width - 1 - y, x),
        };
        sy * width + sx
    };
    let turned = (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| pixels[source(x, y)])
        .collect();
    *pixels = turned;
    (w, h)
}

/// The Windows side: capturing, cutting out and saving. Region capture
/// builds on `capture`, `Frame::crop` and `save` too.
#[cfg(windows)]
pub mod imp {
    use std::path::{Path, PathBuf};
    use std::sync::mpsc::sync_channel;
    use std::thread::JoinHandle;

    use windows::Win32::Foundation::{
        CloseHandle, E_ACCESSDENIED, E_FAIL, GENERIC_WRITE, HMODULE, HWND, LPARAM, POINT, RECT,
        WPARAM,
    };
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
    use windows::Win32::Graphics::Direct3D11::{
        D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ,
        D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
        D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
    };
    use windows::Win32::Graphics::Dwm::{
        DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
    };
    use windows::Win32::Graphics::Dxgi::Common::{
        DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020, DXGI_FORMAT_R16G16B16A16_FLOAT,
        DXGI_MODE_ROTATION_ROTATE90, DXGI_MODE_ROTATION_ROTATE180, DXGI_MODE_ROTATION_ROTATE270,
    };
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_NOT_CURRENTLY_AVAILABLE,
        DXGI_ERROR_SESSION_DISCONNECTED, DXGI_ERROR_UNSUPPORTED, DXGI_ERROR_WAIT_TIMEOUT,
        DXGI_OUTDUPL_FRAME_INFO, IDXGIAdapter1, IDXGIFactory1, IDXGIOutput, IDXGIOutput5,
        IDXGIOutput6, IDXGIOutputDuplication, IDXGIResource,
    };
    use windows::Win32::Graphics::Gdi::{
        HMONITOR, MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint, MonitorFromWindow,
    };
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_ContainerFormatWmp, GUID_WICPixelFormat24bppBGR,
        GUID_WICPixelFormat64bppRGBAHalf, IWICBitmapFrameEncode, IWICImagingFactory,
        WICBitmapEncoderNoCache,
    };
    use windows::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
    };
    use windows::Win32::System::Com::StructuredStorage::{
        IPropertyBag2, PROPBAG2, PROPVAR_CHANGE_FLAGS, PROPVARIANT, PropVariantChangeType,
    };
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    };
    use windows::Win32::System::SystemInformation::GetLocalTime;
    use windows::Win32::System::Threading::{
        GetCurrentProcessId, GetCurrentThreadId, OpenProcess, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };
    use windows::Win32::System::Variant::{VARIANT, VT_LPWSTR};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey,
        UnregisterHotKey, VK_SNAPSHOT,
    };
    use windows::Win32::UI::Shell::{FOLDERID_Pictures, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    use windows::Win32::UI::WindowsAndMessaging::{
        GA_ROOT, GetAncestor, GetClassNameW, GetCursorPos, GetForegroundWindow, GetMessageW,
        GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, MSG, PM_NOREMOVE,
        PeekMessageW, PostThreadMessageW, WM_HOTKEY, WM_QUIT, WM_USER,
    };
    use windows::core::{GUID, HSTRING, Interface, PCWSTR, PWSTR, w};

    use super::{
        Area, Frame, Options, Rect, Rotation, Screen, Shortcut, Shot, Taken, Target, check_folder,
        check_not_black, file_stem, game_name, is_black, is_shell_class, rotate, shot_folder,
        window_area,
    };

    /// The hotkeys' ids, one for each shortcut, as each has a thread.
    pub const HOTKEY_ID: i32 = 1;
    pub const REGION_HOTKEY_ID: i32 = 2;

    /// A thread that owns the registered hotkey and waits for presses.
    pub struct HotkeyThread {
        id: u32,
        handle: Option<JoinHandle<()>>,
    }

    impl HotkeyThread {
        /// Calls `press` on the thread on each press. Windows lets the
        /// thread that gets a hotkey bring its windows to the front, as the
        /// region overlay needs.
        pub fn start_with(
            shortcut: Shortcut,
            hotkey_id: i32,
            mut press: impl FnMut() + Send + 'static,
        ) -> Result<Self, String> {
            let modifiers = match shortcut {
                Shortcut::Off => return Err("No shortcut".to_owned()),
                Shortcut::CtrlShiftPrintScreen => MOD_CONTROL | MOD_SHIFT,
                Shortcut::CtrlPrintScreen => MOD_CONTROL,
                Shortcut::ShiftPrintScreen => MOD_SHIFT,
                Shortcut::CtrlAltPrintScreen => MOD_CONTROL | MOD_ALT,
            };
            let (ready, registered) = sync_channel(1);
            let handle = std::thread::spawn(move || {
                // SAFETY: plain Win32 calls on this thread's own queue and
                // hotkey.
                unsafe {
                    // Makes the thread's message queue, so a quit message
                    // can't arrive before there is one.
                    let mut msg = MSG::default();
                    let _ = PeekMessageW(&raw mut msg, None, WM_USER, WM_USER, PM_NOREMOVE);
                    let modifiers = HOT_KEY_MODIFIERS(modifiers.0 | MOD_NOREPEAT.0);
                    let result =
                        RegisterHotKey(None, hotkey_id, modifiers, u32::from(VK_SNAPSHOT.0));
                    let ok = result.is_ok();
                    let _ = ready.send(result.map(|()| GetCurrentThreadId()));
                    if !ok {
                        return;
                    }
                    while GetMessageW(&raw mut msg, None, 0, 0).as_bool() {
                        if msg.message == WM_HOTKEY {
                            press();
                        }
                    }
                    let _ = UnregisterHotKey(None, hotkey_id);
                }
            });
            if let Ok(Ok(id)) = registered.recv() {
                Ok(Self {
                    id,
                    handle: Some(handle),
                })
            } else {
                let _ = handle.join();
                Err(format!(
                    "{} is taken by another app. Choose another shortcut.",
                    shortcut.label()
                ))
            }
        }

        pub fn stop(&mut self) {
            // SAFETY: posts to the thread started above, which then ends.
            unsafe {
                let _ = PostThreadMessageW(self.id, WM_QUIT, WPARAM(0), LPARAM(0));
            }
            if let Some(handle) = self.handle.take() {
                let _ = handle.join();
            }
        }
    }

    /// Makes this thread see windows and screens in physical pixels, as
    /// desktop duplication gives them, also in a process that isn't DPI
    /// aware, such as the command line's.
    pub fn dpi_aware() {
        use windows::Win32::UI::HiDpi::{
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext,
        };
        // SAFETY: changes only this thread's DPI awareness.
        unsafe {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
    }

    /// The user's Pictures folder, wherever it was moved, e.g. to OneDrive.
    pub fn pictures() -> Option<PathBuf> {
        // SAFETY: the returned string is copied, then freed as documented.
        unsafe {
            let path = SHGetKnownFolderPath(&FOLDERID_Pictures, KF_FLAG_DEFAULT, None).ok()?;
            let text = path.to_string().ok();
            CoTaskMemFree(Some(path.0 as *const _));
            text.map(PathBuf::from)
        }
    }

    /// Takes a screenshot of `target` as the options say and saves it as
    /// JPEG XR.
    pub fn take(target: Target, options: &Options) -> Taken {
        check_folder(options)?;
        dpi_aware();
        // SAFETY: initializes COM for this thread, as WIC needs; the window
        // calls only read.
        let (monitor, window) = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            match target {
                Target::Foreground => {
                    let front = GetForegroundWindow();
                    (
                        MonitorFromWindow(front, MONITOR_DEFAULTTOPRIMARY),
                        app_window(front),
                    )
                }
                Target::Pointer => {
                    let mut point = POINT::default();
                    let _ = GetCursorPos(&raw mut point);
                    (MonitorFromPoint(point, MONITOR_DEFAULTTOPRIMARY), None)
                }
            }
        };
        if options.area == Area::All {
            let frame = capture_all()?;
            check_not_black(&frame)?;
            return save(frame, options, game_of(window), Area::All);
        }
        let screen = capture(monitor)?;
        // Judged on the whole screen: a window that really is black, as a
        // game fading out, is still saved.
        check_not_black(&screen)?;
        let cut = window
            .filter(|_| options.area == Area::Window)
            .and_then(window_rect)
            .and_then(|rect| window_area(rect, screen.bounds()))
            .and_then(|rect| screen.crop(rect));
        let (frame, area) = match cut {
            Some(frame) => (frame, Area::Window),
            None => (screen, Area::Screen),
        };
        save(frame, options, game_of(window), area)
    }

    /// Saves `frame` as a JPEG XR file named after `game` and the time, in
    /// the folder the options give for them (see `shot_folder`), which is
    /// made if need be. Returns the shot, with `hdr` as the file was
    /// written (see the fallback below).
    /// The shutter sounds once the folder is there, before the file is
    /// encoded, so it comes right away but not for a capture that can't
    /// be kept. The frame is then kept in memory for converting the
    /// screenshot (see `fresh`).
    pub fn save(frame: Frame, options: &Options, game: String, area: Area) -> Result<Shot, String> {
        // SAFETY: fills a plain struct.
        let now = unsafe { GetLocalTime() };
        let folder = &shot_folder(options, &game, (now.wYear, now.wMonth));
        std::fs::create_dir_all(folder)
            .map_err(|e| format!("Can't make {}: {e}", folder.display()))?;
        crate::capture::sound::shutter();
        let stem = file_stem(
            &game,
            [
                now.wYear,
                now.wMonth,
                now.wDay,
                now.wHour,
                now.wMinute,
                now.wSecond,
            ],
        );
        let mut path = folder.join(format!("{stem}.jxr"));
        let mut n = 2;
        while path.exists() {
            path = folder.join(format!("{stem} ({n}).jxr"));
            n += 1;
        }
        // Written under another name first, so a watch folder or the app
        // never sees half a file.
        let partial = path.with_extension("jxr.partial");
        // SAFETY: COM was initialized on this thread by `take` or the
        // caller; a second call is harmless.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let mut frame = frame;
        let mut written = save_jxr(&frame, &partial);
        if written.is_err() && !frame.hdr {
            // Should Windows not take 8-bit pixels, the half floats keep
            // the picture all the same, only read as HDR.
            let _ = std::fs::remove_file(&partial);
            frame.hdr = true;
            written = save_jxr(&frame, &partial);
        }
        if let Err(e) = written {
            let _ = std::fs::remove_file(&partial);
            return Err(format!("Couldn't save the screenshot: {}", e.message()));
        }
        std::fs::rename(&partial, &path).map_err(|e| {
            let _ = std::fs::remove_file(&partial);
            format!("Couldn't save the screenshot: {e}")
        })?;
        let hdr = frame.hdr;
        super::fresh::keep(&path, frame);
        Ok(Shot {
            path,
            game,
            hdr,
            area,
        })
    }

    /// `window`'s top-level window, if it is an app's window a screenshot
    /// can show: not the desktop, the taskbar or another part of the
    /// shell, not hdrshot's own, and not minimized or hidden.
    pub fn app_window(window: HWND) -> Option<HWND> {
        if window.is_invalid() {
            return None;
        }
        // SAFETY: Win32 calls that only read about the window; the buffers'
        // lengths are passed with them.
        unsafe {
            let root = GetAncestor(window, GA_ROOT);
            let window = if root.is_invalid() { window } else { root };
            if !IsWindowVisible(window).as_bool() || IsIconic(window).as_bool() {
                return None;
            }
            // E.g. on another virtual desktop, or a suspended store app.
            let mut cloaked = 0u32;
            let is_cloaked = DwmGetWindowAttribute(
                window,
                DWMWA_CLOAKED,
                (&raw mut cloaked).cast(),
                size_of::<u32>() as u32,
            )
            .is_ok()
                && cloaked != 0;
            let mut process = 0;
            GetWindowThreadProcessId(window, Some(&raw mut process));
            let mut class = [0u16; 256];
            let len = GetClassNameW(window, &mut class);
            let class = String::from_utf16_lossy(&class[..len.max(0) as usize]);
            let own = process == GetCurrentProcessId();
            (!is_cloaked && !own && !is_shell_class(&class)).then_some(window)
        }
    }

    /// Where `window` shows on the desktop, in physical pixels, without the
    /// invisible borders Windows adds for resizing.
    pub fn window_rect(window: HWND) -> Option<Rect> {
        let mut rect = RECT::default();
        // SAFETY: the struct's size is passed with it. hdrshot is aware of
        // each screen's scale (winit sets it up), and the frame bounds are
        // in physical pixels regardless, as the screens' places are.
        unsafe {
            DwmGetWindowAttribute(
                window,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                (&raw mut rect).cast(),
                size_of::<RECT>() as u32,
            )
            .ok()?;
        }
        Some(Rect {
            left: rect.left,
            top: rect.top,
            right: rect.right,
            bottom: rect.bottom,
        })
    }

    /// The name to file a screenshot of `window` under (see `game_name`);
    /// "Desktop" without one.
    pub fn game_of(window: Option<HWND>) -> String {
        let Some(window) = window else {
            return game_name("", "", "");
        };
        let (description, product) = program_names(window).unwrap_or_default();
        game_name(&description, &product, &window_title(window))
    }

    fn window_title(window: HWND) -> String {
        let mut text = [0u16; 256];
        // SAFETY: the buffer's length is passed with it.
        let len = unsafe { GetWindowTextW(window, &mut text) };
        let title = String::from_utf16_lossy(&text[..len.max(0) as usize]);
        // The desktop itself.
        if title == "Program Manager" {
            String::new()
        } else {
            title
        }
    }

    /// The description and product name in the version information of the
    /// program that shows `window`, e.g. the game's name. `None` when it
    /// can't be read, as for a game that runs as administrator.
    fn program_names(window: HWND) -> Option<(String, String)> {
        // SAFETY: the process handle is closed after use; the version data
        // outlives the pointers into it, which VerQueryValueW returns with
        // their lengths.
        unsafe {
            let mut process = 0;
            GetWindowThreadProcessId(window, Some(&raw mut process));
            if process == 0 {
                return None;
            }
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?;
            let mut path = [0u16; 1024];
            let mut len = path.len() as u32;
            let named = QueryFullProcessImageNameW(
                handle,
                PROCESS_NAME_WIN32,
                PWSTR(path.as_mut_ptr()),
                &raw mut len,
            );
            let _ = CloseHandle(handle);
            named.ok()?;
            let file = PCWSTR(path.as_ptr());
            let size = GetFileVersionInfoSizeW(file, None);
            if size == 0 {
                return None;
            }
            // In u32s, so the values inside are aligned for reading.
            let mut data = vec![0u32; (size as usize).div_ceil(4)];
            GetFileVersionInfoW(file, None, size, data.as_mut_ptr().cast()).ok()?;
            let block = data.as_ptr().cast::<std::ffi::c_void>();
            let mut languages = Vec::new();
            let mut value = std::ptr::null_mut();
            let mut len = 0u32;
            if VerQueryValueW(
                block,
                w!("\\VarFileInfo\\Translation"),
                &raw mut value,
                &raw mut len,
            )
            .as_bool()
                && !value.is_null()
            {
                let pairs = std::slice::from_raw_parts(value as *const [u16; 2], len as usize / 4);
                languages.extend(pairs.iter().map(|[l, c]| format!("{l:04x}{c:04x}")));
            }
            // US English, as most programs have, in Unicode and Windows'
            // Western code page.
            languages.extend(["040904b0".to_owned(), "040904e4".to_owned()]);
            let text = |key: &str| {
                languages.iter().find_map(|language| {
                    let name = HSTRING::from(format!("\\StringFileInfo\\{language}\\{key}"));
                    let mut value = std::ptr::null_mut();
                    let mut len = 0u32;
                    if !VerQueryValueW(block, &name, &raw mut value, &raw mut len).as_bool()
                        || value.is_null()
                        || len == 0
                    {
                        return None;
                    }
                    let chars = std::slice::from_raw_parts(value as *const u16, len as usize);
                    let end = chars.iter().position(|&c| c == 0).unwrap_or(chars.len());
                    Some(String::from_utf16_lossy(&chars[..end]))
                })
            };
            Some((
                text("FileDescription").unwrap_or_default(),
                text("ProductName").unwrap_or_default(),
            ))
        }
    }

    /// Says what went wrong in words.
    fn describe(e: &windows::core::Error) -> String {
        let code = e.code();
        if code == E_ACCESSDENIED {
            "Windows doesn't allow screenshots right now, e.g. while a UAC prompt or \
             the lock screen shows"
                .to_owned()
        } else if code == DXGI_ERROR_UNSUPPORTED {
            "Windows can't capture this screen with this graphics driver. On a laptop \
             with two graphics chips, set hdrshot to Power saving under Settings > \
             System > Display > Graphics."
                .to_owned()
        } else if code == DXGI_ERROR_NOT_CURRENTLY_AVAILABLE {
            "Too many apps are capturing the screen right now".to_owned()
        } else if code == DXGI_ERROR_SESSION_DISCONNECTED || code == DXGI_ERROR_ACCESS_LOST {
            "The screen changed while taking the screenshot. Try again.".to_owned()
        } else {
            format!("Couldn't capture the screen: {}", e.message())
        }
    }

    /// One in half float.
    const HALF_ONE: u16 = 0x3c00;

    /// How long to wait for the screen to show a new frame. A game shows
    /// one every few milliseconds; a still desktop may show none.
    const FRAME_WAIT_MS: u32 = 250;

    /// How long to wait before each new try when a capture is only black:
    /// about a second in all.
    const BLACK_RETRY_MS: [u64; 4] = [50, 150, 300, 500];

    /// No new try starts after this long, as each capture of a still
    /// screen can wait up to a second for a frame (see `newest_frame`).
    const BLACK_RETRY_LIMIT: std::time::Duration = std::time::Duration::from_secs(2);

    /// The picture `monitor` shows, the whole screen, turned the way it
    /// shows it and placed where the screen is on the desktop.
    pub fn capture(monitor: HMONITOR) -> Result<Frame, String> {
        let start = std::time::Instant::now();
        let mut frame = capture_screen(monitor).map_err(|e| describe(&e))?;
        // Should a capture still come out only black, every pixel zero,
        // though the screen shows something (#74), a fresh capture a moment
        // later has the real picture. A screen that really is black, as a
        // game's loading screen, just takes a second or two longer.
        for wait in BLACK_RETRY_MS {
            if !is_black(&frame.pixels) || start.elapsed() >= BLACK_RETRY_LIMIT {
                break;
            }
            super::history::black_retry();
            std::thread::sleep(std::time::Duration::from_millis(wait));
            frame = capture_screen(monitor).map_err(|e| describe(&e))?;
        }
        Ok(frame)
    }

    /// Every screen's picture, each turned the way it shows it and
    /// placed where the screen is on the desktop. They are captured at the
    /// same time, so that a game on one screen and a chat on another match.
    pub fn capture_screens() -> Result<Vec<(Frame, HMONITOR)>, String> {
        // SAFETY: plain DXGI enumeration.
        let monitors = unsafe { screens() }.map_err(|e| describe(&e))?;
        // As numbers, as handles can't go to other threads; they stay valid
        // as long as the screens are there.
        let handles: Vec<isize> = monitors.iter().map(|m| m.0 as isize).collect();
        let frames: Vec<Result<Frame, String>> = std::thread::scope(|scope| {
            // Collected first: iterators are lazy, so joining in the same
            // chain would capture one screen after another.
            #[expect(
                clippy::needless_collect,
                reason = "every thread must start before the first join"
            )]
            let threads: Vec<_> = handles
                .iter()
                .map(|&m| {
                    scope.spawn(move || {
                        // Each thread sees screens in physical pixels too.
                        dpi_aware();
                        capture(HMONITOR(m as *mut _))
                    })
                })
                .collect();
            threads
                .into_iter()
                .map(|t| {
                    t.join()
                        .unwrap_or_else(|_| Err("Couldn't capture a screen".to_owned()))
                })
                .collect()
        });
        frames
            .into_iter()
            .zip(monitors)
            .map(|(frame, monitor)| frame.map(|f| (f, monitor)))
            .collect()
    }

    /// All screens in one picture (see `stitch`).
    pub fn capture_all() -> Result<Frame, String> {
        let frames: Vec<Frame> = capture_screens()?.into_iter().map(|(f, _)| f).collect();
        let screens: Vec<Screen> = frames.iter().map(Frame::screen).collect();
        let mut all = super::stitch(frames).ok_or_else(|| "No screen found".to_owned())?;
        all.match_screens(&screens);
        Ok(all)
    }

    /// Each screen attached to the desktop: its name, size, whether HDR is
    /// on, bits per color and peak brightness, as Windows reports them.
    pub fn screens_report() -> Vec<String> {
        let mut lines = Vec::new();
        // SAFETY: plain DXGI enumeration.
        unsafe {
            let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else {
                return lines;
            };
            // A screen can be listed under both chips of a laptop (#74):
            // report it once, as `screens` does.
            let mut seen = Vec::new();
            let mut a = 0;
            while let Ok(adapter) = factory.EnumAdapters1(a) {
                let mut o = 0;
                while let Ok(output) = adapter.EnumOutputs(o) {
                    o += 1;
                    let Ok(desc) = output.GetDesc() else { continue };
                    if !desc.AttachedToDesktop.as_bool() || seen.contains(&desc.Monitor) {
                        continue;
                    }
                    seen.push(desc.Monitor);
                    let name = String::from_utf16_lossy(&desc.DeviceName)
                        .trim_end_matches('\0')
                        .to_owned();
                    let r = desc.DesktopCoordinates;
                    use std::fmt::Write as _;
                    let mut line = format!("{name}: {}×{}", r.right - r.left, r.bottom - r.top);
                    match output.cast::<IDXGIOutput6>().and_then(|o| o.GetDesc1()) {
                        Ok(d) => {
                            let hdr = d.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020;
                            let _ = write!(
                                line,
                                ", HDR {}, {}-bit, up to {} nits",
                                if hdr { "on" } else { "off" },
                                d.BitsPerColor,
                                d.MaxLuminance.round()
                            );
                        }
                        Err(_) => line.push_str(", HDR unknown"),
                    }
                    lines.push(line);
                }
                a += 1;
            }
        }
        lines
    }

    /// The screens that show part of the desktop.
    unsafe fn screens() -> windows::core::Result<Vec<HMONITOR>> {
        // SAFETY: plain DXGI enumeration.
        unsafe {
            let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
            let mut monitors = Vec::new();
            let mut a = 0;
            while let Ok(adapter) = factory.EnumAdapters1(a) {
                let mut o = 0;
                while let Ok(output) = adapter.EnumOutputs(o) {
                    let desc = output.GetDesc()?;
                    if desc.AttachedToDesktop.as_bool() && !monitors.contains(&desc.Monitor) {
                        monitors.push(desc.Monitor);
                    }
                    o += 1;
                }
                a += 1;
            }
            if monitors.is_empty() {
                return Err(windows::core::Error::new(E_FAIL, "No screen found"));
            }
            Ok(monitors)
        }
    }

    fn capture_screen(monitor: HMONITOR) -> windows::core::Result<Frame> {
        // SAFETY: COM calls on objects made here; the mapped memory is
        // read within its row pitch and unmapped before it's released.
        unsafe {
            let mut candidates = find_outputs(monitor)?.into_iter();
            let (output, device, context, duplication) = loop {
                // `find_outputs` gives at least one, and the last one's
                // error is returned rather than going on.
                let Some((adapter, output)) = candidates.next() else {
                    return Err(missing("screen"));
                };
                match duplicate(&adapter, &output) {
                    Ok((device, context, duplication)) => {
                        break (output, device, context, duplication);
                    }
                    // Another chip may list the same screen and be the one
                    // that can capture it (see `find_outputs`).
                    Err(_) if candidates.len() > 0 => {}
                    Err(e) => return Err(e),
                }
            };
            // Where the screen is on the desktop, as shown, so turned
            // like the picture once `rotate` has turned it.
            let place = output.GetDesc()?.DesktopCoordinates;
            // HDR shows in the PQ (ST 2084) color space. When Windows can't
            // say, as before Windows 10 version 1803, no warning is better
            // than a wrong one.
            let hdr = output
                .cast::<IDXGIOutput6>()
                .and_then(|o| o.GetDesc1())
                .map_or(true, |d| {
                    d.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020
                });
            let sdr_white = hdr
                .then(|| super::region::imp::sdr_white(monitor))
                .flatten()
                .map(|white| white * crate::color::SCRGB_WHITE_NITS);
            let rotation = match duplication.GetDesc().Rotation {
                DXGI_MODE_ROTATION_ROTATE90 => Rotation::Cw90,
                DXGI_MODE_ROTATION_ROTATE180 => Rotation::Cw180,
                DXGI_MODE_ROTATION_ROTATE270 => Rotation::Cw270,
                _ => Rotation::None,
            };
            let staging = newest_frame(&duplication, &device, &context)?;
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            staging.GetDesc(&raw mut desc);
            if desc.Format != DXGI_FORMAT_R16G16B16A16_FLOAT {
                return Err(windows::core::Error::new(
                    E_FAIL,
                    "Windows gave the screen in a format other than 16-bit float",
                ));
            }
            let (width, height) = (desc.Width as usize, desc.Height as usize);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&raw mut mapped))?;
            let mut pixels = Vec::with_capacity(width * height);
            for y in 0..height {
                let row = (mapped.pData as *const u8).add(y * mapped.RowPitch as usize);
                #[expect(clippy::cast_ptr_alignment, reason = "Direct3D aligns mapped rows")]
                let row = std::slice::from_raw_parts(row.cast::<[u16; 4]>(), width);
                // The alpha channel means nothing on a screen.
                pixels.extend(row.iter().map(|&[r, g, b, _]| [r, g, b, HALF_ONE]));
            }
            context.Unmap(&staging, 0);
            let (width, height) = rotate(&mut pixels, width, height, rotation);
            Ok(Frame {
                width,
                height,
                pixels,
                left: place.left,
                top: place.top,
                hdr,
                sdr_white,
            })
        }
    }

    /// The error for a Windows call that succeeded without giving `what`.
    fn missing(what: &str) -> windows::core::Error {
        windows::core::Error::new(E_FAIL, format!("Windows gave no {what}"))
    }

    /// A device on `adapter` and a duplication of `output` on it, which
    /// gives the screen's picture in 16-bit float.
    unsafe fn duplicate(
        adapter: &IDXGIAdapter1,
        output: &IDXGIOutput,
    ) -> windows::core::Result<(ID3D11Device, ID3D11DeviceContext, IDXGIOutputDuplication)> {
        // SAFETY: COM calls on objects made here or passed in.
        unsafe {
            let output: IDXGIOutput5 = output.cast().map_err(|_| {
                windows::core::Error::new(
                    E_FAIL,
                    "HDR screenshots need Windows 10 version 1703 or later",
                )
            })?;
            let mut device: Option<ID3D11Device> = None;
            let mut context: Option<ID3D11DeviceContext> = None;
            D3D11CreateDevice(
                adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&raw mut device),
                None,
                Some(&raw mut context),
            )?;
            let (Some(device), Some(context)) = (device, context) else {
                return Err(missing("Direct3D device"));
            };
            // Float even when HDR is off: Windows converts the desktop.
            let duplication =
                output.DuplicateOutput1(&device, 0, &[DXGI_FORMAT_R16G16B16A16_FLOAT])?;
            Ok((device, context, duplication))
        }
    }

    /// The graphics adapters and outputs that show `monitor`, in Windows'
    /// order. On a laptop with two graphics chips, such as Intel and
    /// NVIDIA, the screen can be listed under both, and only the chip it is
    /// wired to can capture it, so each is tried in turn. When none lists
    /// it, the first screen on the desktop.
    unsafe fn find_outputs(
        monitor: HMONITOR,
    ) -> windows::core::Result<Vec<(IDXGIAdapter1, IDXGIOutput)>> {
        // SAFETY: plain DXGI enumeration.
        unsafe {
            let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
            let mut found = Vec::new();
            let mut first = None;
            let mut a = 0;
            while let Ok(adapter) = factory.EnumAdapters1(a) {
                let mut o = 0;
                while let Ok(output) = adapter.EnumOutputs(o) {
                    let desc = output.GetDesc()?;
                    if desc.Monitor == monitor {
                        found.push((adapter.clone(), output));
                    } else if first.is_none() && desc.AttachedToDesktop.as_bool() {
                        first = Some((adapter.clone(), output));
                    }
                    o += 1;
                }
                a += 1;
            }
            if found.is_empty() {
                found.extend(first);
            }
            if found.is_empty() {
                return Err(windows::core::Error::new(E_FAIL, "No screen found"));
            }
            Ok(found)
        }
    }

    /// Copies the screen's picture into a texture the CPU can read. A
    /// frame Windows doesn't mark as presented (no present time or no
    /// accumulated frames), which the first one can be, may hold no picture
    /// at all, only black (#74; FFmpeg's ddagrab never uses such frames
    /// either), so this waits up to a second for one that was presented and
    /// keeps the other only when none comes, as on a still desktop.
    unsafe fn newest_frame(
        duplication: &IDXGIOutputDuplication,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
    ) -> windows::core::Result<ID3D11Texture2D> {
        // SAFETY: each acquired frame is released before the next.
        unsafe {
            let mut staging: Option<ID3D11Texture2D> = None;
            for _ in 0..4 {
                let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
                let mut resource: Option<IDXGIResource> = None;
                match duplication.AcquireNextFrame(FRAME_WAIT_MS, &raw mut info, &raw mut resource)
                {
                    Ok(()) => {}
                    Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => continue,
                    Err(e) => return Err(e),
                }
                let presented = info.LastPresentTime != 0 && info.AccumulatedFrames != 0;
                let copied = match resource {
                    Some(resource) if presented || staging.is_none() => {
                        let texture: ID3D11Texture2D = resource.cast()?;
                        let mut desc = D3D11_TEXTURE2D_DESC::default();
                        texture.GetDesc(&raw mut desc);
                        // A frame that wasn't presented can even come in
                        // another format, so the copy of a presented one
                        // gets a texture that fits it: copying between
                        // textures that differ does nothing.
                        let fits = staging.as_ref().is_some_and(|s| {
                            let mut have = D3D11_TEXTURE2D_DESC::default();
                            s.GetDesc(&raw mut have);
                            (have.Width, have.Height, have.Format)
                                == (desc.Width, desc.Height, desc.Format)
                        });
                        if !fits {
                            staging = None;
                            desc.Usage = D3D11_USAGE_STAGING;
                            desc.BindFlags = 0;
                            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
                            desc.MiscFlags = 0;
                            desc.MipLevels = 1;
                            desc.ArraySize = 1;
                            device.CreateTexture2D(
                                &raw const desc,
                                None,
                                Some(&raw mut staging),
                            )?;
                        }
                        context.CopyResource(
                            staging.as_ref().ok_or_else(|| missing("copy"))?,
                            &texture,
                        );
                        true
                    }
                    _ => false,
                };
                duplication.ReleaseFrame()?;
                if presented && copied {
                    break;
                }
            }
            staging.ok_or_else(|| {
                windows::core::Error::new(
                    DXGI_ERROR_WAIT_TIMEOUT,
                    "The screen didn't show a picture in time",
                )
            })
        }
    }

    /// Saves `frame` as a lossless JPEG XR file with Windows' own encoder,
    /// the format Game Bar saves HDR screenshots in: half floats for an HDR
    /// screen, 8-bit sRGB for an SDR one.
    fn save_jxr(frame: &Frame, path: &Path) -> windows::core::Result<()> {
        // SAFETY: COM calls on objects made here; the pixels outlive them.
        unsafe {
            let factory: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let stream = factory.CreateStream()?;
            let name = HSTRING::from(path.as_os_str());
            stream.InitializeFromFilename(PCWSTR(name.as_ptr()), GENERIC_WRITE.0)?;
            let encoder = factory.CreateEncoder(&GUID_ContainerFormatWmp, std::ptr::null())?;
            encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
            let mut encode: Option<IWICBitmapFrameEncode> = None;
            let mut options: Option<IPropertyBag2> = None;
            encoder.CreateNewFrame(&raw mut encode, &raw mut options)?;
            let encode = encode.ok_or_else(|| missing("JPEG XR frame"))?;
            if let Some(options) = &options {
                // 1.0 is lossless.
                let name = PROPBAG2 {
                    pstrName: PWSTR(w!("ImageQuality").as_ptr().cast_mut()),
                    ..Default::default()
                };
                options.Write(1, &raw const name, &VARIANT::from(1.0f32))?;
            }
            encode.Initialize(options.as_ref())?;
            encode.SetSize(frame.width as u32, frame.height as u32)?;
            // A screen with HDR off shows 8-bit SDR: saved as that, so
            // the file is an SDR picture. (Game Bar saves a PNG then.)
            let (wanted, sdr): (GUID, Vec<u8>) = if frame.hdr {
                (GUID_WICPixelFormat64bppRGBAHalf, Vec::new())
            } else {
                (GUID_WICPixelFormat24bppBGR, frame.sdr_bgr())
            };
            let mut format = wanted;
            encode.SetPixelFormat(&raw mut format)?;
            if format != wanted {
                return Err(windows::core::Error::new(
                    DXGI_ERROR_UNSUPPORTED,
                    "Windows' JPEG XR encoder doesn't take the screen's pixels",
                ));
            }
            if let Some(white) = frame.sdr_white {
                // The picture is worth keeping without it.
                let _ = set_sdr_white(&encode, white);
            }
            let (bytes, size) = if frame.hdr {
                let bytes = std::slice::from_raw_parts(
                    frame.pixels.as_ptr().cast::<u8>(),
                    frame.pixels.len() * 8,
                );
                (bytes, 8)
            } else {
                (sdr.as_slice(), 3)
            };
            let stride = frame.width as u32 * size;
            // In bands, as WIC limits the size of one call.
            let band = (16 * 1024 * 1024 / stride as usize).max(1);
            for rows in bytes.chunks(band * stride as usize) {
                encode.WritePixels(rows.len() as u32 / stride, stride, rows)?;
            }
            encode.Commit()?;
            encoder.Commit()?;
            Ok(())
        }
    }

    /// Notes the screen's SDR white, `white` nits, in the file's metadata
    /// (see `screen_white`).
    unsafe fn set_sdr_white(
        encode: &IWICBitmapFrameEncode,
        white: f32,
    ) -> windows::core::Result<()> {
        // SAFETY: COM calls on a live object with values made here.
        unsafe {
            // XMP takes an LPWSTR, but not the BSTR a string converts to.
            let text = PROPVARIANT::from(white.to_string().as_str());
            let mut value = PROPVARIANT::default();
            PropVariantChangeType(
                &raw mut value,
                &raw const text,
                PROPVAR_CHANGE_FLAGS(0),
                VT_LPWSTR,
            )?;
            let name = HSTRING::from(crate::screen_white::wic_query());
            encode
                .GetMetadataQueryWriter()?
                .SetMetadataByName(&name, &raw const value)
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Windows' encoder writes a file that hdrshot reads back as the
        /// same HDR picture.
        #[test]
        fn jxr_round_trip() {
            // SAFETY: initializes COM for this test thread.
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let half = |v: f32| {
                // Exact for these values: 0.5, 1, 4.
                match v {
                    0.5 => 0x3800,
                    1.0 => 0x3c00,
                    _ => 0x4400,
                }
            };
            let (width, height) = (16, 8);
            let pixels = (0..width * height)
                .map(|i| {
                    let v = [0.5, 1.0, 4.0][i % 3];
                    [half(v), half(1.0), half(0.5), HALF_ONE]
                })
                .collect();
            let frame = Frame {
                width,
                height,
                pixels,
                left: 0,
                top: 0,
                hdr: true,
                sdr_white: Some(416.0),
            };
            let path =
                std::env::temp_dir().join(format!("hdrshot-shot-{}.jxr", std::process::id()));
            save_jxr(&frame, &path).unwrap();
            let bytes = std::fs::read(&path).unwrap();
            let image = crate::decode::decode(&bytes).unwrap();
            let _ = std::fs::remove_file(&path);
            assert_eq!((image.width, image.height), (16, 8));
            assert_eq!(image.screen_white, Some(416.0));
            for (i, p) in image.pixels.iter().enumerate() {
                let v = [0.5, 1.0, 4.0][i % 3];
                assert!((p[0] - v).abs() < 1e-3, "{p:?} at {i}");
                assert!((p[1] - 1.0).abs() < 1e-3 && (p[2] - 0.5).abs() < 1e-3);
            }
        }

        /// A desktop on an HDR screen, saved as a screenshot, gives an SDR
        /// picture with the desktop's own colors (#113), from the file as
        /// well as from memory.
        #[test]
        fn sdr_of_a_screenshot_is_the_desktop() {
            // SAFETY: initializes COM for this test thread.
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let _lock = crate::capture::fresh::TEST_LOCK
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let gray = |i: usize| (i % 256) as u8;
            let pixels = (0..64 * 16)
                .map(|i| {
                    let linear = crate::color::srgb_decode(f32::from(gray(i)) / 255.0);
                    let half = half::f16::from_f32(linear * 3.0).to_bits();
                    [half, half, half, HALF_ONE]
                })
                .collect();
            let frame = Frame {
                width: 64,
                height: 16,
                pixels,
                left: 0,
                top: 0,
                hdr: true,
                sdr_white: Some(240.0),
            };
            let dir = std::env::temp_dir().join(format!("hdrshot-sdr-{}", std::process::id()));
            let options = Options {
                folder: dir.clone(),
                ..Default::default()
            };
            let path = save(frame, &options, "Sdr".to_owned(), Area::Screen)
                .unwrap()
                .path;
            let input = crate::InputOptions::default();
            let images = [
                crate::input::decode_file(&path, &input).unwrap(),
                crate::capture::fresh::image(&path).unwrap(),
            ];
            let _ = std::fs::remove_dir_all(&dir);
            for image in images {
                let levels = crate::light_levels(&image);
                let rgb = crate::encode::sdr_rgb8(&image, &levels, &crate::SdrOptions::default());
                let want: Vec<u8> = (0..64 * 16).flat_map(|i| [gray(i); 3]).collect();
                assert_eq!(rgb, want);
            }
        }

        /// The picture kept in memory for converting a screenshot just
        /// taken is exactly what its JPEG XR file decodes to, for any
        /// colors a screen shows: negative ones outside sRGB, tiny ones and
        /// highlights. A screen with HDR off saves an 8-bit SDR file, and
        /// the kept picture is that SDR picture too.
        #[test]
        fn kept_picture_is_the_saved_file() {
            let _lock = crate::capture::fresh::TEST_LOCK
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            kept_picture_matches(true);
            kept_picture_matches(false);
        }

        fn kept_picture_matches(hdr: bool) {
            // SAFETY: initializes COM for this test thread.
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let mut seed = 7u32;
            let mut half = || loop {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                let bits = (seed >> 16) as u16;
                // Finite half floats up to 65504.
                if (bits >> 10) & 0x1f != 0x1f {
                    return bits;
                }
            };
            let (width, height) = (97, 61);
            let pixels = (0..width * height)
                .map(|_| [half(), half(), half(), HALF_ONE])
                .collect();
            let frame = Frame {
                width,
                height,
                pixels,
                left: 0,
                top: 0,
                hdr,
                sdr_white: hdr.then_some(240.0),
            };
            let dir =
                std::env::temp_dir().join(format!("hdrshot-kept-{}-{hdr}", std::process::id()));
            let options = Options {
                folder: dir.clone(),
                ..Default::default()
            };
            let path = save(frame, &options, "Kept".to_owned(), Area::Screen)
                .unwrap()
                .path;
            let decoded = crate::decode::decode(&std::fs::read(&path).unwrap()).unwrap();
            let kept = crate::capture::fresh::image(&path).unwrap();
            let _ = std::fs::remove_dir_all(&dir);
            assert_eq!((kept.width, kept.height), (decoded.width, decoded.height));
            assert_eq!(kept.alpha, decoded.alpha);
            assert_eq!((kept.hdr, decoded.hdr), (hdr, hdr));
            let white = hdr.then_some(240.0);
            assert_eq!((kept.screen_white, decoded.screen_white), (white, white));
            let bits = |p: &[[f32; 3]]| -> Vec<[u32; 3]> {
                p.iter().map(|c| c.map(f32::to_bits)).collect()
            };
            assert_eq!(bits(&kept.pixels), bits(&decoded.pixels));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn black_frames() {
        let one = 0x3c00;
        assert!(is_black(&[[0, 0, 0, one], [0x8000, 0, 0x8000, one]]));
        // A tiny dark gray still counts as a picture.
        assert!(!is_black(&[[0, 0, 0, one], [0, 1, 0, one]]));
        assert!(!is_black(&[[0x8001, 0, 0, one]]));
        let frame = |pixels| Frame {
            width: 2,
            height: 1,
            pixels,
            left: 0,
            top: 0,
            hdr: true,
            sdr_white: None,
        };
        assert_eq!(
            check_not_black(&frame(vec![[0, 0, 0, one]; 2])),
            Err(BLACK.to_owned())
        );
        assert!(check_not_black(&frame(vec![[0, 0x3c00, 0, one]; 2])).is_ok());
    }

    #[test]
    fn names_like_game_bar() {
        let time = [2026, 11, 28, 9, 5, 2];
        assert_eq!(
            file_stem("Some Game", time),
            "Some Game 2026-11-28 09-05-02"
        );
        assert_eq!(
            file_stem("  A: B / C?  ", time),
            "A B C 2026-11-28 09-05-02"
        );
        assert_eq!(file_stem("", time), "Screenshot 2026-11-28 09-05-02");
        assert_eq!(file_stem("...", time), "Screenshot 2026-11-28 09-05-02");
        let long = "x".repeat(100);
        assert_eq!(file_stem(&long, time).len(), 60 + 20);
    }

    #[test]
    fn rotations() {
        // 3 by 2:
        // a b c
        // d e f
        let image = vec!['a', 'b', 'c', 'd', 'e', 'f'];
        let turned = |rotation| {
            let mut pixels = image.clone();
            let size = rotate(&mut pixels, 3, 2, rotation);
            (size, pixels.into_iter().collect::<String>())
        };
        assert_eq!(turned(Rotation::None), ((3, 2), "abcdef".into()));
        // Turned clockwise: d a / e b / f c.
        assert_eq!(turned(Rotation::Cw90), ((2, 3), "daebfc".into()));
        assert_eq!(turned(Rotation::Cw180), ((3, 2), "fedcba".into()));
        // Counterclockwise: c f / b e / a d.
        assert_eq!(turned(Rotation::Cw270), ((2, 3), "cfbead".into()));
    }

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    /// A 4 by 3 frame on a screen to the left of the main one, each pixel
    /// holding its own position.
    fn frame() -> Frame {
        Frame {
            width: 4,
            height: 3,
            pixels: (0..3)
                .flat_map(|y| (0..4).map(move |x| [x, y, 0, 0x3c00]))
                .collect(),
            left: -4,
            top: 10,
            hdr: false,
            sdr_white: None,
        }
    }

    #[test]
    fn crops_in_desktop_coordinates() {
        let frame = frame();
        assert_eq!(frame.bounds(), rect(-4, 10, 0, 13));
        let part = frame.crop(rect(-3, 11, -1, 13)).unwrap();
        assert_eq!((part.width, part.height), (2, 2));
        assert_eq!((part.left, part.top, part.hdr), (-3, 11, false));
        let positions: Vec<_> = part.pixels.iter().map(|p| (p[0], p[1])).collect();
        assert_eq!(positions, [(1, 1), (2, 1), (1, 2), (2, 2)]);
        // Partly off the frame: cut to it.
        let part = frame.crop(rect(-2, 0, 50, 11)).unwrap();
        assert_eq!(
            (part.width, part.height, part.left, part.top),
            (2, 1, -2, 10)
        );
        assert_eq!(part.pixels[0][..2], [2, 0]);
        // All of it.
        assert_eq!(frame.crop(rect(-100, -100, 100, 100)), Some(frame.clone()));
        // Off it, or empty.
        assert_eq!(frame.crop(rect(0, 10, 5, 13)), None);
        assert_eq!(frame.crop(rect(-3, 11, -3, 12)), None);
    }

    #[test]
    fn window_or_whole_screen() {
        let screen = rect(1920, 0, 3840, 1080);
        // A window on the screen, partly off it.
        assert_eq!(
            window_area(rect(1800, 100, 2600, 700), screen),
            Some(rect(1920, 100, 2600, 700))
        );
        // Maximized, above the taskbar: the window.
        assert_eq!(
            window_area(rect(1920, 0, 3840, 1032), screen),
            Some(rect(1920, 0, 3840, 1032))
        );
        // Full screen, give or take a few pixels: the whole screen.
        assert_eq!(window_area(screen, screen), None);
        assert_eq!(window_area(rect(1912, -8, 3848, 1088), screen), None);
        assert_eq!(window_area(rect(1922, 2, 3838, 1078), screen), None);
        // Tiny, or on another screen.
        assert_eq!(window_area(rect(2000, 100, 2050, 600), screen), None);
        assert_eq!(window_area(rect(0, 0, 800, 600), screen), None);
    }

    #[test]
    fn shell_windows() {
        assert!(is_shell_class("Progman"));
        assert!(is_shell_class("WorkerW"));
        assert!(is_shell_class("Shell_TrayWnd"));
        assert!(!is_shell_class("UnrealWindow"));
        assert!(!is_shell_class("CabinetWClass"));
    }

    #[test]
    fn names_games() {
        assert_eq!(
            game_name("Cyberpunk 2077", "Cyberpunk", "x"),
            "Cyberpunk 2077"
        );
        assert_eq!(game_name("ELDEN RING\u{2122}", "", "x"), "ELDEN RING");
        // Engine names say nothing: the product or the title instead.
        assert_eq!(
            game_name("Unity Player", "Hollow Knight", "x"),
            "Hollow Knight"
        );
        assert_eq!(game_name("", "UnrealGame", "Some Game  "), "Some Game");
        assert_eq!(
            game_name("Game-Win64-Shipping", "", "Some: Game"),
            "Some Game"
        );
        assert_eq!(game_name("game.exe", "", "Title"), "Title");
        assert_eq!(game_name("  ", "", ""), "Desktop");
        assert_eq!(game_name("", "", "???"), "Desktop");
    }

    #[test]
    fn no_screenshot_without_a_folder() {
        let mut options = Options::default();
        assert_eq!(
            check_folder(&options),
            Err("Choose a folder for screenshots in Settings".to_owned())
        );
        options.folder = PathBuf::from("shots");
        assert_eq!(check_folder(&options), Ok(()));
    }

    #[test]
    fn folder_per_game() {
        let mut options = Options {
            folder: PathBuf::from("shots"),
            area: Area::Window,
            game_folders: true,
            month_folders: false,
            keep_originals: false,
            delay: Default::default(),
        };
        let folder = |options: &Options, game: &str| shot_folder(options, game, (2026, 12));
        assert_eq!(folder(&options, "Some Game"), Path::new("shots/Some Game"));
        options.keep_originals = true;
        assert_eq!(
            folder(&options, "Some Game"),
            Path::new("shots/Some Game/originals")
        );
        options.keep_originals = false;
        assert_eq!(folder(&options, "A/B: C."), Path::new("shots/A B C"));
        assert_eq!(folder(&options, "..."), Path::new("shots/Desktop"));
        assert_eq!(folder(&options, "con"), Path::new("shots/con_"));
        assert_eq!(folder(&options, "COM1"), Path::new("shots/COM1_"));
        assert_eq!(folder(&options, "Company"), Path::new("shots/Company"));
        assert_eq!(
            folder(&options, &"y".repeat(100)),
            Path::new("shots").join("y".repeat(60))
        );
        options.game_folders = false;
        assert_eq!(folder(&options, "Some Game"), Path::new("shots"));
    }

    #[test]
    fn screens_are_put_together_where_they_are() {
        let half = |v: u16| [v, v, v, HALF_FLOAT_ONE];
        let screen = |left: i32, top: i32, width: usize, height: usize, v: u16, hdr: bool| Frame {
            width,
            height,
            pixels: vec![half(v); width * height],
            left,
            top,
            hdr,
            sdr_white: None,
        };
        // A 4 by 2 screen and a 2 by 3 one to its left, a row higher.
        let all = stitch(vec![
            screen(0, 0, 4, 2, 1, false),
            screen(-2, -1, 2, 3, 2, true),
        ])
        .unwrap();
        assert_eq!((all.left, all.top, all.width, all.height), (-2, -1, 6, 3));
        assert!(all.hdr);
        let at = |x: i32, y: i32| all.pixels[((y + 1) * 6 + x + 2) as usize][0];
        assert_eq!(at(-2, -1), 2);
        assert_eq!(at(-1, 1), 2);
        assert_eq!(at(0, -1), 0);
        assert_eq!(at(3, -1), 0);
        assert_eq!(at(0, 0), 1);
        assert_eq!(at(3, 1), 1);
        // One screen is just that screen.
        let one = stitch(vec![screen(5, 5, 2, 2, 3, false)]).unwrap();
        assert_eq!((one.left, one.width, one.pixels[0][0]), (5, 2, 3));
        assert!(stitch(Vec::new()).is_none());
        // A region across both cuts from either.
        let part = all
            .crop(Rect {
                left: -1,
                top: 0,
                right: 1,
                bottom: 1,
            })
            .unwrap();
        assert_eq!(part.pixels.iter().map(|p| p[0]).collect::<Vec<_>>(), [2, 1]);
    }

    /// A picture across an SDR and an HDR screen shows the desktop alike on
    /// both: SDR white on the SDR screen, 1 in scRGB, becomes as bright as
    /// SDR white on the HDR screen. A part of only one screen is as that
    /// screen showed it.
    #[test]
    fn screens_are_matched() {
        let half = |v: f32| half::f16::from_f32(v).to_bits();
        let screen = |left: i32, value: f32, hdr: bool, sdr_white: Option<f32>| Frame {
            width: 2,
            height: 2,
            pixels: vec![[half(value), half(0.0), half(value / 2.0), HALF_FLOAT_ONE]; 4],
            left,
            top: 0,
            hdr,
            sdr_white,
        };
        let part = |frames: &[Frame], left: i32, right: i32| {
            let screens: Vec<Screen> = frames.iter().map(Frame::screen).collect();
            let all = stitch(frames.to_vec()).unwrap();
            let mut part = all
                .crop(Rect {
                    left,
                    top: 0,
                    right,
                    bottom: 2,
                })
                .unwrap();
            part.match_screens(&screens);
            let reds: Vec<f32> = part
                .pixels
                .iter()
                .map(|p| half::f16::from_bits(p[0]).to_f32())
                .collect();
            assert!(part.pixels.iter().all(|p| p[3] == HALF_FLOAT_ONE));
            (part.hdr, part.sdr_white, reds)
        };
        // SDR white on both, HDR at 240 nits.
        let frames = [
            screen(0, 1.0, false, None),
            screen(2, 3.0, true, Some(240.0)),
        ];
        assert_eq!(part(&frames, 0, 4), (true, Some(240.0), vec![3.0; 8]));
        assert_eq!(part(&frames, 1, 3), (true, Some(240.0), vec![3.0; 4]));
        assert_eq!(part(&frames, 0, 2), (false, None, vec![1.0; 4]));
        assert_eq!(part(&frames, 2, 4), (true, Some(240.0), vec![3.0; 4]));
        // Windows didn't say: as the screens gave them.
        let unknown = [screen(0, 1.0, false, None), screen(2, 3.0, true, None)];
        let as_is = [1.0, 1.0, 3.0, 3.0].repeat(2);
        assert_eq!(part(&unknown, 0, 4), (true, None, as_is));
        // Two HDR screens keep their brightness, and the brightest white.
        let both = [
            screen(0, 2.5, true, Some(200.0)),
            screen(2, 5.0, true, Some(400.0)),
        ];
        let as_is = [2.5, 2.5, 5.0, 5.0].repeat(2);
        assert_eq!(part(&both, 0, 4), (true, Some(400.0), as_is));
    }

    #[test]
    fn folder_per_month() {
        let mut options = Options {
            folder: PathBuf::from("shots"),
            area: Area::Window,
            game_folders: true,
            month_folders: true,
            keep_originals: false,
            delay: Default::default(),
        };
        assert_eq!(
            shot_folder(&options, "Some Game", (2026, 3)),
            Path::new("shots/Some Game/2026-03")
        );
        options.game_folders = false;
        assert_eq!(
            shot_folder(&options, "Some Game", (2026, 12)),
            Path::new("shots/2026-12")
        );
        assert!(is_month_folder("2026-12"));
        assert!(is_month_folder(&month_folder(2027, 1)));
        assert!(!is_month_folder("2026-13"));
        assert!(!is_month_folder("2026-00"));
        assert!(!is_month_folder("Game 2026"));
        assert!(!is_month_folder("2026_12"));
    }

    #[test]
    fn names_without_trailing_dots_or_spaces() {
        let time = [2026, 11, 28, 9, 5, 2];
        assert_eq!(file_stem("Game\u{ae} .", time), "Game 2026-11-28 09-05-02");
        let long = format!("{} tail", "x".repeat(59));
        assert_eq!(
            file_stem(&long, time),
            format!("{} 2026-11-28 09-05-02", "x".repeat(59))
        );
    }
}
