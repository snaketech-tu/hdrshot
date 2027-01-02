//! The crop frame people drag over a picture to pick the part to keep:
//! which part of the frame a press grabs, how a drag moves or resizes it,
//! the shapes it can keep, and the whole pixels it stands for. Shared by
//! the desktop app's crop view and the HDR viewer's, so both behave alike.
//!
//! Frames are measured in the picture's pixels, as `f32`, so they follow
//! the pointer smoothly; [`pixels`] rounds them to the [`Crop`] that is
//! cut.

use hdrshot_core::Crop;

/// A rectangle: left, top, right and bottom edges.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Area {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

/// A point: x to the right, y down.
pub type Point = (f32, f32);

impl Area {
    /// The area from (0, 0) to `size`, (width, height).
    pub const fn sized(size: (f32, f32)) -> Self {
        Self {
            left: 0.0,
            top: 0.0,
            right: size.0,
            bottom: size.1,
        }
    }

    /// The area with corners `a` and `b`, in any order.
    pub const fn spanning(a: Point, b: Point) -> Self {
        Self {
            left: a.0.min(b.0),
            top: a.1.min(b.1),
            right: a.0.max(b.0),
            bottom: a.1.max(b.1),
        }
    }

    pub const fn width(&self) -> f32 {
        self.right - self.left
    }

    pub const fn height(&self) -> f32 {
        self.bottom - self.top
    }

    pub const fn center(&self) -> Point {
        (
            f32::midpoint(self.left, self.right),
            f32::midpoint(self.top, self.bottom),
        )
    }

    pub fn contains(&self, p: Point) -> bool {
        p.0 >= self.left && p.0 <= self.right && p.1 >= self.top && p.1 <= self.bottom
    }

    pub fn contains_area(&self, other: &Self) -> bool {
        other.left >= self.left
            && other.right <= self.right
            && other.top >= self.top
            && other.bottom <= self.bottom
    }

    /// The part of the area inside `other`.
    #[must_use]
    pub const fn intersect(&self, other: &Self) -> Self {
        Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        }
    }

    /// The area moved by `by`.
    #[must_use]
    pub const fn shifted(&self, by: Point) -> Self {
        Self {
            left: self.left + by.0,
            top: self.top + by.1,
            right: self.right + by.0,
            bottom: self.bottom + by.1,
        }
    }

    /// `p`, moved into the area.
    pub const fn clamp(&self, p: Point) -> Point {
        (
            p.0.clamp(self.left, self.right),
            p.1.clamp(self.top, self.bottom),
        )
    }

    /// The area `size` large around `center`.
    pub const fn around(center: Point, size: (f32, f32)) -> Self {
        Self {
            left: center.0 - size.0 / 2.0,
            top: center.1 - size.1 / 2.0,
            right: center.0 + size.0 / 2.0,
            bottom: center.1 + size.1 / 2.0,
        }
    }
}

/// The part of the frame a press grabs, and a drag then moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grip {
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Shape {
    #[default]
    Free,
    /// The picture's own.
    Original,
    Wide,
    Classic,
    Square,
}

impl Shape {
    pub const ALL: [Self; 5] = [
        Self::Free,
        Self::Original,
        Self::Wide,
        Self::Classic,
        Self::Square,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Free => "Free",
            Self::Original => "Original",
            Self::Wide => "16:9",
            Self::Classic => "4:3",
            Self::Square => "1:1",
        }
    }

    /// Width over height, for a picture `size` large; `None` for any
    /// shape.
    pub fn ratio(self, size: (f32, f32)) -> Option<f32> {
        match self {
            Self::Free => None,
            Self::Original => Some(size.0 / size.1),
            Self::Wide => Some(16.0 / 9.0),
            Self::Classic => Some(4.0 / 3.0),
            Self::Square => Some(1.0),
        }
    }
}

/// How far, in points, the pointer moves before a press outside the frame
/// draws a new one, so a click there keeps it.
pub const CLICK: f32 = 4.0;

