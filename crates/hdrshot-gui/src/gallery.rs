//! The Screenshots view: the screenshots hdrshot took, as a grid of
//! thumbnails, newest first and grouped by day, with a filter by game. A
//! screenshot is its `.jxr` file, or, once that was deleted after
//! converting, the images made from it.
//!
//! It has to stay smooth with thousands of screenshots, so the folder is
//! scanned on a background thread (when the view opens, after each new
//! screenshot and after one is deleted), only the tiles in sight are laid
//! out and drawn, and only their thumbnails are decoded, on threads of
//! their own. Closing frees textures but keeps a bounded local disk cache.

mod cache;

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Condvar, Mutex};
use std::time::SystemTime;

use super::{
    App, COPY_FILE_HINT, Color32, ConvertOptions, CopyKind, Deserialize, Existing, Outputs, Page,
    Path, PathBuf, RECYCLE_BIN, Receiver, RichText, SdrOptions, Sender, Sense, Serialize, Stroke,
    Vec2, channel, convert, copy_menu_open, cover_uv, icons, previews, reveal, screenshot, theme,
    viewer,
};
use viewer::Source;

/// The two views under the header.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum View {
    /// The file list, to convert images.
    #[default]
    Files,
    Screenshots,
}

/// Narrowest a tile gets before the grid drops a column.
const MIN_TILE_WIDTH: f32 = 150.0;
/// Room between tiles.
const GAP: f32 = 8.0;
/// Height of the line under a thumbnail with the game and time.
const CAPTION_HEIGHT: f32 = 26.0;
/// Height of a day's heading.
const HEADING_HEIGHT: f32 = 30.0;
const RADIUS: u8 = 9;
/// Thumbnails are decoded to fit a square this size, in pixels: sharp on
/// the widest tiles at 125 % scale, small enough to keep many.
const THUMB_BOX: u32 = 384;
/// Thumbnails kept, at least: beyond that those seen longest ago go.
const CACHE: usize = 160;
/// Threads decoding thumbnails. Each holds a whole decoded screenshot
/// (about 100 MB for 4K) while it works.
const DECODERS: usize = 2;
/// How deep into subfolders the scan looks. Screenshots are in the folder
/// itself or a folder per game, maybe with a month's and an originals
/// folder in it; deeper ones are someone else's files.
pub(crate) const MAX_DEPTH: usize = 3;

/// The month names for the day headings.
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

/// When a screenshot was taken, as its name says, in local time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Stamp {
    pub(crate) year: u16,
    pub(crate) month: u8,
    pub(crate) day: u8,
    pub(crate) hour: u8,
    pub(crate) minute: u8,
    pub(crate) second: u8,
}

impl Stamp {
    fn date(self) -> (u16, u8, u8) {
        (self.year, self.month, self.day)
    }

    /// When it starts, on Windows, which names screenshots so.
    pub(crate) fn start(self) -> Option<SystemTime> {
        let [month, day, hour, minute, second] =
            [self.month, self.day, self.hour, self.minute, self.second].map(u16::from);
        hdrshot_platform::capture::local_time([self.year, month, day, hour, minute, second])
    }
}

/// What a screenshot's file name says: "Game 2026-11-28 13-45-02", with
/// " (2)" and so on after it for a second one in the same second.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Name<'a> {
    /// The game, empty for a screenshot of no window in particular.
    pub(crate) game: &'a str,
    pub(crate) taken: Option<Stamp>,
    /// The number in brackets, 1 without one.
    pub(crate) number: u32,
}

/// Reads a screenshot's file stem as `screenshot::file_stem` writes it.
/// A stem without the time is all game.
pub(crate) fn parse_stem(stem: &str) -> Name<'_> {
    let (base, number) = without_number(stem);
    // A crop, such as "… 09-05-02_crop_hdr (2)", shows on its own with
    // the time of its screenshot.
    let mut uncropped = split_type(base).0;
    while let Some(rest) = uncropped.strip_suffix(hdrshot_core::crop::CROP_ENDING) {
        uncropped = rest;
    }
    // A crop of the second screenshot of a second, "… 09-05-02 (2)_crop".
    let base = if uncropped.len() < split_type(base).0.len() {
        without_number(uncropped).0
    } else {
        base
    };
    // "YYYY-MM-DD HH-MM-SS"
    let len = 19;
    if let Some(at) = base.len().checked_sub(len)
        && base.is_char_boundary(at)
        && let Some(taken) = parse_stamp(&base[at..])
    {
        let rest = &base[..at];
        if rest.is_empty() || rest.ends_with(' ') {
            return Name {
                game: rest.trim(),
                taken: Some(taken),
                number,
            };
        }
    }
    Name {
        game: stem,
        taken: None,
        number: 1,
    }
}

/// "2026-11-28 13-45-02", as screenshot names end.
fn parse_stamp(text: &str) -> Option<Stamp> {
    let bytes = text.as_bytes();
    let shape = bytes.len() == 19
        && bytes.iter().enumerate().all(|(i, &b)| match i {
            4 | 7 | 13 | 16 => b == b'-',
            10 => b == b' ',
            _ => b.is_ascii_digit(),
        });
    if !shape {
        return None;
    }
    let number = |from: usize, to: usize| text[from..to].parse::<u16>().ok();
    let stamp = Stamp {
        year: number(0, 4)?,
        month: number(5, 7)? as u8,
        day: number(8, 10)? as u8,
        hour: number(11, 13)? as u8,
        minute: number(14, 16)? as u8,
        second: number(17, 19)? as u8,
    };
    // Year 0 isn't a real one, and the weekday needs the year before.
    let valid = stamp.year > 0
        && (1..=12).contains(&stamp.month)
        && (1..=31).contains(&stamp.day)
        && stamp.hour < 24
        && stamp.minute < 60
        && stamp.second < 60;
    valid.then_some(stamp)
}

/// The game of the screenshot at `relative`, its path inside the
/// screenshot folder: the folder it is in, if it is in one (one folder per
/// game, maybe with one per month in it), else its name without the time. Also returns that time and the
/// number after it.
pub(crate) fn describe(relative: &Path) -> (String, Option<Stamp>, u32) {
    let stem = relative.file_stem().unwrap_or_default().to_string_lossy();
    let name = parse_stem(&stem);
    // The game's folder, if any: the first one that isn't a month's.
    let folder = relative
        .parent()
        .into_iter()
        .flat_map(Path::components)
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .find(|name| {
            !hdrshot_platform::capture::is_month_folder(name)
                && name != hdrshot_core::ORIGINALS_FOLDER
        });
    let game = match (folder, name.taken) {
        (Some(folder), _) => folder,
        (None, Some(_)) if !name.game.is_empty() => name.game.to_owned(),
        (None, Some(_)) => "Screenshot".to_owned(),
        (None, None) => "Other".to_owned(),
    };
    (game, name.taken, name.number)
}

/// The heading of a day: "Saturday, 28 November 2026".
pub(crate) fn day_heading((year, month, day): (u16, u8, u8)) -> String {
    let weekday = WEEKDAYS[weekday(year, month, day)];
    let month = MONTHS[usize::from(month.clamp(1, 12)) - 1];
    format!("{weekday}, {day} {month} {year}")
}

/// The day of the week, 0 for Sunday (Sakamoto's method).
fn weekday(year: u16, month: u8, day: u8) -> usize {
    const OFFSETS: [usize; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let month = usize::from(month.clamp(1, 12));
    let year = usize::from(year).saturating_sub(usize::from(month < 3));
    (year + year / 4 - year / 100 + year / 400 + OFFSETS[month - 1] + usize::from(day)) % 7
}

/// What an image of a screenshot is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum ImageKind {
    Hdr,
    Sdr,
    /// A copy made for Discord.
    Discord,
}

/// One screenshot in the folder.
pub(crate) struct Shot {
    /// Its JPEG XR file, unless it was deleted once converted.
    original: Option<PathBuf>,
    /// The images made from it that are there, the HDR ones first.
    images: Vec<(ImageKind, PathBuf)>,
    /// The file shown: the JPEG XR file if it is there, else the first
    /// image.
    pub(crate) image: PathBuf,
    pub(crate) game: String,
    /// When it was taken, from its name; `None` for files named otherwise.
    pub(crate) taken: Option<Stamp>,
    /// The number after the time, for two taken in the same second.
    number: u32,
    /// For ordering files whose name has no time.
    modified: Option<SystemTime>,
}

impl Shot {
    /// Whether its JPEG XR file is there.
    fn original(&self) -> bool {
        self.original.is_some()
    }

    fn made(&self, kind: ImageKind) -> Option<&PathBuf> {
        self.images
            .iter()
            .find(|(k, _)| *k == kind)
            .map(|(_, path)| path)
    }

    /// Its HDR and SDR images.
    fn outputs(&self) -> Outputs {
        Outputs {
            hdr: self.made(ImageKind::Hdr).cloned(),
            sdr: self.made(ImageKind::Sdr).cloned(),
            ..Outputs::default()
        }
    }

    /// Every file of it, for the Recycle Bin: the JPEG XR file and the
    /// images made from it, so none of them shows up as a tile again.
    fn files(&self) -> Vec<PathBuf> {
        self.original
            .iter()
            .chain(self.images.iter().map(|(_, path)| path))
            .cloned()
            .collect()
    }
}

/// Newest first: by the time in the name, then those without one by when
/// they were last changed.
fn newest_first(a: &Shot, b: &Shot) -> Ordering {
    match (a.taken, b.taken) {
        (Some(x), Some(y)) => (y, b.number).cmp(&(x, a.number)),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => b.modified.cmp(&a.modified),
    }
    .then_with(|| b.image.cmp(&a.image))
}

/// Image files a screenshot's images can be.
const IMAGE_EXTENSIONS: [&str; 5] = ["png", "avif", "jxl", "jpg", "jpeg"];

/// What image names end in after the screenshot's name, as `{type}` and
/// the Discord copy write them.
const TYPE_ENDINGS: [(&str, ImageKind); 3] = [
    ("_discord", ImageKind::Discord),
    ("_hdr", ImageKind::Hdr),
    ("_sdr", ImageKind::Sdr),
];

