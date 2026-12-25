//! Cropping an image: a view over the window that shows the picture,
//! tone-mapped to SDR, with a frame to drag around the part to keep. Saving
//! converts that part with the current output settings, so it stays HDR,
//! into a new file named with `_crop`.

use std::sync::mpsc::{Receiver, channel};

use egui::{Pos2, Rect};
use hdrshot_core::Crop;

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
    frame: Rect,
}

/// A drag of the frame that is under way.
#[derive(Clone, Copy)]
struct Drag {
    grip: Grip,
    /// The frame and the pointer, in the image's pixels, when it began.
    frame: Rect,
    from: Pos2,
    /// Whether the pointer has moved [`CLICK`] points from where it was
    /// pressed: until then a new frame doesn't replace the old one.
    moved: bool,
}

/// How far, in points, the pointer moves before a press outside the frame
/// draws a new one, so a click there keeps it.
const CLICK: f32 = 4.0;

/// The part of the frame being dragged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Grip {
    /// The whole frame, from inside it.
    Move,
    /// A new frame, drawn from outside the old one.
    New,
    /// A corner: whether it is the right one, and the bottom one.
    Corner {
        right: bool,
        bottom: bool,
    },
    Left,
    Right,
    Top,
    Bottom,
}

/// The shape the frame keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Aspect {
    Free,
    Original,
    Wide,
    Classic,
    Square,
}

impl Aspect {
    const ALL: [Self; 5] = [
        Self::Free,
        Self::Original,
        Self::Wide,
        Self::Classic,
        Self::Square,
    ];

