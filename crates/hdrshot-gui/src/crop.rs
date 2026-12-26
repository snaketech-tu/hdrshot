//! Cropping an image: a view over the window that shows the picture,
//! tone-mapped to SDR, with a frame to drag around the part to keep. Saving
//! converts that part with the current output settings, so it stays HDR,
//! into a new file named with `_crop`.

use std::sync::mpsc::{Receiver, TryRecvError, channel};

use egui::{Pos2, Rect};
use hdrshot_platform::crop_frame::{self, Area, Drag, Grip, Shape as Aspect};
use hdrshot_platform::view::{self, ViewOptions};

use super::{
    App, AppEvent, Color32, ConvertOptions, Outputs, PathBuf, Sense, Vec2, previews, theme,
};

/// Largest picture shown, in pixels.
const MAX_SIZE: (u32, u32) = (3840, 2160);
/// Room above the picture for the name and the buttons, and below it for
/// the frame's size and the hint.
const TOP: f32 = 96.0;
const BOTTOM: f32 = 56.0;
const SIDE: f32 = 32.0;
/// How near, in points, the pointer must be to a corner or an edge of the
/// frame to drag it.
const GRAB: f32 = 12.0;
const LIGHT: Color32 = Color32::from_rgb(232, 234, 238);
const DIM: Color32 = Color32::from_rgb(150, 155, 165);

/// What Crop in the right-click menus does.
pub(crate) const CROP_HINT: &str =
    "Keep part of the image, saved as a new image that stays HDR (or SDR, for an SDR image)";

/// The HDR viewer opened to crop, while it is open: what it crops and how
/// the crop is saved.
pub(crate) struct HdrCrop {
    path: PathBuf,
    /// The image made from it; see [`Cropper::made`].
    made: Option<PathBuf>,
    options: ConvertOptions,
    closed: Receiver<Result<view::Viewed, String>>,
}

/// The open crop view.
pub(crate) struct Cropper {
    path: PathBuf,
    /// The image made from it, cropped instead if `path` is moved to the
    /// Recycle Bin while the view is open.
    made: Option<PathBuf>,
    /// The options it is saved with; `crop` is filled in on saving.
    options: ConvertOptions,
    loaded: Receiver<Result<Loaded, String>>,
    picture: Option<Picture>,
    error: Option<String>,
    aspect: Aspect,
    drag: Option<Drag>,
}

struct Loaded {
    image: egui::ColorImage,
    /// The size of the image itself, which the frame is measured in.
    size: Vec2,
}

struct Picture {
    texture: egui::TextureHandle,
    size: Vec2,
    /// The part to keep, in the image's pixels.
    frame: Area,
}

impl App {
    /// Opens the crop view on row `row`: on its original, or the image
    /// made from it if the original is gone.
    pub(crate) fn crop_row(&mut self, row: usize, ctx: &egui::Context) {
        let Some(entry) = self.files.get(row) else {
            return;
        };
        let made = match &entry.status {
            crate::Status::Done(outputs) => outputs.hdr.clone().or_else(|| outputs.sdr.clone()),
            crate::Status::Waiting | crate::Status::Converting | crate::Status::Failed(_) => None,
        };
        let path = match &made {
            Some(made) if entry.original_gone => made.clone(),
            _ => entry.path.clone(),
        };
        let screenshot = self.is_screenshot(&entry.path);
        let options = self.batch_options(crate::Existing::KeepBoth, screenshot);
        self.open_cropper(path, made, options, ctx);
    }

    /// Opens the crop view on `path`, to save its crop with `options`;
    /// `made` is the image made from it, if any.
    pub(crate) fn open_cropper(
        &mut self,
        path: PathBuf,
        made: Option<PathBuf>,
        options: ConvertOptions,
        ctx: &egui::Context,
    ) {
        if self.settings.save_folder_missing() {
            self.show_toast("Choose a folder to save into first".to_owned(), ctx);
            return;
        }
        // Saved at the size of the part kept, which the view shows, whatever
        // the session's Size.
        let options = ConvertOptions {
            max_height: None,
            ..options
        };
        if view::AVAILABLE {
            self.open_hdr_cropper(path, made, options, ctx);
        } else {
            self.open_sdr_cropper(path, made, options, ctx);
        }
    }

