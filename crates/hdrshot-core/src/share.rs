//! Copies of the PNGs for pasting elsewhere, chiefly into Discord.

use std::path::{Path, PathBuf};

use crate::{ConvertOptions, Result, input, light_levels, resize, write_hdr_png, write_sdr_png};

/// Largest file Discord takes from an account without Nitro.
pub const DISCORD_LIMIT: u64 = 10_000_000;

/// Heights tried, largest first, when a copy has to be made smaller.
const SMALLER_HEIGHTS: [u32; 3] = [1440, 1080, 720];

/// A PNG made smaller to fit a size limit.
pub struct Smaller {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// The file name of the copy for Discord of the HDR file `path`, e.g.
/// `shot_hdr_discord.png` for `shot_hdr.avif`. The copy lacks the `cICP`
/// chunk most HDR viewers need, so it never takes the name of a saved HDR
/// file: dropped or pasted into a folder, it can't pass for one.
pub fn discord_name(path: &Path) -> String {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    format!("{stem}_discord.png")
}

/// The settings of the HDR PNGs copied for `options`.
fn hdr_png(options: &ConvertOptions) -> crate::PngOptions {
    options.output.hdr().unwrap_or_default().png()
}

/// Writes `png` to a temporary folder that only ever holds the latest copy,
/// as `name`, and returns its path. An HDR PNG loses its `cICP` chunk
/// first (see [`crate::for_discord`]).
pub fn clipboard_file(name: &str, png: &[u8], hdr: bool) -> std::io::Result<PathBuf> {
    let name = file_name_only(name)?;
    let dir = private_temp_dir("hdrshot-clipboard");
    let _ = std::fs::remove_dir_all(&dir);
    create_private_dir(&dir)?;
    let path = dir.join(name);
    if hdr {
        std::fs::write(&path, crate::for_discord(png))?;
    } else {
        std::fs::write(&path, png)?;
    }
    Ok(path)
}

/// How long a screenshot taken only for copying can be left in its folder:
/// one is deleted once copied, so only one of a run that was ended early is
/// older.
const SHOT_TO_COPY_FOR: std::time::Duration = std::time::Duration::from_hours(1);

/// The temporary folder for a screenshot taken only for copying. Clears out
/// any left there.
pub fn shot_to_copy_dir() -> PathBuf {
    let dir = private_temp_dir("hdrshot-region-copy");
    for file in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let old = file
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().is_ok_and(|age| age >= SHOT_TO_COPY_FOR));
        if old {
            let _ = std::fs::remove_file(file.path());
        }
    }
    dir
}

/// How [`copy_shot`] makes the copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CopyShot {
    /// Copy an HDR PNG when the screenshot is HDR, otherwise an SDR PNG.
    pub hdr: bool,
    /// Make an HDR PNG as Discord's Electron client needs it, without the
    /// `cICP` chunk other viewers want (see [`crate::for_discord`]).
    pub for_discord: bool,
    /// Scale the copy down when it is over [`DISCORD_LIMIT`]. An HDR one
    /// only when `for_discord`.
    pub small: bool,
}

/// The copy [`copy_shot`] made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShotCopy {
    /// The file to put on the clipboard.
    pub file: PathBuf,
    pub hdr: bool,
    pub width: u32,
    pub height: u32,
    /// The size of the file.
    pub bytes: u64,
    /// Scaled down to fit [`DISCORD_LIMIT`].
    pub smaller: bool,
}

/// Makes the file to put on the clipboard from a screenshot taken only for
/// copying, as `options` say, and deletes the screenshot, also when this
/// fails. The caller puts [`ShotCopy::file`] on the clipboard.
pub fn copy_shot(shot: &Path, options: &ConvertOptions, copy: CopyShot) -> Result<ShotCopy> {
    let made = make_shot_copy(shot, options, copy);
    let _ = std::fs::remove_file(shot);
    made
}

