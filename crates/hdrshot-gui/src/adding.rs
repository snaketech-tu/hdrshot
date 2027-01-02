//! Adding files: the drop area of the empty window with its tip, the
//! toolbar above the list, and the overlay shown while files are dragged
//! over the window.

use super::{
    App, Color32, Entry, INPUT_EXTENSIONS, Path, PathBuf, RichText, Sense, Status, Stroke,
    StrokeKind, Thumb, Vec2, View, dashed_outline, dragout, icons, images, input_info, startup,
    theme, tray, watching,
};

/// The input formats, named on the empty window's drop area.
pub(crate) const FORMATS: [&str; 8] = [
    "JPEG XR",
    "HDR JPEG",
    "HEIC",
    "HDR AVIF",
    "OpenEXR",
    "Radiance HDR",
    "JPEG XL",
    "HDR PNG",
];

/// Names of the tips under the empty drop area, kept in the settings once
/// hidden.
pub(crate) const WATCH_TIP: &str = "watch-folder";
const SCREENSHOT_TIP: &str = "screenshots";

/// A tip under the empty drop area. Only one shows at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tip {
    /// How to take screenshots. `offer_tray` adds a button that keeps
    /// hdrshot in the tray and starts it with Windows, so the shortcut is
    /// always ready.
    Screenshot { offer_tray: bool },
    /// Watching the folder Game Bar saves screenshots in.
    Watch,
}

impl Tip {
    /// Its name in the settings once hidden.
    const fn name(self) -> &'static str {
        match self {
            Self::Screenshot { .. } => SCREENSHOT_TIP,
            Self::Watch => WATCH_TIP,
        }
    }
}

/// The first of `tips` that isn't `hidden`.
fn choose_tip(hidden: &[String], tips: impl IntoIterator<Item = Option<Tip>>) -> Option<Tip> {
    tips.into_iter()
        .flatten()
        .find(|tip| !hidden.iter().any(|h| h == tip.name()))
}

/// Smallest height of the empty window's drop area, which fits its text.
const MIN_DROP_HEIGHT: f32 = 180.0;

/// Each file of `paths` once, however spelled, with its row among `rows`
/// if it has one there. Each path is read once, so thousands of files on
/// thousands of rows take no time.
fn rows_of<'a>(
    rows: impl Iterator<Item = &'a Path>,
    paths: Vec<PathBuf>,
) -> Vec<(PathBuf, Option<usize>)> {
    use hdrshot_core::capture::lexical;
    // A row of the list, or a file of `paths` taken already.
    let mut known: std::collections::HashMap<PathBuf, Option<usize>> = rows
        .enumerate()
        .map(|(i, row)| (lexical(row), Some(i)))
        .collect();
    let mut found = Vec::new();
    for path in paths {
        let row = known.entry(lexical(&path)).or_insert(Some(usize::MAX));
        match row.take() {
            Some(usize::MAX) => found.push((path, None)),
            Some(i) => found.push((path, Some(i))),
            // Reported twice: taken once.
            None => {}
        }
    }
    found
}

impl App {
    pub(crate) fn add_paths(&mut self, paths: impl IntoIterator<Item = PathBuf>) {
        let mut skipped = 0;
        let mut files = Vec::new();
        for path in paths {
            // Added files show at once, even from the Screenshots view.
            self.settings.view = View::Files;
            if path.is_dir() {
                files.extend(hdrshot_core::find_inputs(&path, true));
            } else if hdrshot_core::is_supported(&path) {
                files.push(path);
            } else {
                skipped += 1;
            }
        }
        self.add_files(files);
        self.notice = (skipped > 0).then(|| {
            format!(
                "Skipped {skipped} file{} that {} not a supported image.",
                if skipped == 1 { "" } else { "s" },
                if skipped == 1 { "is" } else { "are" }
            )
        });
    }