    /// Opens the crop view in the HDR viewer, in true HDR on an HDR
    /// display; the view in this window if it can't open.
    fn open_hdr_cropper(
        &mut self,
        path: PathBuf,
        made: Option<PathBuf>,
        options: ConvertOptions,
        ctx: &egui::Context,
    ) {
        if self.hdr_view.is_some() || self.hdr_crop.is_some() {
            self.show_toast("The HDR viewer is already open".to_owned(), ctx);
            return;
        }
        let view_options = ViewOptions {
            input: options.input,
            sdr: options.sdr,
            full_screen: self.settings.view_full_screen,
            crop: true,
        };
        let (send, closed) = channel();
        let repaint = ctx.clone();
        view::open(vec![path.clone()], 0, view_options, move |result| {
            let _ = send.send(result);
            repaint.request_repaint();
        });
        self.viewer = None;
        self.hdr_crop = Some(HdrCrop {
            path,
            made,
            options,
            closed,
        });
    }

    /// Once the HDR crop view closes, saves what was picked in it; if it
    /// couldn't open, opens the crop view in this window instead.
    pub(crate) fn receive_hdr_crop(&mut self, ctx: &egui::Context) {
        let Some(open) = &self.hdr_crop else {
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
        let Some(HdrCrop {
            path,
            made,
            options,
            ..
        }) = self.hdr_crop.take()
        else {
            return;
        };
        match result {
            Ok(viewed) => {
                self.settings.view_full_screen = viewed.full_screen;
                if let Some(cropped) = viewed.cropped {
                    // Saved, maybe with Enter, which may still be held.
                    self.enter = crate::files::EnterKey::held();
                    let size = (cropped.size.0 as f32, cropped.size.1 as f32);
                    self.save_in_background(path, made, cropped.frame, size, options, ctx);
                }
            }
            Err(e) => {
                self.show_toast(e, ctx);
                self.open_sdr_cropper(path, made, options, ctx);
            }
        }
    }

    /// Opens the crop view in this window: the picture tone-mapped to SDR.
    fn open_sdr_cropper(
        &mut self,
        path: PathBuf,
        made: Option<PathBuf>,
        options: ConvertOptions,
        ctx: &egui::Context,
    ) {
        let (sender, loaded) = channel();
        let screen = ctx.content_rect().size() * ctx.pixels_per_point();
        let size = (
            (screen.x as u32).clamp(1, MAX_SIZE.0),
            (screen.y as u32).clamp(1, MAX_SIZE.1),
        );
        let (file, input, sdr) = (path.clone(), options.input, options.sdr);
        let ctx_ = ctx.clone();
        // Decoded as saving the crop does (an SDR PNG or JPEG too), so the
        // frame is measured in the pixels that are cut.
        std::thread::spawn(move || {
            let loaded = hdrshot_core::input::read_to_show(&file, &input)
                .map(|image| {
                    let preview = hdrshot_core::preview_image(&image, size.0, size.1);
                    Loaded {
                        image: previews::sdr_image(&preview, &sdr),
                        size: Vec2::new(image.width as f32, image.height as f32),
                    }
                })
                .map_err(|e| e.to_string());
            let _ = sender.send(loaded);
            ctx_.request_repaint();
        });
        self.viewer = None;
        self.cropper = Some(Cropper {
            path,
            made,
            options,
            loaded,
            picture: None,
            error: None,
            aspect: Aspect::Free,
            drag: None,
        });
    }

    /// Escape closes the crop view, Enter saves the crop.
    pub(crate) fn cropper_shortcuts(&mut self, ctx: &egui::Context) {
        let pressed = |key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
        if pressed(egui::Key::Escape) {
            self.cropper = None;
        } else if pressed(egui::Key::Enter) {
            self.save_crop(ctx);
            if self.cropper.is_none() {
                self.enter = crate::files::EnterKey::held();
            }
        }
    }

    /// Saves the part in the frame in the background and closes the view;
    /// a toast says what was saved.
    fn save_crop(&mut self, ctx: &egui::Context) {
        let Some(cropper) = self.cropper.take() else {
            return;
        };
        let Some(picture) = &cropper.picture else {
            self.cropper = Some(cropper);
            return;
        };
        let (frame, size) = (picture.frame, (picture.size.x, picture.size.y));
        let (path, made, options) = (cropper.path, cropper.made, cropper.options);
        self.save_in_background(path, made, frame, size, options, ctx);
    }

    /// Saves the part `frame` of `path`, an image `size` big, as [`save`]
    /// does, in the background; a toast says what was saved.
    fn save_in_background(
        &mut self,
        path: PathBuf,
        made: Option<PathBuf>,
        frame: Area,
        size: (f32, f32),
        options: ConvertOptions,
        ctx: &egui::Context,
    ) {
        self.show_toast("Saving the cropped image…".to_owned(), ctx);
        self.events.in_background(move || {
            AppEvent::Cropped(
                save(&path, made.as_deref(), frame, size, options).map_err(|e| e.to_string()),
            )
        });
    }

    /// Says what saving a crop made, or why it failed.
    pub(crate) fn cropped(&mut self, result: Result<Outputs, String>, ctx: &egui::Context) {
        let saved = result.is_ok();
        let message = match result {
            Ok(outputs) => {
                let names: Vec<String> = [outputs.hdr, outputs.sdr]
                    .into_iter()
                    .flatten()
                    .map(|p| {
                        p.file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned()
                    })
                    .collect();
                if names.is_empty() {
                    "Nothing was saved".to_owned()
                } else {
                    format!("Saved {}", names.join(" and "))
                }
            }
            Err(e) => format!("Couldn't save the crop: {e}"),
        };
        // A screenshot's crop shows in the Screenshots tab.
        if saved {
            self.rescan_gallery(ctx);
        }
        self.show_toast(message, ctx);
    }

    /// Covers the window with the crop view while it is open.
    pub(crate) fn cropper_ui(&mut self, ctx: &egui::Context) {
        let Some(cropper) = &mut self.cropper else {
            return;
        };
        cropper.receive(ctx);
        let screen = ctx.content_rect();
        let mut close = false;
        let mut save = false;
        egui::Area::new(egui::Id::unique("cropper"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                ui.allocate_rect(screen, Sense::click());
                ui.painter()
                    .rect_filled(screen, 0.0, Color32::from_rgb(12, 13, 16));
                (close, save) = cropper.header_ui(ui, screen);
                let area = Rect::from_min_max(
                    screen.min + Vec2::new(SIDE, TOP),
                    screen.max - Vec2::new(SIDE, BOTTOM),
                );
                cropper.picture_ui(ui, area);
                cropper.footer_ui(ui, screen);
            });
        if close {
            self.cropper = None;
        } else if save {
            self.save_crop(ctx);
        }
    }
}

impl Cropper {
    fn receive(&mut self, ctx: &egui::Context) {
        if let Ok(loaded) = self.loaded.try_recv() {
            match loaded {
                Ok(Loaded { image, size }) => {
                    let texture = ctx.load_texture("crop", image, egui::TextureOptions::LINEAR);
                    // A shape may have been picked while it loaded.
                    let frame = crop_frame::first_frame((size.x, size.y), self.aspect);
                    self.picture = Some(Picture {
                        texture,
                        size,
                        frame,
                    });
                }
                Err(e) => self.error = Some(e),
            }
        }
    }

