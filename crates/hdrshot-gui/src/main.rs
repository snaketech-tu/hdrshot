#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod adding;
mod assoc;
mod background;
mod convert;
mod crop;
mod dragout;
mod events;
mod files;
mod gallery;
mod hdr_view;
mod icons;
mod jobs;
#[cfg(all(test, target_os = "linux"))]
mod layout_tests;
#[cfg(target_os = "macos")]
mod macos;
mod msix;
mod previews;
mod region;
mod screenshot;
mod selection;
mod settings;
mod setup;
mod shots;
mod single;
mod sound;
mod startup;
mod storage;
mod taskbar;
mod theme;
mod toasts;
mod tray;
mod update;
mod update_ui;
mod viewer;
mod watching;
mod window;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{Receiver, Sender, channel};

use egui::{Color32, RichText, Sense, Stroke, StrokeKind, Vec2};
use hdrshot_core::{
    AvifOptions, ConvertOptions, Existing, HdrFormat, InputOptions, Naming, NamingError, Output,
    OutputKind, Outputs, Precision, SdrFormat, SdrOptions,
};
use serde::{Deserialize, Serialize};

use adding::drop_overlay;
use background::TrayIcon;
use convert::{Copied, Event, Job, Moved, Originals, SharedClipboard, TooBig};
use events::{AppEvent, Events};
use files::{
    BLACK_IMAGE, COPY_FILE_HINT, Entry, Removed, Shown, Status, copy_menu_open, cover_uv,
    dashed_outline, input_info, ok_color, output_kind, reveal, saved_summary, show_in_folder,
};
use gallery::{Gallery, View};
use jobs::{Asking, Batch, Outcome, RECYCLE_BIN, folder_name, images};
use previews::{Previews, THUMB_SIZE, Thumb};
use selection::Selection;
use settings::{
    AfterShot, CopyKind, OutputFor, OverLimit, Settings, SetupStep, ThemeChoice, Tuning,
    output_rows, settings_grid,
};
use toasts::{TOAST_SECONDS, Toast};
use update_ui::Update;
use viewer::Viewer;
use watching::Watch;

/// The app icon, 256 px. Windows also gets `assets/icon.ico` embedded in
/// the executable by `build.rs`.
const ICON_PNG: &[u8] = include_bytes!("../assets/icon.png");

/// Extensions offered in the open dialog, in both cases for platforms whose
/// dialogs match them exactly.
const INPUT_EXTENSIONS: [&str; 24] = [
    "jxr", "wdp", "exr", "hdr", "png", "jxl", "jpg", "jpeg", "heic", "heif", "hif", "avif", "JXR",
    "WDP", "EXR", "HDR", "PNG", "JXL", "JPG", "JPEG", "HEIC", "HEIF", "HIF", "AVIF",
];

fn main() {
    // Files passed on the command line, e.g. by "Open with" or by dropping
    // them onto the program's icon.
    let mut files: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    // Started by the old version after an update; it quits right away.
    let updated = take_flag(&mut files, update::UPDATED_FLAG);
    if updated {
        single::wait_for_exit(std::time::Duration::from_secs(10));
    }
    update::clean_up();
    // Shows the first-run setup again, for testing it.
    let setup = take_flag(&mut files, setup::SETUP_FLAG);
    // From Explorer's "Convert with hdrshot", to convert the files right
    // away, or the start at sign-in.
    let launch = match files.first().and_then(|f| f.to_str()) {
        Some(single::CONVERT_FLAG) => single::Launch::Convert,
        Some(startup::TRAY_FLAG) => single::Launch::Tray,
        _ => single::Launch::Open,
    };
    if launch != single::Launch::Open {
        files.remove(0);
    }
    // The Store package's start at sign-in passes no flag.
    let launch = if launch == single::Launch::Open && msix::started_at_sign_in() {
        single::Launch::Tray
    } else {
        launch
    };
    let listener = match single::claim(&files, launch) {
        Some(single::Claim::HandedOff) => return,
        Some(single::Claim::First(listener)) => Some(listener),
        None => None,
    };
    // Only once this is the running copy: a second one hands its files off
    // and must not delete what the first made.
    convert::clean_up();
    let viewport = egui::ViewportBuilder::default()
        .with_title(format!("hdrshot {}", env!("CARGO_PKG_VERSION")))
        .with_app_id("hdrshot")
        .with_inner_size([560.0, 640.0])
        .with_min_inner_size([420.0, 480.0])
        .with_drag_and_drop(true)
        .with_icon(icon(ICON_PNG));
    if let Err(e) = window::run(viewport, |ctx| {
        let mut app = App::new(ctx, files, launch, listener);
        if updated {
            app.show_toast(format!("Updated to hdrshot {}", update::CURRENT), ctx);
        }
        if setup {
            app.settings.setup = Some(SetupStep::Copy);
        }
        app
    }) {
        eprintln!("hdrshot: {e}");
        std::process::exit(1);
    }
}