/// The newest image made of a screenshot in `dir`, or the output folder of
/// `options` elsewhere, by the time in its name, and when that second
/// starts. It looks through the folders: not for the window's thread.
pub(crate) fn newest_made_in(
    dir: &Path,
    options: &ConvertOptions,
) -> Option<(SystemTime, PathBuf)> {
    let (taken, image) = newest_made(&scan(dir, options))?;
    Some((taken.start()?, image))
}

/// When the second the name of `image`, made of a screenshot, holds
/// starts.
pub(crate) fn taken_from_name(image: &Path) -> Option<SystemTime> {
    let stem = image.file_stem()?.to_str()?;
    parse_stem(split_type(stem).0).taken?.start()
}

/// Of `shots`, the newest whose image was made, by the time in its name,
/// not when it was written, as converting an old one again writes it anew;
/// and the image.
fn newest_made(shots: &[Shot]) -> Option<(Stamp, PathBuf)> {
    shots
        .iter()
        // A crop has its screenshot's time, but isn't the screenshot.
        .filter(|shot| !is_crop(&shot.image))
        .filter_map(|shot| Some(((shot.taken?, shot.number), shot.images.first()?.1.clone())))
        .max_by(|(a, _), (b, _)| a.cmp(b))
        .map(|((taken, _), image)| (taken, image))
}

/// Whether `image` is a crop of a screenshot, named like
/// `… 09-05-02_crop_hdr.png` or `… 09-05-02_crop_hdr (2).png`.
fn is_crop(image: &Path) -> bool {
    let stem = image
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    split_type(without_number(stem).0)
        .0
        .ends_with(hdrshot_core::crop::CROP_ENDING)
}

/// The name of the screenshot, or for a crop of the crop, that an image
/// named `stem` belongs to, and what its ending says the image is. A
/// crop's HDR and SDR images saved as a second crop, `…_crop_hdr (2)` and
/// `…_crop_sdr (2)`, belong to one crop, `…_crop (2)`.
fn image_name(stem: &str, crop: bool) -> (String, Option<ImageKind>) {
    if !crop {
        let (name, named) = split_type(stem);
        return (name.to_owned(), named);
    }
    let (base, number) = without_number(stem);
    let (name, named) = split_type(base);
    match number {
        1 => (name.to_owned(), named),
        n => (format!("{name} ({n})"), named),
    }
}

/// `stem` without the number a second file of that name gets, as in
/// `shot_hdr (2)`, and that number, 1 if none.
fn without_number(stem: &str) -> (&str, u32) {
    stem.strip_suffix(')')
        .and_then(|s| s.rsplit_once(" ("))
        .filter(|(_, n)| n.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|(base, n)| Some((base, n.parse().ok()?)))
        .unwrap_or((stem, 1))
}

/// The name of the screenshot an image named `stem` was made from, and
/// what its ending says the image is.
pub(crate) fn split_type(stem: &str) -> (&str, Option<ImageKind>) {
    let mut name = stem;
    let mut kind = None;
    while let Some((rest, k)) = TYPE_ENDINGS
        .iter()
        .find_map(|&(ending, k)| Some((name.strip_suffix(ending)?, k)))
    {
        name = rest;
        kind = kind.or(Some(k));
    }
    (name, kind)
}

/// What `image` is, by `named` (its name's ending), else the folder it is
/// in, else its format: AVIF and JPEG XL are only made in HDR, and a JPEG
/// is HDR with a gain map (Ultra HDR).
fn kind_of(image: &Path, named: Option<ImageKind>) -> ImageKind {
    let folder = image
        .parent()
        .and_then(Path::file_name)
        .and_then(|n| n.to_str())
        .map(str::to_ascii_lowercase);
    let extension = image
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    named
        .or(match folder.as_deref() {
            Some("hdr") => Some(ImageKind::Hdr),
            Some("sdr") => Some(ImageKind::Sdr),
            _ => None,
        })
        .unwrap_or_else(|| match extension.as_deref() {
            Some("jpg" | "jpeg") if !is_ultra_hdr_jpeg(image) => ImageKind::Sdr,
            _ => ImageKind::Hdr,
        })
}

/// Whether the JPEG `image` has a gain map, read from the file.
fn is_ultra_hdr_jpeg(image: &Path) -> bool {
    #[cfg(test)]
    tests::JPEGS_READ.with(|read| read.set(read.get() + 1));
    hdrshot_core::input::is_ultra_hdr_jpeg(image)
}

/// The folder a screenshot's file belongs to: its own, or the one above
/// for an originals, hdr or sdr folder.
fn home(path: &Path) -> PathBuf {
    let parent = path.parent().unwrap_or_else(|| Path::new(""));
    let up = parent
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| {
            [hdrshot_core::ORIGINALS_FOLDER, "hdr", "sdr"]
                .iter()
                .any(|f| n.eq_ignore_ascii_case(f))
        });
    match parent.parent() {
        Some(above) if up => above.to_path_buf(),
        _ => parent.to_path_buf(),
    }
}

/// A screenshot, by the folder it belongs to and its name.
type Key = (PathBuf, String);

fn key_of(original: &Path) -> Key {
    let stem = original.file_stem().unwrap_or_default().to_string_lossy();
    (home(original), stem.into_owned())
}

/// The files of a screenshot found.
#[derive(Default)]
struct Found {
    original: Option<PathBuf>,
    images: Vec<(ImageKind, PathBuf)>,
}

/// Puts the JPEG XR files `jxr` and `images` in `dir` and its subfolders.
fn walk(dir: &Path, depth: usize, jxr: &mut Vec<PathBuf>, images: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        // Links aren't followed, so a link up the tree can't loop.
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        let is = |ext: &str| {
            path.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(ext))
        };
        if kind.is_dir() {
            if depth > 0 {
                walk(&path, depth - 1, jxr, images);
            }
        } else if kind.is_file() && is("jxr") {
            jxr.push(path);
        } else if kind.is_file() && IMAGE_EXTENSIONS.into_iter().any(is) {
            images.push(path);
        }
    }
}

/// The screenshots in `dir` and its subfolders, newest first: each JPEG
/// XR file with the images made from it, and the images of those whose
/// JPEG XR was deleted once converted. Images go with a screenshot by
/// name, whatever format, type and naming made them, so changing those
/// settings later loses none; `options` name them first, for a pattern of
/// one's own. The output folder of `options`, if elsewhere, is looked
/// through too. Other images aren't screenshots: their name has no time.
fn scan(dir: &Path, options: &ConvertOptions) -> Vec<Shot> {
    let (mut jxr, mut images, mut elsewhere) = (Vec::new(), Vec::new(), Vec::new());
    walk(dir, MAX_DEPTH, &mut jxr, &mut images);
    if let Some(out) = options.output_dir.as_deref()
        && !out.starts_with(dir)
    {
        // Maybe with hdr and sdr folders; the screenshot folder, which
        // may be inside it, was looked through already.
        walk(out, 1, &mut Vec::new(), &mut elsewhere);
        elsewhere.retain(|image| !image.starts_with(dir));
    }
    let mut found: HashMap<Key, Found> = HashMap::new();
    // A screenshot's key by its name, for images in the output folder.
    let mut by_name: HashMap<String, Key> = HashMap::new();
    for path in jxr {
        let mut key = key_of(&path);
        // The same name in a folder and its originals folder: both show.
        if found.contains_key(&key) {
            key = (path.clone(), key.1);
        }
        by_name.entry(key.1.clone()).or_insert_with(|| key.clone());
        found.entry(key).or_default().original = Some(path);
    }
    let images = images.into_iter().map(|p| (p, false));
    for (image, away) in images.chain(elsewhere.into_iter().map(|p| (p, true))) {
        let Some(stem) = image.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let (name, named) = image_name(stem, is_crop(&image));
        let name = name.as_str();
        let by_options = source_of(&image, options)
            .map(|(source, hdr)| {
                let kind = if hdr { ImageKind::Hdr } else { ImageKind::Sdr };
                (key_of(&source), kind)
            })
            .filter(|(key, _)| found.contains_key(key));
        let (key, kind) = if let Some(by_options) = by_options {
            by_options
        } else {
            let key = away
                .then(|| by_name.get(name).cloned())
                .flatten()
                .unwrap_or_else(|| (home(&image), name.to_owned()));
            // Other images aren't looked into: an output folder such as
            // Pictures may hold thousands.
            if !found.contains_key(&key) && parse_stem(&key.1).taken.is_none() {
                continue;
            }
            (key, kind_of(&image, named))
        };
        found.entry(key).or_default().images.push((kind, image));
    }
    let mut shots: Vec<Shot> = found
        .into_iter()
        .filter_map(|(key, found)| shot_of(dir, key, found))
        .collect();
    shots.sort_by(newest_first);
    shots
}

/// The screenshot that the original and images `found` under `key` make,
/// described by its place in `dir`; `None` if there is nothing to show.
fn shot_of(dir: &Path, (folder, name): Key, found: Found) -> Option<Shot> {
    let Found {
        original,
        mut images,
    } = found;
    images.sort();
    let image = original
        .clone()
        .or_else(|| images.first().map(|(_, path)| path.clone()))?;
    let place = original
        .clone()
        .unwrap_or_else(|| folder.join(format!("{name}.jxr")));
    let relative = place
        .strip_prefix(dir)
        .unwrap_or_else(|_| Path::new(place.file_name().unwrap_or_default()));
    let (game, taken, number) = describe(relative);
    let modified = match taken {
        Some(_) => None,
        None => std::fs::metadata(&image).and_then(|m| m.modified()).ok(),
    };
    Some(Shot {
        original,
        images,
        image,
        game,
        taken,
        number,
        modified,
    })
}

/// The JPEG XR screenshot `image` was made from, deleted or not, if
/// `options` name its images so, and whether it is the HDR one. The name
/// may end in the type, as in "_hdr", and it may be in a folder of the
/// type's.
fn source_of(image: &Path, options: &ConvertOptions) -> Option<(PathBuf, bool)> {
    let stem = image.file_stem()?.to_str()?;
    let bare = stem.rsplit_once('_').map(|(name, _)| name);
    // The folder it is in, or the one above, with Subfolders.
    let dirs = image.ancestors().skip(1).take(2);
    let names = [Some(stem), bare].into_iter().flatten();
    dirs.flat_map(|dir| {
        names
            .clone()
            .map(move |name| dir.join(format!("{name}.jxr")))
    })
    .find_map(|source| {
        let outputs = hdrshot_core::output_paths(&source, options);
        if outputs.hdr.as_deref() == Some(image) {
            Some((source, true))
        } else if outputs.sdr.as_deref() == Some(image) {
            Some((source, false))
        } else {
            None
        }
    })
}