    /// Adds the files at `paths` that aren't in the list yet, each once,
    /// however spelled; the rows of all of them.
    pub(crate) fn add_files(&mut self, paths: Vec<PathBuf>) -> Vec<usize> {
        let rows = rows_of(self.files.iter().map(|e| e.path.as_path()), paths);
        rows.into_iter()
            .map(|(path, row)| {
                row.unwrap_or_else(|| {
                    let size = hdrshot_core::input::dimensions(&path).ok();
                    let bytes = std::fs::metadata(&path).ok().map(|m| m.len());
                    self.previews.request(&path);
                    self.files.push(Entry {
                        info: input_info(&path, size, bytes),
                        path,
                        status: Status::Waiting,
                        size,
                        saved: String::new(),
                        thumb: Thumb::Loading,
                        original_gone: false,
                    });
                    self.files.len() - 1
                })
            })
            .collect()
    }

    /// Asks for images with the system's file dialog and adds them.
    pub(crate) fn choose_files(&mut self) {
        if let Some(paths) = rfd::FileDialog::new()
            .set_title("Choose HDR images")
            .add_filter("HDR images", &INPUT_EXTENSIONS)
            .pick_files()
        {
            self.add_paths(paths);
        }
    }

    /// The empty window: a large drop area, with a tip under it until it
    /// is followed or hidden.
    pub(crate) fn empty_ui(&mut self, ui: &mut egui::Ui) {
        // The drop area takes what the tip leaves. The tip's text can wrap,
        // so its height is only known once laid out: it is remembered, and
        // when it changes, the pass is redone. In a window too short for
        // both, only the drop area shows.
        let tip_id = egui::Id::unique("empty window tip height");
        let tip_height = ui.data(|d| d.get_temp::<f32>(tip_id)).unwrap_or_default();
        let available = ui.available_height();
        let tip = self
            .current_tip()
            .filter(|_| available - tip_height >= MIN_DROP_HEIGHT);
        let reserved = if tip.is_some() { tip_height } else { 0.0 };
        self.drop_area(ui, (available - reserved).max(MIN_DROP_HEIGHT));
        let top = ui.cursor().top();
        match tip {
            Some(Tip::Screenshot { offer_tray }) => self.screenshot_tip(ui, offer_tray),
            Some(Tip::Watch) => self.watch_tip(ui),
            None => return,
        }
        let used = ui.cursor().top() - top;
        if (used - tip_height).abs() > 0.5 {
            ui.data_mut(|d| d.insert_temp(tip_id, used));
            ui.ctx().request_discard("the tip's height changed");
        }
    }

    /// The tip that applies and isn't hidden, if any: the screenshot one
    /// first, since a new user can't find the shortcut alone, then the
    /// watch folder one.
    fn current_tip(&self) -> Option<Tip> {
        let s = &self.settings;
        let always_running = s.tray && (s.start_with_windows || !startup::SUPPORTED);
        let screenshot = Tip::Screenshot {
            offer_tray: tray::SUPPORTED && !always_running,
        };
        choose_tip(
            &s.hidden_tips,
            [
                self.shortcut_name().is_some().then_some(screenshot),
                self.watch_tip_applies().then_some(Tip::Watch),
            ],
        )
    }

    /// Whether the watch folder tip applies: not once watching is on or
    /// another folder is chosen to watch.
    fn watch_tip_applies(&self) -> bool {
        let folders = watching::capture_folders();
        !self.settings.watch
            && !folders.is_empty()
            && self
                .settings
                .watch_dir
                .as_ref()
                .is_none_or(|dir| folders.iter().any(|f| &f.dir == dir))
    }

    /// The first-start card: how to take screenshots, and that the
    /// shortcut needs hdrshot running, with an offer to keep it running.
    fn screenshot_tip(&mut self, ui: &mut egui::Ui, offer_tray: bool) {
        let Some(keys) = self.shortcut_name() else {
            return;
        };
        let text = if offer_tray {
            format!(
                "Press {keys} in a game to save an HDR screenshot. The shortcut \
                 only works while hdrshot runs, so keep it in the tray to have it \
                 ready."
            )
        } else {
            format!(
                "Press {keys} in a game to save an HDR screenshot. The shortcut \
                 only works while hdrshot runs, open or in the tray."
            )
        };
        let buttons: &[&str] = if offer_tray {
            &["Keep in tray and start with Windows", "Not now"]
        } else {
            &["Got it"]
        };
        match stacked_tip(
            ui,
            icons::camera,
            "Take HDR screenshots",
            &text,
            buttons,
            true,
        ) {
            Some(0) if offer_tray => {
                let ctx = ui.ctx().clone();
                self.settings.tray = true;
                // The same as turning both on in Settings.
                let started = !startup::SUPPORTED || {
                    self.settings.start_with_windows = true;
                    self.apply_start_with_windows(&ctx)
                };
                if started {
                    self.show_toast(
                        "hdrshot now starts with Windows and stays in the tray".into(),
                        &ctx,
                    );
                }
                self.settings.hidden_tips.push(SCREENSHOT_TIP.into());
            }
            Some(_) => self.settings.hidden_tips.push(SCREENSHOT_TIP.into()),
            None => {}
        }
    }

