//! The large preview: one image as big as the window, tone-mapped to SDR.
//! Clicking a thumbnail or pressing Space opens it, in the file list or the
//! Screenshots view. It is decoded when asked and freed when closed, so the
//! list keeps only its small previews.

use std::sync::mpsc::{Receiver, Sender, channel};

use super::{
    App, Color32, Existing, InputOptions, Path, PathBuf, SdrOptions, Sense, Status, Thumb, Vec2,
    icons, previews, theme,
};

/// Largest preview made, in pixels.
const MAX_SIZE: (u32, u32) = (3840, 2160);

/// Room around the picture for the name above it and the hint below.
const TOP: f32 = 52.0;
const BOTTOM: f32 = 40.0;
/// Room on each side for the previous and next buttons.
const SIDE: f32 = 52.0;
/// Text over the dark backdrop.
const LIGHT: Color32 = Color32::from_rgb(232, 234, 238);
/// Dimmer text over the dark backdrop.
const DIM: Color32 = Color32::from_rgb(150, 155, 165);

/// The images the large preview steps through.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Source {
    Files,
    /// The screenshots the Screenshots view shows.
    Gallery,
}

pub(crate) struct Viewer {
    source: Source,
    path: PathBuf,
    /// The row's small preview, enlarged, until the large one is ready.
    placeholder: Option<egui::TextureHandle>,
    image: Option<egui::TextureHandle>,
    error: Option<String>,
    /// The file whose details show below the picture: the HDR file made
    /// from it once converted, else the image itself.
    inspected: PathBuf,
    /// What that file is, e.g. "HDR · PNG · PQ (BT.2100), 10-bit · peak
    /// 913 nits", once read.
    info: Option<Result<hdrshot_core::inspect::FileInfo, String>>,
    loader: Loader,
}

/// What the loader makes: an image at most this size, with these options.
struct Request {
    path: PathBuf,
    inspect: PathBuf,
    size: (u32, u32),
    input: InputOptions,
    sdr: SdrOptions,
}

enum Loaded {
    Image(PathBuf, Result<egui::ColorImage, String>),
    Info(PathBuf, Result<hdrshot_core::inspect::FileInfo, String>),
}

/// Makes the large previews on one thread, one at a time. Requests made
/// meanwhile, e.g. by holding an arrow key, are skipped but the last.
/// The thread ends when the preview closes.
struct Loader {
    requests: Sender<Request>,
    loaded: Receiver<Loaded>,
}

impl Loader {
    fn new(ctx: &egui::Context) -> Self {
        let (requests, waiting) = channel::<Request>();
        let (sender, loaded) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut next: Option<Request> = None;
            loop {
                let mut request = match next.take() {
                    Some(request) => request,
                    None => match waiting.recv() {
                        Ok(request) => request,
                        Err(_) => break,
                    },
                };
                while let Ok(newer) = waiting.try_recv() {
                    request = newer;
                }
                let Request {
                    path,
                    inspect,
                    size,
                    input,
                    sdr,
                } = request;
                let image = hdrshot_core::preview(&path, &input, size.0, size.1)
                    .map(|preview| previews::sdr_image(&preview, &sdr))
                    .map_err(|e| e.to_string());
                if sender.send(Loaded::Image(path, image)).is_err() {
                    break;
                }
                ctx.request_repaint();
                // After the picture, which matters more; skipped when
                // another image was asked for meanwhile.
                if let Ok(newer) = waiting.try_recv() {
                    next = Some(newer);
                    continue;
                }
                let info = hdrshot_core::inspect::inspect(&inspect).map_err(|e| e.to_string());
                if sender.send(Loaded::Info(inspect, info)).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Self { requests, loaded }
    }
}

impl App {
    /// Shows the large preview of row `row`, with the current settings.
    pub(crate) fn open_viewer(&mut self, row: usize, ctx: &egui::Context) {
        let Some(entry) = self.files.get(row) else {
            return;
        };
        let placeholder = match &entry.thumb {
            Thumb::Ready { preview, .. } => Some(previews::texture(
                ctx,
                "viewer placeholder",
                &preview.restore(),
                &self.convert_options(Existing::Skip).sdr,
            )),
            Thumb::Loading | Thumb::Failed => None,
        };
        let path = entry.path.clone();
        self.show_viewer(Source::Files, path, placeholder, ctx);
        self.selection.set(row);
    }

