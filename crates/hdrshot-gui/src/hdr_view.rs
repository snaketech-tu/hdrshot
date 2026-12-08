//! The HDR viewer: images full screen in true HDR on an HDR display (see
//! `hdrshot_core::view`). It runs on a thread of its own with its own
//! window, so this window keeps its CPU renderer; when it closes, the
//! image shown last is selected here, and shown in the large preview if
//! that was open.

use std::sync::mpsc::{Receiver, channel};

use hdrshot_core::view::{self, ViewOptions};

use super::{App, Existing, PathBuf};
use crate::viewer::Source;

/// The tooltip of View in HDR.
pub(crate) const VIEW_HDR_HINT: &str = "Full screen, in true HDR on an HDR display (F). \
     Left and Right step through the images, the wheel zooms, T fits highlights brighter \
     than the display to it, Esc closes.";

/// The HDR viewer while it is open: where its images came from and what
/// it says when it closes.
pub(crate) struct HdrView {
    source: Source,
    preview_open: bool,
    closed: Receiver<Result<usize, String>>,
}

impl App {
    /// Opens the HDR viewer on the image at `index` of `source`'s images.
    pub(crate) fn open_hdr_viewer(&mut self, source: Source, index: usize, ctx: &egui::Context) {
        if self.hdr_view.is_some() {
            return;
        }
        let files = match source {
            Source::Files => self
                .files
                .iter()
                .map(|e| self.file_to_show(&e.path))
                .collect(),
            Source::Gallery => self.gallery.images(),
        };
        let options = self.convert_options(Existing::Skip);
        let options = ViewOptions {
            input: options.input,
            sdr: options.sdr,
        };
        let (send, closed) = channel();
        let ctx = ctx.clone();
        let started = std::thread::Builder::new()
            .name("hdr viewer".to_owned())
            .spawn(move || {
                let _ = send.send(view::show(files, index, &options));
                ctx.request_repaint();
            });
        if started.is_ok() {
            self.hdr_view = Some(HdrView {
                source,
                preview_open: self.viewer.is_some(),
                closed,
            });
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
        let Ok(result) = open.closed.try_recv() else {
            return;
        };
        let (source, preview_open) = (open.source, open.preview_open);
        self.hdr_view = None;
        match result {
            Ok(index) => match source {
                Source::Files => {
                    self.selection.set(index);
                    if preview_open {
                        self.open_viewer(index, ctx);
                    }
                }
                Source::Gallery => {
                    if preview_open {
                        self.open_gallery_viewer(index, ctx);
                    }
                }
            },
            Err(e) => self.show_toast(e, ctx),
        }
    }
}