    /// The tip offering to watch the folder Game Bar saves screenshots in.
    fn watch_tip(&mut self, ui: &mut egui::Ui) {
        let Some(folder) = watching::capture_folders().first() else {
            return;
        };
        match tip(
            ui,
            icons::eye,
            &format!("Watch the {} folder", folder.app),
            &format!(
                "Convert new {} screenshots as soon as you take them, while \
                 hdrshot is open.",
                folder.app
            ),
            "Turn on",
        ) {
            Some(true) => {
                let ctx = ui.ctx().clone();
                self.show_toast(format!("Watching {}", folder.dir.display()), &ctx);
                self.settings.watch_dir = Some(folder.dir.clone());
                self.settings.watch = true;
            }
            Some(false) => self.settings.hidden_tips.push(WATCH_TIP.into()),
            None => {}
        }
    }

    /// The large drop area of the empty window, which opens the file dialog
    /// when clicked.
    fn drop_area(&mut self, ui: &mut egui::Ui, height: f32) {
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), "Choose files")
        });
        let visuals = ui.visuals();
        let accent = visuals.selection.bg_fill;
        let highlighted = response.hovered() || response.has_focus();
        let painter = ui.painter();
        painter.rect_filled(rect, 16.0, visuals.faint_bg_color);
        if highlighted {
            painter.rect_filled(rect, 16.0, accent.gamma_multiply(0.10));
            painter.rect_stroke(rect, 16.0, Stroke::new(1.5, accent), StrokeKind::Inside);
        } else {
            let stroke = Stroke::new(1.5, accent.gamma_multiply(0.48));
            dashed_outline(painter, rect.shrink(1.0), 16.0, stroke);
        }

        // Leave room for wrapped format tags and hide the logo first on short windows.
        let painter = &painter.with_clip_rect(rect);
        let tags = FormatTags::new(painter, visuals, rect.width());
        let extra = tags.extra_height();
        let spacious = height >= 260.0 + extra;
        let offset = if spacious { 18.0 } else { 52.0 };
        let mut center = rect.center() - Vec2::new(0.0, offset + extra / 2.0);
        center.y = center.y.max(rect.top() + 20.0);
        if spacious {
            painter.image(
                self.logo.id(),
                egui::Rect::from_center_size(center - Vec2::new(0.0, 52.0), Vec2::splat(54.0)),
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        painter.text(
            center,
            egui::Align2::CENTER_CENTER,
            "Drop HDR images or folders here",
            theme::semibold(18.0),
            visuals.text_color(),
        );
        let paste = if cfg!(target_os = "macos") {
            "Cmd+V"
        } else {
            "Ctrl+V"
        };
        painter.text(
            center + Vec2::new(0.0, 24.0),
            egui::Align2::CENTER_CENTER,
            format!("Or paste copied files with {paste}"),
            egui::FontId::proportional(13.0),
            visuals.weak_text_color(),
        );
        let button =
            egui::Rect::from_center_size(center + Vec2::new(0.0, 64.0), Vec2::new(134.0, 36.0));
        painter.rect_filled(button, 9.0, accent);
        painter.text(
            button.center(),
            egui::Align2::CENTER_CENTER,
            "Choose files",
            theme::semibold(14.0),
            Color32::WHITE,
        );
        tags.paint(painter, visuals, center + Vec2::new(0.0, 105.0));

        if response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            self.choose_files();
        }
    }

    /// The line above the list: how many files it holds, Add files and
    /// Clear.
    pub(crate) fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let total = self.files.len();
            let converted = self
                .files
                .iter()
                .filter(|e| matches!(e.status, Status::Done(_)))
                .count();
            let mut count = images(total);
            if converted > 0 {
                count = format!("{count}, {converted} converted");
            }
            ui.label(RichText::new(count).weak());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if theme::icon_text_button(ui, icons::plus, "Add files")
                    .on_hover_text("Choose more images. You can also drop them on the window.")
                    .clicked()
                {
                    self.choose_files();
                }
                ui.add_enabled_ui(!self.running(), |ui| {
                    ui.menu_button("Clear", |ui| self.clear_menu(ui, converted))
                        .response
                        .on_hover_text("Remove files from the list");
                });
            });
        });
    }
}