/// Whether the command line starts with `flag`, which is then removed.
fn take_flag(args: &mut Vec<PathBuf>, flag: &str) -> bool {
    let found = args.first().is_some_and(|f| f.as_os_str() == flag);
    if found {
        args.remove(0);
    }
    found
}

fn logo_texture(ctx: &egui::Context, name: &str, png: &[u8]) -> egui::TextureHandle {
    let icon = icon(png);
    ctx.load_texture(
        name,
        egui::ColorImage::from_rgba_unmultiplied(
            [icon.width as usize, icon.height as usize],
            &icon.rgba,
        ),
        egui::TextureOptions::LINEAR,
    )
}

#[expect(clippy::expect_used, reason = "the bundled icon is a fixed, valid PNG")]
fn icon(bytes: &[u8]) -> egui::IconData {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().expect("bundled icon is a valid PNG");
    let mut rgba = vec![0; reader.output_buffer_size().expect("icon fits in memory")];
    let info = reader
        .next_frame(&mut rgba)
        .expect("bundled icon is a valid PNG");
    assert_eq!(
        info.color_type,
        png::ColorType::Rgba,
        "bundled icon is RGBA"
    );
    rgba.truncate(info.buffer_size());
    egui::IconData {
        rgba,
        width: info.width,
        height: info.height,
    }
}

struct App {
    settings: Settings,
    tuning: Tuning,
    /// Largest output height; `None` keeps the source resolution. Not
    /// remembered, so every session starts at the source resolution.
    max_height: Option<u32>,
    files: Vec<Entry>,
    job: Option<Job>,
    /// The running batch, or the last one.
    batch: Batch,
    /// Whether the banner summing up the last batch shows.
    banner: bool,
    /// The original converted last, whose row keeps its Copy for Discord
    /// button.
    last_converted: Option<PathBuf>,
    /// A note about files just added, such as unsupported ones skipped.
    notice: Option<String>,
    clipboard: SharedClipboard,
    toast: Option<Toast>,
    /// Sends what other threads have to say; read by `receive_events`.
    events: Events,
    inbox: Receiver<AppEvent>,
    /// A copy over Discord's size limit, and whether a smaller one is
    /// being made.
    too_big: Option<(TooBig, bool)>,
    page: Page,
    /// Whether hdrshot opens `.jxr` files; rechecked when the window
    /// regains focus, since the choice is made in the system's settings.
    opens_hdr_files: bool,
    /// Rows picked by clicking them, for the keyboard shortcuts and the
    /// right-click menu.
    selection: Selection,
    /// Rows just removed, until their Undo expires.
    removed: Option<Removed>,
    /// The large preview, while open.
    viewer: Option<Viewer>,
    /// The crop view, while open.
    cropper: Option<crop::Cropper>,
    /// The HDR viewer, while open.
    hdr_view: Option<hdr_view::HdrView>,
    /// The HDR viewer opened to crop, while open.
    hdr_crop: Option<crop::HdrCrop>,
    /// Enter is ignored here until it is let go: set when a view that
    /// Enter closes hands back, so a held Enter doesn't start converting.
    enter: files::EnterKey,
    previews: Previews,
    shown: Option<Shown>,
    /// A batch waiting for the user to say what to do with PNGs that
    /// already exist.
    asking: Option<Asking>,
    update: Update,
    /// The app icon, shown in the header.
    logo: egui::TextureHandle,
    github: egui::TextureHandle,
    stars: Option<u32>,
    watch: Watch,
    /// Images to convert right away, from the watch folder and "Convert
    /// with hdrshot" in another launch, waiting for the running batch to
    /// end.
    waiting: Vec<PathBuf>,
    /// Screenshots hdrshot took that were in a batch with other files,
    /// converted as a batch of their own once that one ends (see
    /// `App::start_some`). Dropped when it is stopped or cancelled.
    deferred: Vec<PathBuf>,
    /// Whether the next screenshot batch leaves the clipboard alone, as
    /// the batch it was set aside from copied already.
    keep_clipboard: bool,
    /// `egui` time when the last of them arrived.
    last_arrival: f64,
    tray: TrayIcon,
    visibility: Visibility,
    shots: shots::Shots,
    gallery: Gallery,
}

