//! The update check: its button, dialog and background work.

use super::{
    App, AppEvent, Color32, Command, RichText, SETTINGS_KEY, Sense, Stroke, Vec2, msix, storage,
    theme, update,
};

/// How long hdrshot waits between the checks it makes by itself, in
/// seconds: a week.
const CHECK_INTERVAL: u64 = 7 * 24 * 60 * 60;

impl App {
    pub(crate) fn check_for_updates(&mut self) {
        self.update = Update::Checking;
        self.start_check(false);
    }

    /// Looks for a newer version if the last check was a week ago, unless
    /// the user turned that off. Only a newer version is reported: the
    /// footer link then offers it.
    pub(crate) fn weekly_update_check(&self) {
        if !msix::packaged()
            && self.settings.update_check
            && check_due(self.settings.last_update_check, unix_now())
        {
            self.start_check(true);
        }
    }

    fn start_check(&self, quiet: bool) {
        self.events.in_background(move || {
            AppEvent::Update(UpdateMessage::Checked(update::check(), quiet))
        });
    }

    pub(crate) fn install_update(&mut self) {
        let Update::Available { releases, .. } = std::mem::take(&mut self.update) else {
            return;
        };
        let Some(download) = releases[0].download.clone() else {
            return;
        };
        self.update = Update::Installing(releases);
        self.events.in_background(move || {
            AppEvent::Update(UpdateMessage::Installed(update::install(&download)))
        });
    }

    /// Saves the settings and ends the app, for an update.
    pub(crate) fn quit(&self) -> ! {
        storage::save(SETTINGS_KEY, &self.settings);
        std::process::exit(0)
    }

    pub(crate) fn on_update(&mut self, message: UpdateMessage, ctx: &egui::Context) {
        if let UpdateMessage::Checked(Ok(_), _) = message {
            self.settings.last_update_check = unix_now();
        }
        match message {
            // A check of its own says nothing unless it finds a newer
            // version, and leaves an open dialog alone.
            UpdateMessage::Checked(Ok(update::Checked::Newer(releases)), true) => {
                if matches!(self.update, Update::Idle) {
                    self.update = Update::Found(releases);
                }
            }
            UpdateMessage::Checked(_, true) => {}
            UpdateMessage::Checked(Ok(update::Checked::UpToDate), false) => {
                self.update = Update::Idle;
                let text = format!("hdrshot {} is the latest version", update::CURRENT);
                self.show_toast(text, ctx);
            }
            UpdateMessage::Checked(Ok(update::Checked::Newer(releases)), false) => {
                self.update = Update::Available {
                    releases,
                    error: None,
                };
            }
            UpdateMessage::Checked(Err(e), false) => {
                self.update = Update::Idle;
                self.show_toast(e, ctx);
            }
            UpdateMessage::Installed(Ok(update::Installed::Restart(exe))) => {
                if matches!(update::restart(&exe), Ok(())) {
                    self.quit()
                }
                self.update = Update::Idle;
                let text = "The update is installed. Start hdrshot again to use it.";
                self.show_toast(text.into(), ctx);
            }
            UpdateMessage::Installed(Ok(update::Installed::Opened)) => {
                self.update = Update::Opened;
            }
            UpdateMessage::Installed(Err(e)) => {
                if let Update::Installing(releases) = std::mem::take(&mut self.update) {
                    self.update = Update::Available {
                        releases,
                        error: Some(e),
                    };
                }
            }
        }
    }