impl App {
    /// The Clear menu: all files, or those `converted`.
    fn clear_menu(&mut self, ui: &mut egui::Ui, converted: usize) {
        let ctx = ui.ctx().clone();
        if ui.button("All files").clicked() {
            self.clear_all(&ctx);
        }
        if ui
            .add_enabled(converted > 0, egui::Button::new("Converted files"))
            .on_hover_text("Keep the files still waiting or failed")
            .clicked()
        {
            self.clear_finished(&ctx);
        }
    }
}

/// While files are dragged over the window, covers it with a large target
/// saying they will be added. Dropping anywhere adds them.
pub(crate) fn drop_overlay(ctx: &egui::Context) {
    // Not for the window's own files being dragged out over it.
    if ctx.input(|i| i.raw.hovered_files.is_empty()) || dragout::active() {
        return;
    }
    let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("drop overlay"));
    let painter = ctx.layer_painter(layer);
    let style = ctx.global_style();
    let visuals = &style.visuals;
    let accent = visuals.selection.bg_fill;
    let screen = ctx.content_rect();
    painter.rect_filled(screen, 0.0, visuals.panel_fill);
    let target = screen.shrink(12.0);
    painter.rect_filled(target, 14.0, accent.gamma_multiply(0.10));
    dashed_outline(&painter, target, 14.0, Stroke::new(2.0, accent));
    let center = target.center();
    let circle = center - Vec2::new(0.0, 44.0);
    painter.circle_filled(circle, 34.0, accent.gamma_multiply(0.2));
    icons::drop(
        &painter,
        egui::Rect::from_center_size(circle, Vec2::splat(30.0)),
        accent,
    );
    painter.text(
        center + Vec2::new(0.0, 8.0),
        egui::Align2::CENTER_CENTER,
        "Release to add",
        theme::semibold(18.0),
        visuals.text_color(),
    );
    painter.text(
        center + Vec2::new(0.0, 34.0),
        egui::Align2::CENTER_CENTER,
        "Nothing is converted until you press Convert.",
        egui::FontId::proportional(13.0),
        visuals.weak_text_color(),
    );
}

/// Gap between the input format tags, across and down.
const TAG_GAP: f32 = 6.0;

/// The input formats as small tags, wrapped onto as many rows as the drop
/// area's width needs, the rows as even as they can be.
struct FormatTags {
    galleys: Vec<std::sync::Arc<egui::Galley>>,
    widths: Vec<f32>,
    rows: Vec<std::ops::Range<usize>>,
    row_height: f32,
}

impl FormatTags {
    fn new(painter: &egui::Painter, visuals: &egui::Visuals, width: f32) -> Self {
        let font = egui::FontId::proportional(11.5);
        let galleys: Vec<_> = FORMATS
            .iter()
            .map(|f| {
                painter.layout_no_wrap((*f).to_owned(), font.clone(), visuals.weak_text_color())
            })
            .collect();
        let widths: Vec<f32> = galleys.iter().map(|g| g.size().x + 16.0).collect();
        let rows = tag_rows(&widths, TAG_GAP, width - 32.0);
        let row_height = galleys.iter().map(|g| g.size().y + 6.0).fold(0.0, f32::max);
        Self {
            galleys,
            widths,
            rows,
            row_height,
        }
    }

    /// How much taller the tags are than a single row.
    fn extra_height(&self) -> f32 {
        self.rows.len().saturating_sub(1) as f32 * (self.row_height + TAG_GAP)
    }

