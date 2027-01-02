//! Cropping in the HDR viewer ([`super::ViewOptions::crop`]): the picture
//! in true HDR with the crop frame over it, and a bar at the bottom with
//! the shapes, Cancel and Save. This holds what doesn't depend on the
//! platform: where things go on the screen, and what the pointer and the
//! keys do. The frame itself behaves as in the desktop app's crop view
//! ([`crate::crop_frame`]).
//!
//! Everything here is in the window's pixels, from its top left corner;
//! `unit` is pixels per point (the screen's scale), so the bar and the
//! margins keep their size on every screen.

use crate::crop_frame::{self, Area, Drag, Grip, Point, Shape};

use super::Camera;

/// The bar's height, in points: a line of text and a row of buttons.
const BAR: f32 = 78.0;
/// Room around the picture, in points, so the frame's handles can be
/// grabbed at the picture's edges.
const MARGIN: f32 = 24.0;
/// How near, in points, the pointer must be to a corner or an edge of the
/// frame to drag it.
pub const GRAB: f32 = 12.0;
/// The buttons' sizes and gaps, in points.
const SHAPE_WIDTH: f32 = 72.0;
const ACTION_WIDTH: f32 = 88.0;
const BUTTON_HEIGHT: f32 = 30.0;
const GAP: f32 = 6.0;
const GROUP_GAP: f32 = 28.0;
/// Where the text line and the buttons sit in the bar, from its top.
const TEXT_TOP: f32 = 8.0;
const TEXT_HEIGHT: f32 = 24.0;
const BUTTONS_TOP: f32 = 38.0;

/// A button in the bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Shape(Shape),
    Cancel,
    Save,
}

impl Button {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Shape(shape) => shape.label(),
            Self::Cancel => "Cancel",
            Self::Save => "Save",
        }
    }
}

/// Where everything goes in a window `screen` pixels large.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    /// Where the picture may go.
    pub room: Area,
    /// The bar along the bottom, and its line of text.
    pub bar: Area,
    pub text: Area,
    /// The buttons, left to right.
    pub buttons: Vec<(Button, Area)>,
    /// Pixels per point.
    pub unit: f32,
}

impl Layout {
    pub fn new(screen: (u32, u32), unit: f32) -> Self {
        let (w, h) = (screen.0 as f32, screen.1 as f32);
        // On whole pixels, so the bar's text is drawn sharp.
        let bar_top = (h - (BAR * unit).round()).max(0.0);
        let bar = Area {
            left: 0.0,
            top: bar_top,
            right: w,
            bottom: h,
        };
        let text = Area {
            left: 16.0 * unit,
            top: bar_top + TEXT_TOP * unit,
            right: (w - 16.0 * unit).max(16.0 * unit),
            bottom: bar_top + (TEXT_TOP + TEXT_HEIGHT) * unit,
        };
        let shapes = Shape::ALL.len() as f32;
        let total =
            shapes * SHAPE_WIDTH + (shapes - 1.0) * GAP + GROUP_GAP + 2.0 * ACTION_WIDTH + GAP;
        // Narrower in a small window, so every button stays on it.
        let fit = ((w - 32.0 * unit) / (total * unit)).clamp(0.4, 1.0);
        let step = unit * fit;
        let mut x = (w - total * step) / 2.0;
        let top = bar_top + BUTTONS_TOP * unit;
        let mut buttons = Vec::new();
        let mut put = |button: Button, width: f32, x: &mut f32| {
            buttons.push((
                button,
                Area {
                    left: *x,
                    top,
                    right: *x + width * step,
                    bottom: top + BUTTON_HEIGHT * unit,
                },
            ));
        };
        for shape in Shape::ALL {
            put(Button::Shape(shape), SHAPE_WIDTH, &mut x);
            x += (SHAPE_WIDTH + GAP) * step;
        }
        x += (GROUP_GAP - GAP) * step;
        put(Button::Cancel, ACTION_WIDTH, &mut x);
        x += (ACTION_WIDTH + GAP) * step;
        put(Button::Save, ACTION_WIDTH, &mut x);
        let margin = MARGIN * unit;
        let room = Area {
            left: margin.min(w / 2.0),
            top: margin.min(bar_top / 2.0),
            right: (w - margin).max(w / 2.0),
            bottom: (bar_top - margin).max(bar_top / 2.0),
        };
        Self {
            room,
            bar,
            text,
            buttons,
            unit,
        }
    }

