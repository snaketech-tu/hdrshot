//! Background conversion, so the window stays responsive while files are
//! decoded and encoded.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;

use hdrshot_core::{ConvertOptions, Outputs, share};

use crate::settings::{CopyKind, OverLimit};

pub enum Event {
    Started(usize),
    Finished(usize, Result<Outputs, String>),
    /// The original of a converted file was moved to the Recycle Bin, for
    /// the reason given, or why it couldn't be.
    Trashed(usize, Moved, Result<(), String>),
    /// The batch is over; carries the outcome of copying the last image
    /// to the clipboard, if that was asked for.
    Done(Option<Copied>),
}

/// Kept by the app for as long as it runs: on Linux a copied image is only
/// available while its `Clipboard` exists.
pub type SharedClipboard = Arc<Mutex<Option<arboard::Clipboard>>>;

/// A running batch. Dropping it does not stop the thread; call `cancel`.
pub struct Job {
    pub events: Receiver<Event>,
    cancel: Arc<AtomicBool>,
    thread: thread::JoinHandle<()>,
}

/// Converts `path` and keeps the Discord PNG made from the same decoded
/// image next to the HDR output, as Copy for Discord would make it.
fn convert_with_discord_png(
    path: &Path,
    options: &ConvertOptions,
) -> hdrshot_core::Result<Outputs> {
    let (outputs, discord) = hdrshot_core::convert_file_with_discord_png(path, options)?;
    if let (Some(hdr), Some(png)) = (&outputs.hdr, discord) {
        save_discord_png(hdr, &png);
    }
    Ok(outputs)
}

/// Why an original went to the Recycle Bin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moved {
    /// Move originals to the Recycle Bin is on: the summary says so.
    Asked,
    /// A screenshot hdrshot just took: that goes without a word.
    Captured,
}

/// What happens to the originals of a batch once converted.
pub enum Originals {
    Keep,
    /// Moved to the Recycle Bin.
    Trash,
    /// These are moved to the Recycle Bin without a word, the others
    /// kept: the JPEG XR files of screenshots hdrshot just took, unless
    /// they are to be kept.
    Captured(std::collections::HashSet<PathBuf>),
}

impl Originals {
    /// What happens to the originals of converted files: they go when
    /// `trash`.
    pub const fn of_files(trash: bool) -> Self {
        if trash { Self::Trash } else { Self::Keep }
    }

    /// What happens to the originals of a batch of screenshots, `files`.
    /// Those in `captured`, the screenshots hdrshot just took, go unless
    /// `keep`, and leave `captured`: each is only in one batch, so
    /// converted again, even after a stopped batch, it stays. They are
    /// told by their exact [`hdrshot_core::capture::lexical`] path: when
    /// unsure, the original stays.
    pub fn of_screenshots<'a>(
        files: impl IntoIterator<Item = &'a PathBuf>,
        keep: bool,
        captured: &mut std::collections::HashSet<PathBuf>,
    ) -> Self {
        let mut these = std::collections::HashSet::new();
        for file in files {
            if captured.remove(&hdrshot_core::capture::lexical(file)) {
                these.insert(file.clone());
            }
        }
        if keep || these.is_empty() {
            Self::Keep
        } else {
            Self::Captured(these)
        }
    }

    /// Whether `path` goes once converted.
    pub fn goes(&self, path: &Path) -> bool {
        self.why(path).is_some()
    }

    /// Why `path` goes once converted, if it does.
    pub fn why(&self, path: &Path) -> Option<Moved> {
        match self {
            Self::Keep => None,
            Self::Trash => Some(Moved::Asked),
            Self::Captured(these) => these.contains(path).then_some(Moved::Captured),
        }
    }
}

