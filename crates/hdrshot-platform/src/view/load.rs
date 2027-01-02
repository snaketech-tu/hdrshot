//! What the viewers on every platform share: the thread that decodes
//! images, the next and previous ones ahead of time, and the viewer's
//! book of the images it holds on the GPU.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

use rayon::prelude::*;

use super::{Camera, Display, Shown, ViewOptions};
use hdrshot_core::color::{SCRGB_WHITE_NITS, srgb_decode};
use hdrshot_core::{ScRgbImage, input, light_levels, resize, sdr_rgb8};

/// The largest texture Direct3D 11 and Metal take on every GPU.
const MAX_TEXTURE: u32 = 16_384;

/// An image decoded for the viewer, as the GPU takes it.
pub(super) struct Prepared {
    index: usize,
    /// The display state it was made for; see [`Images::generation`].
    generation: u32,
    result: Result<Pixels, String>,
}

pub(super) struct Pixels {
    pub(super) width: u32,
    pub(super) height: u32,
    /// The image's own size, larger than the texture's for an image the
    /// GPU can't take whole.
    pub(super) full: (u32, u32),
    /// RGBA half floats, linear, alpha 1.
    pub(super) rgba: Vec<u16>,
    /// What the image is; see [`Look`].
    pub(super) look: Look,
    /// How long reading and decoding it took.
    pub(super) took: Duration,
}

/// What decides how bright an image shows, applied when drawing so a
/// change of screen or SDR white needs no new decode.
#[derive(Clone, Copy)]
pub(super) struct Look {
    /// Whether the image is HDR.
    pub(super) hdr: bool,
    /// The image's own SDR white in nits, for gain map photos.
    pub(super) white: Option<f32>,
    /// Its brightest channel, in scRGB, as decoded.
    pub(super) max: f32,
}

impl Look {
    /// The multiplier for its pixels on `display`, which the texture was
    /// made for: HDR pixels are scaled there, SDR ones are final.
    pub(super) fn scale(&self, display: &Display) -> f32 {
        if display.hdr {
            super::hdr_scale(self.hdr, self.white, display)
        } else {
            1.0
        }
    }
}

/// What the loader is asked for: these images, in this order, made for
/// a display that shows HDR or not. `dropped` are images the viewer let
/// go of since its last request, so the loader makes them again if they
/// are wanted again; the others it sent are not made twice.
struct Wanted {
    generation: u32,
    display: Display,
    indices: Vec<usize>,
    dropped: Vec<usize>,
}

