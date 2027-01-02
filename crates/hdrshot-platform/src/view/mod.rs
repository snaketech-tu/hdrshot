//! The HDR viewer: images full screen, in HDR on an HDR display.
//!
//! It is a window of its own, full screen or not. On Windows it is drawn
//! with Direct3D 11 in scRGB (half floats, linear, 1.0 = 80 nits), the
//! format Windows composes HDR in. Images are decoded to scRGB anyway, so
//! they are shown with the brightness the file holds, untouched. On macOS
//! it is drawn with Metal in extended linear sRGB, the same with 1.0 at
//! SDR white (EDR), taken as 100 nits as macOS does for HDR video. With HDR
//! off, or on an SDR display, the image is tone-mapped to SDR as the SDR
//! outputs are.
//!
//! Highlights brighter than the display can show are left to the display
//! by default, as Windows Photos does; [`Action::RollOff`] instead rolls
//! them off smoothly into the display's range ([`roll_off`]).
//!
//! This module holds what doesn't depend on the platform: the keys, the
//! zoom and pan, the tone curve, the info line. The decoding and the
//! images kept are in `load`, the windows in `imp` (Windows) and `mac`.

use std::path::{Path, PathBuf};

use hdrshot_core::color::SCRGB_WHITE_NITS;
use hdrshot_core::{InputOptions, SdrOptions};

#[cfg_attr(
    not(any(windows, target_os = "macos")),
    allow(dead_code, reason = "used by the viewers")
)]
pub(crate) mod crop;
#[cfg(windows)]
mod imp;
#[cfg(any(windows, target_os = "macos"))]
mod load;
#[cfg(target_os = "macos")]
mod mac;

/// What the viewer needs besides the files.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ViewOptions {
    /// How the files are read, as when converting them.
    pub input: InputOptions,
    /// How images are tone-mapped when the display shows SDR.
    pub sdr: SdrOptions,
    /// Open full screen rather than in a window. [`Action::FullScreen`]
    /// switches while it is open.
    pub full_screen: bool,
    /// Crop the first image instead of stepping through them: the frame,
    /// the shapes and Save are on it, and [`Viewed::cropped`] says what
    /// was saved.
    pub crop: bool,
}

/// How the viewer was left when it closed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Viewed {
    /// The index of the image shown last, so the caller can select it.
    pub index: usize,
    /// Whether it was full screen, to open it so the next time.
    pub full_screen: bool,
    /// When cropping, the part to keep, if Save was chosen.
    pub cropped: Option<Cropped>,
}

/// The part of an image to keep, as picked in the viewer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cropped {
    /// The frame, in the pixels of an image `size` large.
    pub frame: crate::crop_frame::Area,
    /// The image's size as decoded, which the frame is measured in. To
    /// cut another copy of the same picture (a smaller one, say), scale
    /// it with [`crate::crop_frame::scaled_crop`].
    pub size: (u32, u32),
}

impl Cropped {
    /// The pixels to cut from the image the viewer showed.
    pub fn crop(&self) -> hdrshot_core::Crop {
        crate::crop_frame::scaled_crop(
            self.frame,
            (self.size.0 as f32, self.size.1 as f32),
            self.size,
        )
    }
}

/// Whether this platform has the HDR viewer.
pub const AVAILABLE: bool = cfg!(any(windows, target_os = "macos"));

/// Shows `files`, starting with `files[start]`, until the user closes
/// the viewer. Blocks. On Windows, call it on a thread of its own when
/// the caller has a window to keep running; on macOS, call it on the main
/// thread of a program without windows of its own, such as the CLI, as
/// it runs the app's event loop. Elsewhere use [`open`].
#[cfg_attr(
    not(any(windows, target_os = "macos")),
    allow(clippy::unnecessary_wraps, reason = "Windows and macOS can fail")
)]
pub fn show(files: Vec<PathBuf>, start: usize, options: &ViewOptions) -> Result<Viewed, String> {
    if files.is_empty() {
        return Err("No images to show".to_owned());
    }
    let start = start.min(files.len() - 1);
    let (files, start, offset) = to_open(files, start, options);
    #[cfg(windows)]
    {
        imp::show(files, start, options).map(|v| offset_by(v, offset))
    }
    #[cfg(target_os = "macos")]
    {
        mac::show(files, start, options).map(|v| offset_by(v, offset))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (files, start, offset);
        Err(UNAVAILABLE.to_owned())
    }
}