/// A drag of the frame that is under way.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drag {
    pub grip: Grip,
    /// The frame and the pointer, in the picture's pixels, when it began.
    pub frame: Area,
    pub from: Point,
    /// Whether the pointer has moved [`CLICK`] points from where it was
    /// pressed: until then a new frame doesn't replace the old one.
    pub moved: bool,
}

impl Drag {
    /// The frame with the pointer at `to`, in the picture's pixels, which
    /// is `scale` screen points per pixel; `None` while a press outside
    /// the frame hasn't become a drag, which keeps the frame as it is.
    pub fn to(&mut self, to: Point, bounds: Area, ratio: Option<f32>, scale: f32) -> Option<Area> {
        let distance = (to.0 - self.from.0).hypot(to.1 - self.from.1);
        self.moved |= distance * scale >= CLICK;
        (self.grip != Grip::New || self.moved).then(|| dragged(*self, to, bounds, ratio))
    }
}

/// The part of the frame `frame` (on screen) that a press at `p` grabs,
/// within `grab` points of a corner or an edge. With a `fixed` shape only
/// the corners resize it.
pub fn grip_at(frame: Area, p: Point, fixed: bool, grab: f32) -> Grip {
    let near = |a: f32, b: f32| (a - b).abs() <= grab;
    let (left, right) = (near(p.0, frame.left), near(p.0, frame.right));
    let (top, bottom) = (near(p.1, frame.top), near(p.1, frame.bottom));
    let across = p.0 >= frame.left - grab && p.0 <= frame.right + grab;
    let along = p.1 >= frame.top - grab && p.1 <= frame.bottom + grab;
    let center = frame.center();
    match (left || right, top || bottom) {
        (true, true) => Grip::Corner {
            right: right && (!left || p.0 > center.0),
            bottom: bottom && (!top || p.1 > center.1),
        },
        _ if fixed && frame.contains(p) => Grip::Move,
        (true, false) if along && !fixed => {
            if left && !(right && p.0 > center.0) {
                Grip::Left
            } else {
                Grip::Right
            }
        }
        (false, true) if across && !fixed => {
            if top && !(bottom && p.1 > center.1) {
                Grip::Top
            } else {
                Grip::Bottom
            }
        }
        _ if frame.contains(p) => Grip::Move,
        _ => Grip::New,
    }
}

/// The frame after `drag` has moved the pointer to `to`, all in the
/// picture's pixels, kept inside `bounds` and, with a `ratio`, to that
/// width over height.
pub fn dragged(drag: Drag, to: Point, bounds: Area, ratio: Option<f32>) -> Area {
    let start = drag.frame.intersect(&bounds);
    // From the pointer as it is, so a press in the margin around the
    // picture doesn't make the frame jump; each result is clamped below.
    let delta = (to.0 - drag.from.0, to.1 - drag.from.1);
    // Within [low, high], or no move if the frame fills that way.
    let limit = |d: f32, low: f32, high: f32| if low <= high { d.clamp(low, high) } else { 0.0 };
    match drag.grip {
        Grip::Move => start.shifted((
            limit(
                delta.0,
                bounds.left - start.left,
                bounds.right - start.right,
            ),
            limit(
                delta.1,
                bounds.top - start.top,
                bounds.bottom - start.bottom,
            ),
        )),
        Grip::New => from_corner(bounds.clamp(drag.from), bounds.clamp(to), bounds, ratio),
        Grip::Corner { right, bottom } => {
            let anchor = (
                if right { start.left } else { start.right },
                if bottom { start.top } else { start.bottom },
            );
            let corner = (
                if right { start.right } else { start.left },
                if bottom { start.bottom } else { start.top },
            );
            from_corner(
                anchor,
                (corner.0 + delta.0, corner.1 + delta.1),
                bounds,
                ratio,
            )
        }
        Grip::Left => Area {
            left: (start.left + delta.0).clamp(bounds.left, (start.right - 1.0).max(bounds.left)),
            ..start
        },
        Grip::Right => Area {
            right: (start.right + delta.0)
                .clamp((start.left + 1.0).min(bounds.right), bounds.right),
            ..start
        },
        Grip::Top => Area {
            top: (start.top + delta.1).clamp(bounds.top, (start.bottom - 1.0).max(bounds.top)),
            ..start
        },
        Grip::Bottom => Area {
            bottom: (start.bottom + delta.1)
                .clamp((start.top + 1.0).min(bounds.bottom), bounds.bottom),
            ..start
        },
    }
}