    const fn label(self) -> &'static str {
        match self {
            Self::Free => "Free",
            Self::Original => "Original",
            Self::Wide => "16:9",
            Self::Classic => "4:3",
            Self::Square => "1:1",
        }
    }

    /// Width over height, for an image `size`; `None` for any shape.
    fn ratio(self, size: Vec2) -> Option<f32> {
        match self {
            Self::Free => None,
            Self::Original => Some(size.x / size.y),
            Self::Wide => Some(16.0 / 9.0),
            Self::Classic => Some(4.0 / 3.0),
            Self::Square => Some(1.0),
        }
    }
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
        let (sender, loaded) = channel();
        let screen = ctx.content_rect().size() * ctx.pixels_per_point();
        let size = (
            (screen.x as u32).clamp(1, MAX_SIZE.0),
            (screen.y as u32).clamp(1, MAX_SIZE.1),
        );
        // Saved at the size of the part kept, which the view shows, whatever
        // the session's Size.
        let options = ConvertOptions {
            max_height: None,
            ..options
        };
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
        let (frame, size) = (picture.frame, picture.size);
        let (path, made, options) = (cropper.path, cropper.made, cropper.options);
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
                    let whole = Rect::from_min_size(Pos2::ZERO, size);
                    // A shape may have been picked while it loaded.
                    let frame = self
                        .aspect
                        .ratio(size)
                        .map_or(whole, |ratio| fit_ratio(whole, ratio));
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
            && let Some(ratio) = aspect.ratio(picture.size)
        {
            picture.frame = fit_ratio(picture.frame, ratio);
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
        let to_screen = |p: Pos2| shown.min + p.to_vec2() * scale;
        let to_image = |p: Pos2| ((p - shown.min) / scale).to_pos2();

        // Drags anywhere over the picture, and a bit around it, so the
        // frame can be pulled right up to the edges.
        let response = ui.allocate_rect(shown.expand(GRAB), Sense::drag());
        let frame_on_screen =
            Rect::from_min_max(to_screen(picture.frame.min), to_screen(picture.frame.max));
        let fixed = self.aspect.ratio(picture.size).is_some();
        let pointed = response
            .hover_pos()
            .map(|p| grip_at(frame_on_screen, p, fixed));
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
            if let Some(to) = pointer {
                drag.moved |= (to_image(to) - drag.from).length() * scale >= CLICK;
            }
            let drag = *drag;
            // A click outside the frame, without a drag, keeps it.
            let waiting = drag.grip == Grip::New && !drag.moved;
            if ui.input(|i| i.pointer.primary_down()) {
                if let Some(to) = pointer.filter(|_| !waiting) {
                    let bounds = Rect::from_min_size(Pos2::ZERO, picture.size);
                    let ratio = self.aspect.ratio(picture.size);
                    picture.frame = dragged(drag, to_image(to), bounds, ratio);
                }
            } else {
                self.drag = None;
            }
        }

        egui::Image::new((picture.texture.id(), shown.size())).paint_at(ui, shown);
        let frame = Rect::from_min_max(to_screen(picture.frame.min), to_screen(picture.frame.max));
        paint_frame(ui.painter(), shown, frame);
    }

    /// The frame's size in pixels and what saving makes.
    fn footer_ui(&self, ui: &egui::Ui, screen: Rect) {
        let size = match &self.picture {
            Some(picture) => {
                let crop = pixels(picture.frame);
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
    frame: Rect,
    size: Vec2,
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
    if (ratio(width as f32, height as f32) / ratio(size.x, size.y) - 1.0).abs() > 0.01 {
        return Err(std::io::Error::other(format!(
            "{} is gone, and the image made from it has another shape",
            path.display()
        ))
        .into());
    }
    let scale = Vec2::new(width as f32 / size.x, height as f32 / size.y);
    let frame = Rect::from_min_max(
        (frame.min.to_vec2() * scale).to_pos2(),
        (frame.max.to_vec2() * scale).to_pos2(),
    );
    let crop = pixels(frame);
    let options = ConvertOptions {
        // Rounding at the right or bottom edge of a smaller image must not
        // start the crop past it.
        crop: Some(Crop {
            x: crop.x.min(width.saturating_sub(1)),
            y: crop.y.min(height.saturating_sub(1)),
            ..crop
        }),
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

/// The frame `frame`, in the image's pixels, as whole pixels to cut.
fn pixels(frame: Rect) -> Crop {
    let x = frame.min.x.round().max(0.0);
    let y = frame.min.y.round().max(0.0);
    Crop {
        x: x as u32,
        y: y as u32,
        width: ((frame.max.x.round() - x) as u32).max(1),
        height: ((frame.max.y.round() - y) as u32).max(1),
    }
}

/// The part of the frame `frame` (on screen) that a press at `p` grabs.
/// With a `fixed` shape only the corners resize it.
fn grip_at(frame: Rect, p: Pos2, fixed: bool) -> Grip {
    let near = |a: f32, b: f32| (a - b).abs() <= GRAB;
    let (left, right) = (near(p.x, frame.left()), near(p.x, frame.right()));
    let (top, bottom) = (near(p.y, frame.top()), near(p.y, frame.bottom()));
    let across = p.x >= frame.left() - GRAB && p.x <= frame.right() + GRAB;
    let along = p.y >= frame.top() - GRAB && p.y <= frame.bottom() + GRAB;
    match (left || right, top || bottom) {
        (true, true) => Grip::Corner {
            right: right && (!left || p.x > frame.center().x),
            bottom: bottom && (!top || p.y > frame.center().y),
        },
        _ if fixed && frame.contains(p) => Grip::Move,
        (true, false) if along && !fixed => {
            if left && !(right && p.x > frame.center().x) {
                Grip::Left
            } else {
                Grip::Right
            }
        }
        (false, true) if across && !fixed => {
            if top && !(bottom && p.y > frame.center().y) {
                Grip::Top
            } else {
                Grip::Bottom
            }
        }
        _ if frame.contains(p) => Grip::Move,
        _ => Grip::New,
    }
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

/// The frame after `drag` has moved the pointer to `to`, all in the
/// image's pixels, kept inside `bounds` and, with a `ratio`, to that
/// width over height.
fn dragged(drag: Drag, to: Pos2, bounds: Rect, ratio: Option<f32>) -> Rect {
    let start = drag.frame.intersect(bounds);
    // From the pointer as it is, so a press in the margin around the
    // picture doesn't make the frame jump; each result is clamped below.
    let delta = to - drag.from;
    // Within [low, high], or no move if the frame fills that way.
    let limit = |d: f32, low: f32, high: f32| if low <= high { d.clamp(low, high) } else { 0.0 };
    let (left, right) = (bounds.min.x, bounds.max.x);
    let (top, bottom) = (bounds.min.y, bounds.max.y);
    match drag.grip {
        Grip::Move => start.translate(Vec2::new(
            limit(delta.x, left - start.min.x, right - start.max.x),
            limit(delta.y, top - start.min.y, bottom - start.max.y),
        )),
        Grip::New => from_corner(bounds.clamp(drag.from), bounds.clamp(to), bounds, ratio),
        Grip::Corner { right, bottom } => {
            let anchor = egui::pos2(
                if right { start.min.x } else { start.max.x },
                if bottom { start.min.y } else { start.max.y },
            );
            let corner = egui::pos2(
                if right { start.max.x } else { start.min.x },
                if bottom { start.max.y } else { start.min.y },
            );
            from_corner(anchor, corner + delta, bounds, ratio)
        }
        Grip::Left => Rect {
            min: egui::pos2(
                (start.min.x + delta.x).clamp(left, (start.max.x - 1.0).max(left)),
                start.min.y,
            ),
            ..start
        },
        Grip::Right => Rect {
            max: egui::pos2(
                (start.max.x + delta.x).clamp((start.min.x + 1.0).min(right), right),
                start.max.y,
            ),
            ..start
        },
        Grip::Top => Rect {
            min: egui::pos2(
                start.min.x,
                (start.min.y + delta.y).clamp(top, (start.max.y - 1.0).max(top)),
            ),
            ..start
        },
        Grip::Bottom => Rect {
            max: egui::pos2(
                start.max.x,
                (start.max.y + delta.y).clamp((start.min.y + 1.0).min(bottom), bottom),
            ),
            ..start
        },
    }
}

/// The frame from the fixed corner `anchor` to the pointer at `to`, inside
/// `bounds`, at least a pixel in size; with a `ratio`, the largest frame of
/// that shape the pointer reaches.
fn from_corner(anchor: Pos2, to: Pos2, bounds: Rect, ratio: Option<f32>) -> Rect {
    // From an anchor on the right or bottom edge the frame can only grow
    // back into the picture, never a pixel past it.
    let right =
        (to.x >= anchor.x && bounds.max.x - anchor.x >= 1.0) || anchor.x - bounds.min.x < 1.0;
    let down =
        (to.y >= anchor.y && bounds.max.y - anchor.y >= 1.0) || anchor.y - bounds.min.y < 1.0;
    let room_x = if right {
        bounds.max.x - anchor.x
    } else {
        anchor.x - bounds.min.x
    };
    let room_y = if down {
        bounds.max.y - anchor.y
    } else {
        anchor.y - bounds.min.y
    };
    let (mut w, mut h) = ((to.x - anchor.x).abs(), (to.y - anchor.y).abs());
    if let Some(ratio) = ratio {
        w = w.max(h * ratio).min(room_x).min(room_y * ratio);
        h = w / ratio;
    } else {
        w = w.min(room_x);
        h = h.min(room_y);
    }
    let (w, h) = (
        w.max(1.0).min(room_x.max(1.0)),
        h.max(1.0).min(room_y.max(1.0)),
    );
    let far = egui::pos2(
        if right { anchor.x + w } else { anchor.x - w },
        if down { anchor.y + h } else { anchor.y - h },
    );
    Rect::from_two_pos(anchor, far)
}

/// The largest frame `ratio` wide per unit high inside `frame`, centered
/// on it.
fn fit_ratio(frame: Rect, ratio: f32) -> Rect {
    let size = if frame.width() / frame.height() > ratio {
        Vec2::new(frame.height() * ratio, frame.height())
    } else {
        Vec2::new(frame.width(), frame.width() / ratio)
    };
    Rect::from_center_size(frame.center(), size)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds() -> Rect {
        Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 200.0))
    }

    fn drag(grip: Grip, frame: Rect, from: Pos2, to: Pos2, ratio: Option<f32>) -> Rect {
        dragged(
            Drag {
                grip,
                frame,
                from,
                moved: true,
            },
            to,
            bounds(),
            ratio,
        )
    }

    #[test]
    fn frames_move_but_stay_inside() {
        let frame = Rect::from_min_size(egui::pos2(10.0, 10.0), Vec2::splat(50.0));
        let moved = drag(
            Grip::Move,
            frame,
            egui::pos2(20.0, 20.0),
            egui::pos2(30.0, 25.0),
            None,
        );
        assert_eq!(moved, frame.translate(Vec2::new(10.0, 5.0)));
        let far = drag(
            Grip::Move,
            frame,
            egui::pos2(20.0, 20.0),
            egui::pos2(999.0, -99.0),
            None,
        );
        assert_eq!(
            far,
            Rect::from_min_size(egui::pos2(350.0, 0.0), Vec2::splat(50.0))
        );
    }

    #[test]
    fn new_frames_follow_the_pointer_and_keep_their_shape() {
        let free = drag(
            Grip::New,
            bounds(),
            egui::pos2(100.0, 50.0),
            egui::pos2(40.0, 150.0),
            None,
        );
        assert_eq!(
            free,
            Rect::from_min_max(egui::pos2(40.0, 50.0), egui::pos2(100.0, 150.0))
        );
        // 2:1, limited by the room below the start.
        let wide = drag(
            Grip::New,
            bounds(),
            egui::pos2(100.0, 100.0),
            egui::pos2(400.0, 120.0),
            Some(2.0),
        );
        assert_eq!(
            wide,
            Rect::from_min_max(egui::pos2(100.0, 100.0), egui::pos2(300.0, 200.0))
        );
        // A click without a drag still gives a pixel.
        let click = drag(
            Grip::New,
            bounds(),
            egui::pos2(5.0, 5.0),
            egui::pos2(5.0, 5.0),
            None,
        );
        assert_eq!(click.size(), Vec2::splat(1.0));
    }

    #[test]
    fn corners_and_edges_resize() {
        let frame = Rect::from_min_max(egui::pos2(100.0, 50.0), egui::pos2(200.0, 150.0));
        let corner = Grip::Corner {
            right: false,
            bottom: false,
        };
        let resized = drag(corner, frame, frame.min, egui::pos2(80.0, 40.0), None);
        assert_eq!(
            resized,
            Rect::from_min_max(egui::pos2(80.0, 40.0), frame.max)
        );
        // Past the opposite corner, it flips around it.
        let flipped = drag(corner, frame, frame.min, egui::pos2(250.0, 160.0), None);
        assert_eq!(
            flipped,
            Rect::from_min_max(frame.max, egui::pos2(250.0, 160.0))
        );
        let square = drag(
            Grip::Corner {
                right: true,
                bottom: true,
            },
            frame,
            frame.max,
            egui::pos2(260.0, 160.0),
            Some(1.0),
        );
        // Limited by the room below.
        assert_eq!(
            square,
            Rect::from_min_max(frame.min, egui::pos2(250.0, 200.0))
        );
        let left = drag(Grip::Left, frame, frame.min, egui::pos2(300.0, 0.0), None);
        assert_eq!(left.width(), 1.0);
    }

    #[test]
    fn edges_stop_at_the_picture_and_moving_never_fails() {
        let whole = bounds();
        // Grabbed just inside the left edge, pulled far off the picture.
        let left = drag(
            Grip::Left,
            whole,
            egui::pos2(20.0, 50.0),
            egui::pos2(-500.0, 50.0),
            None,
        );
        assert_eq!(left, whole);
        // Grabbed in the margin outside the picture: no jump inward.
        let outside = drag(
            Grip::Left,
            whole,
            egui::pos2(-10.0, 50.0),
            egui::pos2(-10.0, 50.0),
            None,
        );
        assert_eq!(outside, whole);
        let right = drag(
            Grip::Right,
            whole,
            egui::pos2(390.0, 50.0),
            egui::pos2(900.0, 50.0),
            None,
        );
        assert_eq!(right, whole);
        // Even a frame larger than the picture moves without a panic.
        let big = whole.expand(30.0);
        let moved = drag(
            Grip::Move,
            big,
            egui::pos2(100.0, 100.0),
            egui::pos2(150.0, 90.0),
            None,
        );
        assert_eq!(moved, whole);
    }

    #[test]
    fn grips_follow_the_pointer() {
        let frame = Rect::from_min_max(egui::pos2(100.0, 100.0), egui::pos2(300.0, 200.0));
        assert_eq!(
            grip_at(frame, egui::pos2(103.0, 98.0), false),
            Grip::Corner {
                right: false,
                bottom: false
            }
        );
        assert_eq!(
            grip_at(frame, egui::pos2(299.0, 205.0), true),
            Grip::Corner {
                right: true,
                bottom: true
            }
        );
        assert_eq!(grip_at(frame, egui::pos2(150.0, 102.0), false), Grip::Top);
        assert_eq!(grip_at(frame, egui::pos2(150.0, 102.0), true), Grip::Move);
        assert_eq!(grip_at(frame, egui::pos2(305.0, 150.0), false), Grip::Right);
        assert_eq!(grip_at(frame, egui::pos2(200.0, 150.0), false), Grip::Move);
        assert_eq!(grip_at(frame, egui::pos2(20.0, 20.0), false), Grip::New);
    }

    #[test]
    fn shapes_fit_inside_the_frame() {
        let frame = Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 200.0));
        assert_eq!(
            fit_ratio(frame, 1.0),
            Rect::from_min_size(egui::pos2(100.0, 0.0), Vec2::splat(200.0))
        );
        assert_eq!(fit_ratio(frame, 4.0).size(), Vec2::new(400.0, 100.0));
    }

    #[test]
    fn frames_are_cut_in_whole_pixels() {
        let frame = Rect::from_min_max(egui::pos2(10.4, 0.6), egui::pos2(20.6, 30.2));
        assert_eq!(
            pixels(frame),
            Crop {
                x: 10,
                y: 1,
                width: 11,
                height: 29
            }
        );
    }

    #[test]
    fn edges_dragged_past_the_picture_stop_at_it() {
        let frame = Rect::from_min_max(egui::pos2(100.0, 50.0), egui::pos2(200.0, 150.0));
        // Pressed just inside the right edge, dragged far past the picture.
        let right = drag(
            Grip::Right,
            frame,
            egui::pos2(195.0, 100.0),
            egui::pos2(999.0, 100.0),
            None,
        );
        assert_eq!(right.max.x, 400.0);
        let top = drag(
            Grip::Top,
            frame,
            egui::pos2(150.0, 55.0),
            egui::pos2(150.0, -99.0),
            None,
        );
        assert_eq!(top.min.y, 0.0);
    }

    #[test]
    fn edges_pressed_in_the_margin_dont_jump() {
        let full = bounds();
        // Pressed 10 pixels outside the right edge: the frame keeps its
        // size on the press, then follows the pointer's movement.
        let pressed = drag(
            Grip::Right,
            full,
            egui::pos2(410.0, 100.0),
            egui::pos2(410.0, 100.0),
            None,
        );
        assert_eq!(pressed, full);
        let moved = drag(
            Grip::Right,
            full,
            egui::pos2(410.0, 100.0),
            egui::pos2(380.0, 100.0),
            None,
        );
        assert_eq!(moved.max.x, 370.0);
        let corner = drag(
            Grip::Corner {
                right: true,
                bottom: true,
            },
            full,
            egui::pos2(410.0, 210.0),
            egui::pos2(410.0, 210.0),
            None,
        );
        assert_eq!(corner, full);
    }

    #[test]
    fn new_frames_from_the_far_margin_stay_inside() {
        // A click in the margin right of and below the picture.
        let click = drag(
            Grip::New,
            bounds(),
            egui::pos2(410.0, 210.0),
            egui::pos2(410.0, 210.0),
            None,
        );
        assert!(bounds().contains_rect(click));
        assert_eq!(click.size(), Vec2::splat(1.0));
    }
}