/// What the viewer opens: when cropping, only the image cropped. Also
/// gives the index of its first image among `files`.
fn to_open(
    mut files: Vec<PathBuf>,
    start: usize,
    options: &ViewOptions,
) -> (Vec<PathBuf>, usize, usize) {
    if options.crop {
        (vec![files.swap_remove(start)], 0, start)
    } else {
        (files, start, 0)
    }
}

/// `viewed`, its index counted among all the files again (see
/// [`to_open`]).
#[cfg_attr(
    not(any(windows, target_os = "macos")),
    allow(dead_code, reason = "used by the viewers")
)]
const fn offset_by(mut viewed: Viewed, offset: usize) -> Viewed {
    viewed.index += offset;
    viewed
}

/// Opens the viewer for an app with windows of its own and returns at
/// once; `closed` gets what [`show`] returns once the viewer closes, or
/// why it couldn't open. On Windows the viewer runs on a thread of its
/// own; on macOS it must be called on the main thread, and the viewer
/// runs in the app's event loop there.
pub fn open(
    files: Vec<PathBuf>,
    start: usize,
    options: ViewOptions,
    closed: impl FnOnce(Result<Viewed, String>) + Send + 'static,
) {
    if files.is_empty() {
        closed(Err("No images to show".to_owned()));
        return;
    }
    let start = start.min(files.len() - 1);
    let (files, start, offset) = to_open(files, start, &options);
    let closed = move |result: Result<Viewed, String>| closed(result.map(|v| offset_by(v, offset)));
    #[cfg(windows)]
    {
        let closed = std::sync::Arc::new(std::sync::Mutex::new(Some(closed)));
        let on_thread = std::sync::Arc::clone(&closed);
        let started = std::thread::Builder::new()
            .name("hdr viewer".to_owned())
            .spawn(move || {
                let result = imp::show(files, start, &options);
                if let Some(closed) = take(&on_thread) {
                    closed(result);
                }
            });
        if let Err(e) = started
            && let Some(closed) = take(&closed)
        {
            closed(Err(format!("Couldn't open the HDR viewer: {e}")));
        }
    }
    #[cfg(target_os = "macos")]
    {
        mac::open(files, start, options, Box::new(closed));
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (files, start, options);
        closed(Err(UNAVAILABLE.to_owned()));
    }
}

/// The callback in `slot`, once.
#[cfg(windows)]
fn take<T>(slot: &std::sync::Mutex<Option<T>>) -> Option<T> {
    slot.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take()
}

/// Gets the viewer ready ahead of time, so it opens faster: loads the
/// graphics driver and compiles the viewer's shaders. Takes a moment;
/// call it on a thread of its own, e.g. when an app starts. Does nothing
/// where there is no viewer.
pub fn warm_up() {
    #[cfg(windows)]
    imp::warm_up();
    #[cfg(target_os = "macos")]
    mac::warm_up();
}

/// Why [`show`] fails on other platforms.
pub const UNAVAILABLE: &str = "The HDR viewer is only available on Windows and macOS for now";

/// The images in `paths` to step through: files as given, and the images
/// in each folder (not in subfolders), by name. Unlike converting, a
/// folder's PNG, AVIF, JPEG XL and JPEG files are included, as those are
/// what was made. A file given twice, or also through its folder, is
/// shown once.
pub fn files_to_show(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = Vec::new();
    for path in paths {
        if path.is_dir() {
            let Ok(entries) = std::fs::read_dir(path) else {
                continue;
            };
            let mut found: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_file() && hdrshot_core::is_supported(p))
                .collect();
            found.sort();
            files.extend(found);
        } else {
            files.push(path.clone());
        }
    }
    let mut seen = std::collections::HashSet::new();
    files.retain(|f| seen.insert(std::fs::canonicalize(f).unwrap_or_else(|_| f.clone())));
    files
}

/// The images the viewer keeps around the one shown: it, the next and
/// the previous, in the order they are wanted.
#[cfg_attr(
    not(any(windows, target_os = "macos")),
    allow(dead_code, reason = "used by the viewers")
)]
pub(crate) fn neighbours(index: usize, count: usize) -> Vec<usize> {
    let mut indices = vec![index];
    if index + 1 < count {
        indices.push(index + 1);
    }
    if let Some(previous) = index.checked_sub(1) {
        indices.push(previous);
    }
    indices
}

