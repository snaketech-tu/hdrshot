//! Conversion of HDR images to HDR and SDR PNG.
//!
//! Inputs are JPEG XR (`.jxr`, as made by Windows HDR screenshots), OpenEXR,
//! Radiance `.hdr`, HDR PNG, JPEG XL, and phone HDR photos (JPEG and HEIC
//! with a gain map); see [`input`]. Two outputs are supported:
//! - **HDR**: 16-bit PNG in Rec.2020 primaries with the PQ (SMPTE ST 2084)
//!   transfer function, tagged with a `cICP` chunk and an ICC profile
//!   `cicp` tag so HDR-aware viewers display it in HDR.
//! - **SDR**: tone-mapped 8-bit sRGB PNG, or JPEG ([`SdrFormat`]).

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::SystemTime;

pub mod avif;
pub mod color;
pub mod crop;
pub mod decode;
pub mod encode;
#[cfg(not(target_arch = "wasm32"))]
pub mod fresh;
pub mod icc;
mod idat;
pub mod input;
pub mod inspect;
pub mod jxl;
pub mod resize;
mod screen_white;
pub mod share;
pub mod ultrahdr;

pub use avif::{AvifOptions, write_hdr_avif};
use color::SCRGB_WHITE_NITS;
pub use crop::Crop;
pub use decode::ScRgbImage;
pub use screen_white::NAMESPACE as SCREEN_WHITE_NAMESPACE;

/// Decodes a JPEG XR file. Despite its place at the crate root it reads
/// JPEG XR only; [`input::decode`] reads every supported format.
///
/// # Errors
/// As [`decode::decode`].
#[deprecated(
    since = "2.10.0",
    note = "reads JPEG XR only; use `input::decode`, or `decode::decode` for JPEG XR"
)]
pub fn decode(bytes: &[u8]) -> Result<ScRgbImage> {
    decode::decode(bytes)
}

/// The size of a JPEG XR file. Despite its place at the crate root it
/// reads JPEG XR only; [`input::dimensions`] reads every supported format.
///
/// # Errors
/// As [`decode::dimensions`].
#[deprecated(
    since = "2.10.0",
    note = "reads JPEG XR only; use `input::dimensions`, or `decode::dimensions` for JPEG XR"
)]
pub fn dimensions(path: &Path) -> Result<(u32, u32)> {
    decode::dimensions(path)
}
pub use encode::{
    LightLevels, for_discord, light_levels, sdr_rgb8, write_hdr_png, write_sdr_jpeg, write_sdr_png,
};
pub use input::{InputFormat, InputOptions, is_scan_input, is_supported};
pub use jxl::write_hdr_jxl;
pub use ultrahdr::write_ultra_hdr;

/// What is made for each input: the HDR image, the tone-mapped SDR image,
/// or both, each in its format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Output {
    Hdr(HdrFormat),
    Sdr(SdrFormat),
    Both(HdrFormat, SdrFormat),
}

impl Default for Output {
    fn default() -> Self {
        Self::Hdr(HdrFormat::default())
    }
}

impl Output {
    /// The output of `hdr` and `sdr`; `None` if neither is made.
    pub const fn new(hdr: Option<HdrFormat>, sdr: Option<SdrFormat>) -> Option<Self> {
        match (hdr, sdr) {
            (Some(hdr), Some(sdr)) => Some(Self::Both(hdr, sdr)),
            (Some(hdr), None) => Some(Self::Hdr(hdr)),
            (None, Some(sdr)) => Some(Self::Sdr(sdr)),
            (None, None) => None,
        }
    }

    pub const fn hdr(self) -> Option<HdrFormat> {
        match self {
            Self::Hdr(hdr) | Self::Both(hdr, _) => Some(hdr),
            Self::Sdr(_) => None,
        }
    }

    pub const fn sdr(self) -> Option<SdrFormat> {
        match self {
            Self::Sdr(sdr) | Self::Both(_, sdr) => Some(sdr),
            Self::Hdr(_) => None,
        }
    }

    pub const fn kind(self) -> OutputKind {
        match self {
            Self::Hdr(_) => OutputKind::Hdr,
            Self::Sdr(_) => OutputKind::Sdr,
            Self::Both(..) => OutputKind::Both,
        }
    }

    /// `self` making `kind`, keeping its formats and taking the default
    /// for a format it doesn't have.
    #[must_use]
    pub fn with_kind(self, kind: OutputKind) -> Self {
        let (hdr, sdr) = (
            self.hdr().unwrap_or_default(),
            self.sdr().unwrap_or_default(),
        );
        match kind {
            OutputKind::Hdr => Self::Hdr(hdr),
            OutputKind::Sdr => Self::Sdr(sdr),
            OutputKind::Both => Self::Both(hdr, sdr),
        }
    }

    /// The HDR format, for changing it in place; `None` without one.
    pub const fn hdr_mut(&mut self) -> Option<&mut HdrFormat> {
        match self {
            Self::Hdr(hdr) | Self::Both(hdr, _) => Some(hdr),
            Self::Sdr(_) => None,
        }
    }

    /// The SDR format, for changing it in place; `None` without one.
    pub const fn sdr_mut(&mut self) -> Option<&mut SdrFormat> {
        match self {
            Self::Sdr(sdr) | Self::Both(_, sdr) => Some(sdr),
            Self::Hdr(_) => None,
        }
    }

    /// What it makes, e.g. "HDR PNG + SDR JPEG".
    pub fn label(self) -> String {
        let hdr = self.hdr().map(HdrFormat::label);
        let sdr = self.sdr().map(|sdr| sdr.label().to_owned());
        [hdr, sdr]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" + ")
    }
}

/// Which images an [`Output`] makes, without their formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputKind {
    Hdr,
    Sdr,
    Both,
}

/// How many bits of PQ precision HDR PNG and JPEG XL files keep.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Precision {
    /// 10 bits, what HDR10 displays show.
    #[default]
    TenBit,
    /// All 16 bits: about twice the size for a difference nobody sees, but
    /// BandiView only shows JPEG XL in HDR with them.
    Full,
}

impl Precision {
    pub(crate) const fn bits(self) -> u32 {
        match self {
            Self::TenBit => encode::HDR_SIGNIFICANT_BITS,
            Self::Full => 16,
        }
    }
}

/// Settings of HDR PNG files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PngOptions {
    pub precision: Precision,
    /// Leave out the `cICP` and `mDCV` chunks, as the Discord copy does
    /// (see [`for_discord`]), so Discord's Electron client shows the file
    /// correctly; the new Phoenix client (Rust) doesn't need this anymore.
    /// Windows Photos and most HDR viewers then show it in SDR.
    pub for_discord: bool,
}

