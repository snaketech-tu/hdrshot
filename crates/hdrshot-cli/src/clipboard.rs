//! Copying images to the clipboard.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use hdrshot_core::share::{self, CopyShot, DISCORD_LIMIT, ShotCopy, megabytes};
use hdrshot_core::{ConvertOptions, Outputs};
use hdrshot_platform::capture;

use crate::Args;

/// A saved image to copy.
pub enum Picked {
    Hdr(PathBuf),
    Sdr(PathBuf),
}

impl Picked {
    pub fn path(&self) -> &Path {
        match self {
            Self::Hdr(path) | Self::Sdr(path) => path,
        }
    }
}

/// The image of `input` to copy, preferring the HDR one. A PNG skipped
/// because it already existed counts too.
pub fn pick(input: &Path, outputs: &Outputs, options: &ConvertOptions) -> Option<Picked> {
    let planned = hdrshot_core::output_paths(input, options);
    let made = |written: &Option<PathBuf>, planned: Option<PathBuf>| {
        written
            .clone()
            .or_else(|| planned.filter(|p| outputs.skipped.contains(p)))
    };
    let hdr = (!outputs.sdr_input)
        .then(|| made(&outputs.hdr, planned.hdr))
        .flatten();
    match hdr {
        Some(hdr) => Some(Picked::Hdr(hdr)),
        None => made(&outputs.sdr, planned.sdr).map(Picked::Sdr),
    }
}

/// Copies `picked`, made from `input`, to the clipboard; with `small`, a
/// version that fits Discord's limit. An AVIF, Ultra HDR or JPEG XL
/// output is copied as an HDR PNG instead, since Discord shows AVIF too
/// bright, Ultra HDR JPEGs in SDR only and JPEG XL not at all. Returns
/// the message to print.
pub fn copy(
    input: &Path,
    picked: &Picked,
    options: &ConvertOptions,
    small: bool,
) -> Result<String, String> {
    let png = picked.path();
    let hdr = matches!(picked, Picked::Hdr(_));
    let is_png = png
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("png"));
    // An HDR copy lacks the cICP chunk most viewers need, so it is
    // named as Discord's, never like the saved HDR file.
    let name = if hdr {
        share::discord_name(png)
    } else {
        png.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    };
    let (bytes, size) = if is_png {
        let bytes = std::fs::read(png).map_err(|e| format!("{}: {e}", png.display()))?;
        let size = if hdr {
            hdrshot_core::for_discord(&bytes).len()
        } else {
            bytes.len()
        };
        (bytes, size as u64)
    } else {
        let bytes = share::discord_png(input, options).map_err(|e| e.to_string())?;
        let size = bytes.len() as u64;
        (bytes, size)
    };
    let (bytes, message) = if size <= DISCORD_LIMIT {
        (bytes, format!("Copied {name} to the clipboard"))
    } else if small {
        let smaller = share::smaller_png(input, options, hdr, DISCORD_LIMIT)
            .map_err(|e| e.to_string())?
            .ok_or("even a 720p copy is larger than 10 MB")?;
        let message = format!(
            "Copied {name} at {}×{} ({}) to the clipboard",
            smaller.width,
            smaller.height,
            megabytes(smaller.png.len() as u64)
        );
        (smaller.png, message)
    } else {
        let message = format!(
            "Copied {name} to the clipboard; at {} it is over Discord's 10 MB limit \
             (--copy-small copies a smaller version)",
            megabytes(size)
        );
        (bytes, message)
    };
    let file = share::clipboard_file(&name, &bytes, hdr).map_err(|e| e.to_string())?;
    set(&file)?;
    Ok(message)
}

/// Copies `shot`, taken only for copying, as the copy options of `args`
/// say: for Discord unless `--copy-file`. Returns the copy and the message
/// to print.
pub fn copy_only(
    shot: &capture::Shot,
    options: &ConvertOptions,
    args: &Args,
) -> Result<(ShotCopy, String), String> {
    let for_discord = !args.copy_file;
    let how = CopyShot {
        hdr: options.output.hdr().is_some(),
        for_discord,
        small: args.copy_small,
    };
    let copy = share::copy_shot(&shot.path, options, how).map_err(|e| e.to_string())?;
    set(&copy.file)?;
    let mut message = format!(
        "Copied a region of {} ({}×{}, {}) to the clipboard",
        shot.game,
        copy.width,
        copy.height,
        megabytes(copy.bytes)
    );
    if for_discord && copy.bytes > DISCORD_LIMIT {
        message.push_str(if args.copy_small {
            "; even a 720p copy is over Discord's 10 MB limit"
        } else {
            "; it is over Discord's 10 MB limit (--copy-small copies a smaller version)"
        });
    }
    Ok((copy, message))
}

/// Copies the saved file `path` itself to the clipboard, unchanged.
/// Returns the message to print.
pub fn copy_saved(path: &Path) -> Result<String, String> {
    if !path.exists() {
        return Err(format!("{} isn't there anymore", path.display()));
    }
    set(path)?;
    Ok(format!(
        "Copied {} to the clipboard",
        path.file_name().unwrap_or_default().to_string_lossy()
    ))
}

/// Windows and macOS keep the file on the clipboard after hdrshot exits.
#[cfg(not(target_os = "linux"))]
fn set(file: &Path) -> Result<(), String> {
    arboard::Clipboard::new()
        .and_then(|mut c| c.set().file_list(&[file]))
        .map_err(|e| e.to_string())
}

/// On Linux the clipboard only holds what a running program offers, so
/// a background copy of hdrshot offers the file until something else
/// is copied.
#[cfg(target_os = "linux")]
fn set(file: &Path) -> Result<(), String> {
    use std::process::{Command, Stdio};
    // Fails fast when there is no display to copy to.
    arboard::Clipboard::new().map_err(|e| e.to_string())?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    Command::new(exe)
        .arg(crate::HOLD_CLIPBOARD)
        .arg(file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(drop)
        .map_err(|e| e.to_string())
}

/// Offers `file` on the clipboard until something else is copied.
pub fn hold(file: &Path) -> ExitCode {
    #[cfg(target_os = "linux")]
    {
        use arboard::SetExtLinux;
        let held = arboard::Clipboard::new().and_then(|mut c| c.set().wait().file_list(&[file]));
        if held.is_err() {
            return ExitCode::FAILURE;
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = file;
    ExitCode::SUCCESS
}