/// The loader's book of what to decode. The viewer asks for the images it
/// lacks, and says which ones it let go of since it last asked; images
/// sent are not made twice unless let go of, even when a request is
/// skipped for a newer one or crosses an image on its way to the viewer.
#[cfg_attr(
    not(any(windows, target_os = "macos")),
    allow(dead_code, reason = "used by the viewers")
)]
#[derive(Debug, Default)]
pub(crate) struct Requests {
    generation: u32,
    wanted: Vec<usize>,
    sent: Vec<usize>,
}

#[cfg_attr(
    not(any(windows, target_os = "macos")),
    allow(dead_code, reason = "used by the viewers")
)]
impl Requests {
    /// Takes in a request. A new generation (the display switched between
    /// HDR and SDR) makes everything again.
    pub(crate) fn take(&mut self, generation: u32, wanted: &[usize], dropped: &[usize]) {
        if generation != self.generation {
            self.generation = generation;
            self.sent.clear();
        }
        self.sent.retain(|i| !dropped.contains(i));
        wanted.clone_into(&mut self.wanted);
    }

    /// The image to make next, if any.
    pub(crate) fn next(&self) -> Option<usize> {
        self.wanted.iter().copied().find(|i| !self.sent.contains(i))
    }

    pub(crate) fn sent(&mut self, index: usize) {
        self.sent.push(index);
    }
}

/// What a key or button does in the viewer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Leave full screen if it was switched on in the viewer, else close.
    Escape,
    Close,
    /// Switch between full screen and a window.
    FullScreen,
    Previous,
    Next,
    First,
    Last,
    ZoomIn,
    ZoomOut,
    /// Fit the image to the screen.
    Fit,
    /// Show the image at 100%, pixel for pixel.
    Actual,
    /// Switch the highlight roll-off to the display's peak on or off.
    RollOff,
    /// Pin the info line on or off.
    Info,
}

/// The action of the key with Windows virtual-key code `key`, if any.
pub fn key_action(key: u16) -> Option<Action> {
    Some(match key {
        0x1b => Action::Escape,
        // Space and Enter, as the large preview closes with Space.
        0x20 | 0x0d => Action::Close,
        // F and F11. Alt+Enter and a double-click too, handled apart.
        0x46 | 0x7a => Action::FullScreen,
        // Left, Up, Page Up, Backspace.
        0x25 | 0x26 | 0x21 | 0x08 => Action::Previous,
        // Right, Down, Page Down.
        0x27 | 0x28 | 0x22 => Action::Next,
        0x24 => Action::First,
        0x23 => Action::Last,
        // +, = and numpad +.
        0xbb | 0x6b => Action::ZoomIn,
        // - and numpad -.
        0xbd | 0x6d => Action::ZoomOut,
        // 0 and numpad 0.
        0x30 | 0x60 => Action::Fit,
        // 1 and numpad 1.
        0x31 | 0x61 => Action::Actual,
        0x54 => Action::RollOff,
        0x49 => Action::Info,
        _ => return None,
    })
}

/// The modifier keys held with a key on a Mac.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Held {
    pub command: bool,
    pub control: bool,
}

/// The action of a key on a Mac: `code` is its virtual key code, `text`
/// what it types without modifiers, so letters follow the keyboard layout.
/// With Command held, only Command-W (close) and Control-Command-F (full
/// screen) are the viewer's.
pub fn mac_key_action(code: u16, text: &str, held: Held) -> Option<Action> {
    let text = text.to_lowercase();
    if held.command {
        return match text.as_str() {
            "w" => Some(Action::Close),
            "f" if held.control => Some(Action::FullScreen),
            _ => None,
        };
    }
    Some(match code {
        53 => Action::Escape,
        // Space, Return and Enter.
        49 | 36 | 76 => Action::Close,
        103 => Action::FullScreen,
        // Left, Up, Page Up, Delete.
        123 | 126 | 116 | 51 => Action::Previous,
        // Right, Down, Page Down.
        124 | 125 | 121 => Action::Next,
        115 => Action::First,
        119 => Action::Last,
        _ => match text.as_str() {
            "f" => Action::FullScreen,
            "+" | "=" => Action::ZoomIn,
            "-" => Action::ZoomOut,
            "0" => Action::Fit,
            "1" => Action::Actual,
            "t" => Action::RollOff,
            "i" => Action::Info,
            _ => return None,
        },
    })
}