    /// Paints the tags with the first row centered on `first_row`.
    fn paint(self, painter: &egui::Painter, visuals: &egui::Visuals, first_row: egui::Pos2) {
        let color = visuals.weak_text_color();
        let mut y = first_row.y;
        for row in self.rows {
            let row_width = self.widths[row.clone()]
                .iter()
                .map(|w| w + TAG_GAP)
                .sum::<f32>()
                - TAG_GAP;
            let mut x = first_row.x - row_width / 2.0;
            for galley in &self.galleys[row] {
                let size = galley.size() + Vec2::new(16.0, 6.0);
                let rect = egui::Rect::from_min_size(egui::pos2(x, y - size.y / 2.0), size);
                painter.rect(
                    rect,
                    size.y / 2.0,
                    visuals.widgets.inactive.bg_fill,
                    Stroke::NONE,
                    StrokeKind::Inside,
                );
                painter.galley(rect.center() - galley.size() / 2.0, galley.clone(), color);
                x = rect.right() + TAG_GAP;
            }
            y += self.row_height + TAG_GAP;
        }
    }
}

/// Splits tags of the given `widths` into rows no wider than `max`: as few
/// rows as wrapping needs, with the tags spread evenly over them when they
/// still fit that way. A tag wider than `max` gets a row of its own.
fn tag_rows(widths: &[f32], gap: f32, max: f32) -> Vec<std::ops::Range<usize>> {
    let fits = |row: &[f32]| row.iter().map(|w| w + gap).sum::<f32>() - gap <= max;
    let mut greedy = Vec::new();
    let mut start = 0;
    for end in 1..=widths.len() {
        if end - start > 1 && !fits(&widths[start..end]) {
            greedy.push(start..end - 1);
            start = end - 1;
        }
    }
    if start < widths.len() {
        greedy.push(start..widths.len());
    }
    // The same number of rows, the first `widths.len() % rows` of them with
    // one tag more than the rest.
    let rows = greedy.len().max(1);
    let (per_row, longer) = (widths.len() / rows, widths.len() % rows);
    let mut even = Vec::with_capacity(rows);
    let mut start = 0;
    for row in 0..rows {
        let end = start + per_row + usize::from(row < longer);
        if end > start {
            even.push(start..end);
        }
        start = end;
    }
    if even.len() == greedy.len() && even.iter().all(|row| fits(&widths[row.clone()])) {
        even
    } else {
        greedy
    }
}

/// A card with an icon, a title, a line of text and a button, plus a
/// cross to hide it. Returns `Some(true)` when the button is clicked and
/// `Some(false)` when the cross is.
fn tip(
    ui: &mut egui::Ui,
    icon: icons::Icon,
    title: &str,
    text: &str,
    button: &str,
) -> Option<bool> {
    let mut clicked = None;
    theme::card(ui, |ui| {
        ui.horizontal(|ui| {
            let accent = theme::accent(ui);
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
            ui.painter()
                .circle_filled(rect.center(), 16.0, accent.gamma_multiply(0.14));
            icon(
                ui.painter(),
                egui::Rect::from_center_size(rect.center(), Vec2::splat(16.0)),
                accent,
            );
            ui.add_space(4.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if theme::small_icon_button(ui, icons::cross)
                    .on_hover_text("Don't show this again")
                    .clicked()
                {
                    clicked = Some(false);
                }
                if ui.button(button).clicked() {
                    clicked = Some(true);
                }
                ui.add_space(4.0);
                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(RichText::new(title).font(theme::semibold(13.5)));
                    ui.label(RichText::new(text).size(12.5).weak());
                });
            });
        });
    });
    clicked
}

/// A card with an icon, a title and text beside it, and a row of buttons
/// under the text, which fits a narrow window better than [`tip`] when the
/// buttons are long. Returns the index of the button clicked.
fn stacked_tip(
    ui: &mut egui::Ui,
    icon: icons::Icon,
    title: &str,
    text: &str,
    buttons: &[&str],
    primary_first: bool,
) -> Option<usize> {
    let mut clicked = None;
    theme::card(ui, |ui| {
        ui.horizontal_top(|ui| {
            let accent = theme::accent(ui);
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
            ui.painter()
                .circle_filled(rect.center(), 16.0, accent.gamma_multiply(0.14));
            icon(
                ui.painter(),
                egui::Rect::from_center_size(rect.center(), Vec2::splat(16.0)),
                accent,
            );
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(RichText::new(title).font(theme::semibold(13.5)));
                ui.label(RichText::new(text).size(12.5).weak());
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    clicked = tip_buttons(ui, buttons, primary_first);
                });
            });
        });
    });
    clicked
}