    /// The name, the shapes to pick from, Save and close; whether close
    /// and Save were clicked.
    fn header_ui(&mut self, ui: &mut egui::Ui, screen: Rect) -> (bool, bool) {
        let name = self.path.file_name().unwrap_or_default().to_string_lossy();
        ui.painter().text(
            egui::pos2(screen.left() + 18.0, screen.top() + 26.0),
            egui::Align2::LEFT_CENTER,
            format!("Crop {name}"),
            theme::semibold(15.0),
            LIGHT,
        );
        let close_rect = Rect::from_center_size(
            egui::pos2(screen.right() - 30.0, screen.top() + 26.0),
            Vec2::splat(30.0),
        );
        let close = round_button(ui, close_rect, "Close (Esc)", |painter, rect| {
            crate::icons::cross(painter, rect, Color32::WHITE);
        });
        let save_rect = Rect::from_min_size(
            egui::pos2(close_rect.left() - 12.0 - 74.0, close_rect.top()),
            Vec2::new(74.0, 30.0),
        );
        let ready = self.picture.is_some();
        let save = ui
            .put(
                save_rect,
                theme::primary(ui, theme::primary_button("Save")).min_size(save_rect.size()),
            )
            .on_hover_text("Save the part in the frame as a new image (Enter)")
            .clicked()
            && ready;

        // The shapes, as pills in a row.
        let mut x = screen.left() + 18.0;
        let y = screen.top() + 66.0;
        for aspect in Aspect::ALL {
            let font = egui::FontId::proportional(13.0);
            let width = ui
                .painter()
                .layout_no_wrap(aspect.label().to_owned(), font.clone(), LIGHT)
                .size()
                .x
                + 24.0;
            let rect = Rect::from_min_size(egui::pos2(x, y - 13.0), Vec2::new(width, 26.0));
            let response = ui
                .allocate_rect(rect, Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let chosen = self.aspect == aspect;
            let fill = match (chosen, response.hovered()) {
                (true, _) => Color32::from_white_alpha(70),
                (false, true) => Color32::from_white_alpha(36),
                (false, false) => Color32::from_white_alpha(14),
            };
            ui.painter().rect_filled(rect, 13.0, fill);
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                aspect.label(),
                font,
                LIGHT,
            );
            if response.clicked() {
                self.set_aspect(aspect);
            }
            x = rect.right() + 6.0;
        }
        (close, save)
    }