    /// Shows the large preview of `path`, one of `source`'s images, with
    /// the current settings and `placeholder` enlarged until it is ready.
    pub(crate) fn show_viewer(
        &mut self,
        source: Source,
        path: PathBuf,
        placeholder: Option<egui::TextureHandle>,
        ctx: &egui::Context,
    ) {
        let options = self.convert_options(Existing::Skip);
        let screen = ctx.content_rect().size() * ctx.pixels_per_point();
        let size = (
            (screen.x as u32).clamp(1, MAX_SIZE.0),
            (screen.y as u32).clamp(1, MAX_SIZE.1),
        );
        let loader = match self.viewer.take() {
            Some(viewer) => viewer.loader,
            None => Loader::new(ctx),
        };
        let inspected = self.saved_file(&path, source);
        // Fails only if the thread panicked; the spinner then stays.
        let _ = loader.requests.send(Request {
            path: path.clone(),
            inspect: inspected.clone(),
            size,
            input: options.input,
            sdr: options.sdr,
        });
        self.viewer = Some(Viewer {
            source,
            path,
            placeholder,
            image: None,
            error: None,
            inspected,
            info: None,
            loader,
        });
    }

    /// The file made from `path` whose details the preview shows: its HDR
    /// file once converted (else its SDR one), or `path` itself.
    fn saved_file(&self, path: &Path, source: Source) -> PathBuf {
        let made = match source {
            Source::Files => {
                self.files
                    .iter()
                    .find(|e| e.path == path)
                    .and_then(|e| match &e.status {
                        Status::Done(outputs) => {
                            outputs.hdr.clone().or_else(|| outputs.sdr.clone())
                        }
                        Status::Waiting | Status::Converting | Status::Failed(_) => None,
                    })
            }
            Source::Gallery => {
                let outputs =
                    hdrshot_core::output_paths(path, &self.batch_options(Existing::Skip, true));
                [outputs.hdr, outputs.sdr]
                    .into_iter()
                    .flatten()
                    .find(|p| p.exists())
            }
        };
        made.unwrap_or_else(|| path.to_path_buf())
    }

    /// Where the image shown is in its list, if it is still there, and
    /// how many images the list has.
    fn viewer_place(&self) -> (Option<usize>, usize) {
        let Some(viewer) = &self.viewer else {
            return (None, 0);
        };
        match viewer.source {
            Source::Files => (
                self.files.iter().position(|e| e.path == viewer.path),
                self.files.len(),
            ),
            Source::Gallery => (self.gallery.position(&viewer.path), self.gallery.len()),
        }
    }

    /// Shows the previous (`step` -1) or next (1) image.
    fn viewer_step(&mut self, step: isize, ctx: &egui::Context) {
        let (Some(row), count) = self.viewer_place() else {
            return;
        };
        let Some(next) = row.checked_add_signed(step).filter(|&n| n < count) else {
            return;
        };
        match self.viewer.as_ref().map(|v| v.source) {
            Some(Source::Files) => self.open_viewer(next, ctx),
            Some(Source::Gallery) => self.open_gallery_viewer(next, ctx),
            None => {}
        }
    }

    /// Escape or Space closes the preview; Left and Right show the
    /// previous and next image; F shows it full screen in HDR.
    pub(crate) fn viewer_shortcuts(&mut self, ctx: &egui::Context) {
        let pressed = |key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
        if pressed(egui::Key::Escape) || pressed(egui::Key::Space) {
            self.viewer = None;
        } else if hdrshot_platform::view::AVAILABLE && pressed(egui::Key::F) {
            self.view_shown_in_hdr(ctx);
        } else if pressed(egui::Key::ArrowLeft) || pressed(egui::Key::ArrowUp) {
            self.viewer_step(-1, ctx);
        } else if pressed(egui::Key::ArrowRight) || pressed(egui::Key::ArrowDown) {
            self.viewer_step(1, ctx);
        }
    }

    /// Opens the HDR viewer on the image the large preview shows.
    fn view_shown_in_hdr(&mut self, ctx: &egui::Context) {
        let (Some(row), _) = self.viewer_place() else {
            return;
        };
        if let Some(source) = self.viewer.as_ref().map(|v| v.source) {
            self.open_hdr_viewer(source, row, ctx);
        }
    }