/// Zoom steps per wheel notch or key press.
pub const ZOOM_STEP: f32 = 1.25;
/// The closest and farthest zoom, relative to 100%.
pub const MAX_ZOOM: f32 = 32.0;
pub const MIN_ZOOM: f32 = 0.02;

/// How the image lies on the screen: fitted, or zoomed with a point of
/// the image at the screen's centre.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    /// Screen pixels per image pixel; `None` fits the image, never above
    /// 100%.
    pub zoom: Option<f32>,
    /// The image point, in image pixels, at the screen's centre when
    /// zoomed.
    pub center: (f32, f32),
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            zoom: None,
            center: (0.0, 0.0),
        }
    }
}

impl Camera {
    /// The scale that fits `image` into `screen`, both (width, height).
    pub fn fit_scale(image: (u32, u32), screen: (u32, u32)) -> f32 {
        let sx = screen.0 as f32 / image.0.max(1) as f32;
        let sy = screen.1 as f32 / image.1.max(1) as f32;
        sx.min(sy).min(1.0)
    }

    /// Screen pixels per image pixel.
    pub fn scale(&self, image: (u32, u32), screen: (u32, u32)) -> f32 {
        self.zoom.unwrap_or_else(|| Self::fit_scale(image, screen))
    }

    /// Where the image is drawn on the screen: left, top, right, bottom in
    /// screen pixels. An image smaller than the screen on an axis is
    /// centred on it; a larger one is kept covering it.
    pub fn rect(&self, image: (u32, u32), screen: (u32, u32)) -> [f32; 4] {
        let scale = self.scale(image, screen);
        let (w, h) = (image.0 as f32 * scale, image.1 as f32 * scale);
        let (sw, sh) = (screen.0 as f32, screen.1 as f32);
        let place = |size: f32, screen: f32, center: f32| {
            if self.zoom.is_none() || size <= screen {
                ((screen - size) / 2.0).round()
            } else {
                (screen / 2.0 - center * scale).clamp(screen - size, 0.0)
            }
        };
        let left = place(w, sw, self.center.0);
        let top = place(h, sh, self.center.1);
        [left, top, left + w, top + h]
    }

    /// Zooms by `factor` keeping the image point under `at` (screen
    /// pixels) where it is.
    pub fn zoom_at(&mut self, factor: f32, at: (f32, f32), image: (u32, u32), screen: (u32, u32)) {
        let rect = self.rect(image, screen);
        let scale = self.scale(image, screen);
        let new = (scale * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        let fit = Self::fit_scale(image, screen);
        // The point under the pointer, in image pixels.
        let px = (at.0 - rect[0]) / scale;
        let py = (at.1 - rect[1]) / scale;
        // Zooming out past the fit snaps back to it.
        if factor < 1.0 && new <= fit {
            *self = Self::default();
            return;
        }
        let (sw, sh) = (screen.0 as f32, screen.1 as f32);
        self.zoom = Some(new);
        self.center = (px + (sw / 2.0 - at.0) / new, py + (sh / 2.0 - at.1) / new);
        self.clamp(image, screen);
    }

    /// Shows the image at 100%, centred on the image point under `at`.
    pub fn actual_at(&mut self, at: (f32, f32), image: (u32, u32), screen: (u32, u32)) {
        let scale = self.scale(image, screen);
        self.zoom_at(1.0 / scale, at, image, screen);
        if self.zoom.is_none() {
            // 100% is the fit: the image is smaller than the screen.
            self.zoom = Some(1.0);
            self.center = (image.0 as f32 / 2.0, image.1 as f32 / 2.0);
        }
    }

    /// Moves the image by `delta` screen pixels, as dragging it does.
    pub fn pan(&mut self, delta: (f32, f32), image: (u32, u32), screen: (u32, u32)) {
        let Some(zoom) = self.zoom else {
            return;
        };
        self.center.0 -= delta.0 / zoom;
        self.center.1 -= delta.1 / zoom;
        self.clamp(image, screen);
    }

    /// Keeps the centre where the image still covers the screen.
    fn clamp(&mut self, image: (u32, u32), screen: (u32, u32)) {
        let Some(zoom) = self.zoom else {
            return;
        };
        let clamp = |center: f32, size: u32, screen: u32| {
            let half = screen as f32 / 2.0 / zoom;
            let size = size as f32;
            if half * 2.0 >= size {
                size / 2.0
            } else {
                center.clamp(half, size - half)
            }
        };
        self.center = (
            clamp(self.center.0, image.0, screen.0),
            clamp(self.center.1, image.1, screen.1),
        );
    }
}

/// What the display shows and how bright, as Windows reports it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Display {
    /// Whether HDR is on for it.
    pub hdr: bool,
    /// Its peak brightness, in scRGB (1.0 = 80 nits).
    pub peak: f32,
    /// The brightness Windows gives SDR white on it, in scRGB.
    pub sdr_white: f32,
}

