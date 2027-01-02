//! The app's look: colors taken from the icon (slate and a bright blue),
//! the Inter typeface, rounded widgets, and a few shared widgets built
//! from them.

use std::sync::Arc;

use egui::{
    Color32, CornerRadius, FontData, FontFamily, FontId, RichText, Sense, Stroke, StrokeKind,
    Theme, Vec2, Visuals,
};

use crate::icons;

/// Height of buttons, segmented choices and setting rows.
pub const ROW_HEIGHT: f32 = 26.0;

const RADIUS: u8 = 7;

struct Palette {
    panel: Color32,
    card: Color32,
    extreme: Color32,
    inactive: Color32,
    hovered: Color32,
    active: Color32,
    border: Color32,
    text: Color32,
    /// Secondary text, such as hints and setting labels.
    weak: Color32,
    accent: Color32,
    error: Color32,
}

// Slate with a blue cast and the teal of the icon's sky, as flat colors.
const DARK: Palette = Palette {
    panel: Color32::from_rgb(12, 17, 24),
    card: Color32::from_rgb(20, 28, 39),
    extreme: Color32::from_rgb(8, 12, 18),
    inactive: Color32::from_rgb(29, 40, 54),
    hovered: Color32::from_rgb(39, 53, 71),
    active: Color32::from_rgb(49, 66, 87),
    border: Color32::from_rgb(33, 45, 60),
    text: Color32::from_rgb(234, 239, 245),
    weak: Color32::from_rgb(140, 154, 171),
    accent: Color32::from_rgb(36, 136, 194),
    error: Color32::from_rgb(242, 104, 96),
};

const LIGHT: Palette = Palette {
    panel: Color32::from_rgb(243, 246, 250),
    card: Color32::from_rgb(255, 255, 255),
    extreme: Color32::from_rgb(255, 255, 255),
    inactive: Color32::from_rgb(229, 236, 243),
    hovered: Color32::from_rgb(216, 227, 238),
    active: Color32::from_rgb(201, 215, 230),
    border: Color32::from_rgb(213, 222, 232),
    text: Color32::from_rgb(17, 29, 44),
    weak: Color32::from_rgb(84, 99, 118),
    accent: Color32::from_rgb(22, 114, 168),
    error: Color32::from_rgb(196, 43, 28),
};

fn visuals(base: Visuals, p: &Palette) -> Visuals {
    let mut v = base;
    let radius = CornerRadius::same(RADIUS);
    v.panel_fill = p.panel;
    v.window_fill = p.card;
    v.faint_bg_color = p.card;
    v.extreme_bg_color = p.extreme;
    v.code.bg_color = p.inactive;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(10);
    v.weak_text_color = Some(p.weak);
    v.error_fg_color = p.error;
    v.hyperlink_color = p.accent;
    v.selection.bg_fill = p.accent;
    v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
    v.slider_trailing_fill = true;
    v.collapsing_header_frame = false;
    v.indent_has_left_vline = false;

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.card;
    w.noninteractive.weak_bg_fill = p.card;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    for (state, fill) in [
        (&mut w.inactive, p.inactive),
        (&mut w.hovered, p.hovered),
        (&mut w.active, p.active),
        (&mut w.open, p.hovered),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::NONE;
        state.fg_stroke.color = p.text;
        state.expansion = 0.0;
    }
    w.hovered.bg_stroke = Stroke::new(1.0, p.border);
    // Pressed and keyboard-focused widgets get an accent outline, so Tab
    // shows where it is.
    w.active.bg_stroke = Stroke::new(1.5, p.accent);
    for state in [
        &mut w.noninteractive,
        &mut w.inactive,
        &mut w.hovered,
        &mut w.active,
        &mut w.open,
    ] {
        state.corner_radius = radius;
    }
    v
}

/// The family of [`semibold`].
const SEMIBOLD: &str = "semibold";

