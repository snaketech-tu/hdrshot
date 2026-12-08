//! The pictures of the last screenshots saved, kept in memory, so that
//! converting a screenshot and showing its preview don't read back and
//! decode the JPEG XR file just written: that took longer than capturing.
//! A picture is used only while its file is the one saved, the same size
//! and time; JPEG XR keeps the half floats losslessly, so both give the
//! same image.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use rayon::prelude::*;

use crate::capture::Frame;
use crate::decode::ScRgbImage;

/// How many screenshots' pictures are kept: the newest. One of a 4K screen
/// takes about 66 MB.
#[cfg_attr(not(windows), allow(dead_code, reason = "used by the Windows capture"))]
const KEEP: usize = 2;

struct Kept {
    /// As [`crate::capture::lexical`] spells it.
    path: PathBuf,
    /// The file's size and time when saved.
    stamp: (u64, SystemTime),
    frame: Arc<Frame>,
}

static KEPT: Mutex<Vec<Kept>> = Mutex::new(Vec::new());

/// The file's size and time, if it is there.
fn stamp(path: &Path) -> Option<(u64, SystemTime)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()?))
}

/// Keeps `frame`, just saved to `path`, as the newest screenshot's.
#[cfg_attr(not(windows), allow(dead_code, reason = "used by the Windows capture"))]
pub(crate) fn keep(path: &Path, frame: Frame) {
    let Some(stamp) = stamp(path) else { return };
    let path = crate::capture::lexical(path);
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    kept.retain(|k| k.path != path);
    if kept.len() >= KEEP {
        kept.remove(0);
    }
    kept.push(Kept {
        path,
        stamp,
        frame: Arc::new(frame),
    });
}

/// The picture of the screenshot saved to `path`, if it is one of the
/// last ones and the file is still the one saved.
pub fn image(path: &Path) -> Option<ScRgbImage> {
    let frame = {
        let lexical = crate::capture::lexical(path);
        let kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
        let found = kept.iter().find(|k| k.path == lexical)?;
        (stamp(path)? == found.stamp).then(|| found.frame.clone())?
    };
    Some(to_image(&frame))
}

/// `frame` as the image its JPEG XR file decodes to: opaque, as the
/// screen's alpha is set to one when captured, and HDR, as half floats
/// are.
fn to_image(frame: &Frame) -> ScRgbImage {
    let half = |bits: u16| half::f16::from_bits(bits).to_f32();
    let pixels = frame
        .pixels
        .par_iter()
        .map(|&[r, g, b, _]| [half(r), half(g), half(b)])
        .collect();
    ScRgbImage::new(frame.width as u32, frame.height as u32, pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(value: u16) -> Frame {
        Frame {
            width: 2,
            height: 1,
            pixels: vec![[0x3c00, 0x4000, value, 0x3c00], [0xc000, 0, 0x3800, 0x3c00]],
            left: 0,
            top: 0,
            hdr: true,
        }
    }

    #[test]
    fn kept_while_the_file_is_the_one_saved() {
        let dir = std::env::temp_dir().join(format!("hdrshot-fresh-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Game 2026-12-08 01-00-00.jxr");
        std::fs::write(&path, b"saved").unwrap();
        keep(&path, frame(0x4400));
        let image = image(&path).unwrap();
        assert_eq!((image.width, image.height), (2, 1));
        assert_eq!(image.pixels, vec![[1.0, 2.0, 4.0], [-2.0, 0.0, 0.5]]);
        assert!(image.hdr && image.alpha.is_none() && image.sdr_white.is_none());
        // Replaced by another file of another size: read from the file.
        std::fs::write(&path, b"another file").unwrap();
        assert!(super::image(&path).is_none());
        // Only the newest are kept.
        let others: Vec<_> = (0..KEEP)
            .map(|n| {
                let other = dir.join(format!("Other {n}.jxr"));
                std::fs::write(&other, b"x").unwrap();
                keep(&other, frame(0));
                other
            })
            .collect();
        assert!(super::image(&others[KEEP - 1]).is_some());
        std::fs::write(&path, b"saved").unwrap();
        keep(&path, frame(0));
        assert!(super::image(&others[0]).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