/// File format of the HDR output, with the settings only it has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum HdrFormat {
    /// 16-bit PNG, lossless; shown in HDR by Windows Photos and browsers.
    Png(PngOptions),
    /// 10-bit AVIF, about a twentieth of the PNG's size.
    Avif(AvifOptions),
    /// SDR JPEG with a gain map: SDR in every viewer, HDR in those that
    /// read gain maps.
    UltraHdr,
    /// Lossless JPEG XL, 16-bit by default: BandiView shows 10-bit JPEG XL
    /// files washed out, in SDR.
    Jxl(Precision),
}

impl Default for HdrFormat {
    fn default() -> Self {
        Self::Png(PngOptions::default())
    }
}

impl HdrFormat {
    /// Every format, with default settings.
    pub const ALL: [Self; 4] = [
        Self::Png(PngOptions {
            precision: Precision::TenBit,
            for_discord: false,
        }),
        Self::Avif(AvifOptions::DEFAULT),
        Self::UltraHdr,
        Self::Jxl(Precision::Full),
    ];

    /// Whether `self` and `other` are the same format, whatever their
    /// settings.
    pub const fn same_format(self, other: Self) -> bool {
        self.index() == other.index()
    }

    /// Its place in [`Self::ALL`].
    pub const fn index(self) -> usize {
        match self {
            Self::Png(_) => 0,
            Self::Avif(_) => 1,
            Self::UltraHdr => 2,
            Self::Jxl(_) => 3,
        }
    }

    /// Its name as the app and the docs show it, e.g. "JPEG XL".
    pub const fn name(self) -> &'static str {
        match self {
            Self::Png(_) => "PNG",
            Self::Avif(_) => "AVIF",
            Self::UltraHdr => "Ultra HDR JPEG",
            Self::Jxl(_) => "JPEG XL",
        }
    }

    /// What its files are called, e.g. "HDR PNG"; Ultra HDR says HDR
    /// already.
    pub fn label(self) -> String {
        match self {
            Self::Png(png) if png.for_discord => "HDR PNG for Discord's Electron client".to_owned(),
            Self::UltraHdr => self.name().to_owned(),
            other @ (Self::Png(_) | Self::Avif(_) | Self::Jxl(_)) => {
                format!("HDR {}", other.name())
            }
        }
    }

    /// Where a file in this format is shown in HDR, in one sentence. The
    /// app, `--help` and the docs' table use these words (a test checks
    /// the docs).
    pub const fn shows_hdr_in(self) -> &'static str {
        match self {
            Self::Png(_) => {
                "Shown in HDR by Windows Photos, Chrome, Edge and most HDR viewers. \
                 For Discord, use Copy for Discord."
            }
            Self::Avif(_) => {
                "Shown in HDR by Chrome, Edge and Firefox. Discord shows it too \
                 bright, so Copy for Discord gives a PNG."
            }
            Self::UltraHdr => {
                "Shown in HDR by Chrome, Edge and Android, and in SDR by every \
                 other app."
            }
            Self::Jxl(_) => {
                "Shown in HDR by Chrome and viewers with JPEG XL HDR support. \
                 Discord can't show it."
            }
        }
    }

    /// File extension, without the dot.
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Png(_) => "png",
            Self::Avif(_) => "avif",
            Self::UltraHdr => "jpg",
            Self::Jxl(_) => "jxl",
        }
    }

    /// The precision of a lossless format.
    pub const fn precision(self) -> Option<Precision> {
        match self {
            Self::Png(PngOptions { precision, .. }) | Self::Jxl(precision) => Some(precision),
            Self::Avif(_) | Self::UltraHdr => None,
        }
    }

    /// The settings of an HDR PNG made in place of this format, as for the
    /// Discord copy. A JPEG XL's 16 bits are for BandiView, so its PNG keeps
    /// 10, which halves the size against Discord's limit.
    pub const fn png(self) -> PngOptions {
        match self {
            Self::Png(png) => png,
            Self::Avif(_) | Self::UltraHdr | Self::Jxl(_) => PngOptions {
                precision: Precision::TenBit,
                for_discord: false,
            },
        }
    }
}

/// Tone mapping of the SDR output.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SdrOptions {
    /// HDR luminance, in nits, that becomes SDR white. Defaults to 80,
    /// scRGB 1.0, which is how Windows shows these screenshots as SDR; for
    /// gain map photos, the photo's own SDR white, and for hdrshot's
    /// screenshots of an HDR screen, the screen's ([`Self::for_image`]).
    pub white_nits: f32,
    /// Luminance, in nits, that maps to the SDR maximum. `None` uses the
    /// image's 99.9th percentile, so a few tiny specular pixels don't
    /// darken the whole picture.
    pub peak_nits: Option<f32>,
}

impl SdrOptions {
    /// These options for `image`: the default white becomes the image's
    /// own SDR white, or that of the screen it shows, if it has one. An SDR source, such as an 8-bit JPEG XR
    /// or the SDR PNG or JPEG of a crop, keeps its pixels as they are: the
    /// defaults pass it through unchanged, as there is nothing to tone-map.
    #[must_use]
    pub fn for_image(&self, image: &ScRgbImage) -> Self {
        match image.sdr_white.or(image.screen_white) {
            Some(white) if self.white_nits == Self::default().white_nits => Self {
                white_nits: white,
                ..*self
            },
            None if !image.hdr => Self::default(),
            _ => *self,
        }
    }
}

impl Default for SdrOptions {
    fn default() -> Self {
        Self {
            white_nits: SCRGB_WHITE_NITS,
            peak_nits: None,
        }
    }
}

/// File format of the SDR output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum SdrFormat {
    /// 8-bit PNG, lossless.
    #[default]
    Png,
    /// Baseline JPEG of the given quality (1 to 100). Transparency is lost.
    Jpeg { quality: u8 },
}

impl SdrFormat {
    pub const DEFAULT_JPEG_QUALITY: u8 = 90;
    pub const JPEG: Self = Self::Jpeg {
        quality: Self::DEFAULT_JPEG_QUALITY,
    };

    /// File extension, without the dot.
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg { .. } => "jpg",
        }
    }

    /// What its files are called, e.g. "SDR JPEG".
    pub const fn label(self) -> &'static str {
        match self {
            Self::Png => "SDR PNG",
            Self::Jpeg { .. } => "SDR JPEG",
        }
    }
}

/// What to do when an output file already exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Existing {
    /// Leave the existing file alone and don't write that output.
    #[default]
    Skip,
    /// Replace the existing file.
    Replace,
    /// Write to a new name, e.g. `shot_hdr (2).png`.
    KeepBoth,
}

/// How output files are named.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Naming {
    /// File name without extension. `{name}` is replaced by the input's name
    /// without extension, `{type}` by `hdr` or `sdr`.
    pub pattern: String,
    /// Put HDR and SDR images into `hdr` and `sdr` subfolders.
    pub subfolders: bool,
}

/// Why a [`Naming`] can't name the outputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NamingError {
    #[error("the name pattern needs {{name}}, or every file gets the same name")]
    NoName,
    #[error("the name pattern can't contain folders; use the output folder")]
    Folder,
    #[error("with both HDR and SDR images in one folder, the name pattern needs {{type}}")]
    NoType,
}