/// What the window shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    /// The file list or the screenshots.
    Main,
    /// The Settings page, slid in over the main one.
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Visibility {
    Shown,
    /// Closed, with hdrshot running on in the tray.
    InTray,
    /// Quit chosen from the tray icon's menu.
    Quitting,
}

/// Tooltip for the Copy for Discord buttons; the README's "Sharing on
/// Discord" section has the details.
fn discord_copy_hint() -> String {
    let mut hint = "Copy the image (the HDR one if made) as a PNG that Discord shows \
         correctly.\nDiscord's Electron client turns HDR PNGs with a cICP chunk yellow, and \
         Discord shows AVIF too bright, Ultra HDR JPEGs in SDR and JPEG XL not at all, so the \
         copy is an HDR PNG without that chunk.\nYour saved files are unchanged."
        .to_owned();
    if dragout::SUPPORTED {
        hint.push_str(
            "\nDragging the row into Discord, a browser or a folder gives the same file.",
        );
    }
    hint
}

const SETTINGS_KEY: &str = "settings";

impl App {
    /// Opens with `files` in the list, converting them right away if
    /// started from "Convert with hdrshot", or hidden in the tray if
    /// started at sign-in.
    fn new(
        ctx: &egui::Context,
        files: Vec<PathBuf>,
        launch: single::Launch,
        listener: Option<single::Listener>,
    ) -> Self {
        let settings: Settings = storage::load(SETTINGS_KEY).unwrap_or_default();
        let hidden = launch == single::Launch::Tray && settings.tray && tray::SUPPORTED;
        let (sender, inbox) = channel();
        let events = Events::new(sender, ctx.clone());
        if let Some(listener) = listener {
            listener.serve(events.clone());
        }
        #[cfg(target_os = "macos")]
        macos::receive_opened_files(events.clone());
        theme::apply(ctx);
        theme::sync_motion(ctx);
        hdr_view::warm_up(hidden);
        let mut app = Self::with(ctx, settings, events, inbox, hidden);
        if assoc::SUPPORTED {
            assoc::refresh();
        }
        if app.settings.start_with_windows {
            startup::refresh();
        }
        if launch == single::Launch::Convert {
            // To see them convert.
            app.settings.view = View::Files;
            app.waiting = files;
        } else {
            app.add_paths(files);
        }
        if app.settings.theme != ThemeChoice::System {
            app.settings.theme.apply(ctx);
        }
        app.weekly_update_check();
        let cached = storage::load::<(u64, u32)>(STARS_KEY);
        app.stars = cached.map(|(_, count)| count);
        // Store copies have no automatic checks to turn off.
        if !msix::packaged()
            && app.settings.update_check
            && cached.is_none_or(|(time, _)| {
                update_ui::unix_now()
                    .checked_sub(time)
                    .is_none_or(|age| age >= 86_400)
            })
        {
            app.events
                .in_background(|| AppEvent::Stars(update::stars()));
        }
        app
    }