    /// Covers the window with the large preview while it is open.
    pub(crate) fn viewer_ui(&mut self, ctx: &egui::Context) {
        let (row, count) = self.viewer_place();
        let Some(viewer) = &mut self.viewer else {
            return;
        };
        viewer.receive(ctx);
        let screen = ctx.content_rect();
        let mut close = false;
        let mut step = 0;
        let mut hdr = false;
        egui::Area::new(egui::Id::unique("viewer"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                // Dark in both themes, as photo viewers are.
                let backdrop = ui.allocate_rect(screen, Sense::click());
                close |= backdrop.clicked();
                ui.painter()
                    .rect_filled(screen, 0.0, Color32::from_rgb(12, 13, 16));

                close |= viewer.header_ui(ui, screen, row, count);
                hdr =
                    hdrshot_platform::view::AVAILABLE && row.is_some() && hdr_button_ui(ui, screen);

                let area = egui::Rect::from_min_max(
                    screen.min + Vec2::new(SIDE, TOP),
                    screen.max - Vec2::new(SIDE, BOTTOM),
                );
                viewer.picture_ui(ui, area);

                step = arrows_ui(ui, screen, area, row, count);
                viewer.info_ui(ui, screen);
            });
        if close {
            self.viewer = None;
        } else if hdr {
            self.view_shown_in_hdr(ctx);
        } else if step != 0 {
            self.viewer_step(step, ctx);
        }
    }
}

impl Viewer {
    /// Takes in what the loader has read: images of rows shown before are
    /// dropped.
    fn receive(&mut self, ctx: &egui::Context) {
        while let Ok(loaded) = self.loader.loaded.try_recv() {
            match loaded {
                Loaded::Image(path, _) if path != self.path => {}
                Loaded::Image(_, Ok(image)) => {
                    self.image =
                        Some(ctx.load_texture("viewer", image, egui::TextureOptions::LINEAR));
                    self.placeholder = None;
                }
                Loaded::Image(_, Err(e)) => self.error = Some(e),
                Loaded::Info(path, info) if path == self.inspected => self.info = Some(info),
                Loaded::Info(..) => {}
            }
        }
    }

    /// The file name, its place in the list and the close button; whether
    /// that was clicked.
    fn header_ui(
        &self,
        ui: &mut egui::Ui,
        screen: egui::Rect,
        row: Option<usize>,
        count: usize,
    ) -> bool {
        let painter = ui.painter();
        let name = self
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let name_pos = egui::pos2(screen.left() + 18.0, screen.top() + TOP / 2.0);
        let name_rect = painter.text(
            name_pos,
            egui::Align2::LEFT_CENTER,
            &name,
            theme::semibold(15.0),
            LIGHT,
        );
        if let Some(row) = row
            && count > 1
        {
            painter.text(
                name_rect.right_center() + Vec2::new(10.0, 0.0),
                egui::Align2::LEFT_CENTER,
                format!("{} of {count}", row + 1),
                egui::FontId::proportional(13.0),
                DIM,
            );
        }
        let close_rect = egui::Rect::from_center_size(
            egui::pos2(screen.right() - 30.0, screen.top() + TOP / 2.0),
            Vec2::splat(30.0),
        );
        overlay_button(ui, close_rect, icons::cross, "Close (Esc)").clicked()
    }

    /// The image, or while it loads its thumbnail and a spinner.
    fn picture_ui(&self, ui: &mut egui::Ui, area: egui::Rect) {
        let shown = self.image.as_ref().or(self.placeholder.as_ref());
        if let Some(texture) = shown {
            let [w, h] = texture.resolution();
            let size = Vec2::new(w as f32, h as f32);
            // The large image at most at its own size in pixels,
            // the small one enlarged to fill.
            let mut scale = (area.width() / size.x).min(area.height() / size.y);
            if self.image.is_some() {
                scale = scale.min(1.0 / ui.ctx().pixels_per_point());
            }
            let rect = egui::Rect::from_center_size(area.center(), size * scale);
            // Clicks on the picture don't close it.
            ui.allocate_rect(rect, Sense::click());
            egui::Image::new((texture.id(), rect.size()))
                .corner_radius(4.0)
                .paint_at(ui, rect);
        }
        if let Some(error) = &self.error {
            ui.painter().text(
                area.center(),
                egui::Align2::CENTER_CENTER,
                format!("Can't show this image: {error}"),
                egui::FontId::proportional(14.0),
                LIGHT,
            );
        } else if self.image.is_none() {
            let spinner = egui::Rect::from_center_size(
                egui::pos2(area.center().x, area.bottom() - 18.0),
                Vec2::splat(22.0),
            );
            ui.put(spinner, egui::Spinner::new().size(20.0).color(LIGHT));
        }
    }