impl Naming {
    pub const DEFAULT_PATTERN: &str = "{name}_{type}";

    pub fn check(&self, output: Output) -> std::result::Result<(), NamingError> {
        if !self.pattern.contains("{name}") {
            return Err(NamingError::NoName);
        }
        if self.pattern.contains(['/', '\\']) {
            return Err(NamingError::Folder);
        }
        if matches!(output, Output::Both(..))
            && !self.subfolders
            && !self.pattern.contains("{type}")
        {
            return Err(NamingError::NoType);
        }
        Ok(())
    }
}

impl Default for Naming {
    fn default() -> Self {
        Self {
            pattern: Self::DEFAULT_PATTERN.into(),
            subfolders: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ConvertOptions {
    pub output: Output,
    pub input: InputOptions,
    /// Directory to write into; `None` writes next to the input file.
    pub output_dir: Option<PathBuf>,
    pub naming: Naming,
    /// Brightest luminance, in nits, of the HDR output; brighter
    /// highlights roll off smoothly up to it. `None` keeps the image's
    /// brightness, as the original.
    pub hdr_peak_nits: Option<f32>,
    pub sdr: SdrOptions,
    /// Scale images taller than this down to this height. `None` keeps the
    /// source resolution.
    pub max_height: Option<u32>,
    /// Keep only this part of the image, before any scaling. The outputs
    /// are named with `_crop` (see [`crop::cropped_stem`]). `None` keeps
    /// the whole image.
    pub crop: Option<Crop>,
    pub existing: Existing,
    /// Give the outputs the modified time of the input, so folders sorted
    /// by date stay in capture order.
    pub keep_date: bool,
    /// Inputs in a folder named [`ORIGINALS_FOLDER`] write their files to
    /// the folder above it, when there is no `output_dir`: screenshots keep
    /// their JPEG XR there.
    pub originals_folder: bool,
}

/// The folder screenshots keep their JPEG XR originals in, inside the
/// folder their images go to.
pub const ORIGINALS_FOLDER: &str = "originals";

impl Default for ConvertOptions {
    fn default() -> Self {
        Self {
            output: Output::default(),
            input: InputOptions::default(),
            output_dir: None,
            naming: Naming::default(),
            hdr_peak_nits: None,
            sdr: SdrOptions::default(),
            max_height: None,
            crop: None,
            existing: Existing::default(),
            keep_date: true,
            originals_folder: false,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("could not decode image: {0}")]
    Decode(String),
    #[error("unsupported pixel format: {0}")]
    UnsupportedFormat(String),
    #[error(
        "not a supported image (JPEG XR, OpenEXR, Radiance HDR, HDR PNG, JPEG XL, HDR JPEG or HEIC)"
    )]
    UnknownFormat,
    #[error("not an HDR image: {0}")]
    NotHdr(String),
    #[error("{0}")]
    Crop(#[from] crop::CropError),
    #[error("the output would replace the input file {}", .0.display())]
    SameAsInput(PathBuf),
    #[error("could not write PNG: {0}")]
    Encode(#[from] png::EncodingError),
    #[error("could not write AVIF: {0}")]
    EncodeAvif(String),
    #[error("could not write JPEG XL: {0}")]
    EncodeJxl(String),
    #[error("could not write Ultra HDR JPEG: {0}")]
    EncodeUltraHdr(String),
    #[error("could not write JPEG: {0}")]
    EncodeJpeg(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Paths of the files written for one input.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outputs {
    pub hdr: Option<PathBuf>,
    pub sdr: Option<PathBuf>,
    /// Outputs that already existed and were left alone
    /// ([`Existing::Skip`]).
    pub skipped: Vec<PathBuf>,
    /// The input is an 8-bit SDR JPEG XR, so no HDR PNG was made even if one
    /// was asked for: it would only be the SDR picture in an HDR file.
    pub sdr_input: bool,
    /// Every pixel of the image is black, so the files hold only black.
    /// They are still written, as some images are meant to be black, but
    /// callers say so instead of reporting a plain success.
    pub black: bool,
}

impl Outputs {
    /// `path` as `existing` says, noting it as skipped if it's kept.
    fn resolve(&mut self, path: PathBuf, existing: Existing) -> Option<PathBuf> {
        let resolved = resolve_existing(path.clone(), existing);
        if resolved.is_none() {
            self.skipped.push(path);
        }
        resolved
    }

    /// Whether every output asked for was written: at least one, and none
    /// left alone because it already existed. Only then may the input be
    /// removed, as `--trash-originals` does.
    pub fn complete(&self) -> bool {
        (self.hdr.is_some() || self.sdr.is_some()) && self.skipped.is_empty()
    }
}

/// Whether `path` names a JPEG XR file (`.jxr` or `.wdp`).
pub fn is_jxr(path: &Path) -> bool {
    InputFormat::from_path(path) == Some(InputFormat::Jxr)
}

/// `path` spelled so that two spellings of one file are equal, from its
/// text alone: absolute, without `.` and `..`, and on Windows, where names
/// are the same in any case, in lower case.
pub fn lexical(path: &Path) -> PathBuf {
    use std::path::Component;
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

/// The images in `dir` to convert, sorted by path; with `recursive`, also
/// those in its subfolders. Unreadable folders are left out.
///
/// PNGs are not included, since a folder of converted images holds the
/// PNGs made from them; pass HDR PNGs by name instead. JPEGs are included
/// only if they are phone photos with a gain map, and JPEG XL files only if
/// hdrshot didn't write them (see [`input::is_scan_input`]).
pub fn find_inputs(dir: &Path, recursive: bool) -> Vec<PathBuf> {
    fn walk(dir: &Path, recursive: bool, seen: &mut HashSet<PathBuf>, out: &mut Vec<PathBuf>) {
        // A link back up the tree would otherwise be followed forever.
        if !seen.insert(dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf())) {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if recursive {
                    walk(&path, recursive, seen, out);
                }
            } else if is_scan_input(&path) {
                out.push(path);
            }
        }
    }
    let mut found = Vec::new();
    walk(dir, recursive, &mut HashSet::new(), &mut found);
    found.sort();
    found
}

/// Output paths that `convert_file` will write for `input`, before
/// [`ConvertOptions::existing`] is applied.
pub fn output_paths(input: &Path, options: &ConvertOptions) -> Outputs {
    let dir = options
        .output_dir
        .clone()
        .or_else(|| {
            let parent = input.parent()?;
            let originals = options.originals_folder
                && parent.file_name().is_some_and(|n| n == ORIGINALS_FOLDER);
            // A crop of an image made into an hdr or sdr subfolder goes
            // into that subfolder again, not one inside it.
            let made = options.crop.is_some()
                && options.naming.subfolders
                && parent.file_name().is_some_and(|n| n == "hdr" || n == "sdr")
                && crop::made_by_hdrshot(input);
            let originals = originals || made;
            match parent.parent() {
                Some(above) if originals => Some(above.to_path_buf()),
                _ => Some(parent.to_path_buf()),
            }
        })
        .unwrap_or_default();
    let mut stem = input
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    if options.crop.is_some() {
        stem = crop::cropped_stem(&stem);
    }
    let naming = &options.naming;
    #[expect(
        clippy::literal_string_with_formatting_args,
        reason = "naming placeholders"
    )]
    let path = |kind: &str, extension: &str| {
        let name = naming
            .pattern
            .replace("{name}", &stem)
            .replace("{type}", kind);
        let dir = if naming.subfolders {
            dir.join(kind)
        } else {
            dir.clone()
        };
        dir.join(format!("{name}.{extension}"))
    };
    Outputs {
        hdr: options.output.hdr().map(|f| path("hdr", f.extension())),
        sdr: options.output.sdr().map(|f| path("sdr", f.extension())),
        ..Outputs::default()
    }
}

/// For each of `inputs`, converted together with `options`, an output file
/// that an earlier input also makes, and that input's index. Converting
/// both would leave only one of the two results, so callers leave such
/// inputs out and say why.
pub fn output_conflicts(
    inputs: &[PathBuf],
    options: &ConvertOptions,
) -> Vec<Option<(PathBuf, usize)>> {
    output_conflicts_by(inputs, |_| options)
}

/// As [`output_conflicts`], for inputs converted with different options,
/// such as screenshots among other images: `options_for` gives each
/// input's.
pub fn output_conflicts_by<'a>(
    inputs: &[PathBuf],
    options_for: impl Fn(&Path) -> &'a ConvertOptions,
) -> Vec<Option<(PathBuf, usize)>> {
    let mut makers: HashMap<PathBuf, usize> = HashMap::new();
    inputs
        .iter()
        .enumerate()
        .map(|(i, input)| {
            let planned = output_paths(input, options_for(input));
            let paths: Vec<PathBuf> = [planned.hdr, planned.sdr].into_iter().flatten().collect();
            let keys: Vec<PathBuf> = paths.iter().map(|p| file_key(p)).collect();
            if let Some((path, &earlier)) = paths
                .iter()
                .zip(&keys)
                .find_map(|(path, key)| Some((path, makers.get(key)?)))
            {
                return Some((path.clone(), earlier));
            }
            for key in keys {
                makers.insert(key, i);
            }
            None
        })
        .collect()
}

/// The big-endian `u32` at `at` in `bytes`, if they reach that far.
pub(crate) fn be_u32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(*bytes.get(at..)?.first_chunk()?))
}