/// Inter for all text, in a regular and a semibold weight. Both are
/// subsets with the Latin letters, and digits of equal width so counts
/// don't jiggle; other characters, such as Cyrillic or Chinese file names,
/// come from egui's fonts and the system's.
fn fonts() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    for (name, data) in [
        (
            "Inter",
            &include_bytes!("../assets/fonts/Inter-Regular.ttf")[..],
        ),
        (
            "Inter SemiBold",
            &include_bytes!("../assets/fonts/Inter-SemiBold.ttf")[..],
        ),
    ] {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(data)));
    }
    let proportional = fonts.families.entry(FontFamily::Proportional).or_default();
    let fallbacks = proportional.clone();
    proportional.insert(0, "Inter".to_owned());
    let mut semibold = vec!["Inter SemiBold".to_owned()];
    semibold.extend(fallbacks);
    fonts
        .families
        .insert(FontFamily::Name(SEMIBOLD.into()), semibold);
    fonts
}

/// Inter SemiBold, for titles, headings and the main button.
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

/// Sets the fonts, colors and spacing for both the dark and light theme;
/// the system's choice decides which one shows.
pub fn apply(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    ctx.set_visuals_of(Theme::Dark, visuals(Visuals::dark(), &DARK));
    ctx.set_visuals_of(Theme::Light, visuals(Visuals::light(), &LIGHT));
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = Vec2::new(8.0, 8.0);
        style.spacing.button_padding = Vec2::new(12.0, 4.0);
        style.spacing.interact_size.y = ROW_HEIGHT - 4.0;
        style.spacing.menu_margin = egui::Margin::same(8);
        style.interaction.selectable_labels = false;
    });
}

/// The accent color of the current theme.
pub fn accent(ui: &egui::Ui) -> Color32 {
    ui.visuals().selection.bg_fill
}

/// A rounded card holding a group of controls.
pub fn card<R>(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let visuals = ui.visuals();
    egui::Frame::new()
        .fill(visuals.faint_bg_color)
        .stroke(visuals.widgets.noninteractive.bg_stroke)
        .corner_radius(12.0)
        .inner_margin(egui::Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add_contents(ui)
        })
        .inner
}

/// The label of a setting row, vertically centered on the row's controls.
pub fn row_label(ui: &mut egui::Ui, text: &str) {
    ui.allocate_ui_with_layout(
        Vec2::new(0.0, ROW_HEIGHT),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| ui.label(RichText::new(text).color(ui.visuals().weak_text_color())),
    );
}

/// A setting's control followed by an [`info_icon`] that explains it, the
/// one way settings show their explanations: hovering the icon shows it,
/// clicking it keeps it open. The control's text wraps where the row is too
/// narrow, leaving room for the icon, unless `ui` sets how text wraps: in
/// a grid column other than the last, which is as wide as it was last frame,
/// wrapping text would only get narrower. Returns what `add` returns.
pub fn explained<R>(ui: &mut egui::Ui, text: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.horizontal(|ui| {
        let icon = info_icon_size(ui) + ui.spacing().item_spacing.x;
        let inner = ui
            .scope(|ui| {
                ui.set_max_width(ui.available_width() - icon);
                if !sizes_to_content(ui) {
                    let wrap = &mut ui.style_mut().wrap_mode;
                    wrap.get_or_insert(egui::TextWrapMode::Wrap);
                }
                add(ui)
            })
            .inner;
        info_icon(ui, text);
        inner
    })
    .inner
}

/// Whether `ui` takes the size of what is put in it, so controls should
/// take the room they want rather than fit the width left: in a sizing
/// pass, which measures them, and in a menu (in the foreground), where
/// the width left is only what the content took last frame.
fn sizes_to_content(ui: &egui::Ui) -> bool {
    ui.is_sizing_pass() || ui.layer_id().order == egui::Order::Foreground
}

/// How wide an [`info_icon`] is.
pub fn info_icon_size(ui: &egui::Ui) -> f32 {
    ui.spacing().interact_size.y.min(16.0)
}