impl Job {
    /// Convert `files` one after another (the core already uses every CPU
    /// core per image). Each event carries the file's index in `files`.
    /// With `clipboard`, the last image written is copied to it, as its
    /// [`CopyKind`] says, and made smaller right away if it is too large
    /// for Discord and its [`OverLimit`] says so. Unless
    /// [`Originals::Keep`], the originals whose outputs were all written go
    /// at the end, unless the batch was stopped.
    pub fn start(
        files: Vec<(usize, PathBuf)>,
        options: ConvertOptions,
        clipboard: Option<(SharedClipboard, CopyKind, OverLimit)>,
        originals: Originals,
        ctx: egui::Context,
    ) -> Self {
        let (tx, events) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let thread = thread::spawn(move || {
            let send = |tx: &Sender<Event>, event| {
                let _ = tx.send(event);
                ctx.request_repaint();
            };
            // The last file converted and its PNGs.
            let mut last = None;
            // Files whose outputs were all written, for `originals`.
            let mut complete = Vec::new();
            let count = files.len();
            let for_discord = matches!(clipboard, Some((_, CopyKind::Discord, _)));
            for (n, (index, path)) in files.into_iter().enumerate() {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                send(&tx, Event::Started(index));
                // The Discord PNG of an AVIF, Ultra HDR or JPEG XL result is
                // made from the image already decoded, but only for the last file, the
                // one copied after the batch. Other rows make theirs when
                // they are copied, from the original, so when the originals
                // go every file gets one now.
                let goes = originals.goes(&path);
                let result = if goes || (for_discord && n + 1 == count) {
                    convert_with_discord_png(&path, &options)
                } else {
                    hdrshot_core::convert_file(&path, &options)
                };
                if let Ok(outputs) = &result
                    && (outputs.hdr.is_some() || outputs.sdr.is_some())
                {
                    last = Some((path.clone(), outputs.clone()));
                }
                if result.as_ref().is_ok_and(Outputs::complete) {
                    complete.push((index, path));
                }
                send(
                    &tx,
                    Event::Finished(index, result.map_err(|e| e.to_string())),
                );
            }
            let copied = clipboard.zip(last).map(|(clipboard, (input, outputs))| {
                let (clipboard, kind, over_limit) = clipboard;
                let copied = copy_as(kind, &clipboard, &input, &outputs, &options);
                // Here rather than once the batch is over, so its note, a
                // notification when the window is in the tray, can say what
                // was copied.
                match copied.too_big {
                    Some(too_big) if over_limit == OverLimit::Smaller => {
                        Copied::from(copy_smaller(&clipboard, &too_big, &options))
                    }
                    _ => copied,
                }
            });
            // After the copy, which may still read the last original.
            if !stop.load(Ordering::Relaxed) {
                for (index, path) in complete {
                    if let Some(why) = originals.why(&path) {
                        let result = ::trash::delete(&path).map_err(|e| e.to_string());
                        send(&tx, Event::Trashed(index, why, result));
                    }
                }
            }
            send(&tx, Event::Done(copied));
        });
        Self {
            events,
            cancel,
            thread,
        }
    }

    /// Stop after the file that is currently being converted.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// Stops after the file that is currently being converted and waits
    /// until it is written.
    pub fn finish(self) {
        self.cancel();
        let _ = self.thread.join();
    }
}

/// The outcome of a clipboard copy.
pub struct Copied {
    pub message: String,
    /// Set when the copy is too large for Discord, to offer a smaller one.
    pub too_big: Option<TooBig>,
}

impl From<String> for Copied {
    fn from(message: String) -> Self {
        Self {
            message,
            too_big: None,
        }
    }
}

/// Folder for the Discord PNGs of AVIF, Ultra HDR and JPEG XL outputs made
/// while converting, so that copying the last file of a batch is instant.
/// Emptied when the app starts, and kept to [`DISCORD_KEPT`] outputs.
fn discord_dir() -> PathBuf {
    share::private_temp_dir("hdrshot-discord")
}

/// How many outputs' Discord PNGs are kept, so a long session in the tray
/// doesn't fill the temp folder. A copy pasted after its PNG was dropped
/// still works: copying makes it again.
const DISCORD_KEPT: usize = 32;