    /// The button at `p`, if any.
    pub fn button_at(&self, p: Point) -> Option<Button> {
        self.buttons
            .iter()
            .find(|(_, area)| area.contains(p))
            .map(|&(button, _)| button)
    }

    /// The size of [`Self::room`] in whole pixels, as the camera takes it.
    pub fn room_size(&self) -> (u32, u32) {
        (
            self.room.width().max(1.0) as u32,
            self.room.height().max(1.0) as u32,
        )
    }

    /// Where `camera` shows a picture `size` large: inside the room.
    pub fn placed(&self, camera: &Camera, size: (u32, u32)) -> Placed {
        let rect = camera.rect(size, self.room_size());
        let shown = Area {
            left: rect[0],
            top: rect[1],
            right: rect[2],
            bottom: rect[3],
        }
        .shifted((self.room.left, self.room.top));
        Placed {
            shown,
            scale: camera.scale(size, self.room_size()),
        }
    }

    /// `p` in the room's own pixels, as the camera takes points.
    pub fn in_room(&self, p: Point) -> Point {
        (p.0 - self.room.left, p.1 - self.room.top)
    }
}

/// Where the picture is on the screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    pub shown: Area,
    /// Screen pixels per picture pixel.
    pub scale: f32,
}

impl Placed {
    /// `p`, on the screen, in the picture's pixels.
    pub fn to_picture(self, p: Point) -> Point {
        (
            (p.0 - self.shown.left) / self.scale,
            (p.1 - self.shown.top) / self.scale,
        )
    }

    /// `area`, in the picture's pixels, on the screen.
    pub fn to_screen(self, area: Area) -> Area {
        Area {
            left: self.shown.left + area.left * self.scale,
            top: self.shown.top + area.top * self.scale,
            right: self.shown.left + area.right * self.scale,
            bottom: self.shown.top + area.bottom * self.scale,
        }
    }
}

/// What the pointer points at, for its cursor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pointing {
    /// Nothing that reacts.
    Nothing,
    Button,
    Frame(Grip),
}

/// What happened, for the window to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing to show.
    None,
    /// Draw again.
    Redraw,
    Save,
    Cancel,
}

/// The crop frame and the bar's state.
#[derive(Debug, Default)]
pub struct Cropping {
    /// The part to keep, in the image's own pixels; `None` until the
    /// image's size is known.
    pub frame: Option<Area>,
    pub shape: Shape,
    drag: Option<Drag>,
    /// The button under the pointer, and the one pressed.
    pub hover: Option<Button>,
    pressed: Option<Button>,
}

impl Cropping {
    /// Starts the frame once the image is known to be `size` large.
    pub fn start(&mut self, size: (u32, u32)) {
        if self.frame.is_none() {
            self.frame = Some(crop_frame::first_frame(
                (size.0 as f32, size.1 as f32),
                self.shape,
            ));
        }
    }

    /// The frame as whole pixels, once there is one.
    pub fn pixels(&self) -> Option<hdrshot_core::Crop> {
        self.frame.map(crop_frame::pixels)
    }

    /// Whether a drag of the frame or a press of a button is under way.
    pub const fn busy(&self) -> bool {
        self.drag.is_some() || self.pressed.is_some()
    }

    /// Picks the shape the frame keeps and fits the frame to it.
    pub fn set_shape(&mut self, shape: Shape, size: (u32, u32)) {
        self.shape = shape;
        let size = (size.0 as f32, size.1 as f32);
        if let Some(frame) = &mut self.frame
            && let Some(ratio) = shape.ratio(size)
        {
            *frame = crop_frame::fit_ratio(*frame, ratio);
        }
    }

    /// What the pointer at `p` points at, with the picture `size` large
    /// `placed` on the screen.
    pub fn pointing(
        &self,
        p: Point,
        layout: &Layout,
        placed: Option<&Placed>,
        size: (u32, u32),
    ) -> Pointing {
        if let Some(drag) = &self.drag {
            return Pointing::Frame(drag.grip);
        }
        // The bar spans the window, so its sides and bottom are the window's.
        let on_window =
            p.0 >= 0.0 && p.1 >= 0.0 && p.0 < layout.bar.right && p.1 < layout.bar.bottom;
        if !on_window {
            return Pointing::Nothing;
        }
        if layout.bar.contains(p) {
            return if layout.button_at(p).is_some() {
                Pointing::Button
            } else {
                Pointing::Nothing
            };
        }
        match (self.frame, placed) {
            (Some(frame), Some(placed)) => {
                let fixed = self.shape.ratio((size.0 as f32, size.1 as f32)).is_some();
                Pointing::Frame(crop_frame::grip_at(
                    placed.to_screen(frame),
                    p,
                    fixed,
                    GRAB * layout.unit,
                ))
            }
            _ => Pointing::Nothing,
        }
    }