/// A small "i" in a circle, drawn rather than taken from a font, that
/// explains something: hovering it shows `text` as a tooltip, and clicking
/// it shows `text` in a box that stays until the next click elsewhere.
///
/// The box keeps its open state itself rather than in egui's memory, which
/// holds one open popup at a time: opening it there closed the settings
/// menu the icon sits in. It also counts as that menu's open submenu, so
/// the click that closes the box leaves the menu open.
pub fn info_icon(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let size = info_icon_size(ui);
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let popup_id = response.id.with("info");
    let mut open = ui.data(|d| d.get_temp::<bool>(popup_id).unwrap_or(false));
    if response.clicked() {
        open = !open;
    }
    let shown = egui::Popup::from_response(&response)
        .id(popup_id)
        .open_bool(&mut open)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .width(320.0)
        .show(|ui| ui.label(text))
        .is_some();
    if shown {
        egui::containers::menu::MenuState::from_id(ui.ctx(), ui.layer_id().id, |menu| {
            menu.open_item = Some(popup_id);
        });
    }
    ui.data_mut(|d| d.insert_temp(popup_id, open));
    focus_ring(ui, &response, size / 2.0);
    let color = if response.hovered() || open {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let painter = ui.painter();
    painter.circle_stroke(rect.center(), size / 2.0 - 1.0, Stroke::new(1.2, color));
    let x = rect.center().x;
    painter.circle_filled(
        egui::pos2(x, rect.center().y - size * 0.2),
        size * 0.07,
        color,
    );
    painter.line_segment(
        [
            egui::pos2(x, rect.center().y - size * 0.05),
            egui::pos2(x, rect.center().y + size * 0.25),
        ],
        Stroke::new(1.5, color),
    );
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if open {
        response
    } else {
        response.on_hover_text(text)
    }
}

/// The main action: filled with the accent color, white text.
pub fn primary_button(text: &str) -> egui::Button<'static> {
    egui::Button::new(
        RichText::new(text.to_owned())
            .font(semibold(14.5))
            .color(Color32::WHITE),
    )
    .min_size(Vec2::new(150.0, BIG_HEIGHT))
    .corner_radius(9.0)
}

/// A button as large as [`primary_button`], without the accent fill.
pub fn secondary_button(text: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text.to_owned()).font(semibold(14.5)))
        .min_size(Vec2::new(90.0, BIG_HEIGHT))
        .corner_radius(9.0)
}

/// Height of the main button and those beside it.
pub const BIG_HEIGHT: f32 = 34.0;

/// A wide button-shaped progress bar: the accent fills it from the left as
/// `fraction` grows, and `text` shows white over the filled part.
pub fn progress_bar(ui: &mut egui::Ui, width: f32, fraction: f32, text: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, BIG_HEIGHT), Sense::hover());
    let accent = accent(ui);
    let text_color = ui.visuals().strong_text_color();
    let painter = ui.painter();
    painter.rect_filled(rect, 8.0, accent.gamma_multiply(0.22));
    let split = rect.left() + rect.width() * fraction.clamp(0.0, 1.0);
    let filled = rect.with_max_x(split);
    if filled.width() > 0.5 {
        painter
            .with_clip_rect(filled)
            .rect_filled(rect, 8.0, accent);
    }
    let galley = painter.layout_no_wrap(text.to_owned(), semibold(14.0), Color32::PLACEHOLDER);
    let pos = rect.center() - galley.size() / 2.0;
    painter
        .with_clip_rect(filled)
        .galley_with_override_text_color(pos, galley.clone(), Color32::WHITE);
    painter
        .with_clip_rect(rect.with_min_x(split))
        .galley_with_override_text_color(pos, galley, text_color);
    response
}

/// The outline around a custom widget that has keyboard focus.
pub fn focus_ring(ui: &egui::Ui, response: &egui::Response, radius: f32) {
    if response.has_focus() {
        ui.painter().rect_stroke(
            response.rect.expand(2.0),
            radius + 2.0,
            Stroke::new(1.5, accent(ui)),
            StrokeKind::Outside,
        );
    }
}

/// Applies [`primary_button`]'s accent fill, which needs the theme.
pub fn primary(ui: &egui::Ui, button: egui::Button<'static>) -> egui::Button<'static> {
    button.fill(accent(ui))
}

/// Room on each side of a segment's label, and the least it shrinks to
/// where the segments don't fit.
const SEGMENT_PAD: f32 = 12.0;
const MIN_SEGMENT_PAD: f32 = 6.0;

fn segment_galleys<'a>(
    ui: &egui::Ui,
    labels: impl Iterator<Item = &'a str>,
) -> Vec<Arc<egui::Galley>> {
    let font = FontId::proportional(13.5);
    labels
        .map(|label| {
            ui.painter()
                .layout_no_wrap(label.to_owned(), font.clone(), Color32::PLACEHOLDER)
        })
        .collect()
}

