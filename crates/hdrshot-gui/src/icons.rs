//! Small line icons drawn with shapes, since the bundled fonts have no icon
//! glyphs. Each draws itself into a square `rect` in `color`.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, Vec2, pos2};

/// An icon drawn into a square in a color.
pub type Icon = fn(&Painter, Rect, Color32);

fn stroke(rect: Rect, color: Color32) -> Stroke {
    Stroke::new((rect.width() / 9.0).clamp(1.3, 2.4), color)
}

/// A point in `rect`, with `x` and `y` from 0 to 1.
fn at(rect: Rect, x: f32, y: f32) -> Pos2 {
    rect.min + Vec2::new(x * rect.width(), y * rect.height())
}

/// Two sliders: the Settings button.
pub fn settings(painter: &Painter, rect: Rect, color: Color32) {
    let stroke = stroke(rect, color);
    let r = rect.width() * 0.15;
    for (y, knob) in [(0.28, 0.68), (0.72, 0.36)] {
        let y = rect.top() + rect.height() * y;
        let x = rect.left() + rect.width() * knob;
        painter.line_segment([pos2(rect.left(), y), pos2(x - r, y)], stroke);
        painter.line_segment([pos2(x + r, y), pos2(rect.right(), y)], stroke);
        painter.circle_stroke(pos2(x, y), r, stroke);
    }
}

/// A "<": back.
pub fn back(painter: &Painter, rect: Rect, color: Color32) {
    painter.line(
        vec![
            at(rect, 0.62, 0.18),
            at(rect, 0.3, 0.5),
            at(rect, 0.62, 0.82),
        ],
        stroke(rect, color),
    );
}

/// A "v": the arrow that opens a button's menu.
pub fn down(painter: &Painter, rect: Rect, color: Color32) {
    painter.line(
        vec![
            at(rect, 0.2, 0.38),
            at(rect, 0.5, 0.68),
            at(rect, 0.8, 0.38),
        ],
        stroke(rect, color),
    );
}

/// A ">": forward.
pub fn forward(painter: &Painter, rect: Rect, color: Color32) {
    painter.line(
        vec![
            at(rect, 0.38, 0.18),
            at(rect, 0.7, 0.5),
            at(rect, 0.38, 0.82),
        ],
        stroke(rect, color),
    );
}

/// A "+": add.
pub fn plus(painter: &Painter, rect: Rect, color: Color32) {
    let stroke = stroke(rect, color);
    painter.line_segment([at(rect, 0.5, 0.12), at(rect, 0.5, 0.88)], stroke);
    painter.line_segment([at(rect, 0.12, 0.5), at(rect, 0.88, 0.5)], stroke);
}

/// An "x": remove.
pub fn cross(painter: &Painter, rect: Rect, color: Color32) {
    let stroke = stroke(rect, color);
    painter.line_segment([at(rect, 0.22, 0.22), at(rect, 0.78, 0.78)], stroke);
    painter.line_segment([at(rect, 0.78, 0.22), at(rect, 0.22, 0.78)], stroke);
}

/// A bin with a lid: move to the Recycle Bin.
pub fn trash(painter: &Painter, rect: Rect, color: Color32) {
    let stroke = stroke(rect, color);
    painter.line_segment([at(rect, 0.12, 0.24), at(rect, 0.88, 0.24)], stroke);
    painter.line(
        vec![
            at(rect, 0.38, 0.24),
            at(rect, 0.4, 0.1),
            at(rect, 0.6, 0.1),
            at(rect, 0.62, 0.24),
        ],
        stroke,
    );
    painter.line(
        vec![
            at(rect, 0.22, 0.24),
            at(rect, 0.28, 0.9),
            at(rect, 0.72, 0.9),
            at(rect, 0.78, 0.24),
        ],
        stroke,
    );
    painter.line_segment([at(rect, 0.42, 0.4), at(rect, 0.43, 0.74)], stroke);
    painter.line_segment([at(rect, 0.58, 0.4), at(rect, 0.57, 0.74)], stroke);
}

/// A folder: show in folder.
pub fn folder(painter: &Painter, rect: Rect, color: Color32) {
    let points = vec![
        at(rect, 0.06, 0.2),
        at(rect, 0.4, 0.2),
        at(rect, 0.5, 0.32),
        at(rect, 0.94, 0.32),
        at(rect, 0.94, 0.84),
        at(rect, 0.06, 0.84),
    ];
    painter.add(Shape::closed_line(points, stroke(rect, color)));
}

/// A box with an arrow leaving it: open.
pub fn open(painter: &Painter, rect: Rect, color: Color32) {
    let stroke = stroke(rect, color);
    painter.line(
        vec![
            at(rect, 0.44, 0.14),
            at(rect, 0.14, 0.14),
            at(rect, 0.14, 0.86),
            at(rect, 0.86, 0.86),
            at(rect, 0.86, 0.56),
        ],
        stroke,
    );
    painter.line_segment([at(rect, 0.46, 0.54), at(rect, 0.88, 0.12)], stroke);
    painter.line(
        vec![
            at(rect, 0.6, 0.12),
            at(rect, 0.88, 0.12),
            at(rect, 0.88, 0.4),
        ],
        stroke,
    );
}