    /// The app with `settings` and nothing yet in it, before anything
    /// outside it (the system, other threads, the disk) is touched.
    fn with(
        ctx: &egui::Context,
        settings: Settings,
        events: Events,
        inbox: Receiver<AppEvent>,
        hidden: bool,
    ) -> Self {
        let logo = logo_texture(ctx, "logo", ICON_PNG);
        Self {
            settings,
            tuning: Tuning::default(),
            max_height: None,
            files: Vec::new(),
            job: None,
            batch: Batch::default(),
            banner: false,
            last_converted: None,
            notice: None,
            clipboard: SharedClipboard::default(),
            toast: None,
            events,
            inbox,
            too_big: None,
            page: Page::Main,
            opens_hdr_files: assoc::SUPPORTED && assoc::is_default(),
            selection: Selection::default(),
            removed: None,
            viewer: None,
            cropper: None,
            hdr_view: None,
            hdr_crop: None,
            enter: files::EnterKey::Free,
            previews: Previews::new(ctx.clone()),
            shown: None,
            asking: None,
            update: Update::Idle,
            logo,
            github: logo_texture(ctx, "GitHub", include_bytes!("../assets/github.png")),
            stars: None,
            watch: Watch::Off,
            waiting: Vec::new(),
            deferred: Vec::new(),
            keep_clipboard: false,
            last_arrival: 0.0,
            tray: TrayIcon::Off,
            visibility: if hidden {
                Visibility::InTray
            } else {
                Visibility::Shown
            },
            shots: shots::Shots::default(),
            gallery: Gallery::default(),
        }
    }

    /// Acts on what other threads sent since the last frame.
    fn receive_events(&mut self, ctx: &egui::Context) {
        let events: Vec<_> = self.inbox.try_iter().collect();
        for event in events {
            match event {
                // Adding is safe mid-batch: new rows go at the end and the
                // batch only refers to the rows it started with.
                AppEvent::Opened(files) => {
                    self.add_paths(files);
                    self.page = Page::Main;
                    self.show_window(ctx);
                }
                AppEvent::Convert(path) => self.queue_convert(path, ctx),
                AppEvent::Copied(copied) => self.copied_ui(copied, ctx),
                AppEvent::Cropped(result) => self.cropped(result, ctx),
                AppEvent::Stars(count) => {
                    if let Some(count) = count {
                        self.stars = Some(count);
                        storage::save(STARS_KEY, &(update_ui::unix_now(), count));
                    }
                }
                AppEvent::Update(message) => self.on_update(message, ctx),
                AppEvent::Tray(event) => self.on_tray(event, ctx),
            }
        }
    }

    fn settings_shown(&self) -> bool {
        self.page == Page::Settings
    }

    /// Whether the window is closed, with hdrshot in the tray.
    fn in_tray(&self) -> bool {
        self.visibility != Visibility::Shown
    }

    fn running(&self) -> bool {
        self.job.is_some()
    }

    /// Makes hdrshot the app that opens `.jxr` files, or opens the
    /// system's settings to finish that.
    fn make_default_app(&mut self, ctx: &egui::Context) {
        match assoc::make_default() {
            Ok(assoc::Outcome::Done) => {
                self.opens_hdr_files = true;
                self.show_toast(format!("hdrshot now opens {} files", assoc::DEFAULTS), ctx);
            }
            Ok(assoc::Outcome::Confirm) => self.show_toast(
                format!(
                    "In Settings, choose hdrshot for {} to finish",
                    assoc::DEFAULTS
                ),
                ctx,
            ),
            Err(e) => self.show_toast(e, ctx),
        }
    }