    /// Picks the shape the frame keeps, and fits the frame to it: the
    /// largest frame of that shape inside the current one.
    fn set_aspect(&mut self, aspect: Aspect) {
        self.aspect = aspect;
        if let Some(picture) = &mut self.picture
            && let Some(ratio) = aspect.ratio((picture.size.x, picture.size.y))
        {
            picture.frame = crop_frame::fit_ratio(picture.frame, ratio);
        }
    }

    /// The picture with the frame over it, which the pointer drags.
    fn picture_ui(&mut self, ui: &mut egui::Ui, area: Rect) {
        if let Some(error) = &self.error {
            ui.painter().text(
                area.center(),
                egui::Align2::CENTER_CENTER,
                format!("Can't crop this image: {error}"),
                egui::FontId::proportional(14.0),
                LIGHT,
            );
            return;
        }
        let Some(picture) = &mut self.picture else {
            ui.put(
                Rect::from_center_size(area.center(), Vec2::splat(22.0)),
                egui::Spinner::new().size(20.0).color(LIGHT),
            );
            return;
        };
        let scale = (area.width() / picture.size.x).min(area.height() / picture.size.y);
        let shown = Rect::from_center_size(area.center(), picture.size * scale);
        let on_screen = |a: Area| {
            Rect::from_min_max(
                shown.min + Vec2::new(a.left, a.top) * scale,
                shown.min + Vec2::new(a.right, a.bottom) * scale,
            )
        };
        let to_image = |p: Pos2| {
            let p = (p - shown.min) / scale;
            (p.x, p.y)
        };
        let size = (picture.size.x, picture.size.y);

        // Drags anywhere over the picture, and a bit around it, so the
        // frame can be pulled right up to the edges.
        let response = ui.allocate_rect(shown.expand(GRAB), Sense::drag());
        let frame_on_screen = to_area(on_screen(picture.frame));
        let ratio = self.aspect.ratio(size);
        let pointed = response
            .hover_pos()
            .map(|p| crop_frame::grip_at(frame_on_screen, (p.x, p.y), ratio.is_some(), GRAB));
        if let Some(grip) = self.drag.map(|d| d.grip).or(pointed) {
            response.on_hover_cursor(cursor(grip));
        }
        let pointer = ui.input(|i| i.pointer.interact_pos());
        if ui.input(|i| i.pointer.primary_pressed())
            && let (Some(grip), Some(from)) = (pointed, pointer)
        {
            self.drag = Some(Drag {
                grip,
                frame: picture.frame,
                from: to_image(from),
                moved: false,
            });
        }
        if let Some(drag) = &mut self.drag {
            if ui.input(|i| i.pointer.primary_down()) {
                // A click outside the frame, without a drag, keeps it.
                if let Some(to) = pointer
                    && let Some(frame) = drag.to(to_image(to), Area::sized(size), ratio, scale)
                {
                    picture.frame = frame;
                }
            } else {
                self.drag = None;
            }
        }

        egui::Image::new((picture.texture.id(), shown.size())).paint_at(ui, shown);
        paint_frame(ui.painter(), shown, on_screen(picture.frame));
    }