impl Display {
    /// The display's peak in nits, for the info line.
    pub fn peak_nits(&self) -> f32 {
        self.peak * SCRGB_WHITE_NITS
    }
}

/// How an image's pixels become the display's, as the shader applies
/// them: multiplied by `scale`, then rolled off from `knee` to fit
/// `source_peak` into `target_peak` when `target_peak` is lower.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tone {
    pub scale: f32,
    pub knee: f32,
    pub source_peak: f32,
    pub target_peak: f32,
}

impl Tone {
    /// Leaves pixels as they are.
    pub const IDENTITY: Self = Self {
        scale: 1.0,
        knee: f32::MAX,
        source_peak: 1.0,
        target_peak: 1.0,
    };

    /// The tone for an image whose brightest pixel (after `scale`) is
    /// `peak`, in scRGB, on `display`, rolled off to it if `roll_off`.
    pub fn new(scale: f32, peak: f32, display: &Display, roll_off: bool) -> Self {
        if !roll_off || !display.hdr || peak <= display.peak {
            return Self {
                scale,
                ..Self::IDENTITY
            };
        }
        // Below the knee nothing changes: at most SDR white, so the
        // picture's mid tones stay put, and well below the peak.
        let knee = (display.peak * 0.6).max(display.sdr_white.min(display.peak * 0.9));
        Self {
            scale,
            knee,
            source_peak: peak,
            target_peak: display.peak,
        }
    }

    /// Applies the tone to one value (the shader does the same to each
    /// pixel's brightest channel and scales the others with it).
    pub fn apply(&self, value: f32) -> f32 {
        roll_off(
            value * self.scale,
            self.knee,
            self.source_peak,
            self.target_peak,
        )
    }
}

/// Highlight roll-off: the identity up to `knee`, then `source` maps to
/// `target` along an extended Reinhard curve, smooth at the knee. Values
/// above `source` keep rising slowly. Mirrored by the viewer's shader.
pub fn roll_off(value: f32, knee: f32, source: f32, target: f32) -> f32 {
    if value <= knee || source <= target {
        return value;
    }
    let range_out = target - knee;
    let range_in = source - knee;
    if range_out <= 0.0 {
        return target;
    }
    let x = (value - knee) / range_out;
    let w = range_in / range_out;
    knee + range_out * x * (1.0 + x / (w * w)) / (1.0 + x)
}

/// How bright to show an image's pixels on an HDR display: HDR images as
/// they are; SDR ones with their white at the display's SDR white; photos
/// with their own SDR white (gain map photos) with that white there too,
/// as Windows shows them.
pub fn hdr_scale(hdr: bool, image_sdr_white_nits: Option<f32>, display: &Display) -> f32 {
    match (hdr, image_sdr_white_nits) {
        (false, _) => display.sdr_white,
        (true, Some(white)) if white > 0.0 => display.sdr_white * SCRGB_WHITE_NITS / white,
        (true, _) => 1.0,
    }
}

/// What the viewer knows about the image shown, for the info line.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    pub width: u32,
    pub height: u32,
    pub hdr: bool,
    /// Its brightest pixel as shown, in nits.
    pub peak_nits: f32,
}