    /// Whether hdrshot opens HDR images, with a button to make it, on the
    /// Settings page.
    fn default_app_ui(&mut self, ui: &mut egui::Ui) {
        if self.opens_hdr_files {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                icons::done(ui.painter(), rect.center(), 7.0, ok_color(ui));
                ui.label(format!("hdrshot opens {} files", assoc::DEFAULTS));
                theme::info_icon(ui, assoc::EXPLANATION);
            });
            return;
        }
        if theme::explained(ui, assoc::EXPLANATION, |ui| {
            ui.button("Open HDR images with hdrshot")
        })
        .clicked()
        {
            let ctx = ui.ctx().clone();
            self.make_default_app(&ctx);
        }
    }

    /// The app's icon and name, with the Settings button and, while the
    /// watch folder is on, its pill. Where screenshots are supported, the
    /// switch between the file list and the Screenshots view follows the
    /// name, or takes its place in a narrow window, or goes on a row of
    /// its own if even that leaves no room.
    fn header(&mut self, ui: &mut egui::Ui) {
        // The buttons on the right, as wide as in the last frame.
        let right_id = egui::Id::unique("header buttons width");
        let right = ui.data(|d| d.get_temp::<f32>(right_id)).unwrap_or(70.0);
        let toggle = screenshot::SUPPORTED.then(|| Self::view_toggle_width(ui));
        let font = theme::semibold(19.0);
        let name_width = ui
            .painter()
            .layout_no_wrap("hdrshot".to_owned(), font.clone(), Color32::PLACEHOLDER)
            .size()
            .x
            + ui.spacing().item_spacing.x;
        let mut below = false;
        ui.horizontal(|ui| {
            ui.add(egui::Image::new((self.logo.id(), Vec2::splat(30.0))));
            ui.add_space(2.0);
            // Room between the logo and the buttons, less a gap on each side.
            let free = ui.available_width() - right - 12.0;
            let inline = toggle.is_some_and(|width| width <= free);
            below = toggle.is_some() && !inline;
            if toggle.is_none_or(|width| width + name_width <= free || below) {
                ui.label(RichText::new("hdrshot").font(font));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if theme::icon_button(ui, icons::settings)
                    .on_hover_text("Settings")
                    .clicked()
                {
                    self.page = Page::Settings;
                }
                self.camera_button(ui);
                self.watch_pill(ui);
                let used = ui.min_rect().width();
                if (used - right).abs() > 0.5 {
                    ui.data_mut(|d| d.insert_temp(right_id, used));
                    ui.ctx().request_discard("the header's buttons changed");
                }
                if inline {
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add_space(6.0);
                        self.view_toggle(ui);
                    });
                }
            });
        });
        if below {
            ui.add_space(8.0);
            self.view_toggle(ui);
        }
    }
}

impl App {
    /// Follows the window getting focus, and takes files dropped on it.
    fn window_input(&mut self, ui: &egui::Ui, ctx: &egui::Context) {
        let focused = ui.input(|i| {
            i.raw
                .events
                .iter()
                .any(|e| matches!(e, egui::Event::WindowFocused(true)))
        });
        if focused {
            if assoc::SUPPORTED {
                self.opens_hdr_files = assoc::is_default();
            }
            theme::sync_motion(ctx);
        }
        // Not the files being dragged out, dropped back onto the window.
        let dropped: Vec<PathBuf> = ui.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|path| !dragout::is_dragged(path))
                .collect()
        });
        if !dropped.is_empty() {
            self.add_paths(dropped);
            self.page = Page::Main;
            self.viewer = None;
            self.cropper = None;
        }
    }
}

impl window::App for App {
    fn ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.poll_job(&ctx);
        self.window_input(ui, &ctx);
        // Before the shortcuts, which ignore a held Enter that saved a crop.
        self.receive_hdr_view(&ctx);
        self.receive_hdr_crop(&ctx);
        self.shortcuts(&ctx);
        self.receive_events(&ctx);
        self.sync_watch(&ctx);
        self.sync_screenshots(&ctx);
        self.sync_newest_made();
        self.receive_watched(&ctx);
        self.sync_tray(&ctx);
        self.sync_gallery(&ctx);
        for (path, thumb) in self.previews.finished(&ctx) {
            if let Some(entry) = self.files.iter_mut().find(|e| e.path == path) {
                entry.thumb = thumb;
            }
        }

