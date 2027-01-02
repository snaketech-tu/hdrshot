//! The pictures of the last screenshots saved, kept in memory, so that
//! converting a screenshot and showing its preview don't read back and
//! decode the JPEG XR file just written: that took longer than capturing.
//! A picture is used only while its file is the one saved, the same size
//! and time; JPEG XR keeps the pixels losslessly, so both give the same
//! image. Pictures are let go of a minute after saving, so that
//! hdrshot, waiting in the tray, doesn't hold on to them.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use rayon::prelude::*;

use crate::color::{sdr_byte, srgb_decode};
use crate::decode::ScRgbImage;

/// A screenshot's picture as the screen gave it: half floats, red, green,
/// blue and alpha.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<[u16; 4]>,
    /// Whether the screen showed HDR. An SDR screen's picture is saved as
    /// 8-bit sRGB.
    pub hdr: bool,
    /// The screen's SDR white in nits, as the screenshot records it.
    pub sdr_white: Option<f32>,
}

/// How many screenshots' pictures are kept: the newest. One of a 4K screen
/// takes about 66 MB.
const KEEP: usize = 2;

/// How long a picture is kept: long enough to convert, preview and copy a
/// screenshot, even behind a batch; after that its file is read instead.
const KEEP_FOR: Duration = Duration::from_secs(60);

struct Kept {
    /// As [`crate::lexical`] spells it.
    path: PathBuf,
    /// The file's size and time when saved.
    stamp: (u64, SystemTime),
    /// When it was kept.
    at: Instant,
    picture: Arc<Picture>,
}

static KEPT: Mutex<Vec<Kept>> = Mutex::new(Vec::new());

/// Held by tests that keep pictures, as they share [`KEPT`].
#[cfg(test)]
static TEST_LOCK: Mutex<()> = Mutex::new(());

/// The file's size and time, if it is there.
fn stamp(path: &Path) -> Option<(u64, SystemTime)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()?))
}

/// Lets go of the pictures kept for [`KEEP_FOR`] or longer by `now`.
fn expire(kept: &mut Vec<Kept>, now: Instant) {
    kept.retain(|k| now.saturating_duration_since(k.at) < KEEP_FOR);
}

/// Keeps `picture`, just saved to `path`, as the newest screenshot's, for
/// a minute.
pub fn keep(path: &Path, picture: Picture) {
    let Some(stamp) = stamp(path) else { return };
    let path = crate::lexical(path);
    let at = Instant::now();
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    kept.retain(|k| k.path != path);
    if kept.len() >= KEEP {
        kept.remove(0);
    }
    kept.push(Kept {
        path,
        stamp,
        at,
        picture: Arc::new(picture),
    });
    drop(kept);
    // Nothing may ask for it again, so a timer lets go of it. Should the
    // thread not start, the next screenshot replaces it.
    let _ = std::thread::Builder::new()
        .name("hdrshot-fresh".into())
        .spawn(|| {
            std::thread::sleep(KEEP_FOR);
            let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
            expire(&mut kept, Instant::now());
        });
}

/// The picture of the screenshot saved to `path`, if it is one of the
/// last ones and the file is still the one saved.
pub fn image(path: &Path) -> Option<ScRgbImage> {
    let picture = {
        let lexical = crate::lexical(path);
        let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
        expire(&mut kept, Instant::now());
        let found = kept.iter().find(|k| k.path == lexical)?;
        (stamp(path)? == found.stamp).then(|| found.picture.clone())?
    };
    Some(to_image(&picture))
}