/// A thumbnail and the frame it was last in sight.
struct Thumbnail {
    /// `None` if the screenshot couldn't be read.
    texture: Option<egui::TextureHandle>,
    seen: u64,
}

/// What the decoding threads share: the screenshots to decode next, in
/// order, and those being decoded.
#[derive(Default)]
struct Queue {
    wanted: Vec<PathBuf>,
    busy: HashSet<PathBuf>,
    closed: bool,
}

type Decoded = (PathBuf, Option<egui::ColorImage>);

/// Waits for a thumbnail to be wanted and marks it busy; `None` once the
/// loader is dropped.
fn next_wanted(queue: &(Mutex<Queue>, Condvar)) -> Option<PathBuf> {
    let (lock, wake) = queue;
    let mut q = lock
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    while q.wanted.is_empty() && !q.closed {
        q = wake
            .wait(q)
            .unwrap_or_else(std::sync::PoisonError::into_inner);
    }
    if q.closed {
        return None;
    }
    let path = q.wanted.remove(0);
    q.busy.insert(path.clone());
    Some(path)
}

/// Decodes thumbnails on [`DECODERS`] threads. The list of those wanted is
/// replaced every frame with the tiles in sight, so scrolling past
/// thousands doesn't queue them all. The threads end when this is dropped.
struct Loader {
    queue: Arc<(Mutex<Queue>, Condvar)>,
    done: Receiver<Decoded>,
}

impl Loader {
    fn new(ctx: &egui::Context) -> Self {
        let queue = Arc::new((Mutex::new(Queue::default()), Condvar::new()));
        let (sender, done) = channel();
        let cache = Arc::new(cache::Cache::open());
        for _ in 0..DECODERS {
            let (queue, sender, ctx) = (queue.clone(), sender.clone(), ctx.clone());
            let cache = Arc::clone(&cache);
            std::thread::spawn(move || {
                while let Some(path) = next_wanted(&queue) {
                    let image = cache.load(&path, || {
                        hdrshot_core::preview(&path, &Default::default(), THUMB_BOX, THUMB_BOX)
                            .ok()
                            .map(|preview| previews::sdr_image(&preview, &SdrOptions::default()))
                    });
                    // Still busy until the app has it (see `take_done`).
                    if sender.send((path, image)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            });
        }
        Self { queue, done }
    }

    /// The thumbnails decoded since last asked. Only now are they no
    /// longer busy: until the app has them, a frame asking for those not
    /// shown yet would otherwise have them decoded again.
    fn take_done(&self) -> Vec<Decoded> {
        let done: Vec<Decoded> = self.done.try_iter().collect();
        if !done.is_empty() {
            let mut q = self
                .queue
                .0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for (path, _) in &done {
                q.busy.remove(path);
            }
        }
        done
    }

    /// Decodes `paths` next, in order, in place of those asked for before.
    fn want(&self, paths: Vec<PathBuf>) {
        let (lock, wake) = &*self.queue;
        let mut q = lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let busy = &q.busy;
        let wanted: Vec<PathBuf> = paths.into_iter().filter(|p| !busy.contains(p)).collect();
        if wanted != q.wanted {
            q.wanted = wanted;
            wake.notify_all();
        }
    }
}

impl Drop for Loader {
    fn drop(&mut self) {
        let (lock, wake) = &*self.queue;
        let mut q = lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        q.closed = true;
        q.wanted.clear();
        wake.notify_all();
    }
}

/// The Screenshots view's state.
pub(crate) struct Gallery {
    /// The folder scanned.
    dir: Option<PathBuf>,
    shots: Vec<Shot>,
    /// Whether `shots` is what a scan of `dir` found.
    scanned: bool,
    scan: Option<Receiver<Vec<Shot>>>,
    /// Another scan wanted once the running one ends.
    rescan: bool,
    /// The game shown, or `None` for all.
    filter: Option<String>,
    /// Indices into `shots` of those the filter lets through.
    shown: Vec<usize>,
    /// Each game with its number of screenshots, by name.
    games: Vec<(String, usize)>,
    thumbs: HashMap<PathBuf, Thumbnail>,
    /// Loads thumbnails while the view shows.
    loader: Option<Loader>,
    /// Counts the frames the view showed in, for dropping old thumbnails.
    frame: u64,
    /// Whether Settings showed over the view last frame.
    under_settings: bool,
    /// Screenshots moved to the Recycle Bin, or why they couldn't be.
    trashed: (Sender<Trashed>, Receiver<Trashed>),
}

/// A screenshot moved to the Recycle Bin, or why it couldn't be.
type Trashed = (PathBuf, Result<(), String>);

impl Default for Gallery {
    fn default() -> Self {
        Self {
            dir: None,
            shots: Vec::new(),
            scanned: false,
            scan: None,
            rescan: false,
            filter: None,
            shown: Vec::new(),
            games: Vec::new(),
            thumbs: HashMap::new(),
            loader: None,
            frame: 0,
            under_settings: false,
            trashed: channel(),
        }
    }
}

impl Gallery {
    /// Frees the thumbnails and stops decoding them; the list stays, to
    /// show right away the next time.
    pub(crate) fn close(&mut self) {
        self.loader = None;
        self.thumbs.clear();
    }

    /// How many screenshots the filter lets through.
    pub(crate) fn len(&self) -> usize {
        self.shown.len()
    }

    /// Where the screenshot of `path`, the file shown or its JPEG XR, is
    /// among those the filter lets through.
    pub(crate) fn position(&self, path: &Path) -> Option<usize> {
        self.shown.iter().position(|&i| {
            let shot = &self.shots[i];
            shot.image == path || shot.original.as_deref() == Some(path)
        })
    }

    /// The file shown of each screenshot in the grid, in order.
    pub(crate) fn images(&self) -> Vec<PathBuf> {
        self.shown
            .iter()
            .map(|&i| self.shots[i].image.clone())
            .collect()
    }

    fn shot(&self, index: usize) -> Option<&Shot> {
        self.shown.get(index).map(|&i| &self.shots[i])
    }

    /// Counts the games and applies the filter, after `shots` changed.
    fn refilter(&mut self) {
        let mut counts: HashMap<&str, usize> = HashMap::new();
        for shot in &self.shots {
            *counts.entry(&shot.game).or_default() += 1;
        }
        let mut games: Vec<(String, usize)> = counts
            .into_iter()
            .map(|(game, n)| (game.to_owned(), n))
            .collect();
        games.sort_by_cached_key(|(game, _)| game.to_lowercase());
        self.games = games;
        if self
            .filter
            .as_ref()
            .is_some_and(|f| !self.games.iter().any(|(g, _)| g == f))
        {
            self.filter = None;
        }
        self.shown = (0..self.shots.len())
            .filter(|&i| {
                self.filter
                    .as_ref()
                    .is_none_or(|f| &self.shots[i].game == f)
            })
            .collect();
    }
}

/// Something done to a screenshot in the grid.
enum ShotAction {
    /// Show the large preview of the one at this place in the grid.
    View(usize),
    /// Copy it as this, which becomes what the Copy button gives: its
    /// JPEG XR file if there, and its images.
    Copy(Option<PathBuf>, Outputs, CopyKind),
    /// Copy this saved file as it is.
    CopyFile(PathBuf),
    Open(PathBuf),
    ShowInFolder(PathBuf),
    Convert(PathBuf),
    /// Open the crop view on this file; the image made from it, if any.
    Crop(PathBuf, Option<PathBuf>),
    /// Move these files of a screenshot to the Recycle Bin.
    Trash(Vec<PathBuf>),
}

/// A line of the grid: a day's heading or a row of tiles, as a range of
/// places in the grid. When all of a day's screenshots are of one game, its
/// heading names the game and its tiles show only the time.
enum Line {
    Heading(Option<(u16, u8, u8)>, Option<String>),
    Tiles(std::ops::Range<usize>, Caption),
}

/// What a tile's caption shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Caption {
    GameAndTime,
    Time,
}

impl App {
    /// Whether the Screenshots view is chosen, where it's supported.
    pub(crate) fn showing_gallery(&self) -> bool {
        screenshot::SUPPORTED && self.settings.view == View::Screenshots
    }

    /// The options the outputs of a screenshot were made with.
    pub(crate) fn shot_options(&self) -> ConvertOptions {
        self.batch_options(Existing::Skip, true)
    }