fn segments_width(galleys: &[Arc<egui::Galley>], pad: f32) -> f32 {
    galleys.iter().map(|g| g.size().x + 2.0 * pad).sum::<f32>() + 4.0
}

/// The room on each side of the labels that fits the segments in `width`.
fn segment_pad(galleys: &[Arc<egui::Galley>], width: f32) -> f32 {
    let room = width - segments_width(galleys, 0.0);
    (room / (2.0 * galleys.len() as f32)).clamp(MIN_SEGMENT_PAD, SEGMENT_PAD)
}

/// How wide [`segmented`] is with these labels.
/// A drop-down that sets `value` to one of `choices`, each shown as
/// `label` names it.
pub fn dropdown<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    id: &str,
    value: &mut T,
    choices: impl IntoIterator<Item = T>,
    label: impl Fn(T) -> String,
) -> egui::Response {
    egui::ComboBox::from_id_salt(id)
        .selected_text(label(*value))
        .show_ui(ui, |ui| {
            for choice in choices {
                ui.selectable_value(value, choice, label(choice));
            }
        })
        .response
}

pub fn segmented_width<'a>(ui: &egui::Ui, labels: impl IntoIterator<Item = &'a str>) -> f32 {
    segments_width(&segment_galleys(ui, labels.into_iter()), SEGMENT_PAD)
}

/// One of several choices, shown as a row of joined segments with the
/// chosen one filled. Returns whether the choice changed.
pub fn segmented<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    value: &mut T,
    options: &[(T, &str, &str)],
) -> bool {
    let galleys = segment_galleys(ui, options.iter().map(|(_, label, _)| *label));
    let pad = if sizes_to_content(ui) {
        SEGMENT_PAD
    } else {
        segment_pad(&galleys, ui.available_width())
    };
    let width = segments_width(&galleys, pad);
    let base_id = ui.next_auto_id();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, ROW_HEIGHT), Sense::hover());
    let enabled = ui.is_enabled();
    let visuals = ui.visuals().clone();
    ui.painter().rect(
        rect,
        RADIUS,
        visuals.widgets.inactive.bg_fill,
        Stroke::NONE,
        StrokeKind::Inside,
    );
    let mut changed = false;
    let mut x = rect.left() + 2.0;
    for (index, ((option, _, hint), galley)) in options.iter().zip(galleys).enumerate() {
        let segment = egui::Rect::from_min_size(
            egui::pos2(x, rect.top() + 2.0),
            Vec2::new(galley.size().x + 2.0 * pad, ROW_HEIGHT - 4.0),
        );
        x = segment.right();
        let id = base_id.with(index);
        let mut response = ui.interact(segment, id, Sense::click());
        // An empty hint: the row explains the choices with an (i) instead.
        if !hint.is_empty() {
            response = response.on_hover_text(*hint);
        }
        focus_ring(ui, &response, f32::from(RADIUS - 2));
        let selected = *value == *option;
        if response.clicked() && !selected {
            *value = *option;
            changed = true;
        }
        let t = fade(ui, id, response.hovered() && enabled);
        let fill = if selected {
            visuals.selection.bg_fill
        } else {
            visuals.widgets.hovered.bg_fill.gamma_multiply(t)
        };
        let mut text = if selected {
            Color32::WHITE
        } else {
            visuals.text_color()
        };
        if !enabled {
            text = text.gamma_multiply(0.45);
        }
        let painter = ui.painter();
        painter.rect_filled(segment, RADIUS - 2, fill);
        painter.galley_with_override_text_color(
            segment.center() - galley.size() / 2.0,
            galley,
            text,
        );
    }
    changed
}