/// The big-endian `u64` at `at` in `bytes`, if they reach that far.
pub(crate) fn be_u64(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(*bytes.get(at..)?.first_chunk()?))
}

/// `path` spelled the same way whichever way it was given, as far as that
/// can be told before it exists: absolute, and in lowercase where file
/// names ignore case (Windows and macOS).
fn file_key(path: &Path) -> PathBuf {
    let dir = match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    };
    let dir = dir
        .canonicalize()
        .or_else(|_| std::path::absolute(dir))
        .unwrap_or_else(|_| dir.to_path_buf());
    let key = dir.join(path.file_name().unwrap_or_default());
    if cfg!(any(windows, target_os = "macos")) {
        PathBuf::from(key.to_string_lossy().to_lowercase())
    } else {
        key
    }
}

/// Applies `existing` to a planned output path: the path to write, or
/// `None` to skip it.
fn resolve_existing(path: PathBuf, existing: Existing) -> Option<PathBuf> {
    if !path.exists() {
        return Some(path);
    }
    match existing {
        Existing::Skip => None,
        Existing::Replace => Some(path),
        Existing::KeepBoth => {
            let stem = path.file_stem().unwrap_or_default().to_string_lossy();
            let ext = path.extension().unwrap_or_default().to_string_lossy();
            #[expect(clippy::maybe_infinite_iter, reason = "a free name turns up")]
            (2..)
                .map(|n| path.with_file_name(format!("{stem} ({n}).{ext}")))
                .find(|candidate| !candidate.exists())
        }
    }
}

/// `hdr` and `sdr` as they are if neither exists, else both with the
/// first number, as in `shot_crop_hdr (2).png`, that neither has yet.
fn numbered_together(
    hdr: Option<PathBuf>,
    sdr: Option<PathBuf>,
) -> (Option<PathBuf>, Option<PathBuf>) {
    let numbered = |path: &Option<PathBuf>, n: u32| {
        path.as_ref().map(|path| {
            if n == 1 {
                return path.clone();
            }
            let stem = path.file_stem().unwrap_or_default().to_string_lossy();
            let ext = path.extension().unwrap_or_default().to_string_lossy();
            path.with_file_name(format!("{stem} ({n}).{ext}"))
        })
    };
    #[expect(clippy::maybe_infinite_iter, reason = "a free number turns up")]
    let n = (1..)
        .find(|&n| {
            [numbered(&hdr, n), numbered(&sdr, n)]
                .iter()
                .flatten()
                .all(|p| !p.exists())
        })
        .unwrap_or(1);
    (numbered(&hdr, n), numbered(&sdr, n))
}

/// The temporary files being written, or `None` once
/// [`remove_unfinished_files`] has run.
static UNFINISHED: Mutex<Option<Vec<PathBuf>>> = Mutex::new(Some(Vec::new()));

/// Deletes the temporary files of the writes in progress and makes later
/// writes fail, so that a program stopped mid-conversion, such as with
/// Ctrl+C, leaves no temporary file next to its outputs. Call it right
/// before exiting.
pub fn remove_unfinished_files() {
    let mut unfinished = UNFINISHED.lock().unwrap_or_else(PoisonError::into_inner);
    for path in unfinished.take().unwrap_or_default() {
        let _ = std::fs::remove_file(path);
    }
}