/// The info line at the bottom of the viewer, such as "shot.png · 3 of
/// 12 · 3840×2160 · HDR, peak 1,210 nits · display HDR, 1,000 nits ·
/// highlights as in the file (T) · 100%".
pub fn info_line(
    path: &Path,
    place: (usize, usize),
    shown: Option<&Shown>,
    display: &Display,
    roll_off: bool,
    zoom: f32,
) -> String {
    let mut parts = vec![
        path.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
    ];
    if place.1 > 1 {
        parts.push(format!("{} of {}", place.0 + 1, place.1));
    }
    if let Some(shown) = shown {
        parts.push(format!("{}×{}", shown.width, shown.height));
        parts.push(if shown.hdr {
            format!("HDR, peak {} nits", thousands(shown.peak_nits))
        } else {
            "SDR".to_owned()
        });
    }
    if display.hdr {
        parts.push(format!(
            "display HDR, {} nits",
            thousands(display.peak_nits())
        ));
        let over = shown.is_some_and(|s| s.hdr && s.peak_nits > display.peak_nits());
        if over {
            parts.push(
                if roll_off {
                    "highlights fitted to the display (T)"
                } else {
                    "highlights as in the file (T)"
                }
                .to_owned(),
            );
        }
    } else {
        parts.push("display SDR: tone-mapped preview".to_owned());
    }
    parts.push(format!("{}%", (zoom * 100.0).round()));
    parts.join("  ·  ")
}