    /// Opens or closes the view as it shows or not, and takes in what the
    /// background threads found.
    pub(crate) fn sync_gallery(&mut self, ctx: &egui::Context) {
        // Settings over the view keeps its thumbnails, so closing it
        // shows them right away; only no more are decoded meanwhile.
        let active = self.showing_gallery() && !self.in_tray();
        let settings = self.settings_shown();
        let settings_closed =
            std::mem::replace(&mut self.gallery.under_settings, settings) && !settings;
        if active && self.gallery.loader.is_none() {
            self.gallery.loader = Some(Loader::new(ctx));
            self.gallery_folder();
            self.rescan_gallery(ctx);
        } else if !active && self.gallery.loader.is_some() {
            self.gallery.close();
        } else if active && settings_closed {
            // The folder may have been changed there.
            self.gallery_folder();
            self.rescan_gallery(ctx);
        }
        if self.settings_shown()
            && let Some(loader) = &self.gallery.loader
        {
            loader.want(Vec::new());
        }
        if let Some(scan) = &self.gallery.scan {
            match scan.try_recv() {
                Ok(shots) => {
                    self.gallery.scan = None;
                    self.gallery.shots = shots;
                    self.gallery.scanned = true;
                    self.gallery.refilter();
                    let paths: HashSet<&Path> = self
                        .gallery
                        .shots
                        .iter()
                        .map(|s| s.image.as_path())
                        .collect();
                    self.gallery
                        .thumbs
                        .retain(|p, _| paths.contains(p.as_path()));
                    if std::mem::take(&mut self.gallery.rescan) {
                        self.rescan_gallery(ctx);
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.gallery.scan = None,
            }
        }
        let trashed: Vec<_> = self.gallery.trashed.1.try_iter().collect();
        for (path, result) in trashed {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let text = match result {
                Ok(()) => format!("Moved {name} to the {RECYCLE_BIN}"),
                Err(e) => format!("Couldn't move {name} to the {RECYCLE_BIN}: {e}"),
            };
            self.show_toast(text, ctx);
            self.rescan_gallery(ctx);
        }
        if let Some(loader) = &self.gallery.loader {
            for (path, image) in loader.take_done() {
                let texture = image.map(|image| {
                    ctx.load_texture("gallery thumb", image, egui::TextureOptions::LINEAR)
                });
                let seen = self.gallery.frame;
                self.gallery
                    .thumbs
                    .insert(path, Thumbnail { texture, seen });
            }
        }
    }

    /// Points the view at the screenshot folder, emptying it if that is
    /// another one than before.
    fn gallery_folder(&mut self) {
        let dir = self.screenshot_dir();
        if dir != self.gallery.dir {
            self.gallery.dir = dir;
            self.gallery.shots.clear();
            self.gallery.thumbs.clear();
            self.gallery.filter = None;
            self.gallery.refilter();
            self.gallery.scanned = false;
            // What a scan of the folder before finds is out of date.
            self.gallery.scan = None;
            self.gallery.rescan = false;
        }
    }

    /// Looks through the screenshot folder again, in the background, if
    /// the view shows.
    pub(crate) fn rescan_gallery(&mut self, ctx: &egui::Context) {
        let options = self.shot_options();
        let gallery = &mut self.gallery;
        if gallery.loader.is_none() {
            return;
        }
        if gallery.scan.is_some() {
            gallery.rescan = true;
            return;
        }
        let Some(dir) = gallery.dir.clone() else {
            return;
        };
        let (sender, receiver) = channel();
        gallery.scan = Some(receiver);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            if sender.send(scan(&dir, &options)).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    /// The switch between the file list and the Screenshots view.
    pub(crate) fn view_toggle(&mut self, ui: &mut egui::Ui) {
        let mut view = self.settings.view;
        let options = [
            (
                View::Files,
                "Convert",
                "Convert images and see what was made",
            ),
            (
                View::Screenshots,
                "Screenshots",
                "The HDR screenshots hdrshot took",
            ),
        ];
        if theme::segmented(ui, &mut view, &options) {
            self.settings.view = view;
            self.viewer = None;
            self.cropper = None;
        }
    }

    pub(crate) fn view_toggle_width(ui: &egui::Ui) -> f32 {
        theme::segmented_width(ui, ["Convert", "Screenshots"])
    }

    /// Shows the large preview of the screenshot at `index` in the grid.
    pub(crate) fn open_gallery_viewer(&mut self, index: usize, ctx: &egui::Context) {
        let Some(shot) = self.gallery.shot(index) else {
            return;
        };
        let path = shot.image.clone();
        let placeholder = self
            .gallery
            .thumbs
            .get(&path)
            .and_then(|t| t.texture.clone());
        self.show_viewer(Source::Gallery, path, placeholder, ctx);
    }

    /// The Screenshots view under the header.
    pub(crate) fn gallery_ui(&mut self, ui: &mut egui::Ui) {
        self.gallery.frame += 1;
        let Some(dir) = self.gallery.dir.clone() else {
            self.no_folder_ui(ui);
            return;
        };
        if self.gallery.shots.is_empty() {
            if self.gallery.scanned {
                self.no_screenshots_ui(ui);
            } else {
                ui.add_space(24.0);
                ui.vertical_centered(|ui| {
                    ui.spinner();
                    ui.weak("Looking for screenshots…");
                });
            }
            return;
        }
        self.gallery_toolbar(ui, &dir);
        self.saves_as_line(ui);
        ui.add_space(6.0);
        self.grid(ui);
    }

    /// What new screenshots are saved as, with a link to change it, so the
    /// output that applies to screenshots is never a guess.
    fn saves_as_line(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!(
                    "New screenshots are saved as {}",
                    self.settings.screenshot_summary()
                ))
                .weak()
                .size(12.0),
            );
            if ui
                .add(
                    egui::Label::new(RichText::new("Change").size(12.0).color(theme::accent(ui)))
                        .sense(Sense::click()),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Open the Screenshots settings")
                .clicked()
            {
                self.page = Page::Settings;
            }
        });
    }

    /// The game filter, and a button that opens the folder.
    fn gallery_toolbar(&mut self, ui: &mut egui::Ui, dir: &Path) {
        ui.horizontal(|ui| {
            let gallery = &mut self.gallery;
            let total = gallery.shots.len();
            if gallery.games.len() > 1 {
                let all = format!("All games ({total})");
                let selected = match &gallery.filter {
                    Some(game) => {
                        let n = gallery
                            .games
                            .iter()
                            .find(|(g, _)| g == game)
                            .map_or(0, |(_, n)| *n);
                        format!("{game} ({n})")
                    }
                    None => all.clone(),
                };
                let before = gallery.filter.clone();
                let width = (ui.available_width() - 40.0).clamp(120.0, 260.0);
                egui::ComboBox::from_id_salt("gallery game")
                    .selected_text(selected)
                    .width(width)
                    .truncate()
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut gallery.filter, None, all);
                        for (game, n) in &gallery.games {
                            ui.selectable_value(
                                &mut gallery.filter,
                                Some(game.clone()),
                                format!("{game} ({n})"),
                            );
                        }
                    });
                if gallery.filter != before {
                    gallery.refilter();
                }
            } else {
                let count = if total == 1 {
                    "1 screenshot".to_owned()
                } else {
                    format!("{total} screenshots")
                };
                ui.label(RichText::new(count).weak());
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if theme::small_icon_button(ui, icons::folder)
                    .on_hover_text(format!("Open {}", dir.display()))
                    .clicked()
                {
                    reveal(dir);
                }
                if self.gallery.scan.is_some() {
                    ui.add(egui::Spinner::new().size(14.0));
                }
            });
        });
    }

    /// The tiles, by day, laid out and drawn only where in sight.
    fn grid(&mut self, ui: &mut egui::Ui) {
        let copy_kind = self.settings.copy_kind;
        let mut visit = Visit::default();
        let gallery = &self.gallery;
        egui::ScrollArea::vertical()
            .id_salt("gallery")
            .auto_shrink([false, false])
            .show_viewport(ui, |ui, viewport| {
                let size = TileSize::for_width(ui.available_width());
                let lines = lines(gallery, size.columns);
                let height = |line: &Line| match line {
                    Line::Heading(..) => HEADING_HEIGHT,
                    Line::Tiles(..) => size.height + GAP,
                };
                ui.set_height(lines.iter().map(height).sum());
                let origin = ui.max_rect().min;
                // Thumbnails just below are decoded too, after those in sight.
                let ahead = viewport.expand2(Vec2::new(0.0, viewport.height() * 0.75));
                let mut y = 0.0;
                for line in &lines {
                    let top = y;
                    y += height(line);
                    if y < ahead.top() || top > ahead.bottom() {
                        continue;
                    }
                    let in_sight = y >= viewport.top() && top <= viewport.bottom();
                    let at = origin + Vec2::new(0.0, top);
                    match line {
                        Line::Heading(day, game) if in_sight => {
                            day_heading_ui(ui, at, *day, game.as_deref());
                        }
                        Line::Heading(..) => {}
                        Line::Tiles(places, caption) => {
                            let row = TileRow {
                                at,
                                size,
                                in_sight,
                                copy_kind,
                                caption: *caption,
                            };
                            row.show(ui, gallery, places.clone(), &mut visit);
                        }
                    }
                }
            });
        self.keep_thumbs(&visit);
        let Visit {
            mut wanted,
            later,
            action,
            ..
        } = visit;
        wanted.extend(later);
        if let Some(loader) = &self.gallery.loader {
            loader.want(wanted);
        }
        if let Some(action) = action {
            let ctx = ui.ctx().clone();
            self.shot_action(action, &ctx);
        }
    }

    /// Marks the thumbnails `visit` saw as seen this frame and drops the
    /// oldest beyond what the cache keeps.
    fn keep_thumbs(&mut self, visit: &Visit) {
        let frame = self.gallery.frame;
        for path in &visit.seen {
            if let Some(thumb) = self.gallery.thumbs.get_mut(path) {
                thumb.seen = frame;
            }
        }
        let keep = CACHE.max(2 * (visit.seen.len() + visit.later.len()));
        if self.gallery.thumbs.len() > keep {
            let mut ages: Vec<(u64, PathBuf)> = self
                .gallery
                .thumbs
                .iter()
                .map(|(p, t)| (t.seen, p.clone()))
                .collect();
            ages.sort_unstable();
            for (_, path) in ages.into_iter().take(self.gallery.thumbs.len() - keep) {
                self.gallery.thumbs.remove(&path);
            }
        }
    }

    fn shot_action(&mut self, action: ShotAction, ctx: &egui::Context) {
        match action {
            ShotAction::View(place) => self.open_image(Source::Gallery, place, ctx),
            ShotAction::Copy(original, outputs, kind) => {
                self.settings.copy_kind = kind;
                self.copy_shot(original, outputs, kind, ctx);
            }
            ShotAction::Open(path) => self.open_file(&path, ctx),
            ShotAction::ShowInFolder(path) => self.show_file_in_folder(&path, ctx),
            ShotAction::CopyFile(path) => self.copy_saved(path, ctx),
            ShotAction::Convert(path) => self.convert_shot(path, ctx),
            ShotAction::Crop(path, made) => {
                let options = ConvertOptions {
                    existing: Existing::KeepBoth,
                    ..self.shot_options()
                };
                self.open_cropper(path, made, options, ctx);
            }
            ShotAction::Trash(files) => self.trash_shot(files, ctx),
        }
    }

    /// Copies a screenshot as `kind` says, in the background. For Discord:
    /// its converted image if there is one, else a PNG made from it now.
    /// The saved file: its converted image (the HDR one if made), else the
    /// JPEG XR screenshot itself. Without the JPEG XR file, its images
    /// stand in for it.
    fn copy_shot(
        &mut self,
        original: Option<PathBuf>,
        outputs: Outputs,
        kind: CopyKind,
        ctx: &egui::Context,
    ) {
        let options = self.shot_options();
        let made_image = outputs.hdr.clone().or_else(|| outputs.sdr.clone());
        let Some(path) = original.or_else(|| made_image.clone()) else {
            return;
        };
        if kind == CopyKind::File {
            return self.copy_saved(made_image.unwrap_or(path), ctx);
        }
        let clipboard = self.clipboard.clone();
        let made = outputs.hdr.is_some() || outputs.sdr.is_some();
        if !made || convert::copy_makes_png(&outputs) {
            self.show_toast("Making the PNG for Discord…".into(), ctx);
        }
        self.copy_in_background(move || {
            if made {
                convert::copy(&clipboard, &path, &outputs, &options)
            } else {
                convert::copy_original(&clipboard, &path, &options)
            }
        });
    }

    /// Adds a screenshot to the file list, shows the list and converts it,
    /// unless a batch is running, when it waits in the list.
    fn convert_shot(&mut self, path: PathBuf, ctx: &egui::Context) {
        self.add_paths([path.clone()]);
        self.settings.view = View::Files;
        if let Some(row) = self.files.iter().position(|e| e.path == path) {
            self.selection.set(row);
            if self.can_convert() {
                self.start_some(vec![row], ctx);
            }
        }
    }

    /// Moves a screenshot's `files` to the Recycle Bin, in the background,
    /// as that can take a moment. It leaves the grid at once.
    fn trash_shot(&mut self, files: Vec<PathBuf>, ctx: &egui::Context) {
        let Some(first) = files.first().cloned() else {
            return;
        };
        let gallery = &mut self.gallery;
        gallery.shots.retain(|s| !files.contains(&s.image));
        for path in &files {
            gallery.thumbs.remove(path);
        }
        gallery.refilter();
        let sender = gallery.trashed.0.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = ::trash::delete_all(&files).map_err(|e| e.to_string());
            if result.is_ok()
                && let Some(dir) = cache::directory()
            {
                cache::forget(&dir, &files);
            }
            let _ = sender.send((first, result));
            ctx.request_repaint();
        });
    }

    /// Without a folder for screenshots (there's no Pictures folder).
    fn no_folder_ui(&mut self, ui: &mut egui::Ui) {
        empty_message(
            ui,
            "No folder for screenshots",
            "Choose where to save them in Settings.",
        );
        ui.vertical_centered(|ui| {
            if ui.button("Open Settings").clicked() {
                self.page = Page::Settings;
            }
        });
    }

    /// Before the first screenshot: how to take one.
    fn no_screenshots_ui(&mut self, ui: &mut egui::Ui) {
        let how = match self.shortcut_name() {
            Some(keys) => format!("Press {keys} in a game to take an HDR screenshot."),
            None => "Set a shortcut in Settings to take HDR screenshots in games.".to_owned(),
        };
        empty_message(ui, "No screenshots yet", &how);
        ui.vertical_centered(|ui| {
            if theme::icon_text_button(ui, icons::camera, "Take one now")
                .on_hover_text("Take an HDR screenshot of what's behind this window")
                .clicked()
            {
                let ctx = ui.ctx().clone();
                self.screenshot_from_window(&ctx);
            }
        });
    }
}