/// Writes `path` through a temporary file in the same folder that is renamed
/// into place only once complete, so a failed conversion never leaves a
/// broken PNG behind.
fn write_file(
    path: &Path,
    modified: Option<SystemTime>,
    write: impl FnOnce(&mut BufWriter<File>) -> Result<()>,
) -> Result<()> {
    // Unique per write, as files converted at the same time may write to
    // the same folder, or even to the same file.
    static WRITES: AtomicU64 = AtomicU64::new(0);
    let write_id = WRITES.fetch_add(1, Ordering::Relaxed);
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let temp = path.with_file_name(format!(".{name}.{}-{write_id}.tmp", std::process::id()));
    // Created and listed under the lock, so `remove_unfinished_files`
    // finds every temporary file.
    let file = {
        let mut unfinished = UNFINISHED.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(unfinished) = unfinished.as_mut() else {
            return Err(std::io::Error::from(std::io::ErrorKind::Interrupted).into());
        };
        let file = File::create(&temp)?;
        unfinished.push(temp.clone());
        file
    };
    let result = (|| {
        let mut writer = BufWriter::new(file);
        write(&mut writer)?;
        writer.flush()?;
        // Closed before the rename, which Windows needs.
        {
            let file = writer
                .into_inner()
                .map_err(std::io::IntoInnerError::into_error)?;
            if let Some(time) = modified {
                file.set_modified(time)?;
            }
        }
        std::fs::rename(&temp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    if let Some(unfinished) = UNFINISHED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_mut()
    {
        unfinished.retain(|p| *p != temp);
    }
    result
}

/// A small copy of an image for showing it, with the light levels of the
/// full image so it tone-maps like the PNG ([`sdr_rgb8`]).
#[derive(Debug, Clone)]
pub struct Preview {
    pub image: ScRgbImage,
    pub levels: LightLevels,
}

/// Decodes `input` and scales it to fit `max_width`×`max_height`. SDR
/// PNGs and JPEGs, such as the SDR images made, show as SDR.
pub fn preview(
    input: &Path,
    options: &InputOptions,
    max_width: u32,
    max_height: u32,
) -> Result<Preview> {
    let image = input::read_to_show(input, options)?;
    Ok(preview_image(&image, max_width, max_height))
}

/// Like [`preview`], for an image already decoded.
pub fn preview_image(image: &ScRgbImage, max_width: u32, max_height: u32) -> Preview {
    let levels = light_levels(image);
    let (width, height) = resize::fit_box(image.width, image.height, max_width, max_height);
    let image = resize::resize(image, width, height);
    Preview { image, levels }
}

/// The files made from one image by [`convert_bytes`], in memory.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Converted {
    pub hdr: Option<Vec<u8>>,
    pub sdr: Option<Vec<u8>>,
    /// The input is 8-bit SDR, so the SDR image was made in place of the
    /// HDR one, as [`Outputs::sdr_input`].
    pub sdr_input: bool,
    /// Every pixel is black, as [`Outputs::black`].
    pub black: bool,
}

/// Converts the image file in `bytes` as [`convert_file`] does, returning
/// the files instead of writing them. Used where there is no file system,
/// as in the browser version. The options about files (`output_dir`,
/// `naming`, `existing`, `keep_date`) don't apply.
pub fn convert_bytes(bytes: &[u8], options: &ConvertOptions) -> Result<Converted> {
    convert_image(input::decode(bytes, &options.input)?, options)
}

/// Like [`convert_bytes`], for an image already decoded with
/// `options.input`.
pub fn convert_image(image: ScRgbImage, options: &ConvertOptions) -> Result<Converted> {
    let sdr_input = !image.hdr;
    let (hdr, sdr) = made(options.output, sdr_input);
    let image = reshape(image, options)?;
    let levels = light_levels(&image);
    let encode = |write: &dyn Fn(&mut Vec<u8>) -> Result<()>| {
        let mut out = Vec::new();
        write(&mut out).map(|()| out)
    };
    Ok(Converted {
        hdr: hdr
            .map(|f| encode(&|w| write_hdr(&image, &levels, f, options, w)))
            .transpose()?,
        sdr: sdr
            .map(|f| encode(&|w| write_sdr(&image, &levels, f, options, w)))
            .transpose()?,
        sdr_input,
        black: is_black(&levels),
    })
}

/// `image` cut to [`ConvertOptions::crop`], if one is set.
pub(crate) fn cut(image: ScRgbImage, options: &ConvertOptions) -> Result<ScRgbImage> {
    Ok(match options.crop {
        Some(area) => crop::crop(&image, area.within(image.width, image.height)?),
        None => image,
    })
}

/// `image` cut to [`ConvertOptions::crop`], then scaled down to
/// [`ConvertOptions::max_height`] if it is taller.
fn reshape(image: ScRgbImage, options: &ConvertOptions) -> Result<ScRgbImage> {
    let image = cut(image, options)?;
    Ok(match options.max_height {
        Some(max_height) => {
            let (width, height) = resize::fit_height(image.width, image.height, max_height);
            resize::resize(&image, width, height)
        }
        None => image,
    })
}

/// The formats made for an image: an SDR original gets the SDR image in
/// place of the HDR one, as an HDR file would only hold the SDR picture.
const fn made(output: Output, sdr_input: bool) -> (Option<HdrFormat>, Option<SdrFormat>) {
    match (output, sdr_input) {
        (output, false) => (output.hdr(), output.sdr()),
        (Output::Hdr(_), true) => (None, Some(SdrFormat::Png)),
        (Output::Sdr(sdr) | Output::Both(_, sdr), true) => (None, Some(sdr)),
    }
}

fn write_hdr(
    image: &ScRgbImage,
    levels: &LightLevels,
    format: HdrFormat,
    options: &ConvertOptions,
    w: impl Write,
) -> Result<()> {
    let peak = options.hdr_peak_nits;
    match format {
        HdrFormat::Png(png) => write_hdr_png(image, levels, png, peak, &options.sdr, w),
        HdrFormat::Avif(avif) => write_hdr_avif(image, peak, &avif, w),
        HdrFormat::UltraHdr => write_ultra_hdr(image, levels, peak, &options.sdr, w),
        HdrFormat::Jxl(precision) => write_hdr_jxl(image, peak, precision, w),
    }
}

fn write_sdr(
    image: &ScRgbImage,
    levels: &LightLevels,
    format: SdrFormat,
    options: &ConvertOptions,
    w: impl Write,
) -> Result<()> {
    match format {
        SdrFormat::Png => write_sdr_png(image, levels, &options.sdr, w),
        SdrFormat::Jpeg { quality } => write_sdr_jpeg(image, levels, &options.sdr, quality, w),
    }
}

/// Convert one image file according to `options`.
pub fn convert_file(input: &Path, options: &ConvertOptions) -> Result<Outputs> {
    convert(input, options, false).map(|(outputs, _)| outputs)
}

/// Like [`convert_file`], and when the HDR output is an AVIF, Ultra HDR
/// JPEG or JPEG XL, also returns the HDR PNG to copy to Discord in its
/// place (see [`share::discord_png`]), made from the same decoded image. Discord shows
/// AVIF too bright, Ultra HDR JPEGs in SDR only and JPEG XL not at all.
pub fn convert_file_with_discord_png(
    input: &Path,
    options: &ConvertOptions,
) -> Result<(Outputs, Option<Vec<u8>>)> {
    convert(
        input,
        options,
        !matches!(options.output.hdr(), Some(HdrFormat::Png(_))),
    )
}

/// Where `input`'s outputs go, minus those that exist and are kept.
fn planned_outputs(input: &Path, options: &ConvertOptions) -> Result<Outputs> {
    let planned = output_paths(input, options);
    for path in [&planned.hdr, &planned.sdr].into_iter().flatten() {
        if same_file(path, input) {
            return Err(Error::SameAsInput(input.to_path_buf()));
        }
    }
    let mut outputs = Outputs::default();
    if options.crop.is_some() && options.existing == Existing::KeepBoth {
        // A crop's images share one number, so they stay a pair.
        let (hdr, sdr) = numbered_together(planned.hdr, planned.sdr);
        outputs.hdr = hdr;
        outputs.sdr = sdr;
        return Ok(outputs);
    }
    outputs.hdr = planned
        .hdr
        .and_then(|path| outputs.resolve(path, options.existing));
    outputs.sdr = planned
        .sdr
        .and_then(|path| outputs.resolve(path, options.existing));
    Ok(outputs)
}

fn convert(
    input: &Path,
    options: &ConvertOptions,
    discord_png: bool,
) -> Result<(Outputs, Option<Vec<u8>>)> {
    let mut outputs = planned_outputs(input, options)?;
    if outputs.hdr.is_none() && outputs.sdr.is_none() {
        return Ok((outputs, None));
    }

    let modified = if options.keep_date {
        std::fs::metadata(input)?.modified().ok()
    } else {
        None
    };
    // A crop can also be cut from an SDR PNG or JPEG, which converting
    // turns away as it has no HDR to convert: its crop is an SDR image.
    let image = if options.crop.is_some() {
        input::read_to_show(input, &options.input)?
    } else {
        input::read_image(input, &options.input)?
    };
    if !image.hdr {
        outputs.sdr_input = true;
        if outputs.hdr.take().is_some() && options.output.sdr().is_none() {
            // HDR only was asked for: make the SDR PNG instead of nothing.
            let sdr_png = ConvertOptions {
                output: Output::Sdr(SdrFormat::Png),
                ..options.clone()
            };
            outputs.sdr = output_paths(input, &sdr_png)
                .sdr
                .and_then(|path| outputs.resolve(path, options.existing));
        }
        if outputs.sdr.is_none() {
            return Ok((outputs, None));
        }
    }
    let image = reshape(image, options)?;
    let levels = light_levels(&image);
    outputs.black = is_black(&levels);
    for path in [&outputs.hdr, &outputs.sdr].into_iter().flatten() {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
    }
    let (hdr, sdr) = made(options.output, outputs.sdr_input);
    if let (Some(path), Some(format)) = (&outputs.hdr, hdr) {
        write_file(path, modified, |w| {
            write_hdr(&image, &levels, format, options, w)
        })?;
    }
    if let (Some(path), Some(format)) = (&outputs.sdr, sdr) {
        write_file(path, modified, |w| {
            write_sdr(&image, &levels, format, options, w)
        })?;
    }
    for path in [&outputs.hdr, &outputs.sdr].into_iter().flatten() {
        check_written(path)?;
    }
    let discord = if let (true, Some(_), Some(format)) = (discord_png, &outputs.hdr, hdr) {
        let mut png = Vec::new();
        let peak = options.hdr_peak_nits;
        write_hdr_png(&image, &levels, format.png(), peak, &options.sdr, &mut png)?;
        Some(for_discord(&png))
    } else {
        None
    };
    Ok((outputs, discord))
}

/// Whether an image with `levels` is only black.
fn is_black(levels: &LightLevels) -> bool {
    levels.max <= 0.0
}

/// Checks that a file just written is there and not empty, so a success is
/// never reported for a file that didn't end up on disk (a full disk, an
/// antivirus removing it).
fn check_written(path: &Path) -> Result<()> {
    match std::fs::metadata(path) {
        Ok(meta) if meta.len() > 0 => Ok(()),
        Ok(_) => Err(std::io::Error::other(format!("{} was saved empty", path.display())).into()),
        Err(e) => Err(std::io::Error::new(
            e.kind(),
            format!("{} is missing after saving: {e}", path.display()),
        )
        .into()),
    }
}

/// Whether `a` and `b` name the same file, also when only one exists yet.
fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    const BOTH: Output = Output::Both(HdrFormat::ALL[0], SdrFormat::Png);
    use super::*;

    #[test]
    fn docs_say_where_each_format_shows_hdr() {
        // Read at run time: the published crate has no docs folder.
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/desktop-app.md");
        let Ok(docs) = std::fs::read_to_string(path) else {
            return;
        };
        for format in HdrFormat::ALL {
            let row = format!("| {} | {} |", format.name(), format.shows_hdr_in());
            assert!(docs.contains(&row), "docs/desktop-app.md lacks: {row}");
        }
    }

    #[test]
    fn jpeg_xl_is_16_bit_but_its_discord_png_10() {
        let jxl = HdrFormat::ALL[3];
        assert_eq!(jxl.precision(), Some(Precision::Full));
        assert_eq!(jxl.png().precision, Precision::TenBit);
        // A PNG keeps its own precision.
        let png = HdrFormat::Png(PngOptions {
            precision: Precision::Full,
            for_discord: false,
        });
        assert_eq!(png.png().precision, Precision::Full);
    }

    #[test]
    fn black_images_are_flagged() {
        let image = |value: f32| ScRgbImage {
            width: 2,
            height: 1,
            pixels: vec![[0.0, 0.0, 0.0], [value, 0.0, 0.0]],
            alpha: None,
            hdr: true,
            sdr_white: None,
            screen_white: None,
        };
        let options = ConvertOptions::default();
        assert!(convert_image(image(0.0), &options).unwrap().black);
        assert!(!convert_image(image(0.5), &options).unwrap().black);
    }

    #[test]
    fn crops_keep_their_brightness() {
        // 4×2, dark but for one 1000-nit pixel at (2, 1).
        let mut pixels = vec![[0.05f32; 3]; 8];
        pixels[6] = [1000.0 / SCRGB_WHITE_NITS; 3];
        let image = ScRgbImage {
            hdr: true,
            ..ScRgbImage::new(4, 2, pixels)
        };
        let options = ConvertOptions {
            crop: Some(Crop {
                x: 1,
                y: 1,
                width: 2,
                height: 1,
            }),
            ..ConvertOptions::default()
        };
        let png = convert_image(image.clone(), &options).unwrap().hdr.unwrap();
        let back = input::decode(&png, &InputOptions::default()).unwrap();
        assert_eq!((back.width, back.height), (2, 1));
        let nits = back.pixels[1][1] * SCRGB_WHITE_NITS;
        assert!((nits - 1000.0).abs() < 15.0, "{nits}");

        let outside = ConvertOptions {
            crop: Some(Crop {
                x: 4,
                y: 0,
                width: 1,
                height: 1,
            }),
            ..ConvertOptions::default()
        };
        assert!(matches!(
            convert_image(image, &outside),
            Err(Error::Crop(crop::CropError::Outside(4, 2)))
        ));
        assert_eq!(
            output_paths(Path::new("dir/shot_hdr.png"), &options).hdr,
            Some(PathBuf::from("dir/shot_crop_hdr.png"))
        );
    }

    #[test]
    fn crops_are_numbered_as_a_pair_and_stay_in_their_subfolder() {
        let dir = std::env::temp_dir().join(format!("hdrshot-crop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("hdr")).unwrap();
        let options = ConvertOptions {
            output: BOTH,
            crop: Some(Crop {
                x: 0,
                y: 0,
                width: 1,
                height: 1,
            }),
            existing: Existing::KeepBoth,
            ..ConvertOptions::default()
        };
        let input = dir.join("shot.jxr");
        // Only the HDR image of an earlier crop is there.
        std::fs::write(dir.join("shot_crop_hdr.png"), b"x").unwrap();
        let planned = planned_outputs(&input, &options).unwrap();
        assert_eq!(planned.hdr, Some(dir.join("shot_crop_hdr (2).png")));
        assert_eq!(planned.sdr, Some(dir.join("shot_crop_sdr (2).png")));

        let mut sub = options;
        sub.naming.subfolders = true;
        let made = dir.join("hdr").join("shot_hdr.png");
        let paths = output_paths(&made, &sub);
        assert_eq!(paths.hdr, Some(dir.join("hdr").join("shot_crop_hdr.png")));
        // A folder of one's own named hdr is left as it is.
        let own = dir.join("hdr").join("shot.jxr");
        let paths = output_paths(&own, &sub);
        assert_eq!(
            paths.sdr,
            Some(dir.join("hdr").join("sdr").join("shot_crop_sdr.png"))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sdr_pngs_are_cropped_as_they_are() {
        let dir = std::env::temp_dir().join(format!("hdrshot-sdr-crop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // 4×2 8-bit sRGB, every pixel different.
        let rgb: Vec<u8> = (0..24u8).map(|v| v * 10).collect();
        let input = dir.join("photo.png");
        {
            let mut encoder = png::Encoder::new(File::create(&input).unwrap(), 4, 2);
            encoder.set_color(png::ColorType::Rgb);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&rgb).unwrap();
        }
        // Converting turns it away: there is no HDR to convert.
        assert!(matches!(
            convert_file(&input, &ConvertOptions::default()),
            Err(Error::NotHdr(_))
        ));
        let options = ConvertOptions {
            crop: Some(Crop {
                x: 1,
                y: 1,
                width: 2,
                height: 1,
            }),
            // Tone mapping settings don't change an SDR picture.
            sdr: SdrOptions {
                white_nits: 203.0,
                peak_nits: Some(300.0),
            },
            ..ConvertOptions::default()
        };
        let outputs = convert_file(&input, &options).unwrap();
        assert!(outputs.sdr_input && outputs.hdr.is_none());
        let sdr = outputs.sdr.unwrap();
        assert_eq!(sdr, dir.join("photo_crop_sdr.png"));
        let mut reader = png::Decoder::new(std::io::BufReader::new(File::open(&sdr).unwrap()))
            .read_info()
            .unwrap();
        let mut buf = vec![0; reader.output_buffer_size().unwrap()];
        let frame = reader.next_frame(&mut buf).unwrap();
        assert_eq!((frame.width, frame.height), (2, 1));
        assert_eq!(&buf[..frame.buffer_size()], &rgb[15..21]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn complete_only_when_everything_was_written() {
        let written = Outputs {
            hdr: Some("a_hdr.png".into()),
            sdr: Some("a_sdr.png".into()),
            ..Default::default()
        };
        assert!(written.complete());
        let partly = Outputs {
            hdr: Some("a_hdr.png".into()),
            skipped: vec!["a_sdr.png".into()],
            ..Default::default()
        };
        assert!(!partly.complete());
        assert!(!Outputs::default().complete());
    }

    #[test]
    fn output_paths_next_to_input() {
        // HDR only by default.
        let out = output_paths(Path::new("shots/game.jxr"), &ConvertOptions::default());
        assert_eq!(out.hdr, Some(PathBuf::from("shots/game_hdr.png")));
        assert_eq!(out.sdr, None);
        let opts = ConvertOptions {
            output: BOTH,
            ..Default::default()
        };
        let out = output_paths(Path::new("shots/game.jxr"), &opts);
        assert_eq!(out.hdr, Some(PathBuf::from("shots/game_hdr.png")));
        assert_eq!(out.sdr, Some(PathBuf::from("shots/game_sdr.png")));
    }

    #[test]
    fn originals_folder_writes_next_to_it() {
        let input = Path::new("shots/Game/originals/shot.jxr");
        let mut options = ConvertOptions::default();
        assert_eq!(
            output_paths(input, &options).hdr,
            Some(PathBuf::from("shots/Game/originals/shot_hdr.png"))
        );
        options.originals_folder = true;
        assert_eq!(
            output_paths(input, &options).hdr,
            Some(PathBuf::from("shots/Game/shot_hdr.png"))
        );
        // Other folders, and a chosen output folder, are as before.
        assert_eq!(
            output_paths(Path::new("shots/Game/shot.jxr"), &options).hdr,
            Some(PathBuf::from("shots/Game/shot_hdr.png"))
        );
        options.output_dir = Some("out".into());
        assert_eq!(
            output_paths(input, &options).hdr,
            Some(PathBuf::from("out/shot_hdr.png"))
        );
    }

    #[test]
    fn output_paths_follow_naming() {
        let both = |pattern: &str, subfolders| {
            let opts = ConvertOptions {
                output: BOTH,
                naming: Naming {
                    pattern: pattern.into(),
                    subfolders,
                },
                ..Default::default()
            };
            let out = output_paths(Path::new("shots/game.jxr"), &opts);
            (out.hdr.unwrap(), out.sdr.unwrap())
        };
        assert_eq!(
            both("{type}-{name}", false),
            ("shots/hdr-game.png".into(), "shots/sdr-game.png".into())
        );
        assert_eq!(
            both("{name}", true),
            ("shots/hdr/game.png".into(), "shots/sdr/game.png".into())
        );
    }

    #[test]
    fn naming_check() {
        let naming = |pattern: &str, subfolders| Naming {
            pattern: pattern.into(),
            subfolders,
        };
        assert!(Naming::default().check(BOTH).is_ok());
        assert!(naming("{name}", false).check(Output::default()).is_ok());
        assert!(naming("{name}", true).check(BOTH).is_ok());
        assert!(naming("{name}", false).check(BOTH).is_err());
        assert!(naming("shot_{type}", false).check(BOTH).is_err());
        assert!(
            naming("out/{name}", false)
                .check(Output::Sdr(SdrFormat::Png))
                .is_err()
        );
    }

    #[test]
    fn hdr_extension_follows_format() {
        let opts = ConvertOptions {
            output: Output::Both(HdrFormat::ALL[1], SdrFormat::Png),
            ..Default::default()
        };
        let out = output_paths(Path::new("shots/game.jxr"), &opts);
        assert_eq!(out.hdr, Some(PathBuf::from("shots/game_hdr.avif")));
        assert_eq!(out.sdr, Some(PathBuf::from("shots/game_sdr.png")));
    }

    #[test]
    fn output_paths_respects_mode_and_dir() {
        let opts = ConvertOptions {
            output: Output::Sdr(SdrFormat::Png),
            output_dir: Some(PathBuf::from("out")),
            ..Default::default()
        };
        let out = output_paths(Path::new("shots/game.jxr"), &opts);
        assert_eq!(out.hdr, None);
        assert_eq!(out.sdr, Some(PathBuf::from("out/game_sdr.png")));
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir()
            .join("hdrshot-lib")
            .join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn resolve_existing_per_policy() {
        let dir = temp_dir("existing");
        let free = dir.join("free_hdr.png");
        assert_eq!(resolve_existing(free.clone(), Existing::Skip), Some(free));

        let taken = dir.join("shot_hdr.png");
        std::fs::write(&taken, b"old").unwrap();
        std::fs::write(dir.join("shot_hdr (2).png"), b"old").unwrap();
        assert_eq!(resolve_existing(taken.clone(), Existing::Skip), None);
        assert_eq!(
            resolve_existing(taken.clone(), Existing::Replace),
            Some(taken.clone())
        );
        assert_eq!(
            resolve_existing(taken, Existing::KeepBoth),
            Some(dir.join("shot_hdr (3).png"))
        );
    }

    #[test]
    fn discord_png_only_for_formats_discord_cannot_show() {
        let fixture = Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/hdr64.jxr"
        ));
        for (format, expected) in [
            (HdrFormat::ALL[0], false),
            (HdrFormat::ALL[1], true),
            (HdrFormat::ALL[2], true),
            (HdrFormat::ALL[3], true),
        ] {
            let options = ConvertOptions {
                output: Output::Hdr(format),
                output_dir: Some(temp_dir(&format!("discord-{}", format.extension()))),
                ..Default::default()
            };
            let (outputs, png) = convert_file_with_discord_png(fixture, &options).unwrap();
            assert!(outputs.hdr.is_some());
            assert_eq!(png.is_some(), expected, "{format:?}");
            if let Some(png) = png {
                assert!(png.starts_with(b"\x89PNG"));
                assert!(!png.windows(4).any(|w| w == b"cICP"));
            }
        }
    }

    #[test]
    fn folder_scans_leave_out_own_jpeg_xl_output() {
        let fixtures = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures"));
        let dir = temp_dir("scan-jxl");
        std::fs::copy(fixtures.join("hdr64.jxr"), dir.join("shot.jxr")).unwrap();
        std::fs::copy(fixtures.join("pq_gradient.jxl"), dir.join("export.jxl")).unwrap();
        let options = ConvertOptions {
            output: Output::Hdr(HdrFormat::ALL[3]),

            ..Default::default()
        };
        let outputs = convert_file(&dir.join("shot.jxr"), &options).unwrap();
        assert_eq!(outputs.hdr, Some(dir.join("shot_hdr.jxl")));
        assert_eq!(
            find_inputs(&dir, false),
            [dir.join("export.jxl"), dir.join("shot.jxr")]
        );
    }

    #[test]
    fn refuses_to_replace_the_input() {
        let dir = temp_dir("same");
        let input = dir.join("shot.png");
        std::fs::write(&input, b"png").unwrap();
        let options = ConvertOptions {
            output: Output::default(),
            naming: Naming {
                pattern: "{name}".into(),
                subfolders: false,
            },
            existing: Existing::Replace,
            ..Default::default()
        };
        assert!(matches!(
            convert_file(&input, &options),
            Err(Error::SameAsInput(_))
        ));
        assert_eq!(std::fs::read(&input).unwrap(), b"png");
    }

    #[test]
    fn folder_scan_finds_inputs_but_not_pngs() {
        let dir = temp_dir("scan");
        for name in ["a.jxr", "b.EXR", "c.hdr", "d.png", "e.txt"] {
            std::fs::write(dir.join(name), b"").unwrap();
        }
        let names: Vec<_> = find_inputs(&dir, false)
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["a.jxr", "b.EXR", "c.hdr"]);
    }

    #[test]
    fn inputs_making_the_same_file_conflict() {
        let into = |dir: &str| ConvertOptions {
            output_dir: Some(PathBuf::from(dir)),
            ..Default::default()
        };
        let inputs: Vec<PathBuf> = ["d1/shot.jxr", "d2/shot.hdr", "d2/other.jxr", "shots/a.jxr"]
            .map(PathBuf::from)
            .into();
        assert_eq!(
            output_conflicts(&inputs, &into("out")),
            [
                None,
                Some((PathBuf::from("out/shot_hdr.png"), 0)),
                None,
                None
            ]
        );
        // Next to each input, only same-named files in one folder clash.
        let same_folder: Vec<PathBuf> = ["shots/a.jxr", "shots/a.exr", "other/a.jxr"]
            .map(PathBuf::from)
            .into();
        let conflicts = output_conflicts(&same_folder, &ConvertOptions::default());
        assert_eq!(
            conflicts,
            [None, Some((PathBuf::from("shots/a_hdr.png"), 0)), None]
        );
        // SDR only: the SDR PNG is what clashes.
        let sdr = ConvertOptions {
            output: Output::Sdr(SdrFormat::Png),
            ..into("out")
        };
        assert_eq!(
            output_conflicts(&inputs[..2], &sdr)[1],
            Some((PathBuf::from("out/shot_sdr.png"), 0))
        );
    }

    #[test]
    fn overlapping_writes_to_one_file_keep_apart() {
        // As when two conversions running at once make the same file.
        let dir = temp_dir("overlap");
        let path = dir.join("shot_hdr.png");
        write_file(&path, None, |outer| {
            outer.write_all(b"outer")?;
            write_file(&path, None, |inner| Ok(inner.write_all(b"inner")?))
        })
        .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"outer");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn folder_scan_survives_a_link_loop() {
        let dir = temp_dir("loop");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub/a.jxr"), b"").unwrap();
        std::os::unix::fs::symlink(&dir, dir.join("sub/back")).unwrap();
        let found = find_inputs(&dir, true);
        assert_eq!(found, [dir.join("sub/a.jxr")]);
    }

    #[test]
    fn failed_write_leaves_nothing_behind() {
        let dir = temp_dir("failed");
        let path = dir.join("shot_hdr.png");
        let result = write_file(&path, None, |w| {
            w.write_all(b"half a PNG")?;
            Err(Error::Decode("simulated failure".into()))
        });
        assert!(result.is_err());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    }

    #[test]
    fn write_sets_modified_time() {
        let dir = temp_dir("modified");
        let path = dir.join("shot_sdr.png");
        let time = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        write_file(&path, Some(time), |w| Ok(w.write_all(b"png")?)).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"png");
        assert_eq!(std::fs::metadata(&path).unwrap().modified().unwrap(), time);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    }
}