/// The frame from the fixed corner `anchor` to the pointer at `to`, inside
/// `bounds`, at least a pixel in size; with a `ratio`, the largest frame of
/// that shape the pointer reaches.
fn from_corner(anchor: Point, to: Point, bounds: Area, ratio: Option<f32>) -> Area {
    // From an anchor on the right or bottom edge the frame can only grow
    // back into the picture, never a pixel past it.
    let right =
        (to.0 >= anchor.0 && bounds.right - anchor.0 >= 1.0) || anchor.0 - bounds.left < 1.0;
    let down = (to.1 >= anchor.1 && bounds.bottom - anchor.1 >= 1.0) || anchor.1 - bounds.top < 1.0;
    let room_x = if right {
        bounds.right - anchor.0
    } else {
        anchor.0 - bounds.left
    };
    let room_y = if down {
        bounds.bottom - anchor.1
    } else {
        anchor.1 - bounds.top
    };
    let (mut w, mut h) = ((to.0 - anchor.0).abs(), (to.1 - anchor.1).abs());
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
    let far = (
        if right { anchor.0 + w } else { anchor.0 - w },
        if down { anchor.1 + h } else { anchor.1 - h },
    );
    Area::spanning(anchor, far)
}

/// The largest frame `ratio` wide per unit high inside `frame`, centered
/// on it.
pub fn fit_ratio(frame: Area, ratio: f32) -> Area {
    let size = if frame.width() / frame.height() > ratio {
        (frame.height() * ratio, frame.height())
    } else {
        (frame.width(), frame.width() / ratio)
    };
    Area::around(frame.center(), size)
}

/// The frame a picture `size` large starts with: all of it, or the
/// largest part of `shape` in its middle.
pub fn first_frame(size: (f32, f32), shape: Shape) -> Area {
    let whole = Area::sized(size);
    shape
        .ratio(size)
        .map_or(whole, |ratio| fit_ratio(whole, ratio))
}

/// The frame `frame`, in a picture's pixels, as whole pixels to cut.
pub fn pixels(frame: Area) -> Crop {
    let x = frame.left.round().max(0.0);
    let y = frame.top.round().max(0.0);
    Crop {
        x: x as u32,
        y: y as u32,
        width: ((frame.right.round() - x) as u32).max(1),
        height: ((frame.bottom.round() - y) as u32).max(1),
    }
}