/// A square button with a drawn icon (see [`icons`]), as the bundled
/// fonts have no icon glyphs.
pub fn icon_button(ui: &mut egui::Ui, paint: icons::Icon) -> egui::Response {
    let size = Vec2::splat(ROW_HEIGHT + 4.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let t = fade(ui, response.id, response.hovered());
    let visuals = ui.visuals();
    let fill = mix(
        visuals.widgets.inactive.bg_fill,
        visuals.widgets.hovered.bg_fill,
        t,
    );
    let color = mix(visuals.text_color(), visuals.strong_text_color(), t);
    ui.painter().rect_filled(rect, RADIUS, fill);
    paint(ui.painter(), rect.shrink(8.0), color);
    focus_ring(ui, &response, f32::from(RADIUS));
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The camera button: an [`icon_button`] filled with the warm yellow of
/// the icon's sun, so taking a screenshot is the action that stands out.
pub fn capture_button(ui: &mut egui::Ui, paint: icons::Icon) -> egui::Response {
    let size = Vec2::splat(ROW_HEIGHT + 4.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let t = fade(ui, response.id, response.hovered());
    let (fill, hover) = if ui.visuals().dark_mode {
        (
            Color32::from_rgb(242, 204, 104),
            Color32::from_rgb(250, 220, 140),
        )
    } else {
        (
            Color32::from_rgb(240, 196, 76),
            Color32::from_rgb(228, 180, 52),
        )
    };
    let ink = Color32::from_rgb(46, 36, 10);
    let mut fill = mix(fill, hover, t);
    if response.is_pointer_button_down_on() {
        fill = mix(fill, ink, 0.15);
    }
    ui.painter().rect_filled(rect, RADIUS, fill);
    // Larger than other buttons' icons, as it has more detail.
    paint(ui.painter(), rect.shrink(6.0), ink);
    focus_ring(ui, &response, f32::from(RADIUS));
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A small icon button without a background until hovered, for the
/// actions on a file's row.
pub fn small_icon_button(ui: &mut egui::Ui, paint: icons::Icon) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
    let t = fade(ui, response.id, response.hovered());
    let visuals = ui.visuals();
    if t > 0.0 {
        ui.painter()
            .rect_filled(rect, 6.0, visuals.widgets.hovered.bg_fill.gamma_multiply(t));
    }
    let color = mix(visuals.text_color(), visuals.strong_text_color(), t);
    paint(ui.painter(), rect.shrink(6.0), color);
    focus_ring(ui, &response, 6.0);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A button with a drawn icon before its text.
pub fn icon_text_button(ui: &mut egui::Ui, paint: icons::Icon, text: &str) -> egui::Response {
    let font = FontId::proportional(13.5);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER);
    let icon = 12.0;
    let size = Vec2::new(galley.size().x + icon + 6.0 + 20.0, ROW_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let enabled = ui.is_enabled();
    let t = fade(ui, response.id, response.hovered() && enabled);
    let visuals = ui.visuals();
    let fill = mix(
        visuals.widgets.inactive.bg_fill,
        visuals.widgets.hovered.bg_fill,
        t,
    );
    let mut color = visuals.text_color();
    if !enabled {
        color = color.gamma_multiply(0.45);
    }
    let painter = ui.painter();
    painter.rect_filled(rect, RADIUS, fill);
    let icon_rect = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 10.0 + icon / 2.0, rect.center().y),
        Vec2::splat(icon),
    );
    paint(painter, icon_rect, color);
    let text_pos = egui::pos2(
        icon_rect.right() + 6.0,
        rect.center().y - galley.size().y / 2.0,
    );
    painter.galley_with_override_text_color(text_pos, galley, color);
    focus_ring(ui, &response, f32::from(RADIUS));
    response
}

/// The heading above a card of settings.
pub fn section(ui: &mut egui::Ui, text: &str) {
    ui.add_space(14.0);
    ui.label(
        RichText::new(text)
            .font(semibold(15.0))
            .color(ui.visuals().strong_text_color()),
    );
}

/// A checkbox whose box has a visible edge, so an unticked one stands out
/// from the card (at least 3:1 contrast, as WCAG asks of controls); the
/// theme's other widgets have no edge.
pub fn checkbox(
    ui: &mut egui::Ui,
    checked: &mut bool,
    text: impl Into<egui::WidgetText>,
) -> egui::Response {
    ui.add(checkbox_widget(checked, text))
}

/// [`checkbox`] as a widget, for `ui.add_enabled`.
pub fn checkbox_widget<'a>(
    checked: &'a mut bool,
    text: impl Into<egui::WidgetText> + 'a,
) -> impl egui::Widget + 'a {
    let text = text.into();
    move |ui: &mut egui::Ui| {
        ui.scope(|ui| {
            let edge = if ui.visuals().dark_mode {
                Color32::from_rgb(110, 126, 148)
            } else {
                Color32::from_rgb(122, 136, 154)
            };
            let w = &mut ui.visuals_mut().widgets;
            w.inactive.bg_stroke = Stroke::new(1.0, edge);
            w.hovered.bg_stroke = Stroke::new(1.0, edge);
            ui.add(egui::Checkbox::new(checked, text))
        })
        .inner
    }
}