/// `value` rounded, with thousands separated by commas.
fn thousands(value: f32) -> String {
    let digits = (value.max(0.0).round() as u64).to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The hint shown with the info line.
pub const HINT: &str = "Esc closes  ·  Left/Right: previous/next  ·  wheel: zoom  ·  0 fit  ·  1 100%  ·  F or double-click: full screen  ·  I keeps this line";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cropping_opens_only_the_image_to_crop() {
        let files: Vec<PathBuf> = ["a.jxr", "b.jxr", "c.jxr"].map(PathBuf::from).into();
        let crop = ViewOptions {
            input: InputOptions::default(),
            sdr: SdrOptions::default(),
            full_screen: false,
            crop: true,
        };
        let (opened, start, offset) = to_open(files.clone(), 2, &crop);
        assert_eq!(
            (opened, start, offset),
            (vec![PathBuf::from("c.jxr")], 0, 2)
        );
        let view = ViewOptions {
            crop: false,
            ..crop
        };
        assert_eq!(to_open(files.clone(), 1, &view), (files, 1, 0));
        let viewed = Viewed {
            index: 0,
            full_screen: false,
            cropped: None,
        };
        assert_eq!(offset_by(viewed, 2).index, 2);
    }

    #[test]
    fn a_cropped_frame_gives_whole_pixels_inside_the_image() {
        let cropped = Cropped {
            frame: crate::crop_frame::Area {
                left: 10.4,
                top: 0.0,
                right: 99.6,
                bottom: 50.0,
            },
            size: (100, 50),
        };
        let crop = cropped.crop();
        assert_eq!((crop.x, crop.y), (10, 0));
        assert!(crop.x + crop.width <= 100 && crop.y + crop.height <= 50);
        assert!(crop.width >= 90 && crop.height == 50);
    }

    const HDR_DISPLAY: Display = Display {
        hdr: true,
        peak: 12.5,
        sdr_white: 2.5,
    };

    #[test]
    fn mac_keys() {
        assert_eq!(
            mac_key_action(53, "\u{1b}", Held::default()),
            Some(Action::Escape)
        );
        assert_eq!(mac_key_action(124, "", Held::default()), Some(Action::Next));
        assert_eq!(
            mac_key_action(3, "f", Held::default()),
            Some(Action::FullScreen)
        );
        // Letters count by what they type, wherever the layout puts them.
        assert_eq!(
            mac_key_action(0, "T", Held::default()),
            Some(Action::RollOff)
        );
        assert_eq!(
            mac_key_action(
                13,
                "w",
                Held {
                    command: true,
                    control: false
                }
            ),
            Some(Action::Close)
        );
        assert_eq!(
            mac_key_action(
                3,
                "f",
                Held {
                    command: true,
                    control: true
                }
            ),
            Some(Action::FullScreen)
        );
        // Command-F and others are left to the system.
        assert_eq!(
            mac_key_action(
                3,
                "f",
                Held {
                    command: true,
                    control: false
                }
            ),
            None
        );
        assert_eq!(mac_key_action(40, "k", Held::default()), None);
    }

    #[test]
    fn keys() {
        assert_eq!(key_action(0x1b), Some(Action::Escape));
        assert_eq!(key_action(0x20), Some(Action::Close));
        assert_eq!(key_action(0x7a), Some(Action::FullScreen));
        assert_eq!(key_action(0x46), Some(Action::FullScreen));
        assert_eq!(key_action(0x25), Some(Action::Previous));
        assert_eq!(key_action(0x27), Some(Action::Next));
        assert_eq!(key_action(0x54), Some(Action::RollOff));
        assert_eq!(key_action(0x31), Some(Action::Actual));
        assert_eq!(key_action(0x41), None);
    }

    /// The viewer's side of [`Requests`], as `imp` does it: it keeps the
    /// neighbours of the image shown, asks for those it lacks and reports
    /// what it let go of.
    struct Viewer {
        held: Vec<usize>,
        dropped: Vec<usize>,
    }

    impl Viewer {
        fn request(&mut self, index: usize, count: usize) -> (Vec<usize>, Vec<usize>) {
            let mut wanted = neighbours(index, count);
            let held = &mut self.held;
            self.dropped
                .extend(held.iter().filter(|i| !wanted.contains(i)));
            held.retain(|i| wanted.contains(i));
            wanted.retain(|i| !held.contains(i));
            (wanted, std::mem::take(&mut self.dropped))
        }

        fn receive(&mut self, index: usize, shown: usize) {
            if index.abs_diff(shown) > 1 {
                self.dropped.push(index);
            } else {
                self.held.push(index);
            }
        }
    }

    #[test]
    fn neighbours_in_order() {
        assert_eq!(neighbours(0, 1), vec![0]);
        assert_eq!(neighbours(0, 3), vec![0, 1]);
        assert_eq!(neighbours(2, 3), vec![2, 1]);
        assert_eq!(neighbours(1, 3), vec![1, 2, 0]);
    }

    /// Going 5, 6, 7 (the last) and back to 5, with the loader seeing
    /// only the last request, still makes 5 again: it was let go of.
    #[test]
    fn skipped_requests_still_remake_dropped_images() {
        let count = 8;
        let mut viewer = Viewer {
            held: Vec::new(),
            dropped: Vec::new(),
        };
        let mut book = Requests::default();
        let (w, d) = viewer.request(5, count);
        book.take(0, &w, &d);
        while let Some(i) = book.next() {
            book.sent(i);
            viewer.receive(i, 5);
        }
        assert_eq!(viewer.held, vec![5, 6, 4]);
        // Three requests the loader takes in at once, the newest last.
        let requests = [
            viewer.request(6, count),
            viewer.request(7, count),
            viewer.request(6, count),
        ];
        for (w, d) in &requests {
            book.take(0, w, d);
        }
        let back = viewer.request(5, count);
        book.take(0, &back.0, &back.1);
        let mut made = Vec::new();
        while let Some(i) = book.next() {
            book.sent(i);
            made.push(i);
            viewer.receive(i, 5);
        }
        assert!(made.contains(&4), "{made:?}");
        let mut held = viewer.held.clone();
        held.sort_unstable();
        assert_eq!(held, vec![4, 5, 6]);
    }

    /// An image on its way to the viewer when the next request leaves
    /// it out of what is lacking isn't made twice.
    #[test]
    fn images_on_the_way_are_not_made_twice() {
        let mut book = Requests::default();
        book.take(0, &[3], &[]);
        assert_eq!(book.next(), Some(3));
        book.sent(3);
        // The viewer hasn't received 3 yet, so asks for it again.
        book.take(0, &[3, 4, 2], &[]);
        assert_eq!(book.next(), Some(4));
        // A new display state makes everything again.
        book.take(1, &[3], &[]);
        assert_eq!(book.next(), Some(3));
    }

    #[test]
    fn fit_never_enlarges() {
        assert_eq!(Camera::fit_scale((1920, 1080), (3840, 2160)), 1.0);
        assert_eq!(Camera::fit_scale((7680, 4320), (3840, 2160)), 0.5);
        let rect = Camera::default().rect((1920, 1080), (3840, 2160));
        assert_eq!(rect, [960.0, 540.0, 2880.0, 1620.0]);
    }

    #[test]
    fn zoom_keeps_point_under_pointer() {
        let (image, screen) = ((3840, 2160), (1920, 1080));
        let mut camera = Camera::default();
        camera.zoom_at(2.0, (480.0, 270.0), image, screen);
        assert_eq!(camera.zoom, Some(1.0));
        // The image point under the pointer was (960, 540).
        let rect = camera.rect(image, screen);
        assert!((480.0 - rect[0] - 960.0).abs() < 0.01);
        assert!((270.0 - rect[1] - 540.0).abs() < 0.01);
        // Zooming back out past the fit returns to it.
        camera.zoom_at(0.4, (480.0, 270.0), image, screen);
        assert_eq!(camera, Camera::default());
    }

    #[test]
    fn pan_stays_on_image() {
        let (image, screen) = ((3840, 2160), (1920, 1080));
        let mut camera = Camera::default();
        camera.actual_at((960.0, 540.0), image, screen);
        camera.pan((100_000.0, 100_000.0), image, screen);
        assert_eq!(camera.rect(image, screen)[..2], [0.0, 0.0]);
        camera.pan((-100_000.0, -100_000.0), image, screen);
        assert_eq!(camera.rect(image, screen)[2..], [1920.0, 1080.0]);
    }

    #[test]
    fn actual_size_of_small_image() {
        let mut camera = Camera::default();
        camera.actual_at((10.0, 10.0), (800, 600), (1920, 1080));
        assert_eq!(camera.zoom, Some(1.0));
        assert_eq!(
            camera.rect((800, 600), (1920, 1080)),
            [560.0, 240.0, 1360.0, 840.0]
        );
    }

    #[test]
    fn roll_off_curve() {
        // Identity below the knee and when the source fits.
        assert_eq!(roll_off(5.0, 7.5, 20.0, 12.5), 5.0);
        assert_eq!(roll_off(15.0, 7.5, 12.0, 12.5), 15.0);
        // The source peak lands on the target, values rise monotonically.
        assert!((roll_off(20.0, 7.5, 20.0, 12.5) - 12.5).abs() < 1e-4);
        let mut last = 7.5;
        for i in 1..100 {
            let v = roll_off(7.5 + i as f32 * 0.2, 7.5, 20.0, 12.5);
            assert!(v > last);
            last = v;
        }
        // Smooth at the knee: slope 1 just above it.
        let slope = (roll_off(7.501, 7.5, 20.0, 12.5) - 7.5) / 0.001;
        assert!((slope - 1.0).abs() < 0.01);
    }

    #[test]
    fn tone_only_when_asked_and_needed() {
        assert_eq!(Tone::new(1.0, 20.0, &HDR_DISPLAY, false).knee, f32::MAX);
        assert_eq!(Tone::new(1.0, 10.0, &HDR_DISPLAY, true).knee, f32::MAX);
        let sdr = Display {
            hdr: false,
            ..HDR_DISPLAY
        };
        assert_eq!(Tone::new(1.0, 20.0, &sdr, true).knee, f32::MAX);
        let tone = Tone::new(1.0, 20.0, &HDR_DISPLAY, true);
        assert!((tone.apply(20.0) - 12.5).abs() < 1e-4);
        assert_eq!(tone.apply(1.0), 1.0);
    }

    #[test]
    fn sdr_images_at_display_white() {
        assert_eq!(hdr_scale(false, None, &HDR_DISPLAY), 2.5);
        assert_eq!(hdr_scale(true, None, &HDR_DISPLAY), 1.0);
        // A gain map photo with 203-nit white shows it at 200 nits.
        let s = hdr_scale(true, Some(203.0), &HDR_DISPLAY);
        assert!((s * 203.0 - 200.0).abs() < 1e-3);
    }

    #[test]
    fn info() {
        let shown = Shown {
            width: 3840,
            height: 2160,
            hdr: true,
            peak_nits: 1210.4,
        };
        let line = info_line(
            Path::new("C:/x/shot.png"),
            (2, 12),
            Some(&shown),
            &HDR_DISPLAY,
            false,
            0.5,
        );
        assert_eq!(
            line,
            "shot.png  ·  3 of 12  ·  3840×2160  ·  HDR, peak 1,210 nits  ·  display HDR, 1,000 nits  ·  highlights as in the file (T)  ·  50%"
        );
        let sdr = Display {
            hdr: false,
            ..HDR_DISPLAY
        };
        let line = info_line(Path::new("a.jxr"), (0, 1), None, &sdr, false, 1.0);
        assert_eq!(line, "a.jxr  ·  display SDR: tone-mapped preview  ·  100%");
    }

    #[test]
    fn folders_expand() {
        let dir = std::env::temp_dir().join(format!("hdrshot-view-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["b.png", "a.jxr", "notes.txt"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        let files = files_to_show(&[dir.clone(), dir.join("a.jxr"), PathBuf::from("z.exr")]);
        assert_eq!(
            files,
            vec![dir.join("a.jxr"), dir.join("b.png"), PathBuf::from("z.exr")]
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