/// A tip's buttons in a row, the first one primary if `primary_first`;
/// the index of the one clicked.
fn tip_buttons(ui: &mut egui::Ui, buttons: &[&str], primary_first: bool) -> Option<usize> {
    let mut clicked = None;
    for (i, label) in buttons.iter().enumerate() {
        let button = if i == 0 && primary_first {
            theme::primary(
                ui,
                egui::Button::new(RichText::new(*label).color(Color32::WHITE)),
            )
        } else {
            egui::Button::new(*label)
        };
        if ui.add(button).clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

#[cfg(test)]
mod tests_rows {
    use super::*;

    #[test]
    fn each_file_is_added_once_and_quickly() {
        let rows: Vec<PathBuf> = (0..5000)
            .map(|i| PathBuf::from(format!("in/{i}.jxr")))
            .collect();
        // Half on the list already, one spelled otherwise, and each of
        // them reported twice, as hdrshot and a watch folder both do.
        let mut paths: Vec<PathBuf> = (2500..7500)
            .map(|i| PathBuf::from(format!("in/{i}.jxr")))
            .collect();
        paths.push(PathBuf::from("in/./x/../7000.jxr"));
        paths.extend(paths.clone());
        let start = std::time::Instant::now();
        let found = rows_of(rows.iter().map(PathBuf::as_path), paths);
        assert!(
            start.elapsed() < std::time::Duration::from_secs(2),
            "{:?}",
            start.elapsed()
        );
        assert_eq!(found.len(), 5000);
        assert_eq!(found.iter().filter(|(_, row)| row.is_some()).count(), 2500);
        assert_eq!(found[0], (PathBuf::from("in/2500.jxr"), Some(2500)));
        assert_eq!(found[2500], (PathBuf::from("in/5000.jxr"), None));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hidden(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| (*n).to_owned()).collect()
    }

    const SHOT: Tip = Tip::Screenshot { offer_tray: true };

    #[test]
    fn screenshot_tip_comes_before_watch_tip() {
        assert_eq!(choose_tip(&[], [Some(SHOT), Some(Tip::Watch)]), Some(SHOT));
    }

    #[test]
    fn hidden_or_unusable_screenshot_tip_leaves_watch_tip() {
        let watch = Some(Tip::Watch);
        let hidden_shot = hidden(&[SCREENSHOT_TIP]);
        assert_eq!(choose_tip(&hidden_shot, [Some(SHOT), watch]), watch);
        // No shortcut registered, e.g. turned off or taken by another app.
        assert_eq!(choose_tip(&[], [None, watch]), watch);
    }

    #[test]
    fn no_tip_once_all_are_hidden_or_moot() {
        let both = hidden(&[SCREENSHOT_TIP, WATCH_TIP]);
        assert_eq!(choose_tip(&both, [Some(SHOT), Some(Tip::Watch)]), None);
        assert_eq!(
            choose_tip(&hidden(&[WATCH_TIP]), [None, Some(Tip::Watch)]),
            None
        );
        assert_eq!(choose_tip(&[], [None, None]), None);
    }

    #[test]
    fn format_tags_wrap_instead_of_dropping() {
        let widths = [60.0; 8];
        // All fit on one row.
        assert_eq!(tag_rows(&widths, 6.0, 600.0), vec![0..8]);
        // Six fit on a row; the eight are spread four and four.
        assert_eq!(tag_rows(&widths, 6.0, 400.0), vec![0..4, 4..8]);
        // Seven over three rows: three, two and two, not three, three, one.
        assert_eq!(tag_rows(&[60.0; 7], 6.0, 200.0), vec![0..3, 3..5, 5..7]);
        // Uneven tags that don't fit evenly keep the greedy split.
        let uneven = [20.0, 20.0, 200.0, 200.0];
        assert_eq!(tag_rows(&uneven, 0.0, 250.0), vec![0..3, 3..4]);
        // A tag wider than the room still shows, on a row of its own.
        assert_eq!(tag_rows(&[500.0, 10.0], 6.0, 100.0), vec![0..1, 1..2]);
        assert_eq!(
            tag_rows(&[], 6.0, 100.0),
            Vec::<std::ops::Range<usize>>::new()
        );
    }
}
