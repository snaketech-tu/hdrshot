//! Draws whole pages of the app at the window sizes people use and checks
//! that nothing is cut off at the side or left out. Linux only: there the
//! platform features that touch the system (tray, shortcuts, screenshots)
//! are off, and the bundled fonts make the layout the same on every run.

use std::sync::mpsc::channel;

use egui::{Event, Pos2, Rect, Shape, Vec2, epaint::ClippedShape};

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
    rows: usize,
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

/// Everything drawn in one frame of `size`, given `events`.
fn frame(app: &mut App, ctx: &egui::Context, size: [f32; 2], events: Vec<Event>) -> Vec<Drawn> {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::from(size))),
        events,
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| app.ui(ui));
    output.textures_delta.clear();
    let mut drawn = Vec::new();
    for ClippedShape {
        clip_rect, shape, ..
    } in output.shapes
    {
        collect(shape, clip_rect, &mut drawn);
    }
    drawn
}

/// Everything drawn in a frame of `size`, once the layout has settled.
fn draw(app: &mut App, ctx: &egui::Context, size: [f32; 2]) -> Vec<Drawn> {
    // Each frame lays out with sizes measured in the one before.
    let mut last = frame(app, ctx, size, Vec::new());
    for _ in 0..10 {
        let drawn = frame(app, ctx, size, Vec::new());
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

/// Clicks the middle of the text `label` drawn in `drawn`.
fn click(app: &mut App, ctx: &egui::Context, size: [f32; 2], drawn: &[Drawn], label: &str) {
    let pos = drawn
        .iter()
        .find(|d| d.text == label)
        .unwrap_or_else(|| panic!("no {label:?} to click"))
        .rect
        .center();
    let button = |pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(app, ctx, size, vec![Event::PointerMoved(pos)]);
    frame(app, ctx, size, vec![button(true)]);
    frame(app, ctx, size, vec![button(false)]);
}

fn collect(shape: Shape, clip: Rect, drawn: &mut Vec<Drawn>) {
    if let Shape::Vec(shapes) = shape {
        for shape in shapes {
            collect(shape, clip, drawn);
        }
        return;
    }
    let (text, broken_word, rows) = if let Shape::Text(text) = &shape {
        let rows = &text.galley.rows;
        let broken = rows.windows(2).any(|pair| {
            let end = pair[0].glyphs.last().map(|g| g.chr);
            let start = pair[1].glyphs.first().map(|g| g.chr);
            !pair[0].ends_with_newline
                && end.is_some_and(char::is_alphanumeric)
                && start.is_some_and(char::is_alphanumeric)
        });
        (text.galley.text().to_owned(), broken, rows.len())
    } else {
        (String::new(), false, 0)
    };
    drawn.push(Drawn {
        text,
        rect: shape.visual_bounding_rect(),
        clip,
        broken_word,
        rows,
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
    app.settings.shutter_sound = true;
    app.settings.shutter_sound_file = Some("custom shutter sound.wav".into());
    app.settings.region_copy_shortcut = "Ctrl+Alt+Shift+Win+F12".parse().unwrap();
    // Tall enough to show the whole page without scrolling.
    for [width, _] in SIZES {
        let size = [width, 3000.0];
        let drawn = draw(&mut app, &ctx, size);
        assert_fits(&drawn, size);
        assert!(shows(&drawn, "Fine-tuning"));
    }
}

#[test]
fn strip_menus_fit() {
    // Each menu, with a label in it that should stay on one line.
    for (chip, label) in [
        ("Format", "PNG for Discord's Electron client"),
        ("After", "Copy the last converted image"),
    ] {
        // A new app, as the first time a menu opens is when it can go wrong.
        let ctx = egui::Context::default();
        let mut app = app(&ctx);
        let size = SIZES[0];
        let drawn = draw(&mut app, &ctx, size);
        click(&mut app, &ctx, size, &drawn, chip);
        let drawn = draw(&mut app, &ctx, size);
        let shown = drawn.iter().find(|d| d.text == label);
        assert!(
            shown.is_some_and(|d| d.rows == 1),
            "{label:?} is missing or wraps in the {chip} menu"
        );
        if chip == "After" {
            // Segments keep their full padding, as on the Settings page.
            let at = |text| drawn.iter().find(|d| d.text == text).unwrap().rect;
            let gap = at("Copy smaller").left() - at("Ask").right();
            assert!(gap > 23.0, "the Over 10 MB segments are squeezed");
        }
        // The menu floats over the margins, and so does its shadow.
        let window = Rect::from_min_size(Pos2::ZERO, Vec2::from(size));
        for d in drawn.iter().filter(|d| !d.text.is_empty()) {
            assert!(
                window.contains_rect(d.rect) && !d.broken_word,
                "{:?} at {:?} is cut off in the {chip} menu",
                d.text,
                d.rect,
            );
        }
    }
}

#[test]
fn format_menu_grows_with_its_rows() {
    let ctx = egui::Context::default();
    let mut app = app(&ctx);
    let size = SIZES[0];
    // Opened narrow, with SDR only, then given the wider HDR rows.
    for label in ["Format", "SDR only", "JPEG", "HDR + SDR"] {
        let drawn = draw(&mut app, &ctx, size);
        click(&mut app, &ctx, size, &drawn, label);
    }
    let drawn = draw(&mut app, &ctx, size);
    let at = |text| drawn.iter().find(|d| d.text == text).unwrap().rect;
    let gap = at("AVIF").left() - at("PNG").right();
    assert!(gap > 23.0, "the HDR format segments are squeezed");
}

#[test]
fn star_count_shows_only_while_pointed_at() {
    for size in SIZES {
        let ctx = egui::Context::default();
        let mut app = app(&ctx);
        app.stars = Some(12345);
        let closed = draw(&mut app, &ctx, size);
        assert!(!shows(&closed, "12345"));
        let credit = |drawn: &[Drawn]| {
            let text = drawn.iter().find(|d| d.text == "by snake.tech");
            text.expect("the credit is drawn").rect
        };

        let logo = Pos2::new(MARGIN + 13.0, size[1] - MARGIN - 13.0);
        frame(&mut app, &ctx, size, vec![Event::PointerMoved(logo)]);
        let open = draw(&mut app, &ctx, size);
        assert_fits(&open, size);
        assert_eq!(credit(&open), credit(&closed));
        let count = open.iter().find(|d| d.text == "12345");
        let count = count.expect("the count is drawn").rect;
        assert!(!count.intersects(credit(&open)));

        // Moving on to the count keeps it there; leaving hides it.
        let on_count = Event::PointerMoved(count.center());
        frame(&mut app, &ctx, size, vec![on_count]);
        assert!(shows(&draw(&mut app, &ctx, size), "12345"));
        frame(&mut app, &ctx, size, vec![Event::PointerGone]);
        assert!(!shows(&draw(&mut app, &ctx, size), "12345"));
        // Where the count was, nothing opens it.
        let on_count = Event::PointerMoved(count.center());
        frame(&mut app, &ctx, size, vec![on_count]);
        assert!(!shows(&draw(&mut app, &ctx, size), "12345"));
    }
}