/// Where the Discord PNG of the HDR output `hdr` is kept: named like it,
/// in a subfolder per output path so outputs of the same name don't mix.
fn discord_path(hdr: &Path) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    hdr.hash(&mut hasher);
    discord_dir()
        .join(format!("{:016x}", hasher.finish()))
        .join(share::discord_name(hdr))
}

/// The Discord PNG of the HDR output `hdr`, if made since `hdr` was last
/// written.
fn ready_discord_png(hdr: &Path) -> Option<PathBuf> {
    let modified = |path: &Path| std::fs::metadata(path).and_then(|m| m.modified()).ok();
    let ready = discord_path(hdr);
    (modified(&ready)? >= modified(hdr)?).then_some(ready)
}

/// Whether copying `outputs` first has to make the Discord PNG of an AVIF,
/// Ultra HDR or JPEG XL result, which takes a second or two.
pub fn copy_makes_png(outputs: &Outputs) -> bool {
    outputs.hdr.as_ref().is_some_and(|hdr| {
        !hdr.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("png"))
            && ready_discord_png(hdr).is_none()
    })
}

fn save_discord_png(hdr: &Path, png: &[u8]) {
    prune_discord_dir();
    let path = discord_path(hdr);
    if let Some(dir) = path.parent()
        && share::create_private_dir(&discord_dir()).is_ok()
        && std::fs::create_dir_all(dir).is_ok()
    {
        let _ = std::fs::write(&path, png);
    }
}

/// Deletes the oldest Discord PNGs, making room for one more.
fn prune_discord_dir() {
    let Ok(entries) = std::fs::read_dir(discord_dir()) else {
        return;
    };
    let mut kept: Vec<_> = entries
        .flatten()
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    if kept.len() < DISCORD_KEPT {
        return;
    }
    kept.sort_unstable_by_key(|(modified, _)| *modified);
    for (_, path) in &kept[..=kept.len() - DISCORD_KEPT] {
        let _ = std::fs::remove_dir_all(path);
    }
}

/// Deletes the Discord PNGs of an earlier run.
pub fn clean_up() {
    let _ = std::fs::remove_dir_all(discord_dir());
}

/// A copied PNG over Discord's upload limit.
#[derive(Clone)]
pub struct TooBig {
    /// The image the copy is of, which says whose options it is made
    /// with: a screenshot's own, even once its JPEG XR is gone.
    pub original: PathBuf,
    /// The file saved from `original`, if it was converted.
    pub saved: Option<PathBuf>,
    /// The copied PNG's file name.
    pub name: String,
    pub hdr: bool,
    pub size: u64,
}

impl TooBig {
    /// What a smaller copy is made from: the original, or the saved file
    /// once the original is gone. Asked when the smaller copy is made, as
    /// a screenshot's JPEG XR goes right after its batch copies it.
    fn made_from(&self) -> &Path {
        self.saved
            .as_deref()
            .map_or(&self.original, |saved| source(&self.original, saved))
    }
}

/// The file of `outputs`, made from `input`, that Copy for Discord and
/// dragging the row out give: the HDR one if made, so pasting or dropping
/// it (into Discord, a browser or a folder) gives the full image, HDR
/// included. An HDR PNG is given without its `cICP` chunk so that it also
/// shows right on Discord. AVIF, Ultra HDR and JPEG XL outputs are given as
/// such a PNG too, because Discord shows AVIF too bright, Ultra HDR JPEGs in
/// SDR only and JPEG XL not at all: the one made while converting, or one made from `input` now
/// if there is none. Returns the file and whether it is HDR.
pub fn discord_file(
    input: &Path,
    outputs: &Outputs,
    options: &ConvertOptions,
) -> Result<(PathBuf, bool), String> {
    let path = match (&outputs.hdr, &outputs.sdr) {
        (Some(hdr), _) => hdr.as_path(),
        (None, Some(sdr)) => return Ok((sdr.clone(), false)),
        (None, None) => return Err("Nothing to copy".to_owned()),
    };
    if let Some(ready) = ready_discord_png(path) {
        return Ok((ready, true));
    }
    let png = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("png"));
    let made = if png {
        std::fs::read(path).map(|bytes| hdrshot_core::for_discord(&bytes))
    } else {
        share::discord_png(source(input, path), options).map_err(std::io::Error::other)
    };
    let ready = discord_path(path);
    made.and_then(|png| {
        std::fs::create_dir_all(ready.parent().unwrap_or_else(|| Path::new(".")))?;
        std::fs::write(&ready, png)
    })
    .map(|()| (ready, true))
    .map_err(|e| e.to_string())
}

