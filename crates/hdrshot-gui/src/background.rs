//! Running in the background on Windows: closing the window leaves hdrshot
//! in the tray, where it keeps watching, it can start there at sign-in,
//! and it says with a notification when images were converted.

use tray::{Tray, TrayEvent, WatchItem};

use super::{App, Outcome, Visibility, folder_name, startup, theme, tray};

/// The tray icon, while hdrshot keeps running with its window closed.
pub(crate) enum TrayIcon {
    Off,
    Shown(Tray),
    /// It couldn't be added; not tried again until restart.
    Failed,
}

impl TrayIcon {
    pub(crate) const fn get(&self) -> Option<&Tray> {
        match self {
            Self::Shown(tray) => Some(tray),
            Self::Off | Self::Failed => None,
        }
    }
}

impl App {
    /// Adds or removes the tray icon to match the settings, keeps its
    /// tooltip and menu up to date and acts on what the user did with it.
    pub(crate) fn sync_tray(&mut self, ctx: &egui::Context) {
        if !self.settings.tray {
            self.tray = TrayIcon::Off;
        } else if matches!(self.tray, TrayIcon::Off) {
            self.tray = Tray::new(self.events.clone()).map_or(TrayIcon::Failed, TrayIcon::Shown);
        }
        // With no icon to open it from, the window can't stay hidden.
        if self.in_tray() && self.tray.get().is_none() {
            self.show_window(ctx);
        }
        // A question about files that exist already needs the window.
        if self.in_tray() && self.asking.is_some() {
            self.show_window(ctx);
        }
        if let Some(tray) = self.tray.get() {
            tray.update(&self.tray_tip(), self.watch_item());
        }
    }

    /// Does what the user chose on the tray icon.
    pub(crate) fn on_tray(&mut self, event: TrayEvent, ctx: &egui::Context) {
        match event {
            TrayEvent::Open => self.show_window(ctx),
            TrayEvent::TogglePause => self.watch.toggle_pause(),
            TrayEvent::Screenshot => self.screenshot_from_tray(ctx),
            TrayEvent::RegionScreenshot => self.region_from_tray(false, ctx),
            TrayEvent::CopyRegion => self.region_from_tray(true, ctx),
            TrayEvent::Quit => self.visibility = Visibility::Quitting,
        }
    }

    /// The tray icon's tooltip, e.g. "hdrshot: watching Captures".
    fn tray_tip(&self) -> String {
        if self.running() {
            let current = (self.batch.done + 1).min(self.batch.total);
            return format!("hdrshot: converting {current} of {}", self.batch.total);
        }
        match (&self.settings.watch_dir, self.settings.watch) {
            (Some(_), true) if self.watch.is_paused() => "hdrshot: watching paused".to_owned(),
            (Some(dir), true) => format!("hdrshot: watching {}", folder_name(dir)),
            _ => "hdrshot".to_owned(),
        }
    }

    fn watch_item(&self) -> WatchItem {
        if !self.settings.watch || self.settings.watch_dir.is_none() {
            WatchItem::None
        } else if self.watch.is_paused() {
            WatchItem::Resume
        } else {
            WatchItem::Pause
        }
    }

    /// Shows the window, hidden in the tray or minimized, in front. Not once
    /// Quit was chosen in the tray, which nothing takes back.
    pub(crate) fn show_window(&mut self, ctx: &egui::Context) {
        if self.visibility == Visibility::Quitting {
            return;
        }
        self.visibility = Visibility::Shown;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    /// The window was closed and hidden; the first time, a notification
    /// says where hdrshot went.
    pub(crate) fn hidden_in_tray(&mut self) {
        self.visibility = Visibility::InTray;
        self.viewer = None;
        self.cropper = None;
        if self.settings.tray_note_shown {
            return;
        }
        let Some(tray) = self.tray.get() else { return };
        let what = match (&self.settings.watch_dir, self.settings.watch) {
            (Some(dir), true) => format!(
                "It keeps converting new images saved in {}. ",
                folder_name(dir)
            ),
            _ => String::new(),
        };
        tray.notify(
            "hdrshot is still running",
            &format!(
                "{what}Click its icon in the notification area to open it again, or \
                 right-click the icon to quit."
            ),
        );
        self.settings.tray_note_shown = true;
    }

    /// Says how the batch that just finished went with a notification,
    /// if the window is hidden or in the background.
    pub(crate) fn notify_batch(&self, ctx: &egui::Context) {
        let Some(tray) = self.tray.get() else { return };
        let background = self.in_tray() || !ctx.input(|i| i.focused);
        // A stopped batch says so, even when nothing went wrong.
        let nothing = self.batch.outcome() == Outcome::Nothing && !self.batch.stopped;
        if !background || !self.settings.notify || nothing {
            return;
        }
        tray.notify(
            &self.batch.notification_title(),
            &self.batch.details().replace(" · ", "\n"),
        );
    }

    /// Registers or removes the start at sign-in to match the setting.
    /// When that fails, the setting goes back and a toast says why.
    /// Returns whether it worked.
    pub(crate) fn apply_start_with_windows(&mut self, ctx: &egui::Context) -> bool {
        let on = self.settings.start_with_windows;
        match startup::set(on) {
            Ok(()) => true,
            Err(e) => {
                self.settings.start_with_windows = !on;
                self.show_toast(e, ctx);
                false
            }
        }
    }

    /// The tray, the start at sign-in and the notifications: rows of a
    /// two-column grid, on the Settings page.
    pub(crate) fn background_rows(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let s = &mut self.settings;
        theme::row_label(ui, "Tray");
        if theme::explained(
            ui,
            "Closing the window leaves hdrshot in the notification area (the \
             system tray), where it keeps watching the watch folder. Click its \
             icon to open the window again; right-click it to pause watching or \
             quit.",
            |ui| {
                theme::checkbox(
                    ui,
                    &mut s.tray,
                    "Keep running in the tray when the window is closed",
                )
            },
        )
        .changed()
            && !s.tray
            && s.start_with_windows
        {
            s.start_with_windows = false;
            if let Err(e) = startup::set(false) {
                self.show_toast(e, &ctx);
            }
        }
        ui.end_row();

        let s = &mut self.settings;
        let tray = s.tray;
        if startup::SUPPORTED {
            theme::row_label(ui, "Startup");
            let response = theme::explained(
                ui,
                "Start hdrshot in the tray when you sign in to Windows, so new \
                 screenshots are converted without opening it first",
                |ui| {
                    ui.add_enabled(
                        tray,
                        theme::checkbox_widget(
                            &mut s.start_with_windows,
                            "Start with Windows, in the tray",
                        ),
                    )
                },
            )
            .on_disabled_hover_text("Turn on Keep running in the tray first");
            if response.changed() {
                self.apply_start_with_windows(&ctx);
            }
            ui.end_row();
        }

        let s = &mut self.settings;
        theme::row_label(ui, "Notifications");
        theme::explained(
            ui,
            "When images are converted while the window is closed or behind \
             other windows, say so with a notification. Click it to open hdrshot.",
            |ui| {
                ui.add_enabled(
                    tray,
                    theme::checkbox_widget(
                        &mut s.notify,
                        "Notify when images are converted in the background",
                    ),
                )
            },
        )
        .on_disabled_hover_text("Turn on Keep running in the tray first");
        ui.end_row();
    }
}