/// An eye: watching.
pub fn eye(painter: &Painter, rect: Rect, color: Color32) {
    let stroke = stroke(rect, color);
    let c = rect.center();
    let (w, h) = (rect.width() / 2.0, rect.height() * 0.3);
    let mut points = Vec::new();
    for i in 0..=12 {
        let t = i as f32 / 12.0 * std::f32::consts::PI;
        points.push(c + Vec2::new(-w * t.cos(), -h * t.sin()));
    }
    for i in 1..12 {
        let t = i as f32 / 12.0 * std::f32::consts::PI;
        points.push(c + Vec2::new(w * t.cos(), h * t.sin()));
    }
    painter.add(Shape::closed_line(points, stroke));
    painter.circle_stroke(c, rect.width() * 0.13, stroke);
}

/// A picture with a mountain and a sun: images.
pub fn image(painter: &Painter, rect: Rect, color: Color32) {
    let stroke = stroke(rect, color);
    let frame = Rect::from_min_max(at(rect, 0.06, 0.16), at(rect, 0.94, 0.84));
    painter.rect_stroke(frame, rect.width() * 0.1, stroke, egui::StrokeKind::Middle);
    painter.line(
        vec![
            at(rect, 0.06, 0.7),
            at(rect, 0.32, 0.48),
            at(rect, 0.5, 0.62),
            at(rect, 0.64, 0.52),
            at(rect, 0.94, 0.74),
        ],
        stroke,
    );
    painter.circle_stroke(at(rect, 0.7, 0.34), rect.width() * 0.07, stroke);
}

/// The outline through `corners`, each a point in `rect` (see [`at`]) and
/// how far from it the line starts to round it off.
fn rounded(rect: Rect, corners: &[(f32, f32, f32)]) -> Vec<Pos2> {
    const STEPS: u8 = 6;
    let n = corners.len();
    let point = |i: usize| at(rect, corners[i % n].0, corners[i % n].1);
    let mut points = Vec::with_capacity(n * (usize::from(STEPS) + 1));
    for (i, corner) in corners.iter().enumerate() {
        let p = point(i);
        let cut = corner.2 * rect.width();
        let from = p + (point(i + n - 1) - p).normalized() * cut;
        let to = p + (point(i + 1) - p).normalized() * cut;
        points.extend((0..=STEPS).map(|step| {
            let t = f32::from(step) / f32::from(STEPS);
            from.lerp(p, t).lerp(p.lerp(to, t), t)
        }));
    }
    points
}

/// A camera: take a screenshot.
pub fn camera(painter: &Painter, rect: Rect, color: Color32) {
    let stroke = Stroke::new((rect.width() / 11.5).clamp(1.2, 2.4), color);
    let body = [
        (0.06, 0.28, 0.1),
        (0.28, 0.28, 0.06),
        (0.37, 0.14, 0.06),
        (0.63, 0.14, 0.06),
        (0.72, 0.28, 0.06),
        (0.94, 0.28, 0.1),
        (0.94, 0.84, 0.1),
        (0.06, 0.84, 0.1),
    ];
    painter.add(Shape::closed_line(rounded(rect, &body), stroke));
    painter.circle_stroke(at(rect, 0.5, 0.55), rect.width() * 0.14, stroke);
}

/// An arrow pointing down onto a line: drop.
pub fn drop(painter: &Painter, rect: Rect, color: Color32) {
    let stroke = stroke(rect, color);
    painter.line_segment([at(rect, 0.5, 0.08), at(rect, 0.5, 0.68)], stroke);
    painter.line(
        vec![
            at(rect, 0.24, 0.44),
            at(rect, 0.5, 0.7),
            at(rect, 0.76, 0.44),
        ],
        stroke,
    );
    painter.line_segment([at(rect, 0.18, 0.9), at(rect, 0.82, 0.9)], stroke);
}

/// A filled circle with a white check: done.
pub fn done(painter: &Painter, center: Pos2, radius: f32, fill: Color32) {
    painter.circle_filled(center, radius, fill);
    let r = radius;
    painter.line(
        vec![
            center + Vec2::new(-0.45 * r, 0.02 * r),
            center + Vec2::new(-0.13 * r, 0.33 * r),
            center + Vec2::new(0.45 * r, -0.3 * r),
        ],
        Stroke::new(r * 0.22, Color32::WHITE),
    );
}

/// A filled circle with a white "!": failed.
pub fn failed(painter: &Painter, center: Pos2, radius: f32, fill: Color32) {
    painter.circle_filled(center, radius, fill);
    let r = radius;
    painter.line_segment(
        [
            center + Vec2::new(0.0, -0.5 * r),
            center + Vec2::new(0.0, 0.12 * r),
        ],
        Stroke::new(r * 0.22, Color32::WHITE),
    );
    painter.circle_filled(center + Vec2::new(0.0, 0.45 * r), r * 0.13, Color32::WHITE);
}

/// A dotted circle: waiting.
pub fn waiting(painter: &Painter, center: Pos2, radius: f32, color: Color32) {
    for i in 0..12 {
        let t = i as f32 / 12.0 * std::f32::consts::TAU;
        painter.circle_filled(
            center + radius * Vec2::new(t.cos(), t.sin()),
            radius * 0.1,
            color,
        );
    }
}

/// A circle with a dash: skipped, as the files were already there.
pub fn skipped(painter: &Painter, center: Pos2, radius: f32, color: Color32) {
    let stroke = Stroke::new(radius * 0.16, color);
    painter.circle_stroke(center, radius * 0.92, stroke);
    painter.line_segment(
        [
            center - Vec2::new(0.42 * radius, 0.0),
            center + Vec2::new(0.42 * radius, 0.0),
        ],
        Stroke::new(radius * 0.2, color),
    );
}