        let margin = egui::Margin::same(16);
        let panel_fill = ui.visuals().panel_fill;
        let frame = egui::Frame::new().inner_margin(margin).fill(panel_fill);
        // The Settings page slides in over the view and out again; the
        // view stays put under it, and isn't drawn while it is covered.
        let settings = theme::slide(
            &ctx,
            egui::Id::unique("settings slide"),
            self.settings_shown(),
        );
        if settings == 1.0 {
            egui::CentralPanel::default().frame(frame).show(ui, |_| {});
        } else if self.showing_gallery() {
            egui::Panel::bottom("actions")
                .show_separator_line(false)
                .frame(frame.inner_margin(egui::Margin { top: 4, ..margin }))
                .show(ui, |ui| self.credit_row(ui));
            egui::CentralPanel::default().frame(frame).show(ui, |ui| {
                self.header(ui);
                ui.add_space(10.0);
                self.gallery_ui(ui);
            });
        } else {
            egui::Panel::bottom("actions")
                .show_separator_line(false)
                .frame(frame.inner_margin(egui::Margin { top: 4, ..margin }))
                .show(ui, |ui| self.bottom_bar(ui));
            egui::CentralPanel::default().frame(frame).show(ui, |ui| {
                self.header(ui);
                ui.add_space(10.0);
                if self.files.is_empty() {
                    self.empty_ui(ui);
                } else {
                    self.toolbar(ui);
                    ui.add_space(2.0);
                    self.file_list(ui);
                }
            });
        }
        if settings > 0.0 {
            self.settings_layer(&ctx, frame, settings);
        }
        self.viewer_ui(&ctx);
        self.cropper_ui(&ctx);
        drop_overlay(&ctx);
        self.existing_dialog(&ctx);
        self.update_dialog(&ctx);
        self.setup_dialog(&ctx);
        self.toast_ui(&ctx);
    }

    fn place(&self) -> Option<window::Place> {
        self.settings.window
    }

    fn on_exit(&mut self, place: Option<window::Place>) {
        if place.is_some() {
            self.settings.window = place;
        }
        storage::save(SETTINGS_KEY, &self.settings);
        // Let the file being converted finish, so its temporary file
        // doesn't stay behind in the user's folder.
        if let Some(job) = self.job.take() {
            job.finish();
        }
    }

    fn starts_hidden(&self) -> bool {
        self.in_tray()
    }

    fn hides_on_close(&self) -> bool {
        self.tray.get().is_some()
    }

    fn on_hide(&mut self, place: Option<window::Place>) {
        if place.is_some() {
            self.settings.window = place;
        }
        self.hidden_in_tray();
        self.gallery.close();
        // hdrshot may now run until Windows shuts down.
        storage::save(SETTINGS_KEY, &self.settings);
    }

    fn wants_quit(&self) -> bool {
        self.visibility == Visibility::Quitting
    }

    fn title_bar_theme(&self) -> Option<winit::window::Theme> {
        match self.settings.theme {
            ThemeChoice::System => None,
            ThemeChoice::Light => Some(winit::window::Theme::Light),
            ThemeChoice::Dark => Some(winit::window::Theme::Dark),
        }
    }

    fn taskbar_progress(&self) -> Option<f32> {
        let batch = &self.batch;
        self.running()
            .then(|| batch.done as f32 / batch.total.max(1) as f32)
    }

    fn paste(&mut self, pasted: window::Pasted, ctx: &egui::Context) {
        self.paste_clipboard(pasted, ctx);
    }
}

const KOFI_URL: &str = "https://ko-fi.com/snake_tech";
const GITHUB_URL: &str = "https://github.com/snaketech-tu/hdrshot";

const STARS_KEY: &str = "github_stars";

/// The GitHub badge's height, and its width with only the logo.
const BADGE: f32 = 26.0;

