//! The HDR viewer: images in true HDR on an HDR display, in a window or
//! full screen (see `hdrshot_core::view`). On Windows, opening an image
//! opens it; elsewhere, and if it can't open, the large SDR preview shows
//! instead. It runs on a thread of its own with its own window, so this
//! window keeps its CPU renderer; when it closes, the image shown last is
//! selected here.

use std::sync::mpsc::{Receiver, TryRecvError, channel};

use hdrshot_core::view::{self, ViewOptions};

use super::{App, Existing, PathBuf};
use crate::viewer::Source;

/// The tooltip of View in HDR.
pub(crate) const VIEW_HDR_HINT: &str = "In true HDR on an HDR display (F). Left and Right \
     step through the images, the wheel zooms, F or a double-click switches full screen, T \
     fits highlights brighter than the display to it, Esc closes.";

/// Gets the HDR viewer ready on a thread of its own: it opens faster with
/// the graphics driver loaded and its shaders compiled. Not for a start in
/// the tray (`hidden`), where it would only take memory until an image is
/// opened.
pub(crate) fn warm_up(hidden: bool) {
    if view::AVAILABLE && !hidden {
        let _ = std::thread::Builder::new()
            .name("viewer warm-up".to_owned())
            .spawn(view::warm_up);
    }
}

/// The HDR viewer while it is open: where its images came from and what
/// it says when it closes.
pub(crate) struct HdrView {
    source: Source,
    preview_open: bool,
    /// Each image's row or screenshot, by its path in the list, as the
    /// list may change while the viewer is open.
    keys: Vec<PathBuf>,
    index: usize,
    closed: Receiver<Result<view::Viewed, String>>,
}

impl App {
    /// Shows the image at `index` of `source`'s images: in the HDR viewer
    /// where there is one, else in the large preview.
    pub(crate) fn open_image(&mut self, source: Source, index: usize, ctx: &egui::Context) {
        if view::AVAILABLE {
            self.open_hdr_viewer(source, index, ctx);
        } else {
            self.open_preview(source, index, ctx);
        }
    }

    fn open_preview(&mut self, source: Source, index: usize, ctx: &egui::Context) {
        match source {
            Source::Files => self.open_viewer(index, ctx),
            Source::Gallery => self.open_gallery_viewer(index, ctx),
        }
    }

    /// Opens the HDR viewer on the image at `index` of `source`'s images.
    pub(crate) fn open_hdr_viewer(&mut self, source: Source, index: usize, ctx: &egui::Context) {
        if self.hdr_view.is_some() {
            self.show_toast("The HDR viewer is already open".to_owned(), ctx);
            return;
        }
        let (keys, files): (Vec<PathBuf>, Vec<PathBuf>) = match source {
            Source::Files => self
                .files
                .iter()
                .map(|e| (e.path.clone(), self.file_to_show(&e.path)))
                .unzip(),
            Source::Gallery => {
                let images = self.gallery.images();
                (images.clone(), images)
            }
        };
        let options = self.convert_options(Existing::Skip);
        let options = ViewOptions {
            input: options.input,
            sdr: options.sdr,
            full_screen: self.settings.view_full_screen,
        };
        let (send, closed) = channel();
        let repaint = ctx.clone();
        let started = std::thread::Builder::new()
            .name("hdr viewer".to_owned())
            .spawn(move || {
                let _ = send.send(view::show(files, index, &options));
                repaint.request_repaint();
            });
        match started {
            Ok(_) => {
                self.hdr_view = Some(HdrView {
                    source,
                    preview_open: self.viewer.is_some(),
                    keys,
                    index,
                    closed,
                });
            }
            Err(e) => {
                self.open_preview(source, index, ctx);
                self.show_toast(format!("Couldn't open the HDR viewer: {e}"), ctx);
            }
        }
    }

    /// The file the HDR viewer shows for a row: the image added, or the
    /// HDR image made from it once that is gone (moved to the Recycle Bin).
    fn file_to_show(&self, path: &std::path::Path) -> PathBuf {
        if path.exists() {
            return path.to_path_buf();
        }
        let made = self
            .files
            .iter()
            .find(|e| e.path == path)
            .and_then(|e| match &e.status {
                super::Status::Done(outputs) => outputs.hdr.clone(),
                super::Status::Waiting | super::Status::Converting | super::Status::Failed(_) => {
                    None
                }
            });
        made.unwrap_or_else(|| path.to_path_buf())
    }

    /// Once the HDR viewer closes, selects the image it showed last.
    pub(crate) fn receive_hdr_view(&mut self, ctx: &egui::Context) {
        let Some(open) = &self.hdr_view else {
            return;
        };
        let result = match open.closed.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            // Its thread ended without a word: it panicked.
            Err(TryRecvError::Disconnected) => {
                Err("The HDR viewer stopped unexpectedly".to_owned())
            }
        };
        let Some(open) = self.hdr_view.take() else {
            return;
        };
        let last = result.as_ref().map_or(open.index, |viewed| viewed.index);
        // Where that image is now; the lists can change meanwhile.
        let place = open.keys.get(last).and_then(|key| match open.source {
            Source::Files => self.files.iter().position(|e| e.path == *key),
            Source::Gallery => self.gallery.position(key),
        });
        match result {
            Ok(viewed) => {
                self.settings.view_full_screen = viewed.full_screen;
                if let Some(place) = place {
                    if open.source == Source::Files {
                        self.selection.set(place);
                    }
                    if open.preview_open {
                        self.open_preview(open.source, place, ctx);
                    }
                }
            }
            // The SDR preview, with why there is no HDR one.
            Err(e) => {
                if let Some(place) = place {
                    self.open_preview(open.source, place, ctx);
                }
                self.show_toast(e, ctx);
            }
        }
    }
}