fn make_shot_copy(shot: &Path, options: &ConvertOptions, copy: CopyShot) -> Result<ShotCopy> {
    let output = if copy.hdr {
        crate::Output::Hdr(crate::HdrFormat::Png(crate::PngOptions {
            for_discord: copy.for_discord,
            ..hdr_png(options)
        }))
    } else {
        crate::Output::Sdr(crate::SdrFormat::Png)
    };
    let options = ConvertOptions {
        output,
        ..options.clone()
    };
    let image = input::read_image(shot, &options.input)?;
    let (width, height) = (image.width, image.height);
    let converted = crate::convert_image(image, &options)?;
    let hdr = converted.hdr.is_some();
    let png = converted.hdr.or(converted.sdr).unwrap_or_default();
    let (mut png, mut width, mut height) = match options.max_height {
        Some(max) => {
            let (width, height) = resize::fit_height(width, height, max);
            (png, width, height)
        }
        None => (png, width, height),
    };
    let mut smaller = false;
    let for_discord = hdr && copy.for_discord;
    if copy.small
        && (for_discord || !hdr)
        && png.len() as u64 > DISCORD_LIMIT
        && let Some(small) = smaller_png(shot, &options, hdr, DISCORD_LIMIT)?
    {
        (png, width, height) = (small.png, small.width, small.height);
        smaller = true;
    }
    let stem = shot.file_stem().unwrap_or_default().to_string_lossy();
    let name = match (hdr, for_discord) {
        (true, true) => format!("{stem}_hdr_discord.png"),
        (true, false) => format!("{stem}_hdr.png"),
        (false, _) => format!("{stem}.png"),
    };
    let file = clipboard_file(&name, &png, for_discord)?;
    Ok(ShotCopy {
        bytes: std::fs::metadata(&file)?.len(),
        file,
        hdr,
        width,
        height,
        smaller,
    })
}

/// The last component of `name`, so `../x.png` can't leave the folder.
fn file_name_only(name: &str) -> std::io::Result<&std::ffi::OsStr> {
    Path::new(name)
        .file_name()
        .ok_or_else(|| std::io::Error::other(format!("{name:?} isn't a file name")))
}

/// A folder named `name` for temporary files only this user may read.
///
/// The system temp folder is already per user on Windows and macOS. On
/// other Unixes `/tmp` is shared, so the folder goes in the user's
/// `$XDG_RUNTIME_DIR` (private by spec) or, without one, their cache folder.
#[must_use]
pub fn private_temp_dir(name: &str) -> PathBuf {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let base = std::env::var_os("XDG_RUNTIME_DIR")
            .or_else(|| std::env::var_os("XDG_CACHE_HOME"))
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::home_dir().map(|h| h.join(".cache")));
        if let Some(base) = base {
            return base.join(name);
        }
    }
    std::env::temp_dir().join(name)
}

/// Creates `dir` (and its parents), readable only by this user on Unix.
///
/// # Errors
/// When the folder can't be made, or, on Unix, belongs to someone else.
pub fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// The HDR PNG of `input` as [`clipboard_file`] writes it, at the size
/// `options` give and cut to their crop. Copies of AVIF, Ultra HDR and JPEG XL outputs use it,
/// since Discord shows AVIF too bright, Ultra HDR JPEGs in SDR only and
/// JPEG XL not at all.
pub fn discord_png(input: &Path, options: &ConvertOptions) -> Result<Vec<u8>> {
    let mut image = crate::cut(input::read_image(input, &options.input)?, options)?;
    if let Some(max) = options.max_height.filter(|&max| max < image.height) {
        let (width, height) = resize::fit_height(image.width, image.height, max);
        image = resize::resize(&image, width, height);
    }
    let levels = light_levels(&image);
    let mut png = Vec::new();
    write_hdr_png(
        &image,
        &levels,
        hdr_png(options),
        options.hdr_peak_nits,
        &options.sdr,
        &mut png,
    )?;
    Ok(crate::for_discord(&png))
}