/// Where the count's bubble starts in the open badge, and how far it stays
/// from the other edges.
const BUBBLE_LEFT: f32 = 27.0;
const BUBBLE_GAP: f32 = 2.0;

/// The text in the GitHub badge's bubble.
fn star_text(ui: &egui::Ui, stars: Option<u32>) -> std::sync::Arc<egui::Galley> {
    let label = stars.map_or_else(|| "Star".to_owned(), |n| n.to_string());
    ui.painter()
        .layout_no_wrap(label, theme::semibold(11.5), Color32::PLACEHOLDER)
}

/// How wide the GitHub badge is when open, with `text` in its bubble.
fn badge_width(text: &egui::Galley) -> f32 {
    BUBBLE_LEFT + 32.0 + text.size().x + BUBBLE_GAP
}

/// The GitHub logo, opening to show the star count while pointed at or
/// focused. It grows to the right, so the logo stays where it is.
fn github_button(ui: &egui::Ui, left: egui::Pos2, mark: egui::TextureId, stars: Option<u32>) {
    let text = star_text(ui, stars);
    let id = ui.scope_id().with("github");
    // From the last frame, as the size to react to depends on it: closed,
    // only the logo opens the badge; open, all of it keeps it open.
    let active = ui
        .ctx()
        .read_response(id)
        .is_some_and(|r| r.hovered() || r.has_focus());
    let t = theme::reveal(ui.ctx(), id.with("reveal"), active);
    let rect = egui::Rect::from_min_size(
        left - Vec2::new(0.0, BADGE / 2.0),
        Vec2::new(egui::lerp(BADGE..=badge_width(&text), t), BADGE),
    );
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Enjoying hdrshot? Give it a star on GitHub.");
    response.widget_info(|| {
        let label = match stars {
            Some(1) => "Star hdrshot on GitHub, 1 star".to_owned(),
            Some(n) => format!("Star hdrshot on GitHub, {n} stars"),
            None => "Star hdrshot on GitHub".to_owned(),
        };
        egui::WidgetInfo::labeled(egui::Role::Link, true, label)
    });
    let visuals = ui.visuals();
    let painter = ui.painter();
    if t > 0.0 {
        let fill = if response.is_pointer_button_down_on() {
            visuals.widgets.active.bg_fill
        } else {
            visuals.widgets.hovered.bg_fill
        };
        painter.rect(
            rect,
            BADGE / 2.0,
            fill.gamma_multiply(t),
            Stroke::new(1.0, visuals.selection.bg_fill.gamma_multiply(t)),
            StrokeKind::Inside,
        );
        paint_stars(ui, rect, text, t);
    }
    painter.image(
        mark,
        egui::Rect::from_center_size(left + Vec2::new(BADGE / 2.0, 0.0), Vec2::splat(16.0)),
        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
        theme::mix(visuals.weak_text_color(), visuals.text_color(), t),
    );
    theme::focus_ring(ui, &response, BADGE / 2.0);
    if response.clicked() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(GITHUB_URL));
    }
}

/// The bubble with a star and the count, in the badge `rect` that is `t` of
/// the way open.
fn paint_stars(ui: &egui::Ui, rect: egui::Rect, text: std::sync::Arc<egui::Galley>, t: f32) {
    let visuals = ui.visuals();
    let bubble = egui::Rect::from_min_max(
        rect.left_top() + Vec2::new(BUBBLE_LEFT, BUBBLE_GAP),
        rect.right_bottom() - Vec2::splat(BUBBLE_GAP),
    );
    if !bubble.is_positive() {
        return;
    }
    // What doesn't fit yet stays hidden, short of the rounded end.
    let mut painter = ui.painter().with_clip_rect(
        rect.with_max_x(rect.right() - 2.0 * BUBBLE_GAP)
            .intersect(ui.clip_rect()),
    );
    painter.multiply_opacity(t);
    ui.painter().rect_filled(
        bubble,
        bubble.height() / 2.0,
        visuals.widgets.inactive.bg_fill.gamma_multiply(t),
    );
    let center = bubble.left_center() + Vec2::new(13.0, 0.0);
    let points = (0..10)
        .map(|i| {
            let angle = std::f32::consts::PI * (i as f32 / 5.0 - 0.5);
            center + Vec2::angled(angle) * if i % 2 == 0 { 5.8 } else { 2.9 }
        })
        .collect();
    let gold = if visuals.dark_mode {
        Color32::from_rgb(255, 207, 89)
    } else {
        Color32::from_rgb(165, 104, 0)
    };
    painter.add(egui::Shape::closed_line(points, Stroke::new(1.6, gold)));
    painter.galley_with_override_text_color(
        bubble.left_center() + Vec2::new(24.0, -text.size().y / 2.0),
        text,
        visuals.text_color(),
    );
}

