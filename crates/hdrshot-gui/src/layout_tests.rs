//! Draws whole pages of the app at the window sizes people use and checks
//! that nothing is cut off at the side or left out. Linux only: there the
//! platform features that touch the system (tray, shortcuts, screenshots)
//! are off, and the bundled fonts make the layout the same on every run.

use std::sync::mpsc::channel;

use egui::{Pos2, Rect, Shape, Vec2, epaint::ClippedShape};

use crate::{App, Page, Settings, adding::FORMATS, events::Events, theme, window::App as _};

/// The default window size, the smallest one and a large one.
const SIZES: [[f32; 2]; 3] = [[560.0, 640.0], [420.0, 480.0], [1200.0, 900.0]];

/// The window's margin at its sides, which every page keeps clear.
const MARGIN: f32 = 16.0;

/// A shape drawn in a frame: its text (empty for other shapes), where it
/// is, the area it is clipped to, and whether its text broke a word to
/// wrap, as it does when squeezed narrower than a word.
struct Drawn {
    text: String,
    rect: Rect,
    clip: Rect,
    broken_word: bool,
}

fn app(ctx: &egui::Context) -> App {
    theme::apply(ctx);
    ctx.all_styles_mut(|style| style.animation_time = 0.0);
    let (sender, inbox) = channel();
    let settings = Settings {
        setup: None,
        ..Settings::default()
    };
    App::with(
        ctx,
        settings,
        Events::new(sender, ctx.clone()),
        inbox,
        false,
    )
}

/// Everything drawn in a frame of `size`, once the layout has settled.
fn draw(app: &mut App, ctx: &egui::Context, size: [f32; 2]) -> Vec<Drawn> {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::from(size))),
        ..Default::default()
    };
    let mut frame = || {
        let mut output = ctx.run_ui(input.clone(), |ui| app.ui(ui));
        output.textures_delta.clear();
        let mut drawn = Vec::new();
        for ClippedShape {
            clip_rect, shape, ..
        } in output.shapes
        {
            collect(shape, clip_rect, &mut drawn);
        }
        drawn
    };
    // Each frame lays out with sizes measured in the one before.
    let mut last = frame();
    for _ in 0..10 {
        let drawn = frame();
        let rects = |d: &[Drawn]| {
            d.iter()
                .filter(|d| d.rect.is_finite())
                .map(|d| d.rect)
                .collect::<Vec<_>>()
        };
        if rects(&drawn) == rects(&last) {
            return drawn;
        }
        last = drawn;
    }
    panic!("the layout of a {size:?} window never settles");
}

fn collect(shape: Shape, clip: Rect, drawn: &mut Vec<Drawn>) {
    if let Shape::Vec(shapes) = shape {
        for shape in shapes {
            collect(shape, clip, drawn);
        }
        return;
    }
    let (text, broken_word) = if let Shape::Text(text) = &shape {
        let rows = &text.galley.rows;
        let broken = rows.windows(2).any(|pair| {
            let end = pair[0].glyphs.last().map(|g| g.chr);
            let start = pair[1].glyphs.first().map(|g| g.chr);
            !pair[0].ends_with_newline
                && end.is_some_and(char::is_alphanumeric)
                && start.is_some_and(char::is_alphanumeric)
        });
        (text.galley.text().to_owned(), broken)
    } else {
        (String::new(), false)
    };
    drawn.push(Drawn {
        text,
        rect: shape.visual_bounding_rect(),
        clip,
        broken_word,
    });
}

/// Panics if something sticks out of the side of its clip area, or into
/// the window's side margins, or a text is squeezed so narrow it breaks
/// words. Backgrounds as wide as the window, and empty
/// shapes, which have no place, are left out.
fn assert_fits(drawn: &[Drawn], size: [f32; 2]) {
    let window = Rect::from_min_size(Pos2::ZERO, Vec2::from(size));
    let inside = window.shrink2(Vec2::new(MARGIN, 0.0));
    let wrong: Vec<String> = drawn
        .iter()
        .filter(|d| d.rect.is_finite() && d.rect.width() < window.width())
        .filter_map(|d| {
            let room = d.clip.intersect(inside);
            let (text, rect) = (&d.text, d.rect);
            if d.broken_word {
                Some(format!("{text:?} at {rect:?} breaks words"))
            } else {
                (rect.left() < room.left() - 0.5 || rect.right() > room.right() + 0.5)
                    .then(|| format!("{text:?} at {rect:?}, clipped to {room:?}"))
            }
        })
        .collect();
    assert!(
        wrong.is_empty(),
        "in a {size:?} window:\n{}",
        wrong.join("\n")
    );
}

fn shows(drawn: &[Drawn], text: &str) -> bool {
    drawn.iter().any(|d| d.text == text)
}

#[test]
fn empty_window_names_every_format() {
    let ctx = egui::Context::default();
    let mut app = app(&ctx);
    for size in SIZES {
        let drawn = draw(&mut app, &ctx, size);
        assert_fits(&drawn, size);
        for format in FORMATS {
            assert!(
                shows(&drawn, format),
                "{format} missing in a {size:?} window"
            );
        }
    }
}

#[test]
fn settings_page_fits() {
    let ctx = egui::Context::default();
    let mut app = app(&ctx);
    app.page = Page::Settings;
    // Tall enough to show the whole page without scrolling.
    for [width, _] in SIZES {
        let size = [width, 3000.0];
        let drawn = draw(&mut app, &ctx, size);
        assert_fits(&drawn, size);
        assert!(shows(&drawn, "Fine-tuning"));
    }
}