/// `picture` as the image its JPEG XR file decodes to: opaque, as the
/// screen's alpha is set to one when captured. An HDR screen's is the half
/// floats; an SDR screen's is saved as 8-bit sRGB ([`sdr_byte`]), so it is
/// those values, read as SDR.
fn to_image(picture: &Picture) -> ScRgbImage {
    let pixels = if picture.hdr {
        let half = |bits: u16| half::f16::from_bits(bits).to_f32();
        picture
            .pixels
            .par_iter()
            .map(|&[r, g, b, _]| [half(r), half(g), half(b)])
            .collect()
    } else {
        let sdr = |bits: u16| srgb_decode(f32::from(sdr_byte(bits)) / 255.0);
        picture
            .pixels
            .par_iter()
            .map(|&[r, g, b, _]| [sdr(r), sdr(g), sdr(b)])
            .collect()
    };
    let mut image = ScRgbImage::new(picture.width as u32, picture.height as u32, pixels);
    image.hdr = picture.hdr;
    image.screen_white = picture.sdr_white;
    image
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An SDR screen's kept picture is what its 8-bit file decodes to,
    /// bit for bit, and reads as SDR. The file is written here with the
    /// `jxr` crate, in the layout Windows' encoder is given.
    #[test]
    fn sdr_picture_is_its_8_bit_file() {
        let pixels: Vec<[u16; 4]> = (0..16 * 16)
            .map(|i: u32| {
                let v = |n: u32| half::f16::from_f32((i * n % 300) as f32 / 255.0 - 0.1).to_bits();
                [v(7), v(13), v(29), 0x3c00]
            })
            .collect();
        let picture = Picture {
            width: 16,
            height: 16,
            pixels,
            hdr: false,
            sdr_white: None,
        };
        let bgr: Vec<u8> = picture
            .pixels
            .iter()
            .flat_map(|&[r, g, b, _]| [sdr_byte(b), sdr_byte(g), sdr_byte(r)])
            .collect();
        let format = jxr::PixelFormat::U8(jxr::ChannelLayout::Bgr);
        let source = jxr::SourceImage::new(16, 16, format, jxr::SourceSamples::U8(&bgr)).unwrap();
        let file = jxr::encode(&source, &jxr::EncodeRequest::lossless()).unwrap();
        let decoded = crate::decode::decode(&file).unwrap();
        let kept = to_image(&picture);
        assert!(!kept.hdr && !decoded.hdr);
        let bits =
            |p: &[[f32; 3]]| -> Vec<[u32; 3]> { p.iter().map(|c| c.map(f32::to_bits)).collect() };
        assert_eq!(bits(&kept.pixels), bits(&decoded.pixels));
        // Converting gives only the SDR PNG, with the screen's own pixels.
        let converted = crate::convert_image(kept, &crate::ConvertOptions::default()).unwrap();
        assert!(converted.sdr_input && converted.hdr.is_none());
        let png = converted.sdr.unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(png))
            .read_info()
            .unwrap();
        let mut rgb = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut rgb).unwrap();
        let rgb = &rgb[..info.buffer_size()];
        let step = info.color_type.samples();
        let screen: Vec<u8> = bgr.chunks(3).flat_map(|p| [p[2], p[1], p[0]]).collect();
        let saved: Vec<u8> = rgb.chunks(step).flat_map(|p| [p[0], p[1], p[2]]).collect();
        assert_eq!(saved, screen);
        // White is 255, and what is below black is 0.
        assert_eq!(sdr_byte(0x3c00), 255);
        assert_eq!(sdr_byte(0xc000), 0);
    }

    fn picture(value: u16) -> Picture {
        Picture {
            width: 2,
            height: 1,
            pixels: vec![[0x3c00, 0x4000, value, 0x3c00], [0xc000, 0, 0x3800, 0x3c00]],
            hdr: true,
            sdr_white: Some(240.0),
        }
    }

    #[test]
    fn kept_while_the_file_is_the_one_saved() {
        let _lock = TEST_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let dir = std::env::temp_dir().join(format!("hdrshot-fresh-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Game 2026-12-08 01-00-00.jxr");
        std::fs::write(&path, b"saved").unwrap();
        keep(&path, picture(0x4400));
        let image = image(&path).unwrap();
        assert_eq!((image.width, image.height), (2, 1));
        assert_eq!(image.pixels, vec![[1.0, 2.0, 4.0], [-2.0, 0.0, 0.5]]);
        assert!(image.hdr && image.alpha.is_none() && image.sdr_white.is_none());
        assert_eq!(image.screen_white, Some(240.0));
        // Replaced by another file of another size: read from the file.
        std::fs::write(&path, b"another file").unwrap();
        assert!(super::image(&path).is_none());
        // Only the newest are kept.
        let others: Vec<_> = (0..KEEP)
            .map(|n| {
                let other = dir.join(format!("Other {n}.jxr"));
                std::fs::write(&other, b"x").unwrap();
                keep(&other, picture(0));
                other
            })
            .collect();
        assert!(super::image(&others[KEEP - 1]).is_some());
        std::fs::write(&path, b"saved").unwrap();
        keep(&path, picture(0));
        assert!(super::image(&others[0]).is_none());
        // Let go of after a while.
        assert!(super::image(&path).is_some());
        expire(&mut KEPT.lock().unwrap(), Instant::now() + KEEP_FOR);
        assert!(super::image(&path).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