/// The HDR (or, with `hdr` false, SDR) PNG of `input`, scaled down to the
/// largest of 1440p, 1080p and 720p, below the height it would have with
/// `options`, at which it fits in `limit` bytes. HDR copies are measured
/// without their `cICP` chunk, as [`clipboard_file`] writes them. `None`
/// when even 720p is too large, or the image is no taller than that.
pub fn smaller_png(
    input: &Path,
    options: &ConvertOptions,
    hdr: bool,
    limit: u64,
) -> Result<Option<Smaller>> {
    smaller_png_at(input, options, hdr, limit, &SMALLER_HEIGHTS)
}

fn smaller_png_at(
    input: &Path,
    options: &ConvertOptions,
    hdr: bool,
    limit: u64,
    heights: &[u32],
) -> Result<Option<Smaller>> {
    let image = crate::cut(input::read_image(input, &options.input)?, options)?;
    let height = options
        .max_height
        .map_or(image.height, |max| image.height.min(max));
    for &max_height in heights.iter().filter(|&&h| h < height) {
        let (width, height) = resize::fit_height(image.width, image.height, max_height);
        let small = resize::resize(&image, width, height);
        let levels = light_levels(&small);
        let mut png = Vec::new();
        if hdr {
            write_hdr_png(
                &small,
                &levels,
                hdr_png(options),
                options.hdr_peak_nits,
                &options.sdr,
                &mut png,
            )?;
            png = crate::for_discord(&png);
        } else {
            write_sdr_png(&small, &levels, &options.sdr, &mut png)?;
        }
        if png.len() as u64 <= limit {
            return Ok(Some(Smaller { png, width, height }));
        }
    }
    Ok(None)
}