    /// The line under the image, its warning on hover.
    fn info_ui(&self, ui: &mut egui::Ui, screen: egui::Rect) {
        let (line, warning) = info_line(&self.inspected, self.info.as_ref());
        let bottom = egui::pos2(screen.center().x, screen.bottom() - BOTTOM / 2.0);
        let line_rect = ui.painter().text(
            bottom,
            egui::Align2::CENTER_CENTER,
            line,
            egui::FontId::proportional(12.5),
            DIM,
        );
        if let Some(warning) = warning {
            // Hovering the line shows why some viewers show SDR.
            ui.allocate_rect(line_rect, Sense::hover())
                .on_hover_text(warning);
        }
    }
}

/// The View in HDR button, left of the close button; whether it was
/// clicked.
fn hdr_button_ui(ui: &mut egui::Ui, screen: egui::Rect) -> bool {
    let font = theme::semibold(13.0);
    let label = "View in HDR";
    let text_width = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), LIGHT)
        .size()
        .x;
    let rect = egui::Rect::from_min_size(
        egui::pos2(
            screen.right() - 56.0 - text_width - 28.0,
            screen.top() + TOP / 2.0 - 15.0,
        ),
        Vec2::new(text_width + 28.0, 30.0),
    );
    let response = ui
        .allocate_rect(rect, Sense::click())
        .on_hover_text(crate::hdr_view::VIEW_HDR_HINT)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let fill = if response.hovered() {
        Color32::from_white_alpha(40)
    } else {
        Color32::from_white_alpha(16)
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 15.0, fill);
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        font,
        LIGHT,
    );
    response.clicked()
}

/// The previous and next buttons; the step clicked, or 0.
fn arrows_ui(
    ui: &mut egui::Ui,
    screen: egui::Rect,
    area: egui::Rect,
    row: Option<usize>,
    count: usize,
) -> isize {
    if let Some(row) = row {
        let middle = area.center().y;
        let previous = egui::Rect::from_center_size(
            egui::pos2(screen.left() + SIDE / 2.0, middle),
            Vec2::splat(36.0),
        );
        let next = egui::Rect::from_center_size(
            egui::pos2(screen.right() - SIDE / 2.0, middle),
            Vec2::splat(36.0),
        );
        if row > 0 && overlay_button(ui, previous, icons::back, "Previous image (Left)").clicked() {
            return -1;
        }
        if row + 1 < count
            && overlay_button(ui, next, icons::forward, "Next image (Right)").clicked()
        {
            return 1;
        }
    }
    0
}

/// The line under the large preview: that it is an SDR preview, and what
/// the file made is, such as "SDR preview · shot_hdr.png: HDR · PNG · PQ
/// (BT.2100), 10-bit · peak 913 nits", so users can tell whether a viewer
/// or the file is why they see no HDR. Also any warning, for its tooltip.
fn info_line(
    inspected: &Path,
    info: Option<&Result<hdrshot_core::inspect::FileInfo, String>>,
) -> (String, Option<String>) {
    let name = inspected.file_name().unwrap_or_default().to_string_lossy();
    match info {
        None => (format!("SDR preview · reading {name}…"), None),
        Some(Err(_)) => (
            "SDR preview; the HDR image keeps the full brightness.".to_owned(),
            None,
        ),
        Some(Ok(info)) => {
            let warning = (!info.warnings.is_empty()).then(|| info.warnings.join("\n\n"));
            let mut line = format!("SDR preview · {name}: {}", info.summary());
            if warning.is_some() {
                line.push_str(" · shown in SDR by some viewers (hover)");
            }
            (line, warning)
        }
    }
}

/// A round button on the dark preview, with a drawn icon.
fn overlay_button(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    icon: icons::Icon,
    hint: &str,
) -> egui::Response {
    let response = ui
        .allocate_rect(rect, Sense::click())
        .on_hover_text(hint)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let fill = if response.hovered() {
        Color32::from_white_alpha(40)
    } else {
        Color32::from_white_alpha(16)
    };
    let painter = ui.painter();
    painter.circle_filled(rect.center(), rect.width() / 2.0, fill);
    icon(painter, rect.shrink(rect.width() * 0.3), Color32::WHITE);
    response
}