    /// The left button went down at `p`.
    pub fn press(
        &mut self,
        p: Point,
        layout: &Layout,
        placed: Option<&Placed>,
        size: (u32, u32),
    ) -> Outcome {
        if layout.bar.contains(p) {
            self.pressed = layout.button_at(p);
            return Outcome::Redraw;
        }
        let (Some(frame), Some(placed)) = (self.frame, placed) else {
            return Outcome::None;
        };
        let Pointing::Frame(grip) = self.pointing(p, layout, Some(placed), size) else {
            return Outcome::None;
        };
        self.drag = Some(Drag {
            grip,
            frame,
            from: placed.to_picture(p),
            moved: false,
        });
        Outcome::None
    }

    /// The pointer moved to `p`, with the left button down or not.
    pub fn moved(
        &mut self,
        p: Point,
        layout: &Layout,
        placed: Option<&Placed>,
        size: (u32, u32),
    ) -> Outcome {
        let hover = if self.drag.is_none() {
            layout.button_at(p)
        } else {
            None
        };
        let mut outcome = if hover == self.hover {
            Outcome::None
        } else {
            self.hover = hover;
            Outcome::Redraw
        };
        if let (Some(drag), Some(placed)) = (&mut self.drag, placed) {
            let bounds = Area::sized((size.0 as f32, size.1 as f32));
            let ratio = self.shape.ratio((size.0 as f32, size.1 as f32));
            // A click outside the frame, without a drag, keeps it.
            let to = placed.to_picture(p);
            if let Some(frame) = drag.to(to, bounds, ratio, placed.scale / layout.unit) {
                if self.frame != Some(frame) {
                    outcome = Outcome::Redraw;
                }
                self.frame = Some(frame);
            }
        }
        outcome
    }

    /// The left button went up at `p`: a click on a button does what it
    /// says.
    pub fn release(&mut self, p: Point, layout: &Layout, size: (u32, u32)) -> Outcome {
        self.drag = None;
        let Some(pressed) = self.pressed.take() else {
            return Outcome::None;
        };
        if layout.button_at(p) != Some(pressed) {
            return Outcome::Redraw;
        }
        match pressed {
            Button::Shape(shape) => {
                self.set_shape(shape, size);
                Outcome::Redraw
            }
            Button::Cancel => Outcome::Cancel,
            Button::Save if self.frame.is_some() => Outcome::Save,
            Button::Save => Outcome::Redraw,
        }
    }

    /// The pointer left the window or the press was lost: nothing is
    /// pressed or pointed at anymore.
    pub fn lost(&mut self) {
        self.drag = None;
        self.pressed = None;
        self.hover = None;
    }

    /// How button `button` shows: (pressed or chosen, under the pointer).
    pub fn looks(&self, button: Button) -> (bool, bool) {
        let chosen = match button {
            Button::Shape(shape) => shape == self.shape,
            Button::Cancel | Button::Save => false,
        };
        (
            chosen || self.pressed == Some(button),
            self.hover == Some(button),
        )
    }