/// A smaller heading for a card within a section of the Settings page.
pub fn subsection(ui: &mut egui::Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(
        RichText::new(text)
            .font(semibold(12.5))
            .color(ui.visuals().weak_text_color()),
    );
}

/// How long hover effects take to fade in and out, in seconds.
const FADE: f32 = 0.12;

/// How long the Settings page takes to slide in or out, in seconds.
const SLIDE: f32 = 0.18;

/// How far the widget `id` has faded towards its hovered look, from 0 to 1.
pub fn fade(ui: &egui::Ui, id: egui::Id, hovered: bool) -> f32 {
    ui.ctx()
        .animate_bool_with_time(id.with("hover fade"), hovered, motion(ui.ctx(), FADE))
}

/// How far the page `id` has slid in, from 0 (gone) to 1 (in place),
/// easing out. egui repaints only while it moves.
pub fn slide(ctx: &egui::Context, id: egui::Id, shown: bool) -> f32 {
    ctx.animate_bool_with_time_and_easing(
        id,
        shown,
        motion(ctx, SLIDE),
        egui::emath::easing::cubic_out,
    )
}

/// How long the GitHub badge takes to open or close, in seconds.
const REVEAL: f32 = 0.15;

/// How far the widget `id` has opened to show more, from 0 to 1, easing out.
pub fn reveal(ctx: &egui::Context, id: egui::Id, open: bool) -> f32 {
    ctx.animate_bool_with_time_and_easing(
        id,
        open,
        motion(ctx, REVEAL),
        egui::emath::easing::cubic_out,
    )
}

/// `seconds`, or none when animations are off.
fn motion(ctx: &egui::Context, seconds: f32) -> f32 {
    if ctx.global_style().animation_time > 0.0 {
        seconds
    } else {
        0.0
    }
}

/// Turns animations, popups' fades included, on or off as the system's
/// setting says: on Windows, "Animation effects" in Settings,
/// Accessibility, Visual effects.
pub fn sync_motion(ctx: &egui::Context) {
    let time = if animations_on() { 1.0 / 12.0 } else { 0.0 };
    ctx.all_styles_mut(|style| style.animation_time = time);
}

#[cfg(windows)]
fn animations_on() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
    };
    let mut on = 1i32;
    // SAFETY: the call writes one BOOL to the pointer, which lives
    // through it.
    let ok =
        unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0) };
    ok == 0 || on != 0
}

#[cfg(not(windows))]
fn animations_on() -> bool {
    true
}

/// The color `t` of the way from `a` to `b`.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    a.lerp_to_gamma(b, t.clamp(0.0, 1.0))
}

/// A raised surface, such as a file's row or a screenshot's tile: `fill`
/// with a hairline edge in `edge`. In the dark theme a faint light line
/// along the top edge lifts it off the window; in the light theme a small
/// shadow does.
pub fn surface(
    painter: &egui::Painter,
    rect: egui::Rect,
    radius: f32,
    fill: Color32,
    edge: Color32,
    dark: bool,
) {
    if !dark {
        let shadow = egui::Shadow {
            offset: [0, 1],
            blur: 3,
            spread: 0,
            color: Color32::from_black_alpha(14),
        };
        painter.add(shadow.as_shape(rect, radius));
    }
    painter.rect(
        rect,
        radius,
        fill,
        Stroke::new(1.0, edge),
        StrokeKind::Inside,
    );
    if dark {
        let y = rect.top() + 1.5;
        painter.line_segment(
            [
                egui::pos2(rect.left() + radius, y),
                egui::pos2(rect.right() - radius, y),
            ],
            Stroke::new(1.0, Color32::from_white_alpha(7)),
        );
    }
}

/// One part of a [`strip`]: a small label over its value.
pub struct StripItem {
    pub label: &'static str,
    pub value: String,
    /// Shows the value in the accent color, for settings that need a look.
    pub accented: bool,
    /// Its menu is open.
    pub open: bool,
}