/// What copies of `input` are made from: the original, or, once it is
/// gone, `saved`, the file made from it. A screenshot's JPEG XR goes to
/// the Recycle Bin once converted.
fn source<'a>(input: &'a Path, saved: &'a Path) -> &'a Path {
    if input.exists() { input } else { saved }
}

/// Put [`discord_file`] of `outputs` on the clipboard as a file.
pub fn copy(
    clipboard: &SharedClipboard,
    input: &Path,
    outputs: &Outputs,
    options: &ConvertOptions,
) -> Copied {
    match discord_file(input, outputs, options) {
        Ok((copy, hdr)) => {
            let saved = (outputs.hdr.as_deref()).or(outputs.sdr.as_deref());
            copy_file(clipboard, input, saved, copy, hdr)
        }
        Err(e) => Copied::from(format!("Could not copy to the clipboard: {e}")),
    }
}

/// Put `outputs`, made from `input`, on the clipboard as `kind` says: the
/// PNG for Discord, or the saved file (the HDR one if made) as it is.
pub fn copy_as(
    kind: CopyKind,
    clipboard: &SharedClipboard,
    input: &Path,
    outputs: &Outputs,
    options: &ConvertOptions,
) -> Copied {
    match kind {
        CopyKind::Discord => copy(clipboard, input, outputs, options),
        CopyKind::File => match outputs.hdr.as_ref().or(outputs.sdr.as_ref()) {
            Some(saved) => copy_saved(clipboard, saved.clone()),
            None => Copied::from("Nothing to copy".to_owned()),
        },
    }
}

/// Put the saved file `path` itself on the clipboard, unchanged.
pub fn copy_saved(clipboard: &SharedClipboard, path: PathBuf) -> Copied {
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    match set_file(clipboard, path) {
        Ok(()) => Copied::from(format!("Copied {name} to the clipboard")),
        Err(e) => Copied::from(e),
    }
}

/// Put the HDR PNG for Discord of `input`, which has not been converted,
/// on the clipboard as a file, made from it now as for an AVIF output.
pub fn copy_original(
    clipboard: &SharedClipboard,
    input: &Path,
    options: &ConvertOptions,
) -> Copied {
    let stem = input.file_stem().unwrap_or_default().to_string_lossy();
    let made = share::discord_png(input, options)
        .map_err(|e| e.to_string())
        // Already without its cICP chunk.
        .and_then(|png| {
            share::clipboard_file(&format!("{stem}_discord.png"), &png, false)
                .map_err(|e| e.to_string())
        });
    match made {
        Ok(copy) => copy_file(clipboard, input, None, copy, true),
        Err(e) => Copied::from(format!("Could not copy to the clipboard: {e}")),
    }
}

/// Put `copy` of `original`, whose saved file is `saved` if it was
/// converted, on the clipboard, saying if it is over Discord's limit.
fn copy_file(
    clipboard: &SharedClipboard,
    original: &Path,
    saved: Option<&Path>,
    copy: PathBuf,
    hdr: bool,
) -> Copied {
    if let Err(e) = set_file(clipboard, copy.clone()) {
        return Copied::from(e);
    }
    let name = copy
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let size = std::fs::metadata(&copy).map_or(0, |m| m.len());
    if size > share::DISCORD_LIMIT {
        Copied {
            message: format!(
                "Copied {name} ({}), more than Discord's {} limit",
                share::megabytes(size),
                share::megabytes(share::DISCORD_LIMIT)
            ),
            too_big: Some(TooBig {
                original: original.to_path_buf(),
                saved: saved.map(Path::to_path_buf),
                name,
                hdr,
                size,
            }),
        }
    } else {
        Copied::from(copied_message(&name, hdr))
    }
}