    /// The bar's line of text for the image `name`.
    pub fn text(&self, name: &str, error: Option<&str>) -> String {
        if let Some(error) = error {
            return format!("Can't crop {name}: {error}");
        }
        match self.pixels() {
            Some(crop) => format!(
                "Crop {name}  ·  {} × {} pixels  ·  drag the frame, Enter saves, Esc cancels",
                crop.width, crop.height
            ),
            None => format!("Loading {name}…"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: (u32, u32) = (1600, 1000);

    #[test]
    fn the_bar_holds_every_button_and_the_picture_stays_above_it() {
        for (screen, unit) in [(SCREEN, 1.0), ((800, 600), 1.5), ((500, 400), 2.0)] {
            let layout = Layout::new(screen, unit);
            assert_eq!(layout.buttons.len(), 7);
            for (_, area) in &layout.buttons {
                assert!(layout.bar.contains_area(area), "{screen:?} {area:?}");
                assert!(area.left >= 0.0 && area.right <= screen.0 as f32);
            }
            // Left to right, without overlapping.
            for pair in layout.buttons.windows(2) {
                assert!(pair[0].1.right <= pair[1].1.left);
            }
            assert!(layout.room.bottom <= layout.bar.top);
        }
    }

    #[test]
    fn buttons_are_found_where_they_are() {
        let layout = Layout::new(SCREEN, 1.0);
        let (button, area) = layout.buttons[6];
        assert_eq!(button, Button::Save);
        assert_eq!(layout.button_at(area.center()), Some(Button::Save));
        assert_eq!(layout.button_at((1.0, 1.0)), None);
    }

    fn placed(layout: &Layout, size: (u32, u32)) -> Placed {
        layout.placed(&Camera::default(), size)
    }

    #[test]
    fn the_picture_is_placed_in_the_room() {
        let layout = Layout::new(SCREEN, 1.0);
        let size = (3000, 1000);
        let placed = placed(&layout, size);
        assert!(layout.room.contains_area(&placed.shown));
        // Points map back and forth.
        let corner = placed.to_screen(Area::sized((3000.0, 1000.0)));
        assert_eq!(corner, placed.shown);
        let p = placed.to_picture((placed.shown.left, placed.shown.top));
        assert!(p.0.abs() < 1e-3 && p.1.abs() < 1e-3);
    }

    #[test]
    fn a_drag_from_a_corner_resizes_the_frame() {
        let layout = Layout::new(SCREEN, 1.0);
        let size = (1000, 500);
        let placed = placed(&layout, size);
        let mut crop = Cropping::default();
        crop.start(size);
        let start = (placed.shown.left, placed.shown.top);
        assert_eq!(
            crop.pointing(start, &layout, Some(&placed), size),
            Pointing::Frame(Grip::Corner {
                right: false,
                bottom: false
            })
        );
        crop.press(start, &layout, Some(&placed), size);
        assert!(crop.busy());
        let to = (
            start.0 + 100.0 * placed.scale,
            start.1 + 50.0 * placed.scale,
        );
        assert_eq!(
            crop.moved(to, &layout, Some(&placed), size),
            Outcome::Redraw
        );
        let frame = crop.frame.unwrap();
        assert!((frame.left - 100.0).abs() < 0.01 && (frame.top - 50.0).abs() < 0.01);
        assert_eq!(crop.release(to, &layout, size), Outcome::None);
        assert!(!crop.busy());
    }

    #[test]
    fn buttons_act_when_released_on_them() {
        let layout = Layout::new(SCREEN, 1.0);
        let size = (1000, 500);
        let mut crop = Cropping::default();
        crop.start(size);
        let at = |button: Button| {
            layout
                .buttons
                .iter()
                .find(|(b, _)| *b == button)
                .map(|(_, a)| a.center())
                .unwrap()
        };
        let square = at(Button::Shape(Shape::Square));
        crop.press(square, &layout, None, size);
        assert_eq!(crop.release(square, &layout, size), Outcome::Redraw);
        assert_eq!(crop.shape, Shape::Square);
        let frame = crop.frame.unwrap();
        assert_eq!((frame.width(), frame.height()), (500.0, 500.0));
        // Pressed on Save but let go elsewhere: nothing.
        crop.press(at(Button::Save), &layout, None, size);
        assert_eq!(crop.release((5.0, 5.0), &layout, size), Outcome::Redraw);
        crop.press(at(Button::Save), &layout, None, size);
        assert_eq!(crop.release(at(Button::Save), &layout, size), Outcome::Save);
        crop.press(at(Button::Cancel), &layout, None, size);
        assert_eq!(
            crop.release(at(Button::Cancel), &layout, size),
            Outcome::Cancel
        );
    }

    #[test]
    fn nothing_is_saved_before_the_image_is_there() {
        let layout = Layout::new(SCREEN, 1.0);
        let mut crop = Cropping::default();
        let save = layout.buttons[6].1.center();
        crop.press(save, &layout, None, (1, 1));
        assert_eq!(crop.release(save, &layout, (1, 1)), Outcome::Redraw);
        assert_eq!(crop.text("a.jxr", None), "Loading a.jxr…");
    }

    #[test]
    fn the_text_gives_the_size_kept() {
        let mut crop = Cropping::default();
        crop.start((3840, 2160));
        assert!(crop.text("shot.jxr", None).contains("3840 × 2160 pixels"));
        assert_eq!(
            crop.text("shot.jxr", Some("broken")),
            "Can't crop shot.jxr: broken"
        );
    }
}