    /// The release notes of a newer version, with Update and Skip.
    pub(crate) fn update_dialog(&mut self, ctx: &egui::Context) {
        let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(16);
        let choice = match &self.update {
            Update::Idle | Update::Checking | Update::Found(_) => return,
            Update::Available { releases, error } => {
                available_modal(ctx, frame, releases, error.as_deref(), self.running())
            }
            Update::Installing(releases) => {
                egui::Modal::new(egui::Id::unique("update"))
                    .frame(frame)
                    .show(ctx, |ui| {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(format!("Downloading hdrshot {}…", releases[0].version));
                        });
                    });
                None
            }
            Update::Opened => opened_modal(ctx, frame),
        };
        match choice {
            Some(Choice::Update) => self.install_update(),
            // The footer link keeps offering the new version.
            Some(Choice::Page | Choice::Skip) => {
                self.update = match std::mem::take(&mut self.update) {
                    Update::Available { releases, .. } => Update::Found(releases),
                    Update::Idle
                    | Update::Checking
                    | Update::Found(_)
                    | Update::Installing(_)
                    | Update::Opened => Update::Idle,
                };
            }
            Some(Choice::Quit) => self.quit(),
            None => {}
        }
    }

    /// The small blue "Check for updates" button at the right end of the
    /// credit line `row`, or "Update to" and the version once one is found.
    pub(crate) fn update_button(&mut self, ui: &mut egui::Ui, row: egui::Rect) {
        let checking = matches!(self.update, Update::Checking);
        let found = self.found_version();
        let label = RichText::new(self.update_text())
            .font(egui::FontId::proportional(12.0))
            .color(theme::accent(ui));
        let width = self.update_button_width(ui);
        let right = ui.max_rect().right();
        let rect = egui::Rect::from_center_size(
            egui::pos2(right - width / 2.0, row.center().y),
            Vec2::new(width, 22.0),
        );
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(
            egui::Layout::centered_and_justified(egui::Direction::TopDown),
        ));
        // Stronger once there is a newer version.
        let fill = theme::accent(ui).gamma_multiply(if found.is_some() { 0.26 } else { 0.14 });
        let button = egui::Button::new(label)
            .fill(fill)
            .stroke(Stroke::NONE)
            .corner_radius(6.0)
            .wrap_mode(egui::TextWrapMode::Extend);
        let hint = match &found {
            // The Store updates its copies itself.
            None if msix::packaged() => format!(
                "You have hdrshot {}. The Microsoft Store keeps it up to date; \
                 click to see its downloads and updates.",
                update::CURRENT
            ),
            Some(version) => format!(
                "hdrshot {version} is available; you have {}. Click for what's new.",
                update::CURRENT
            ),
            None => format!("You have hdrshot {}", update::CURRENT),
        };
        if child
            .add_enabled(!checking, button)
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(hint)
            .clicked()
        {
            if msix::packaged() {
                let _ = Command::new("explorer").arg(msix::STORE_UPDATES).spawn();
            } else if let Update::Found(releases) = std::mem::take(&mut self.update) {
                self.update = Update::Available {
                    releases,
                    error: None,
                };
            } else {
                self.check_for_updates();
            }
        }
    }
}

impl App {
    /// The newest version found by the weekly check, if any.
    fn found_version(&self) -> Option<String> {
        match &self.update {
            Update::Found(releases) => Some(releases[0].version.clone()),
            Update::Idle
            | Update::Checking
            | Update::Available { .. }
            | Update::Installing(_)
            | Update::Opened => None,
        }
    }

    fn update_text(&self) -> String {
        match self.found_version() {
            Some(version) => format!("Update to {version}"),
            None if matches!(self.update, Update::Checking) => "Checking…".to_owned(),
            None => "Check for updates".to_owned(),
        }
    }

    /// How wide the update button is, for the credit line to make room.
    pub(crate) fn update_button_width(&self, ui: &egui::Ui) -> f32 {
        let font = egui::FontId::proportional(12.0);
        let text = ui
            .painter()
            .layout_no_wrap(self.update_text(), font, Color32::PLACEHOLDER);
        text.size().x + 24.0
    }
}

/// What the user chose in the update dialog.
#[derive(Clone, Copy)]
enum Choice {
    Update,
    Page,
    Skip,
    Quit,
}

/// The newer `releases`' notes, with Update (or the download page, or a
/// package manager's command) and Skip. Closing it skips.
fn available_modal(
    ctx: &egui::Context,
    frame: egui::Frame,
    releases: &[update::Release],
    error: Option<&str>,
    running: bool,
) -> Option<Choice> {
    let newest = &releases[0];
    let mut choice = None;
    let modal = egui::Modal::new(egui::Id::unique("update"))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.label(
                RichText::new(format!("hdrshot {} is available", newest.version))
                    .strong()
                    .size(15.0),
            );
            ui.weak(format!("You have version {}.", update::CURRENT));
            egui::ScrollArea::vertical()
                .max_height(300.0)
                .auto_shrink([false, true])
                .show(ui, |ui| release_notes(ui, releases));
            if let Some(error) = error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            let managed = update::package_manager_command();
            if let Some(command) = managed {
                ui.label("This copy was installed with a package manager. Update it with:");
                ui.code(command);
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                choice = match managed {
                    Some(command) => ui.button("Copy command").clicked().then(|| {
                        ctx.copy_text(command.to_owned());
                        Choice::Skip
                    }),
                    None => install_button(ui, newest, error, running),
                };
                if right_button(ui, "Skip", "Keep this version for now") {
                    choice = Some(Choice::Skip);
                }
            });
        });
    let choice = choice.or_else(|| modal.should_close().then_some(Choice::Skip));
    if matches!(choice, Some(Choice::Page)) {
        ctx.open_url(egui::OpenUrl::new_tab(&newest.page));
    }
    choice
}