/// "Made with ♥ by snake.tech", centered, opening the Ko-fi page when
/// clicked. The bundled fonts have no heart glyph, so it's drawn. Returns
/// the button row's rectangle.
fn credit(
    ui: &mut egui::Ui,
    button_width: f32,
    mark: egui::TextureId,
    stars: Option<u32>,
) -> egui::Rect {
    let font = egui::FontId::proportional(11.5);
    let heart_size = 9.0;
    let gap = 4.0;
    let color = ui.visuals().weak_text_color();
    let before = ui
        .painter()
        .layout_no_wrap("Made with".to_owned(), font.clone(), color);
    let after = ui
        .painter()
        .layout_no_wrap("by snake.tech".to_owned(), font, color);
    let size = Vec2::new(
        before.size().x + after.size().x + heart_size + 2.0 * gap,
        before.size().y,
    );
    // On narrow windows, give the credit its own line above the two buttons.
    // The badge counts as open, so that opening never covers the credit.
    let github_width = badge_width(&star_text(ui, stars));
    let stacked = ui.available_width() < size.x + 2.0 * (button_width.max(github_width) + 8.0);
    let height = if stacked { size.y } else { BADGE };
    let (row, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let rect = egui::Rect::from_center_size(row.center(), size);
    let buttons = if stacked {
        ui.allocate_exact_size(Vec2::new(row.width(), BADGE), Sense::hover())
            .0
    } else {
        row
    };
    github_button(ui, buttons.left_center(), mark, stars);
    let response = ui
        .interact(rect, ui.scope_id().with("credit"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(KOFI_URL);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Link,
            true,
            "Made with love by snake.tech, support on Ko-fi",
        )
    });
    theme::focus_ring(ui, &response, 4.0);
    let ink = if response.hovered() || response.has_focus() {
        ui.visuals().text_color()
    } else {
        color
    };
    let painter = ui.painter();
    let mut x = rect.left();
    painter.galley_with_override_text_color(rect.left_top(), before.clone(), ink);
    x += before.size().x + gap;
    let center = egui::pos2(x + heart_size / 2.0, rect.center().y);
    paint_heart(painter, center, heart_size, Color32::from_rgb(220, 70, 90));
    x += heart_size + gap;
    painter.galley_with_override_text_color(egui::pos2(x, rect.top()), after, ink);
    if response.clicked() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(KOFI_URL));
    }
    buttons
}

/// A filled heart `size` points wide, centered on `center`.
fn paint_heart(painter: &egui::Painter, center: egui::Pos2, size: f32, color: Color32) {
    // Two circles for the lobes and a triangle for the point.
    let r = size / 4.0;
    let top = center.y - size * 0.15;
    painter.circle_filled(egui::pos2(center.x - r, top), r, color);
    painter.circle_filled(egui::pos2(center.x + r, top), r, color);
    painter.add(egui::Shape::convex_polygon(
        vec![
            egui::pos2(center.x - 2.0 * r, top + r * 0.25),
            egui::pos2(center.x + 2.0 * r, top + r * 0.25),
            egui::pos2(center.x, center.y + size * 0.45),
        ],
        color,
        Stroke::NONE,
    ));
}