/// File size in megabytes, as Discord counts them, e.g. "14.2 MB"; under
/// 0.1 MB in kilobytes, e.g. "48 KB", so small files don't read "0.0 MB".
pub fn megabytes(bytes: u64) -> String {
    if bytes < 100_000 {
        format!("{} KB", bytes.div_ceil(1000))
    } else {
        format!("{:.1} MB", bytes as f64 / 1_000_000.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Held by tests that write the clipboard file: each write empties its
    /// folder, so another test's file could vanish before it is read.
    static CLIPBOARD_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn clipboard_lock() -> std::sync::MutexGuard<'static, ()> {
        CLIPBOARD_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    #[test]
    fn clipboard_names_stay_in_their_folder() {
        assert_eq!(file_name_only("../../escape.png").unwrap(), "escape.png");
        assert_eq!(file_name_only("dir/shot.png").unwrap(), "shot.png");
        assert!(file_name_only("..").is_err());
        assert!(file_name_only("").is_err());
    }
    use crate::decode::decode;

    const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/hdr64.jxr");

    #[test]
    fn smaller_png_steps_down_until_it_fits() {
        let options = ConvertOptions::default();
        let fixture = Path::new(FIXTURE);
        let try_limit = |limit, hdr| {
            smaller_png_at(fixture, &options, hdr, limit, &[64, 48, 32, 16])
                .unwrap()
                .map(|s| (s.width, s.height, s.png.len() as u64))
        };
        // 64 is not below the fixture's height, so 48 is the first step.
        let (w, h, size) = try_limit(u64::MAX, true).unwrap();
        assert_eq!((w, h), (48, 48));
        // Just under that size, it has to go a step further.
        let (w, h, smaller) = try_limit(size - 1, true).unwrap();
        assert!(w < 48 && h < 48 && smaller < size);
        assert!(try_limit(1, false).is_none());

        let (_, _, png) = smaller_png_at(fixture, &options, true, u64::MAX, &[32])
            .unwrap()
            .map(|s| (s.width, s.height, s.png))
            .unwrap();
        assert!(!png.windows(4).any(|w| w == b"cICP"));
    }

    #[test]
    fn discord_png_is_a_png_without_cicp_whatever_the_format() {
        let options = ConvertOptions {
            output: crate::Output::Hdr(crate::HdrFormat::Avif(crate::AvifOptions::DEFAULT)),
            max_height: Some(32),
            ..Default::default()
        };
        let png = discord_png(Path::new(FIXTURE), &options).unwrap();
        assert!(png.starts_with(b"\x89PNG"));
        assert!(!png.windows(4).any(|w| w == b"cICP"));
        assert!(png.windows(4).any(|w| w == b"cLLI"));
    }

    #[test]
    fn copies_are_cut_to_the_crop() {
        let options = ConvertOptions {
            output: crate::Output::Hdr(crate::HdrFormat::Avif(crate::AvifOptions::DEFAULT)),
            crop: Some(crate::Crop {
                x: 4,
                y: 8,
                width: 20,
                height: 10,
            }),
            ..Default::default()
        };
        let png = discord_png(Path::new(FIXTURE), &options).unwrap();
        let image = input::decode(&png, &options.input).unwrap();
        assert_eq!((image.width, image.height), (20, 10));
        let smaller = smaller_png_at(Path::new(FIXTURE), &options, true, u64::MAX, &[5])
            .unwrap()
            .unwrap();
        assert_eq!((smaller.width, smaller.height), (10, 5));
    }

    #[test]
    fn a_shot_only_for_copying_is_deleted_once_copied() {
        let _lock = clipboard_lock();
        let dir = std::env::temp_dir().join(format!("hdrshot-copy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let shot = dir.join("Game.jxr");
        let hdr = CopyShot {
            hdr: true,
            for_discord: true,
            small: true,
        };
        let options = ConvertOptions {
            output: crate::Output::Sdr(crate::SdrFormat::Jpeg { quality: 90 }),
            max_height: Some(32),
            ..Default::default()
        };
        for (copy, name, tagged) in [
            (hdr, "Game_hdr_discord.png", false),
            (
                CopyShot {
                    for_discord: false,
                    ..hdr
                },
                "Game_hdr.png",
                true,
            ),
            (CopyShot { hdr: false, ..hdr }, "Game.png", false),
        ] {
            std::fs::copy(FIXTURE, &shot).unwrap();
            let made = make_shot_copy(&shot, &options, copy).unwrap();
            assert_eq!(made.file.file_name().unwrap(), name);
            assert_eq!((made.width, made.height, made.hdr), (32, 32, copy.hdr));
            assert!(!made.smaller);
            let _ = copy_shot(&shot, &options, copy).unwrap();
            assert!(!shot.exists());
            // Another test may have replaced the copy meanwhile.
            if let Ok(png) = std::fs::read(&made.file) {
                assert_eq!(png.windows(4).any(|w| w == b"cICP"), tagged, "{name}");
            }
        }
        std::fs::write(&shot, "not an image").unwrap();
        assert!(copy_shot(&shot, &options, hdr).is_err());
        assert!(!shot.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn clipboard_file_strips_cicp_from_hdr_only() {
        let _lock = clipboard_lock();
        let mut png = Vec::new();
        let image = decode(&std::fs::read(FIXTURE).unwrap()).unwrap();
        let options = ConvertOptions::default();
        write_hdr_png(
            &image,
            &light_levels(&image),
            hdr_png(&options),
            None,
            &options.sdr,
            &mut png,
        )
        .unwrap();
        assert!(png.windows(4).any(|w| w == b"cICP"));
        let hdr = std::fs::read(clipboard_file("a.png", &png, true).unwrap()).unwrap();
        assert!(!hdr.windows(4).any(|w| w == b"cICP"));
        let kept = std::fs::read(clipboard_file("b.png", &png, false).unwrap()).unwrap();
        assert_eq!(kept, png);
    }

    #[test]
    fn discord_copies_have_their_own_name() {
        assert_eq!(
            discord_name(Path::new("a/shot_hdr.png")),
            "shot_hdr_discord.png"
        );
        assert_eq!(
            discord_name(Path::new("shot_hdr.avif")),
            "shot_hdr_discord.png"
        );
    }

    #[test]
    fn megabytes_are_decimal() {
        assert_eq!(megabytes(14_230_000), "14.2 MB");
        assert_eq!(megabytes(DISCORD_LIMIT), "10.0 MB");
        assert_eq!(megabytes(100_000), "0.1 MB");
        assert_eq!(megabytes(48_200), "49 KB");
        assert_eq!(megabytes(0), "0 KB");
    }
}