/// The notes of each release, under its version if there are several.
fn release_notes(ui: &mut egui::Ui, releases: &[update::Release]) {
    ui.spacing_mut().item_spacing.y = 4.0;
    for release in releases {
        if releases.len() > 1 {
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!("Version {}", release.version))
                    .strong()
                    .size(14.0),
            );
        }
        notes_ui(ui, &release.notes);
    }
}

/// Update, disabled while converting, where `newest` can be installed
/// from here and installing it gave no `error`; otherwise a button that
/// opens its download page.
fn install_button(
    ui: &mut egui::Ui,
    newest: &update::Release,
    error: Option<&str>,
    running: bool,
) -> Option<Choice> {
    if newest.download.is_none() || error.is_some() {
        let page = ui.button("Open download page").on_hover_text(&newest.page);
        return page.clicked().then_some(Choice::Page);
    }
    let hint = if cfg!(target_os = "macos") {
        "Download the new version and open its disk image"
    } else {
        "Download the new version and restart hdrshot"
    };
    ui.add_enabled(!running, egui::Button::new("Update"))
        .on_hover_text(hint)
        .on_disabled_hover_text("Wait for the conversion to finish")
        .clicked()
        .then_some(Choice::Update)
}

/// A button at the right end of the row; whether it was clicked.
fn right_button(ui: &mut egui::Ui, label: &str, hint: &str) -> bool {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let button = ui.button(label);
        if hint.is_empty() {
            button
        } else {
            button.on_hover_text(hint)
        }
        .clicked()
    })
    .inner
}

/// On macOS once the new disk image is open: how to finish, with Quit.
fn opened_modal(ctx: &egui::Context, frame: egui::Frame) -> Option<Choice> {
    let mut choice = None;
    let modal = egui::Modal::new(egui::Id::unique("update"))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_max_width(360.0);
            ui.label(
                RichText::new("The new version is ready")
                    .strong()
                    .size(15.0),
            );
            ui.label(
                "Quit hdrshot, then drag hdrshot from the opened disk image to \
                 Applications and choose Replace.",
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button("Quit hdrshot").clicked() {
                    choice = Some(Choice::Quit);
                }
                if right_button(ui, "Close", "") {
                    choice = Some(Choice::Skip);
                }
            });
        });
    choice.or_else(|| modal.should_close().then_some(Choice::Skip))
}

/// Where the check for a newer version stands.
#[derive(Default)]
pub(crate) enum Update {
    #[default]
    Idle,
    Checking,
    /// Newer releases found by the weekly check, newest first, offered by
    /// the footer link.
    Found(Vec<update::Release>),
    /// Newer releases, newest first, and why installing the newest failed.
    Available {
        releases: Vec<update::Release>,
        error: Option<String>,
    },
    Installing(Vec<update::Release>),
    /// The new disk image is open (macOS).
    Opened,
}

pub(crate) enum UpdateMessage {
    /// A check's result, and whether it was the weekly one, which reports
    /// only a newer version.
    Checked(Result<update::Checked, String>, bool),
    Installed(Result<update::Installed, String>),
}

/// Whether the weekly check is due, a check having last succeeded at
/// `last` (seconds since 1970). A clock set back makes it due too.
fn check_due(last: u64, now: u64) -> bool {
    now < last || now - last >= CHECK_INTERVAL
}

pub(crate) fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Release notes, as headings, list items and paragraphs.
pub(crate) fn notes_ui(ui: &mut egui::Ui, notes: &str) {
    for block in update::parse_notes(notes) {
        match block {
            update::Block::Heading(text) => {
                ui.add_space(2.0);
                ui.label(RichText::new(text).strong());
            }
            update::Block::Text(text) => {
                ui.label(text);
            }
            update::Block::Item(text) => {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let height = ui.text_style_height(&egui::TextStyle::Body);
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(10.0, height), Sense::hover());
                    let color = ui.visuals().text_color();
                    ui.painter().circle_filled(rect.center(), 2.0, color);
                    ui.add(egui::Label::new(text).wrap());
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_once_a_week() {
        let now = 1_800_000_000;
        assert!(check_due(0, now));
        assert!(!check_due(now - 60, now));
        assert!(!check_due(now - CHECK_INTERVAL + 1, now));
        assert!(check_due(now - CHECK_INTERVAL, now));
        assert!(check_due(now + 3600, now));
    }
}