/// The frame `frame`, measured on a picture `shown` large, as the pixels
/// to cut from the image itself, `image` large: the same part of it, for
/// a picture shown smaller than the image. Never starts past its right or
/// bottom edge.
pub fn scaled_crop(frame: Area, shown: (f32, f32), image: (u32, u32)) -> Crop {
    let scale = (image.0 as f32 / shown.0, image.1 as f32 / shown.1);
    let crop = pixels(Area {
        left: frame.left * scale.0,
        top: frame.top * scale.1,
        right: frame.right * scale.0,
        bottom: frame.bottom * scale.1,
    });
    // Rounding at the right or bottom edge of a smaller picture must not
    // start the crop past it.
    Crop {
        x: crop.x.min(image.0.saturating_sub(1)),
        y: crop.y.min(image.1.saturating_sub(1)),
        ..crop
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds() -> Area {
        Area::sized((400.0, 200.0))
    }

    fn area(left: f32, top: f32, right: f32, bottom: f32) -> Area {
        Area {
            left,
            top,
            right,
            bottom,
        }
    }

    fn drag(grip: Grip, frame: Area, from: Point, to: Point, ratio: Option<f32>) -> Area {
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
        let frame = area(10.0, 10.0, 60.0, 60.0);
        let moved = drag(Grip::Move, frame, (20.0, 20.0), (30.0, 25.0), None);
        assert_eq!(moved, frame.shifted((10.0, 5.0)));
        let far = drag(Grip::Move, frame, (20.0, 20.0), (999.0, -99.0), None);
        assert_eq!(far, area(350.0, 0.0, 400.0, 50.0));
    }

    #[test]
    fn new_frames_follow_the_pointer_and_keep_their_shape() {
        let free = drag(Grip::New, bounds(), (100.0, 50.0), (40.0, 150.0), None);
        assert_eq!(free, area(40.0, 50.0, 100.0, 150.0));
        // 2:1, limited by the room below the start.
        let wide = drag(
            Grip::New,
            bounds(),
            (100.0, 100.0),
            (400.0, 120.0),
            Some(2.0),
        );
        assert_eq!(wide, area(100.0, 100.0, 300.0, 200.0));
        // A click without a drag still gives a pixel.
        let click = drag(Grip::New, bounds(), (5.0, 5.0), (5.0, 5.0), None);
        assert_eq!((click.width(), click.height()), (1.0, 1.0));
    }

    #[test]
    fn corners_and_edges_resize() {
        let frame = area(100.0, 50.0, 200.0, 150.0);
        let corner = Grip::Corner {
            right: false,
            bottom: false,
        };
        let resized = drag(corner, frame, (100.0, 50.0), (80.0, 40.0), None);
        assert_eq!(resized, area(80.0, 40.0, 200.0, 150.0));
        // Past the opposite corner, it flips around it.
        let flipped = drag(corner, frame, (100.0, 50.0), (250.0, 160.0), None);
        assert_eq!(flipped, area(200.0, 150.0, 250.0, 160.0));
        let square = drag(
            Grip::Corner {
                right: true,
                bottom: true,
            },
            frame,
            (200.0, 150.0),
            (260.0, 160.0),
            Some(1.0),
        );
        // Limited by the room below.
        assert_eq!(square, area(100.0, 50.0, 250.0, 200.0));
        let left = drag(Grip::Left, frame, (100.0, 50.0), (300.0, 0.0), None);
        assert_eq!(left.width(), 1.0);
    }

    #[test]
    fn edges_stop_at_the_picture_and_moving_never_fails() {
        let whole = bounds();
        // Grabbed just inside the left edge, pulled far off the picture.
        let left = drag(Grip::Left, whole, (20.0, 50.0), (-500.0, 50.0), None);
        assert_eq!(left, whole);
        // Grabbed in the margin outside the picture: no jump inward.
        let outside = drag(Grip::Left, whole, (-10.0, 50.0), (-10.0, 50.0), None);
        assert_eq!(outside, whole);
        let right = drag(Grip::Right, whole, (390.0, 50.0), (900.0, 50.0), None);
        assert_eq!(right, whole);
        // Even a frame larger than the picture moves without a panic.
        let big = area(-30.0, -30.0, 430.0, 230.0);
        let moved = drag(Grip::Move, big, (100.0, 100.0), (150.0, 90.0), None);
        assert_eq!(moved, whole);
    }

    #[test]
    fn grips_follow_the_pointer() {
        let frame = area(100.0, 100.0, 300.0, 200.0);
        let grab = 12.0;
        assert_eq!(
            grip_at(frame, (103.0, 98.0), false, grab),
            Grip::Corner {
                right: false,
                bottom: false
            }
        );
        assert_eq!(
            grip_at(frame, (299.0, 205.0), true, grab),
            Grip::Corner {
                right: true,
                bottom: true
            }
        );
        assert_eq!(grip_at(frame, (150.0, 102.0), false, grab), Grip::Top);
        assert_eq!(grip_at(frame, (150.0, 102.0), true, grab), Grip::Move);
        assert_eq!(grip_at(frame, (305.0, 150.0), false, grab), Grip::Right);
        assert_eq!(grip_at(frame, (200.0, 150.0), false, grab), Grip::Move);
        assert_eq!(grip_at(frame, (20.0, 20.0), false, grab), Grip::New);
    }

    #[test]
    fn shapes_fit_inside_the_frame() {
        let frame = bounds();
        assert_eq!(fit_ratio(frame, 1.0), area(100.0, 0.0, 300.0, 200.0));
        let wide = fit_ratio(frame, 4.0);
        assert_eq!((wide.width(), wide.height()), (400.0, 100.0));
        assert_eq!(first_frame((400.0, 200.0), Shape::Free), frame);
        assert_eq!(
            first_frame((400.0, 200.0), Shape::Square),
            area(100.0, 0.0, 300.0, 200.0)
        );
    }

    #[test]
    fn frames_are_cut_in_whole_pixels() {
        assert_eq!(
            pixels(area(10.4, 0.6, 20.6, 30.2)),
            Crop {
                x: 10,
                y: 1,
                width: 11,
                height: 29
            }
        );
    }

    #[test]
    fn frames_on_a_smaller_picture_scale_to_the_image() {
        // Shown at half size.
        let crop = scaled_crop(area(10.0, 20.0, 60.0, 70.0), (200.0, 100.0), (400, 200));
        assert_eq!(
            crop,
            Crop {
                x: 20,
                y: 40,
                width: 100,
                height: 100
            }
        );
        // The last column, rounded past the edge, still starts inside it.
        let edge = scaled_crop(area(199.8, 0.0, 200.0, 1.0), (200.0, 100.0), (399, 199));
        assert_eq!(edge.x, 398);
    }

    #[test]
    fn edges_dragged_past_the_picture_stop_at_it() {
        let frame = area(100.0, 50.0, 200.0, 150.0);
        // Pressed just inside the right edge, dragged far past the picture.
        let right = drag(Grip::Right, frame, (195.0, 100.0), (999.0, 100.0), None);
        assert_eq!(right.right, 400.0);
        let top = drag(Grip::Top, frame, (150.0, 55.0), (150.0, -99.0), None);
        assert_eq!(top.top, 0.0);
    }

    #[test]
    fn edges_pressed_in_the_margin_dont_jump() {
        let full = bounds();
        // Pressed 10 pixels outside the right edge: the frame keeps its
        // size on the press, then follows the pointer's movement.
        let pressed = drag(Grip::Right, full, (410.0, 100.0), (410.0, 100.0), None);
        assert_eq!(pressed, full);
        let moved = drag(Grip::Right, full, (410.0, 100.0), (380.0, 100.0), None);
        assert_eq!(moved.right, 370.0);
        let corner = drag(
            Grip::Corner {
                right: true,
                bottom: true,
            },
            full,
            (410.0, 210.0),
            (410.0, 210.0),
            None,
        );
        assert_eq!(corner, full);
    }

    #[test]
    fn new_frames_from_the_far_margin_stay_inside() {
        // A click in the margin right of and below the picture.
        let click = drag(Grip::New, bounds(), (410.0, 210.0), (410.0, 210.0), None);
        assert!(bounds().contains_area(&click));
        assert_eq!((click.width(), click.height()), (1.0, 1.0));
    }

    #[test]
    fn a_click_outside_keeps_the_frame() {
        let frame = area(100.0, 50.0, 200.0, 150.0);
        let mut press = Drag {
            grip: Grip::New,
            frame,
            from: (10.0, 10.0),
            moved: false,
        };
        // Two points on a picture shown at full size: still a click.
        assert_eq!(press.to((12.0, 10.0), bounds(), None, 1.0), None);
        // Five: a new frame.
        let drawn = press.to((15.0, 10.0), bounds(), None, 1.0).unwrap();
        assert_eq!(drawn.left, 10.0);
        // Once a drag, it stays one when the pointer comes back.
        assert!(press.to((11.0, 10.0), bounds(), None, 1.0).is_some());
        // A move from inside follows at once.
        let mut moving = Drag {
            grip: Grip::Move,
            ..press
        };
        moving.moved = false;
        assert!(moving.to((11.0, 10.0), bounds(), None, 1.0).is_some());
    }
}