/// The lines of the grid: a heading for each day, then its screenshots in
/// rows of `columns`.
fn lines(gallery: &Gallery, columns: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    let day = |place: usize| gallery.shot(place).and_then(|s| s.taken).map(Stamp::date);
    let mut start = 0;
    while start < gallery.len() {
        let today = day(start);
        let mut end = start + 1;
        while end < gallery.len() && day(end) == today {
            end += 1;
        }
        // Shots without a time in their name are named after the whole
        // name, so only dated shots have a game to share.
        let game = today.and_then(|_| {
            shared_game((start..end).filter_map(|p| gallery.shot(p).map(|s| s.game.as_str())))
        });
        let caption = if game.is_some() {
            Caption::Time
        } else {
            Caption::GameAndTime
        };
        lines.push(Line::Heading(today, game.map(str::to_owned)));
        let mut row = start;
        while row < end {
            let next = (row + columns).min(end);
            lines.push(Line::Tiles(row..next, caption));
            row = next;
        }
        start = end;
    }
    lines
}

/// The game all of `games` are of, if they are all of the same one (and
/// it has a name).
fn shared_game<'a>(mut games: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let first = games.next().filter(|g| !g.is_empty())?;
    games.all(|g| g == first).then_some(first)
}

/// A large icon with a title and a line under it, centered, for an empty
/// view.
fn empty_message(ui: &mut egui::Ui, title: &str, text: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.22).clamp(12.0, 120.0));
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
        icons::camera(ui.painter(), rect, ui.visuals().weak_text_color());
        ui.add_space(10.0);
        ui.label(RichText::new(title).font(theme::semibold(16.0)));
        ui.add_space(2.0);
        ui.label(RichText::new(text).weak());
        ui.add_space(12.0);
    });
}

/// What drawing the grid found this frame.
#[derive(Default)]
struct Visit {
    /// The thumbnails in sight.
    seen: Vec<PathBuf>,
    /// Thumbnails to load: those in sight, then those just below.
    wanted: Vec<PathBuf>,
    later: Vec<PathBuf>,
    action: Option<ShotAction>,
}

/// The size of the tiles and how many fit in a row.
#[derive(Clone, Copy)]
struct TileSize {
    columns: usize,
    width: f32,
    height: f32,
}

impl TileSize {
    fn for_width(width: f32) -> Self {
        let columns = (((width + GAP) / (MIN_TILE_WIDTH + GAP)).floor() as usize).max(1);
        let tile_width = ((width - GAP * (columns - 1) as f32) / columns as f32).floor();
        let thumb_height = (tile_width * 9.0 / 16.0).round();
        Self {
            columns,
            width: tile_width,
            height: thumb_height + CAPTION_HEIGHT,
        }
    }
}

/// A row of tiles with its top left corner `at`.
struct TileRow {
    at: egui::Pos2,
    size: TileSize,
    /// Drawn only if so; otherwise its thumbnails are only loaded ahead.
    in_sight: bool,
    copy_kind: CopyKind,
    caption: Caption,
}

impl TileRow {
    fn show(
        &self,
        ui: &egui::Ui,
        gallery: &Gallery,
        places: std::ops::Range<usize>,
        visit: &mut Visit,
    ) {
        for (column, place) in places.enumerate() {
            let Some(shot) = gallery.shot(place) else {
                continue;
            };
            let thumb = gallery.thumbs.get(&shot.image);
            if thumb.is_none() {
                let list = if self.in_sight {
                    &mut visit.wanted
                } else {
                    &mut visit.later
                };
                list.push(shot.image.clone());
            }
            if !self.in_sight {
                continue;
            }
            visit.seen.push(shot.image.clone());
            let x = column as f32 * (self.size.width + GAP);
            let rect = egui::Rect::from_min_size(
                self.at + Vec2::new(x, 0.0),
                Vec2::new(self.size.width, self.size.height),
            );
            if let Some(done) = tile(ui, rect, shot, place, thumb, self.copy_kind, self.caption) {
                visit.action = Some(done);
            }
        }
    }
}

/// A day's heading over its tiles, its baseline near the bottom of the
/// line at `at`.
fn day_heading_ui(ui: &egui::Ui, at: egui::Pos2, day: Option<(u16, u8, u8)>, game: Option<&str>) {
    let mut text = day.map_or_else(|| "Other".to_owned(), day_heading);
    if let Some(game) = game {
        text = format!("{text} \u{00b7} {game}");
    }
    let color = ui.visuals().text_color();
    let mut job = egui::text::LayoutJob::simple_singleline(text, theme::semibold(13.5), color);
    // A long game name ends in "…" rather than running off the side.
    job.wrap = egui::text::TextWrapping::truncate_at_width(ui.max_rect().width() - 2.0);
    let painter = ui.painter();
    let heading = painter.layout_job(job);
    let bottom_left = at + Vec2::new(2.0, HEADING_HEIGHT - 9.0);
    painter.galley(
        bottom_left - Vec2::new(0.0, heading.size().y),
        heading,
        color,
    );
}