    /// The frame's size in pixels and what saving makes.
    fn footer_ui(&self, ui: &egui::Ui, screen: Rect) {
        let size = match &self.picture {
            Some(picture) => {
                let crop = crop_frame::pixels(picture.frame);
                format!("{} × {} pixels", crop.width, crop.height)
            }
            None => "Reading the image…".to_owned(),
        };
        let x = screen.center().x;
        let painter = ui.painter();
        painter.text(
            egui::pos2(x, screen.bottom() - BOTTOM + 14.0),
            egui::Align2::CENTER_CENTER,
            size,
            theme::semibold(13.0),
            LIGHT,
        );
        painter.text(
            egui::pos2(x, screen.bottom() - 16.0),
            egui::Align2::CENTER_CENTER,
            "Saved as a new image named with _crop, as bright as the original",
            egui::FontId::proportional(12.0),
            DIM,
        );
    }
}

/// The frame over the picture `shown`, both on screen: the parts cut
/// away dimmed, thirds and corner handles.
fn paint_frame(painter: &egui::Painter, shown: Rect, frame: Rect) {
    // The parts cut away, dimmed.
    let shade = Color32::from_black_alpha(150);
    for part in [
        Rect::from_min_max(shown.min, egui::pos2(shown.max.x, frame.min.y)),
        Rect::from_min_max(egui::pos2(shown.min.x, frame.max.y), shown.max),
        Rect::from_min_max(
            egui::pos2(shown.min.x, frame.min.y),
            egui::pos2(frame.min.x, frame.max.y),
        ),
        Rect::from_min_max(
            egui::pos2(frame.max.x, frame.min.y),
            egui::pos2(shown.max.x, frame.max.y),
        ),
    ] {
        if part.is_positive() {
            painter.rect_filled(part, 0.0, shade);
        }
    }
    // Thirds, to help place the subject.
    let thirds = egui::Stroke::new(1.0, Color32::from_white_alpha(60));
    for k in [1.0 / 3.0, 2.0 / 3.0] {
        let x = frame.min.x + frame.width() * k;
        let y = frame.min.y + frame.height() * k;
        painter.line_segment(
            [egui::pos2(x, frame.min.y), egui::pos2(x, frame.max.y)],
            thirds,
        );
        painter.line_segment(
            [egui::pos2(frame.min.x, y), egui::pos2(frame.max.x, y)],
            thirds,
        );
    }
    painter.rect_stroke(
        frame,
        0.0,
        egui::Stroke::new(1.5, Color32::WHITE),
        egui::StrokeKind::Middle,
    );
    // Corner handles.
    let arm = 14.0_f32.min(frame.width() / 2.0).min(frame.height() / 2.0);
    let handle = egui::Stroke::new(4.0, Color32::WHITE);
    for (corner, dx, dy) in [
        (frame.left_top(), 1.0, 1.0),
        (frame.right_top(), -1.0, 1.0),
        (frame.left_bottom(), 1.0, -1.0),
        (frame.right_bottom(), -1.0, -1.0),
    ] {
        painter.line_segment([corner, corner + Vec2::new(dx * arm, 0.0)], handle);
        painter.line_segment([corner, corner + Vec2::new(0.0, dy * arm)], handle);
    }
}

/// Saves the part `frame` of `path`, an image `size` big, with `options`.
/// A JPEG XR moved to the Recycle Bin after converting while the view was
/// open is cropped from `made`, the image made from it, instead, the frame
/// scaled to its size.
fn save(
    path: &std::path::Path,
    made: Option<&std::path::Path>,
    frame: Area,
    size: (f32, f32),
    options: ConvertOptions,
) -> hdrshot_core::Result<Outputs> {
    // One at a time: two crops of one image saved together would both
    // pick the same free name, and the second would replace the first.
    static SAVING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = SAVING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let source = if path.exists() {
        path.to_path_buf()
    } else {
        made.filter(|made| made.exists())
            .map(std::path::Path::to_path_buf)
            .ok_or_else(|| std::io::Error::other(format!("{} is gone", path.display())))?
    };
    let (width, height) = hdrshot_core::input::dimensions(&source)?;
    // The same picture, maybe smaller: not another image.
    let ratio = |w: f32, h: f32| w / h;
    if (ratio(width as f32, height as f32) / ratio(size.0, size.1) - 1.0).abs() > 0.01 {
        return Err(std::io::Error::other(format!(
            "{} is gone, and the image made from it has another shape",
            path.display()
        ))
        .into());
    }
    let options = ConvertOptions {
        crop: Some(crop_frame::scaled_crop(frame, size, (width, height))),
        ..options
    };
    hdrshot_core::convert_file(&source, &options)
}

/// A round button on the dark view, drawn by `paint`; whether it was
/// clicked.
fn round_button(
    ui: &mut egui::Ui,
    rect: Rect,
    hint: &str,
    paint: impl FnOnce(&egui::Painter, Rect),
) -> bool {
    let response = ui
        .allocate_rect(rect, Sense::click())
        .on_hover_text(hint)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let fill = if response.hovered() {
        Color32::from_white_alpha(40)
    } else {
        Color32::from_white_alpha(16)
    };
    ui.painter()
        .circle_filled(rect.center(), rect.width() / 2.0, fill);
    paint(ui.painter(), rect.shrink(rect.width() * 0.3));
    response.clicked()
}

const fn cursor(grip: Grip) -> egui::CursorIcon {
    match grip {
        Grip::Move => egui::CursorIcon::Move,
        Grip::New => egui::CursorIcon::Crosshair,
        Grip::Corner { right, bottom } if right == bottom => egui::CursorIcon::ResizeNwSe,
        Grip::Corner { .. } => egui::CursorIcon::ResizeNeSw,
        Grip::Left | Grip::Right => egui::CursorIcon::ResizeHorizontal,
        Grip::Top | Grip::Bottom => egui::CursorIcon::ResizeVertical,
    }
}

/// An egui rectangle as the core's.
const fn to_area(rect: Rect) -> Area {
    Area {
        left: rect.min.x,
        top: rect.min.y,
        right: rect.max.x,
        bottom: rect.max.y,
    }
}