/// What a toast says about a copy: for an HDR one, that it is the version
/// made for Discord, so nobody takes it for the saved HDR file.
fn copied_message(name: &str, hdr: bool) -> String {
    if hdr {
        format!(
            "Copied {name}, the version for Discord. Use the saved file for other apps: \
             most HDR viewers show this copy in SDR."
        )
    } else {
        format!("Copied {name} to the clipboard")
    }
}

/// Copy a smaller version of `too_big` that fits Discord's limit.
pub fn copy_smaller(
    clipboard: &SharedClipboard,
    too_big: &TooBig,
    options: &ConvertOptions,
) -> String {
    let fail = |e: &dyn std::fmt::Display| format!("Could not make a smaller copy: {e}");
    let from = too_big.made_from();
    let smaller = match share::smaller_png(from, options, too_big.hdr, share::DISCORD_LIMIT) {
        Ok(Some(smaller)) => smaller,
        Ok(None) => return "Even a 720p copy is larger than 10 MB".into(),
        Err(e) => return fail(&e),
    };
    let path = match share::clipboard_file(&too_big.name, &smaller.png, false) {
        Ok(path) => path,
        Err(e) => return fail(&e),
    };
    match set_file(clipboard, path) {
        Ok(()) => format!(
            "Copied {} at {}×{} ({})",
            too_big.name,
            smaller.width,
            smaller.height,
            share::megabytes(smaller.png.len() as u64)
        ),
        Err(e) => e,
    }
}

pub(crate) fn set_file(clipboard: &SharedClipboard, path: PathBuf) -> Result<(), String> {
    let fail = |e: arboard::Error| format!("Could not copy to the clipboard: {e}");
    let mut clipboard = clipboard
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let clipboard = match &mut *clipboard {
        Some(c) => c,
        None => clipboard.insert(arboard::Clipboard::new().map_err(fail)?),
    };
    clipboard.set().file_list(&[path]).map_err(fail)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests fail loudly")]
    use super::*;
    use hdrshot_core::{HdrFormat, Output, Precision};

    #[test]
    fn copies_come_from_the_saved_file_once_the_original_is_gone() {
        let dir = std::env::temp_dir().join(format!("hdrshot-copy-source-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let input = dir.join("shot.jxr");
        std::fs::write(
            &input,
            include_bytes!("../../hdrshot-core/tests/fixtures/hdr64.jxr"),
        )
        .unwrap();
        let options = ConvertOptions {
            output: Output::Hdr(HdrFormat::Jxl(Precision::default())),
            ..ConvertOptions::default()
        };
        let outputs = hdrshot_core::convert_file(&input, &options).unwrap();
        let saved = outputs.hdr.clone().unwrap();
        assert_eq!(source(&input, &saved), input);
        // Copied too large for Discord while the JPEG XR is still there, as
        // a screenshot's batch copies it right before the JPEG XR goes.
        let too_big = TooBig {
            original: input.clone(),
            saved: Some(saved.clone()),
            name: "shot_hdr_discord.png".to_owned(),
            hdr: true,
            size: share::DISCORD_LIMIT + 1,
        };
        assert_eq!(too_big.made_from(), input);
        // As after a screenshot: the JPEG XR goes, the JPEG XL stays.
        std::fs::remove_file(&input).unwrap();
        assert_eq!(source(&input, &saved), saved);
        let (png, hdr) = discord_file(&input, &outputs, &options).unwrap();
        assert!(hdr && png.is_file());
        // The smaller copy, asked for afterwards, is made from it too.
        assert_eq!(too_big.made_from(), saved);
        assert!(share::smaller_png(too_big.made_from(), &options, true, 1).is_ok());
        let _ = std::fs::remove_file(&png);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