/// Space left and right of a [`strip`] part's text.
const STRIP_PAD: f32 = 10.0;

/// Height of a [`strip`].
pub const STRIP_HEIGHT: f32 = 42.0;

/// A row of settings in one rounded box, split by thin lines, each part a
/// small label over its value; each part is a button. The parts share the
/// width equally, and values too long for their part end in "…".
pub fn strip(ui: &mut egui::Ui, items: &[StripItem]) -> Vec<egui::Response> {
    let enabled = ui.is_enabled();
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, STRIP_HEIGHT), Sense::hover());
    let base_id = ui.scope_id().with("strip");
    // Every part gets the same width, whatever its value says, so that
    // changing a setting doesn't move the parts or the menu open above
    // one; a value too long for its part is cut short with "…".
    let count = items.len().max(1);
    let share = (width / count as f32).floor();
    let mut widths = vec![share; count];
    // The last one takes what rounding down left over.
    widths[count - 1] = width - share * (count - 1) as f32;
    let visuals = ui.visuals().clone();
    let edge = visuals.widgets.noninteractive.bg_stroke.color;
    let radius = 10.0;
    surface(
        ui.painter(),
        rect,
        radius,
        visuals.faint_bg_color,
        edge,
        visuals.dark_mode,
    );
    let mut responses = Vec::new();
    let mut x = rect.left();
    let count = items.len();
    for (index, (item, w)) in items.iter().zip(widths).enumerate() {
        let part = egui::Rect::from_min_size(egui::pos2(x, rect.top()), Vec2::new(w, STRIP_HEIGHT));
        x += w;
        let response = ui.interact(part, base_id.with(index), Sense::click());
        let t = fade(
            ui,
            response.id,
            (response.hovered() && enabled) || item.open,
        );
        let corner = |first: bool, last: bool| CornerRadius {
            nw: if first { radius as u8 } else { 0 },
            sw: if first { radius as u8 } else { 0 },
            ne: if last { radius as u8 } else { 0 },
            se: if last { radius as u8 } else { 0 },
        };
        let painter = ui.painter();
        if t > 0.0 {
            painter.rect_filled(
                part.shrink(1.0),
                corner(index == 0, index + 1 == count),
                visuals.widgets.hovered.bg_fill.gamma_multiply(t),
            );
        }
        if index > 0 {
            painter.line_segment(
                [
                    egui::pos2(part.left(), part.top() + 9.0),
                    egui::pos2(part.left(), part.bottom() - 9.0),
                ],
                Stroke::new(1.0, edge),
            );
        }
        let cut = strip_text(ui, part, item, enabled);
        focus_ring(ui, &response, 6.0);
        // The whole value, when its part is too narrow to show it.
        let response = if cut {
            response.on_hover_text(&item.value)
        } else {
            response
        };
        responses.push(response.on_hover_cursor(egui::CursorIcon::PointingHand));
    }
    responses
}

/// A [`strip`] part's label over its value, the value cut short with "…"
/// when too long; whether it was.
fn strip_text(ui: &egui::Ui, part: egui::Rect, item: &StripItem, enabled: bool) -> bool {
    let pad = STRIP_PAD;
    let visuals = ui.visuals();
    let painter = ui.painter();
    let mut weak = visuals.weak_text_color();
    let mut value = if item.accented {
        visuals.selection.bg_fill
    } else {
        visuals.text_color()
    };
    if !enabled {
        weak = weak.gamma_multiply(0.45);
        value = value.gamma_multiply(0.45);
    }
    let max = (part.width() - 2.0 * pad).max(10.0);
    let elided = |text: &str, font: &FontId, color: Color32| {
        let mut job =
            egui::text::LayoutJob::simple_singleline(text.to_owned(), font.clone(), color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(max);
        painter.layout_job(job)
    };
    let label = elided(item.label, &FontId::proportional(10.5), weak);
    let shown = elided(&item.value, &FontId::proportional(12.5), value);
    let top = part.center().y - (label.size().y + 1.0 + shown.size().y) / 2.0;
    painter.galley(egui::pos2(part.left() + pad, top), label.clone(), weak);
    let cut = shown.elided;
    painter.galley(
        egui::pos2(part.left() + pad, top + label.size().y + 1.0),
        shown,
        value,
    );
    cut
}