/// Starts the thread that decodes images; it ends when `Sender` is
/// dropped. `wake` is called after each image, to have the viewer's
/// thread take it in.
fn start_loader(
    files: Vec<PathBuf>,
    options: ViewOptions,
    wake: impl Fn() + Send + 'static,
) -> (Sender<Wanted>, Receiver<Prepared>) {
    let (wanted_tx, wanted_rx) = channel::<Wanted>();
    let (done_tx, done_rx) = channel();
    std::thread::spawn(move || {
        let mut wanted: Option<Wanted> = None;
        let mut book = super::Requests::default();
        loop {
            // Every request counts, for what it dropped; the newest says
            // what is wanted.
            loop {
                match wanted_rx.try_recv() {
                    Ok(w) => {
                        book.take(w.generation, &w.indices, &w.dropped);
                        wanted = Some(w);
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return,
                }
            }
            let (Some(index), Some(w)) = (book.next(), &wanted) else {
                match wanted_rx.recv() {
                    Ok(w) => {
                        book.take(w.generation, &w.indices, &w.dropped);
                        wanted = Some(w);
                    }
                    Err(_) => return,
                }
                continue;
            };
            let generation = w.generation;
            book.sent(index);
            let Some(file) = files.get(index) else {
                continue;
            };
            let result = prepare_timed(file, &options, &w.display);
            let prepared = Prepared {
                index,
                generation,
                result,
            };
            if done_tx.send(prepared).is_err() {
                return;
            }
            wake();
        }
    });
    (wanted_tx, done_rx)
}

/// Decodes `path` and makes the pixels the viewer draws on `display`.
fn prepare_timed(path: &Path, options: &ViewOptions, display: &Display) -> Result<Pixels, String> {
    let start = Instant::now();
    prepare(path, options, display).map(|mut p| {
        p.took = start.elapsed();
        p
    })
}

fn prepare(path: &Path, options: &ViewOptions, display: &Display) -> Result<Pixels, String> {
    let image = input::read_to_show(path, &options.input).map_err(|e| e.to_string())?;
    // The SDR picture needs the full light levels; HDR only the peak.
    let levels = if display.hdr {
        hdrshot_core::LightLevels {
            max: brightest(&image),
            average: 0.0,
            p999: 0.0,
        }
    } else {
        light_levels(&image)
    };
    let full = (image.width, image.height);
    let image = fit_texture(image);
    let look = Look {
        hdr: image.hdr,
        white: image.sdr_white,
        max: levels.max / SCRGB_WHITE_NITS,
    };
    let rgba = if display.hdr {
        hdr_pixels(&image)
    } else {
        sdr_pixels(&image, &levels, options)
    };
    Ok(Pixels {
        width: image.width,
        height: image.height,
        full,
        rgba,
        look,
        took: Duration::ZERO,
    })
}

/// The brightest channel of any pixel, in nits.
fn brightest(image: &ScRgbImage) -> f32 {
    image
        .pixels
        .par_iter()
        .map(|p| p[0].max(p[1]).max(p[2]))
        .reduce(|| 0.0, f32::max)
        * SCRGB_WHITE_NITS
}

/// `image`, made smaller if the GPU can't take it whole.
fn fit_texture(image: ScRgbImage) -> ScRgbImage {
    if image.width <= MAX_TEXTURE && image.height <= MAX_TEXTURE {
        return image;
    }
    let (w, h) = resize::fit_box(image.width, image.height, MAX_TEXTURE, MAX_TEXTURE);
    resize::resize(&image, w, h)
}

/// The image's scRGB as is, as half floats; transparent parts over black.
/// Negative values, colours outside BT.709, are kept: scRGB has them.
fn hdr_pixels(image: &ScRgbImage) -> Vec<u16> {
    let alpha = image.alpha.as_deref();
    let mut out = vec![0u16; image.pixels.len() * 4];
    out.par_chunks_mut(4).enumerate().for_each(|(i, o)| {
        let a = alpha.map_or(1.0, |a| a[i]);
        let p = image.pixels[i];
        o[0] = half::f16::from_f32(p[0] * a).to_bits();
        o[1] = half::f16::from_f32(p[1] * a).to_bits();
        o[2] = half::f16::from_f32(p[2] * a).to_bits();
        o[3] = half::f16::ONE.to_bits();
    });
    out
}

/// The tone-mapped SDR picture, as the SDR outputs are made, linear;
/// transparent parts over black, as in [`hdr_pixels`].
fn sdr_pixels(
    image: &ScRgbImage,
    levels: &hdrshot_core::LightLevels,
    options: &ViewOptions,
) -> Vec<u16> {
    let rgb = sdr_rgb8(image, levels, &options.sdr);
    let table: Vec<f32> = (0..=255u8)
        .map(|v| srgb_decode(f32::from(v) / 255.0))
        .collect();
    let alpha = image.alpha.as_deref();
    let mut out = vec![0u16; image.pixels.len() * 4];
    out.par_chunks_mut(4)
        .zip(rgb.par_chunks(3))
        .enumerate()
        .for_each(|(i, (o, c))| {
            let a = alpha.map_or(1.0, |a| a[i]);
            for k in 0..3 {
                o[k] = half::f16::from_f32(table[c[k] as usize] * a).to_bits();
            }
            o[3] = half::f16::ONE.to_bits();
        });
    out
}

/// An image on the GPU, as `T`, and what goes with it.
pub(super) struct Loaded<T> {
    pub(super) texture: T,
    pub(super) size: (u32, u32),
    /// The image's own size; see [`Pixels::full`].
    pub(super) full: (u32, u32),
    pub(super) look: Look,
    pub(super) took: Duration,
}

/// The viewer's images: which is shown, and it and its neighbours once
/// decoded and on the GPU, or why they can't be shown.
pub(super) struct Images<T> {
    pub(super) files: Vec<PathBuf>,
    pub(super) index: usize,
    pub(super) display: Display,
    /// Bumped when the display changes between HDR and SDR, or the GPU
    /// was lost, so images made for the old state are made again.
    generation: u32,
    wanted: Sender<Wanted>,
    done: Receiver<Prepared>,
    /// The loader makes each image once, so they are kept while they stay
    /// neighbours.
    loaded: HashMap<usize, Result<Loaded<T>, String>>,
    /// Images let go of since the last request; see [`Wanted::dropped`].
    dropped: Vec<usize>,
}

impl<T> Images<T> {
    /// Starts decoding `files[index]` for `display` at once. `wake` is
    /// called on the loader's thread whenever an image is ready for
    /// [`Self::receive`].
    pub(super) fn new(
        files: Vec<PathBuf>,
        index: usize,
        display: Display,
        options: ViewOptions,
        wake: impl Fn() + Send + 'static,
    ) -> Self {
        let (wanted, done) = start_loader(files.clone(), options, wake);
        let mut images = Self {
            files,
            index,
            display,
            generation: 0,
            wanted,
            done,
            loaded: HashMap::new(),
            dropped: Vec::new(),
        };
        images.request();
        images
    }

    /// Asks the loader for the image shown and its neighbours.
    pub(super) fn request(&mut self) {
        let mut indices = super::neighbours(self.index, self.files.len());
        let dropped: Vec<usize> = self
            .loaded
            .keys()
            .copied()
            .filter(|i| !indices.contains(i))
            .collect();
        self.loaded.retain(|i, _| indices.contains(i));
        self.dropped.extend(dropped);
        indices.retain(|i| !self.loaded.contains_key(i));
        let _ = self.wanted.send(Wanted {
            generation: self.generation,
            display: self.display,
            indices,
            dropped: std::mem::take(&mut self.dropped),
        });
    }

    /// Steps to image `index`, if there is one and it isn't shown;
    /// whether it did. The caller then [requests](Self::request) it.
    pub(super) fn go(&mut self, index: Option<usize>) -> bool {
        match index.filter(|&i| i < self.files.len() && i != self.index) {
            Some(index) => {
                self.index = index;
                true
            }
            None => false,
        }
    }

    /// The last image's index.
    pub(super) fn last(&self) -> Option<usize> {
        self.files.len().checked_sub(1)
    }

    /// The image shown, once it is on the GPU.
    pub(super) fn image(&self) -> Option<&Loaded<T>> {
        self.loaded.get(&self.index).and_then(|l| l.as_ref().ok())
    }

    /// Why the image shown can't be shown, if it can't.
    pub(super) fn error(&self) -> Option<&String> {
        self.loaded.get(&self.index).and_then(|l| l.as_ref().err())
    }

    /// Takes in what the loader made, putting it on the GPU with
    /// `upload`; whether the image shown arrived.
    pub(super) fn receive(&mut self, mut upload: impl FnMut(Pixels) -> Result<T, String>) -> bool {
        let mut current = false;
        while let Ok(prepared) = self.done.try_recv() {
            if prepared.generation != self.generation {
                continue;
            }
            // One the viewer has stepped away from meanwhile is let go.
            if prepared.index.abs_diff(self.index) > 1 {
                self.dropped.push(prepared.index);
                continue;
            }
            let loaded = prepared.result.and_then(|pixels| {
                let (size, full) = ((pixels.width, pixels.height), pixels.full);
                let (look, took) = (pixels.look, pixels.took);
                upload(pixels).map(|texture| Loaded {
                    texture,
                    size,
                    full,
                    look,
                    took,
                })
            });
            current |= prepared.index == self.index;
            self.loaded.insert(prepared.index, loaded);
        }
        current
    }

    /// The display changed: switched between HDR and SDR, everything is
    /// made again. The caller then [requests](Self::request).
    pub(super) fn set_display(&mut self, display: Display) {
        if display.hdr != self.display.hdr {
            self.reset();
        }
        self.display = display;
    }

    /// Lets go of every image, as after the GPU was lost, so all are made
    /// again. The caller then [requests](Self::request).
    pub(super) fn reset(&mut self) {
        self.generation += 1;
        self.loaded.clear();
        self.dropped.clear();
    }

    /// The image shown's file name.
    pub(super) fn name(&self) -> String {
        self.files[self.index]
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }

    /// The info line's two lines, for a screen `screen` pixels large.
    pub(super) fn info_lines(
        &self,
        screen: (u32, u32),
        camera: &Camera,
        roll_off: bool,
    ) -> (String, String) {
        let hint = super::HINT.to_owned();
        if let Some(error) = self.error() {
            return (format!("Can't show {}: {error}", self.name()), hint);
        }
        let Some(image) = self.image() else {
            return (format!("Loading {}…", self.name()), hint);
        };
        let shown = Shown {
            width: image.size.0,
            height: image.size.1,
            hdr: image.look.hdr,
            peak_nits: image.look.max * image.look.scale(&self.display) * SCRGB_WHITE_NITS,
        };
        let line = super::info_line(
            &self.files[self.index],
            (self.index, self.files.len()),
            Some(&shown),
            &self.display,
            roll_off,
            camera.scale(image.size, screen),
        );
        let line = format!("{line}  ·  decoded in {:.2} s", image.took.as_secs_f32());
        (line, hint)
    }
}