/// One screenshot's tile: its thumbnail (`None` while loading), the game
/// and the time, with buttons over the thumbnail while pointed at and a
/// right-click menu. `rect` is the thumbnail with the caption under it.
fn tile(
    ui: &egui::Ui,
    rect: egui::Rect,
    shot: &Shot,
    place: usize,
    thumb: Option<&Thumbnail>,
    copy_kind: CopyKind,
    caption: Caption,
) -> Option<ShotAction> {
    let response = ui
        .interact(
            rect,
            ui.scope_id().with(("shot", &shot.image)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let pointed = ui.rect_contains_pointer(rect);
    let visuals = ui.visuals();
    let t = theme::fade(ui, response.id, pointed || response.context_menu_opened());
    let fill = theme::mix(
        visuals.faint_bg_color,
        visuals.widgets.inactive.weak_bg_fill,
        t,
    );
    let edge = visuals.widgets.noninteractive.bg_stroke.color;
    let edge = theme::mix(edge, theme::mix(edge, visuals.selection.bg_fill, 0.55), t);
    theme::surface(
        ui.painter(),
        rect,
        f32::from(RADIUS),
        fill,
        edge,
        visuals.dark_mode,
    );
    let thumb_height = rect.height() - CAPTION_HEIGHT;
    let thumb_rect = egui::Rect::from_min_size(rect.min, Vec2::new(rect.width(), thumb_height));
    thumbnail_ui(ui, thumb_rect, thumb);
    let caption_rect = egui::Rect::from_min_max(
        egui::pos2(rect.left() + 8.0, thumb_rect.bottom()),
        egui::pos2(rect.right() - 8.0, rect.bottom()),
    );
    caption_ui(ui, caption_rect, shot, caption);

    let mut action = response.clicked().then_some(ShotAction::View(place));
    // Also while the Copy menu is open, so it stays while the pointer
    // moves into it.
    let copy_id = ui.scope_id().with(("copy pill", &shot.image));
    if (pointed || copy_menu_open(ui.ctx(), copy_id))
        && let Some(button) = tile_buttons(ui, thumb_rect, shot, copy_kind, copy_id)
    {
        action = Some(button);
    }
    response.context_menu(|ui| {
        if let Some(menu) = shot_menu(ui, shot, place) {
            action = Some(menu);
            ui.close();
        }
    });
    action
}

/// The picture in a tile: blank while `thumb` loads, an image icon if it
/// couldn't be read.
fn thumbnail_ui(ui: &egui::Ui, rect: egui::Rect, thumb: Option<&Thumbnail>) {
    let top = egui::CornerRadius {
        nw: RADIUS,
        ne: RADIUS,
        sw: 0,
        se: 0,
    };
    let painter = ui.painter();
    let visuals = ui.visuals();
    if let Some(texture) = thumb.and_then(|t| t.texture.as_ref()) {
        let [w, h] = texture.resolution();
        let uv = cover_uv(w as f32 / h.max(1) as f32, rect.width() / rect.height());
        egui::Image::new((texture.id(), rect.size()))
            .uv(uv)
            .corner_radius(top)
            .paint_at(ui, rect);
        return;
    }
    painter.rect_filled(rect, top, visuals.widgets.inactive.bg_fill);
    if thumb.is_some() {
        let icon = egui::Rect::from_center_size(rect.center(), Vec2::splat(22.0));
        icons::image(painter, icon, visuals.weak_text_color());
    }
}

/// The game on the left of a tile's `rect`, the time on the right; or only
/// the time, on the left, when the day's heading names the game.
fn caption_ui(ui: &egui::Ui, rect: egui::Rect, shot: &Shot, caption: Caption) {
    let visuals = ui.visuals();
    let time = shot
        .taken
        .map_or_default(|t| format!("{:02}:{:02}", t.hour, t.minute));
    let painter = ui.painter();
    if caption == Caption::Time {
        let time =
            painter.layout_no_wrap(time, egui::FontId::proportional(13.0), visuals.text_color());
        painter.galley(
            egui::pos2(rect.left(), rect.center().y - time.size().y / 2.0),
            time,
            visuals.text_color(),
        );
        return;
    }
    let time = painter.layout_no_wrap(
        time,
        egui::FontId::proportional(12.0),
        visuals.weak_text_color(),
    );
    let mut job = egui::text::LayoutJob::simple_singleline(
        shot.game.clone(),
        egui::FontId::proportional(13.0),
        visuals.text_color(),
    );
    job.wrap =
        egui::text::TextWrapping::truncate_at_width((rect.width() - time.size().x - 8.0).max(10.0));
    let game = painter.layout_job(job);
    painter.galley(
        egui::pos2(rect.left(), rect.center().y - game.size().y / 2.0),
        game,
        visuals.text_color(),
    );
    painter.galley(
        egui::pos2(
            rect.right() - time.size().x,
            rect.center().y - time.size().y / 2.0,
        ),
        time,
        visuals.weak_text_color(),
    );
}

/// The buttons over a pointed-at tile's thumbnail: Recycle Bin, Show in
/// folder and Open along the top, from the right, and Copy at the bottom
/// left.
fn tile_buttons(
    ui: &egui::Ui,
    thumb_rect: egui::Rect,
    shot: &Shot,
    copy_kind: CopyKind,
    copy_id: egui::Id,
) -> Option<ShotAction> {
    let mut action = None;
    let outputs = shot.outputs();
    let size = 26.0;
    let mut right = thumb_rect.right() - 6.0;
    let mut button = |icon: icons::Icon, hint: String| {
        let at = egui::Rect::from_min_size(
            egui::pos2(right - size, thumb_rect.top() + 6.0),
            Vec2::splat(size),
        );
        right -= size + 4.0;
        tile_button(ui, at, icon, &hint).clicked()
    };
    if button(icons::trash, format!("Move to the {RECYCLE_BIN}")) {
        action = Some(ShotAction::Trash(shot.files()));
    }
    if button(icons::folder, "Show in folder".to_owned()) {
        action = Some(ShotAction::ShowInFolder(shot.image.clone()));
    }
    if let Some(made) = outputs.hdr.as_ref().or(outputs.sdr.as_ref()) {
        let name = made.file_name().unwrap_or_default().to_string_lossy();
        if button(icons::open, format!("Open {name}")) {
            action = Some(ShotAction::Open(made.clone()));
        }
    }
    let at = egui::pos2(thumb_rect.left() + 6.0, thumb_rect.bottom() - 6.0);
    if let Some(kind) = copy_pill(ui, at, copy_kind, copy_id) {
        action = Some(ShotAction::Copy(shot.original.clone(), outputs, kind));
    }
    action
}

/// Crop for `shot`, whose images are `outputs`: from its JPEG XR if it
/// was kept, so nothing is lost.
fn crop_action(shot: &Shot, outputs: &Outputs) -> ShotAction {
    let path = shot.original.clone().unwrap_or_else(|| shot.image.clone());
    let made = (outputs.hdr.clone()).or_else(|| outputs.sdr.clone());
    ShotAction::Crop(path, made)
}

/// The right-click menu of a screenshot's tile.
fn shot_menu(ui: &mut egui::Ui, shot: &Shot, place: usize) -> Option<ShotAction> {
    let mut action = None;
    let outputs = shot.outputs();
    if ui
        .button("Copy for Discord")
        .on_hover_text(COPY_HINT)
        .clicked()
    {
        action = Some(ShotAction::Copy(
            shot.original.clone(),
            outputs.clone(),
            CopyKind::Discord,
        ));
    }
    if ui
        .add_enabled(outputs.hdr.is_some(), egui::Button::new("Copy HDR image"))
        .on_hover_text(COPY_FILE_HINT)
        .clicked()
    {
        action = outputs.hdr.clone().map(ShotAction::CopyFile);
    }
    if ui
        .add_enabled(outputs.sdr.is_some(), egui::Button::new("Copy SDR image"))
        .on_hover_text(COPY_FILE_HINT)
        .clicked()
    {
        action = outputs.sdr.clone().map(ShotAction::CopyFile);
    }
    if ui
        .add_enabled(outputs.hdr.is_some(), egui::Button::new("Open HDR image"))
        .clicked()
    {
        action = outputs.hdr.clone().map(ShotAction::Open);
    }
    if ui
        .add_enabled(outputs.sdr.is_some(), egui::Button::new("Open SDR image"))
        .clicked()
    {
        action = outputs.sdr.clone().map(ShotAction::Open);
    }
    if ui.button("View").clicked() {
        action = Some(ShotAction::View(place));
    }
    if ui
        .button("Crop")
        .on_hover_text(crate::crop::CROP_HINT)
        .clicked()
    {
        action = Some(crop_action(shot, &outputs));
    }
    ui.separator();
    if ui.button("Show in folder").clicked() {
        action = Some(ShotAction::ShowInFolder(shot.image.clone()));
    }
    // Without its JPEG XR, converting again would only re-encode an
    // image already made, and lose quality.
    if ui
        .add_enabled(shot.original(), egui::Button::new("Convert"))
        .on_hover_text("Add it to the file list and convert it")
        .on_disabled_hover_text(
            "Its JPEG XR original was deleted once converted. To convert \
             screenshots again later, turn on Keep the JPEG XR originals in \
             Settings.",
        )
        .clicked()
        && let Some(original) = &shot.original
    {
        action = Some(ShotAction::Convert(original.clone()));
    }
    let trash_hint = if shot.original() {
        "The JPEG XR screenshot and the images made from it"
    } else {
        "Its images"
    };
    if ui
        .button(format!("Move to the {RECYCLE_BIN}"))
        .on_hover_text(trash_hint)
        .clicked()
    {
        action = Some(ShotAction::Trash(shot.files()));
    }
    action
}

/// Tooltip for a screenshot's Copy for Discord.
const COPY_HINT: &str = "Copy the image (the HDR one if made) as a PNG that Discord shows \
     correctly. If the screenshot isn't converted yet, the PNG is made from it. Your saved \
     files are unchanged.";

/// A round dark button over a thumbnail, readable on any picture.
fn tile_button(ui: &egui::Ui, rect: egui::Rect, icon: icons::Icon, hint: &str) -> egui::Response {
    let response = ui
        .interact(
            rect,
            ui.scope_id()
                .with(("tile button", rect.min.x as i32, rect.min.y as i32)),
            Sense::click(),
        )
        .on_hover_text(hint)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let alpha = if response.hovered() { 215 } else { 150 };
    let painter = ui.painter();
    painter.circle_filled(
        rect.center(),
        rect.width() / 2.0,
        Color32::from_black_alpha(alpha),
    );
    icon(painter, rect.shrink(rect.width() * 0.28), Color32::WHITE);
    response
}

/// The Copy button as a dark pill over a thumbnail, its bottom left corner
/// at `at`: a click on its text copies as `kind`, its arrow opens a menu to
/// copy for Discord or the saved file. Returns the kind to copy as, if
/// clicked.
fn copy_pill(ui: &egui::Ui, at: egui::Pos2, kind: CopyKind, id: egui::Id) -> Option<CopyKind> {
    let galley = ui.painter().layout_no_wrap(
        "Copy".to_owned(),
        egui::FontId::proportional(12.0),
        Color32::WHITE,
    );
    let size = galley.size() + Vec2::new(18.0, 9.0);
    let text_rect = egui::Rect::from_min_size(at - Vec2::new(0.0, size.y), size);
    let arrow_rect = egui::Rect::from_min_size(text_rect.right_top(), Vec2::new(20.0, size.y));
    let text = ui
        .interact(text_rect, id.with("text"), Sense::click())
        .on_hover_text(kind.hint())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let arrow = ui
        .interact(arrow_rect, id, Sense::click())
        .on_hover_text("Copy for Discord or the saved file")
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let painter = ui.painter();
    // Whole pixels, as `CornerRadius` keeps them.
    let radius = (size.y / 2.0).round() as u8;
    let alpha = |hovered: bool| if hovered { 215 } else { 150 };
    let left = egui::CornerRadius {
        nw: radius,
        sw: radius,
        ne: 0,
        se: 0,
    };
    let right = egui::CornerRadius {
        nw: 0,
        sw: 0,
        ne: radius,
        se: radius,
    };
    painter.rect_filled(
        text_rect,
        left,
        Color32::from_black_alpha(alpha(text.hovered())),
    );
    painter.rect_filled(
        arrow_rect,
        right,
        Color32::from_black_alpha(alpha(arrow.hovered())),
    );
    painter.vline(
        text_rect.right(),
        text_rect.y_range().shrink(5.0),
        Stroke::new(1.0, Color32::from_white_alpha(90)),
    );
    painter.galley(
        text_rect.center() - galley.size() / 2.0,
        galley,
        Color32::WHITE,
    );
    icons::down(
        painter,
        egui::Rect::from_center_size(arrow_rect.center() - Vec2::new(1.0, 0.0), Vec2::splat(10.0)),
        Color32::WHITE,
    );
    let mut picked = text.clicked().then_some(kind);
    egui::Popup::menu(&arrow).show(|ui| {
        for choice in CopyKind::ALL {
            if ui
                .add(egui::Button::selectable(choice == kind, choice.choice()))
                .on_hover_text(choice.hint())
                .clicked()
            {
                picked = Some(choice);
            }
        }
    });
    picked
}

#[cfg(test)]
mod tests {
    use super::*;
    use hdrshot_core::{HdrFormat, Output, SdrFormat};

    fn stamp(time: [u16; 6]) -> Stamp {
        let [year, month, day, hour, minute, second] = time;
        Stamp {
            year,
            month: month as u8,
            day: day as u8,
            hour: hour as u8,
            minute: minute as u8,
            second: second as u8,
        }
    }

    #[test]
    fn reads_screenshot_names() {
        let time = [2026, 11, 28, 9, 5, 2];
        let stem = screenshot::file_stem("Some Game", time);
        assert_eq!(
            parse_stem(&stem),
            Name {
                game: "Some Game",
                taken: Some(stamp(time)),
                number: 1
            }
        );
        assert_eq!(
            parse_stem("Some Game 2026-11-28 09-05-02 (3)"),
            Name {
                game: "Some Game",
                taken: Some(stamp(time)),
                number: 3
            }
        );
        // A game whose name ends in brackets.
        assert_eq!(parse_stem("Game (2) 2026-11-28 09-05-02").game, "Game (2)");
        assert_eq!(parse_stem("2026-11-28 09-05-02").game, "");
        for other in [
            "holiday",
            "Game 2026-13-28 09-05-02",
            "Game 2026-11-28 09:05:02",
            "Game2026-11-28 09-05-02",
            "Game 2026-11-28 09-05-02 (x)",
            // No year 0, which has no weekday to head its day with.
            "Game 0000-01-15 09-05-02",
            "",
        ] {
            assert_eq!(
                parse_stem(other),
                Name {
                    game: other,
                    taken: None,
                    number: 1
                }
            );
        }
        // Not cut inside a character.
        assert_eq!(parse_stem("ééééééééééééé").taken, None);
        assert!(is_crop(Path::new("G 2026-11-28 09-05-02_crop_hdr (2).png")));
        assert!(is_crop(Path::new("G 2026-11-28 09-05-02_crop.png")));
        assert!(!is_crop(Path::new("G 2026-11-28 09-05-02_hdr.png")));
        assert!(is_crop(Path::new("G 2026-11-28 09-05-02_crop (2).png")));
        assert!(!is_crop(Path::new(
            "Farm_crop_Sim 2026-11-28 09-05-02_hdr.png"
        )));
        assert_eq!(
            image_name("G 2026-11-28 09-05-02_crop_sdr (2)", true),
            (
                "G 2026-11-28 09-05-02_crop (2)".to_owned(),
                Some(ImageKind::Sdr)
            )
        );
        // Crops keep their screenshot's time.
        for crop in [
            "Some Game 2026-11-28 09-05-02_crop",
            "Some Game 2026-11-28 09-05-02_crop_hdr (2)",
            "Some Game 2026-11-28 09-05-02_crop_crop",
            "Some Game 2026-11-28 09-05-02 (2)_crop_hdr",
        ] {
            let name = parse_stem(crop);
            assert_eq!(
                (name.game, name.taken),
                ("Some Game", Some(stamp(time))),
                "{crop}"
            );
        }
    }

    #[test]
    fn games_come_from_folders_or_names() {
        let time = Some(stamp([2026, 11, 28, 9, 5, 2]));
        let flat = Path::new("Some Game 2026-11-28 09-05-02.jxr");
        assert_eq!(describe(flat), ("Some Game".into(), time, 1));
        let nested = Path::new("Some Game").join("Some Game 2026-11-28 09-05-02 (2).jxr");
        assert_eq!(describe(&nested), ("Some Game".into(), time, 2));
        // The folder wins, even over another name.
        let moved = Path::new("Other Game").join("Some Game 2026-11-28 09-05-02.jxr");
        assert_eq!(describe(&moved).0, "Other Game");
        let renamed = Path::new("Elden Ring").join("boss.jxr");
        assert_eq!(describe(&renamed), ("Elden Ring".into(), None, 1));
        assert_eq!(describe(Path::new("boss.jxr")).0, "Other");
        // A month's folder, in a game's or on its own.
        let monthly = Path::new("Some Game")
            .join("2026-11")
            .join("Some Game 2026-11-28 09-05-02.jxr");
        assert_eq!(describe(&monthly), ("Some Game".into(), time, 1));
        let month_only = Path::new("2026-11").join("Some Game 2026-11-28 09-05-02.jxr");
        assert_eq!(describe(&month_only), ("Some Game".into(), time, 1));
        assert_eq!(
            describe(Path::new("2026-11-28 09-05-02.jxr")).0,
            "Screenshot"
        );
        // The originals folder isn't a game.
        let kept = Path::new("Some Game")
            .join("2026-11")
            .join("originals")
            .join("Some Game 2026-11-28 09-05-02.jxr");
        assert_eq!(describe(&kept), ("Some Game".into(), time, 1));
    }

    #[test]
    fn one_game_a_day_goes_in_the_heading() {
        assert_eq!(shared_game(["Game", "Game"].into_iter()), Some("Game"));
        assert_eq!(shared_game(["Game", "Other"].into_iter()), None);
        // Shots of no window in particular have no game to name.
        assert_eq!(shared_game(["", ""].into_iter()), None);
        assert_eq!(shared_game(std::iter::empty()), None);
    }

    #[test]
    fn undated_shots_keep_their_names_on_the_tiles() {
        let path = PathBuf::from("vacation.jxr");
        let (game, taken, number) = describe(&path);
        let mut gallery = Gallery {
            shots: vec![Shot {
                original: None,
                images: Vec::new(),
                image: path,
                game,
                taken,
                number,
                modified: None,
            }],
            ..Default::default()
        };
        gallery.refilter();
        let lines = lines(&gallery, 1);
        assert!(matches!(&lines[0], Line::Heading(None, None)));
        assert!(matches!(&lines[1], Line::Tiles(_, Caption::GameAndTime)));
    }

    #[test]
    fn days_have_headings() {
        assert_eq!(day_heading((2026, 11, 28)), "Saturday, 28 November 2026");
        assert_eq!(day_heading((2024, 2, 29)), "Thursday, 29 February 2024");
        assert_eq!(day_heading((2000, 1, 1)), "Saturday, 1 January 2000");
        // Never underflows, even for a year 0 that names don't give.
        let _ = day_heading((0, 1, 1));
    }

    #[test]
    fn newest_screenshots_come_first() {
        let shot = |name: &str, modified: u64| {
            let path = PathBuf::from(name);
            let (game, taken, number) = describe(&path);
            Shot {
                original: Some(path.clone()),
                images: Vec::new(),
                image: path,
                game,
                taken,
                number,
                modified: Some(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(modified)),
            }
        };
        let mut shots = [
            shot("old.jxr", 1),
            shot("B 2026-11-27 23-59-59.jxr", 0),
            shot("A 2026-11-28 09-05-02.jxr", 0),
            shot("A 2026-11-28 09-05-02 (2).jxr", 0),
            shot("new.jxr", 2),
            shot("A 2026-11-28 09-05-02 (10).jxr", 0),
        ];
        shots.sort_by(newest_first);
        let names: Vec<_> = shots.iter().map(|s| s.image.to_str().unwrap()).collect();
        assert_eq!(
            names,
            [
                "A 2026-11-28 09-05-02 (10).jxr",
                "A 2026-11-28 09-05-02 (2).jxr",
                "A 2026-11-28 09-05-02.jxr",
                "B 2026-11-27 23-59-59.jxr",
                "new.jxr",
                "old.jxr",
            ]
        );
    }

    /// A fresh folder for a test.
    fn test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hdrshot-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn touch(paths: &[&PathBuf]) {
        for path in paths {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"").unwrap();
        }
    }

    #[test]
    fn shows_the_images_of_screenshots_whose_original_was_deleted() {
        let dir = test_dir("gallery-gone");
        let options = ConvertOptions {
            output: Output::Both(HdrFormat::default(), SdrFormat::Png),
            ..ConvertOptions::default()
        };
        let gone = dir.join("Game 2026-11-28 09-05-02.jxr");
        let made = hdrshot_core::output_paths(&gone, &options);
        let (hdr, sdr) = (made.hdr.unwrap(), made.sdr.unwrap());
        let kept = dir.join("Game 2026-11-28 10-00-00.jxr");
        let kept_sdr = hdrshot_core::output_paths(&kept, &options).sdr.unwrap();
        // Not a screenshot: no time in its name.
        let other = dir.join("holiday.png");
        touch(&[&hdr, &sdr, &kept, &kept_sdr, &other]);
        let shots = scan(&dir, &options);
        let found: Vec<_> = shots.iter().map(|s| (&s.original, &s.image)).collect();
        // One tile each: the deleted one shows its HDR image, the other its
        // JPEG XR.
        assert_eq!(found, [(&Some(kept.clone()), &kept), (&None, &hdr)]);
        assert!(!shots[1].original());
        assert_eq!(shots[1].files(), [hdr, sdr]);
        // The kept one's image goes to the Recycle Bin with it, so it
        // doesn't come back as a tile of its own.
        assert_eq!(shots[0].files(), [kept, kept_sdr]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn finds_images_after_the_settings_that_made_them_change() {
        let dir = test_dir("gallery-changed");
        let game = dir.join("Game").join("2026-11");
        let avif = game.join("Game 2026-11-28 09-05-02_hdr.avif");
        let jpeg = game.join("sdr").join("Game 2026-11-28 09-05-02_sdr.jpg");
        // Named by a pattern of the name only.
        let plain = game.join("Game 2026-11-28 09-06-00.png");
        let kept = game.join("originals").join("Game 2026-11-28 09-07-00.jxr");
        let kept_hdr = game.join("Game 2026-11-28 09-07-00_hdr.jxl");
        let discord = game.join("Game 2026-11-28 09-07-00_hdr_discord.png");
        let holiday = game.join("holiday.png");
        touch(&[&avif, &jpeg, &plain, &kept, &kept_hdr, &discord, &holiday]);
        // Now set to HDR PNGs with SDR in a folder, which made none of them.
        let mut options = ConvertOptions::default();
        options.naming.subfolders = true;
        let shots = scan(&dir, &options);
        let found: Vec<_> = shots
            .iter()
            .map(|s| (s.image.clone(), s.files(), s.game.as_str()))
            .collect();
        assert_eq!(
            found,
            [
                (
                    kept.clone(),
                    vec![kept.clone(), kept_hdr.clone(), discord],
                    "Game"
                ),
                (plain.clone(), vec![plain], "Game"),
                (avif.clone(), vec![avif.clone(), jpeg.clone()], "Game"),
            ]
        );
        assert_eq!(shots[2].outputs().hdr, Some(avif.clone()));
        assert_eq!(shots[2].outputs().sdr, Some(jpeg));
        assert_eq!(shots[0].outputs().hdr, Some(kept_hdr));
        // A preview open on its image or JPEG XR finds it.
        let mut gallery = Gallery {
            shots,
            ..Default::default()
        };
        gallery.refilter();
        assert_eq!(gallery.position(&kept), Some(0));
        assert_eq!(gallery.position(&avif), Some(2));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn finds_images_in_an_output_folder_elsewhere() {
        let dir = test_dir("gallery-shots");
        let out = test_dir("gallery-out");
        let kept = dir.join("Game").join("Game 2026-11-28 09-05-02.jxr");
        let kept_hdr = out.join("Game 2026-11-28 09-05-02_hdr.png");
        let gone_hdr = out.join("Other 2026-11-28 10-00-00_hdr.png");
        let unrelated = out.join("holiday_hdr.png");
        touch(&[&kept, &kept_hdr, &gone_hdr, &unrelated]);
        let options = ConvertOptions {
            output_dir: Some(out.clone()),
            ..ConvertOptions::default()
        };
        let shots = scan(&dir, &options);
        let found: Vec<_> = shots
            .iter()
            .map(|s| (s.image.clone(), s.files(), s.game.as_str()))
            .collect();
        assert_eq!(
            found,
            [
                (gone_hdr.clone(), vec![gone_hdr], "Other"),
                (kept.clone(), vec![kept, kept_hdr], "Game"),
            ]
        );
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::remove_dir_all(&out).unwrap();
    }

    #[test]
    fn an_output_folder_around_the_screenshot_folder_counts_once() {
        // Images saved in Pictures, screenshots in Pictures\hdrshot.
        let out = test_dir("gallery-around");
        let dir = out.join("hdrshot");
        let kept = dir.join("Game 2026-11-28 09-05-02.jxr");
        let kept_hdr = dir.join("Game 2026-11-28 09-05-02_hdr.png");
        let gone_hdr = out.join("Game 2026-11-28 10-00-00_hdr.png");
        touch(&[&kept, &kept_hdr, &gone_hdr]);
        let options = ConvertOptions {
            output_dir: Some(out.clone()),
            ..ConvertOptions::default()
        };
        let files: Vec<_> = scan(&dir, &options).iter().map(Shot::files).collect();
        assert_eq!(files, [vec![gone_hdr], vec![kept, kept_hdr]]);
        std::fs::remove_dir_all(&out).unwrap();
    }

    thread_local! {
        /// JPEGs read to tell whether they are HDR, on this thread.
        pub(super) static JPEGS_READ: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    #[test]
    fn reads_only_the_jpegs_of_screenshots() {
        let dir = test_dir("gallery-sniff");
        let out = test_dir("gallery-sniff-out");
        for i in 0..20 {
            std::fs::write(out.join(format!("holiday {i}.jpg")), b"").unwrap();
            std::fs::write(dir.join(format!("photo {i}.jpg")), b"").unwrap();
        }
        std::fs::write(out.join("Game 2026-11-28 09-05-02.jpg"), b"").unwrap();
        let options = ConvertOptions {
            output_dir: Some(out.clone()),
            ..Default::default()
        };
        JPEGS_READ.with(|read| read.set(0));
        let shots = scan(&dir, &options);
        assert_eq!(shots.len(), 1);
        assert_eq!(JPEGS_READ.with(std::cell::Cell::get), 1);
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::remove_dir_all(&out).unwrap();
    }

    #[test]
    fn the_newest_image_made_is_by_its_name_also_in_an_output_folder_elsewhere() {
        let dir = test_dir("gallery-made");
        let out = test_dir("gallery-made-out");
        let save = |path: PathBuf| {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, b"").unwrap();
            path
        };
        save(dir.join("Game 2026-11-28 09-05-02.jxr"));
        save(dir.join("Game 2026-11-27 10-00-00_hdr.png"));
        let away = save(out.join("hdr").join("Game 2026-11-28 09-05-02 (2)_hdr.png"));
        // Converted again last: written last, taken first.
        save(out.join("Game 2026-11-26 10-00-00_hdr.avif"));
        save(dir.join("holiday.png"));
        let options = ConvertOptions {
            output_dir: Some(out.clone()),
            ..Default::default()
        };
        let (taken, image) = newest_made(&scan(&dir, &options)).unwrap();
        assert_eq!(image, away);
        assert_eq!((taken.day, taken.hour, taken.second), (28, 9, 2));
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::remove_dir_all(&out).unwrap();
    }

    #[test]
    fn image_names_say_what_they_are() {
        assert_eq!(
            split_type("A 2026-11-28 09-05-02"),
            ("A 2026-11-28 09-05-02", None)
        );
        assert_eq!(split_type("A_hdr"), ("A", Some(ImageKind::Hdr)));
        assert_eq!(split_type("A_hdr_discord"), ("A", Some(ImageKind::Discord)));
        assert_eq!(kind_of(Path::new("x/sdr/A.png"), None), ImageKind::Sdr);
        assert_eq!(kind_of(Path::new("x/A.jpg"), None), ImageKind::Sdr);
        // A name of the name alone: an Ultra HDR JPEG is HDR, read from it.
        let dir = test_dir("gallery-ultra");
        let shot = include_bytes!("../../hdrshot-core/tests/fixtures/hdr64.jxr");
        for (format, kind) in [
            (HdrFormat::UltraHdr, ImageKind::Hdr),
            (HdrFormat::default(), ImageKind::Sdr),
        ] {
            let mut options = ConvertOptions::default();
            let jpeg = if format == HdrFormat::UltraHdr {
                options.output = Output::Hdr(format);
                hdrshot_core::convert_bytes(shot, &options).unwrap().hdr
            } else {
                options.output = Output::Sdr(SdrFormat::JPEG);
                hdrshot_core::convert_bytes(shot, &options).unwrap().sdr
            };
            let path = dir.join(format!(
                "Game 2026-11-28 09-05-02 {}.jpg",
                format.extension()
            ));
            std::fs::write(&path, jpeg.unwrap()).unwrap();
            assert_eq!(kind_of(&path, None), kind, "{format:?}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(
            kind_of(Path::new("x/A.jpg"), Some(ImageKind::Hdr)),
            ImageKind::Hdr
        );
        assert_eq!(kind_of(Path::new("x/A.avif"), None), ImageKind::Hdr);
    }

    #[test]
    fn scans_folders_and_groups_by_day() {
        let dir = std::env::temp_dir().join(format!("hdrshot-gallery-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let game = dir.join("Some Game");
        std::fs::create_dir_all(game.join("hdr")).unwrap();
        for path in [
            dir.join("Old Game 2026-11-27 10-00-00.jxr"),
            game.join("Some Game 2026-11-28 09-05-02.jxr"),
            game.join("Some Game 2026-11-28 09-06-00.JXR"),
            // Converted images and unfinished screenshots are left out.
            game.join("Some Game 2026-11-28 09-05-02_sdr.png"),
            game.join("Some Game 2026-11-28 09-07-00.jxr.partial"),
            game.join("hdr")
                .join("Some Game 2026-11-28 09-05-02_hdr.png"),
        ] {
            std::fs::write(path, b"").unwrap();
        }
        // Images go in hdr and sdr folders, as with Subfolders.
        let mut options = ConvertOptions::default();
        options.naming.subfolders = true;
        let mut gallery = Gallery {
            shots: scan(&dir, &options),
            ..Default::default()
        };
        gallery.refilter();
        let names: Vec<_> = gallery
            .shots
            .iter()
            .map(|s| s.image.file_name().unwrap().to_str().unwrap())
            .collect();
        assert_eq!(
            names,
            [
                "Some Game 2026-11-28 09-06-00.JXR",
                "Some Game 2026-11-28 09-05-02.jxr",
                "Old Game 2026-11-27 10-00-00.jxr",
            ]
        );
        assert_eq!(
            gallery.games,
            [("Old Game".to_owned(), 1), ("Some Game".to_owned(), 2)]
        );
        let lines = lines(&gallery, 1);
        // Each day has one game: the heading names it, the tiles only the
        // time.
        assert!(
            matches!(&lines[0], Line::Heading(Some((2026, 11, 28)), Some(g)) if g == "Some Game")
        );
        assert!(matches!(&lines[1], Line::Tiles(r, Caption::Time) if *r == (0..1)));
        assert!(matches!(&lines[2], Line::Tiles(r, Caption::Time) if *r == (1..2)));
        assert!(
            matches!(&lines[3], Line::Heading(Some((2026, 11, 27)), Some(g)) if g == "Old Game")
        );
        assert_eq!(lines.len(), 5);

        gallery.filter = Some("Some Game".into());
        gallery.refilter();
        assert_eq!(gallery.len(), 2);
        assert_eq!(
            gallery.position(&dir.join("Old Game 2026-11-27 10-00-00.jxr")),
            None
        );
        // A filter for a game no longer there is dropped.
        gallery.shots.clear();
        gallery.refilter();
        assert_eq!(gallery.filter, None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
