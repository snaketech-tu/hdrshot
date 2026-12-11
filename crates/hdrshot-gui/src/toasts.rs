//! Short messages over the window, and the card for copies too big for Discord.

use super::{App, AppEvent, Copied, Existing, OverLimit, RichText, Vec2, convert, images, theme};

impl App {
    pub(crate) fn show_toast(&mut self, text: String, ctx: &egui::Context) {
        self.show_toast_for(text, TOAST_SECONDS, false, ctx);
    }

    /// Shows a toast for `seconds`; a `warning` isn't hidden by the
    /// toasts after it.
    pub(crate) fn show_toast_for(
        &mut self,
        text: String,
        seconds: f64,
        warning: bool,
        ctx: &egui::Context,
    ) {
        self.toast = Some(Toast {
            text,
            until: ctx.input(|i| i.time) + seconds,
            warning,
        });
    }

    /// Shows the outcome of a clipboard copy. One too large for Discord
    /// stays up with an offer to copy a smaller version, or is made smaller
    /// or kept right away if the user had that choice remembered. A warning
    /// still showing, such as that a screenshot is SDR, stays: the message
    /// goes under it, or the card for a large copy shows it.
    pub(crate) fn copied_ui(&mut self, copied: Copied, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let over_limit = self.settings.over_limit;
        self.too_big = (copied.too_big)
            .filter(|_| over_limit != OverLimit::Keep)
            .map(|too_big| (too_big, false));
        ctx.data_mut(|d| d.remove::<bool>(remember_id()));
        match &mut self.toast {
            Some(toast) if toast.warning && toast.until > now => {
                if self.too_big.is_none() {
                    toast.text = format!("{}\n{}", toast.text, copied.message);
                    toast.until = toast.until.max(now + TOAST_SECONDS);
                }
            }
            _ => self.show_toast(copied.message, ctx),
        }
        if over_limit == OverLimit::Smaller {
            self.copy_smaller_version();
        }
    }

    /// Copies a smaller version of the copy too large for Discord, in the
    /// background; the card says it is being made.
    fn copy_smaller_version(&mut self) {
        let Some((too_big, working)) = &mut self.too_big else {
            return;
        };
        *working = true;
        let too_big = too_big.clone();
        let clipboard = self.clipboard.clone();
        let options = self.batch_options(Existing::Replace, self.is_screenshot(&too_big.original));
        self.copy_in_background(move || {
            Copied::from(convert::copy_smaller(&clipboard, &too_big, &options))
        });
    }

    pub(crate) fn too_big_ui(&mut self, ctx: &egui::Context) {
        let Some((too_big, working)) = &self.too_big else {
            return;
        };
        let now = ctx.input(|i| i.time);
        let mut make_smaller = false;
        let mut close = false;
        let mut remember = ctx.data(|d| d.get_temp(remember_id()).unwrap_or(false));
        egui::Area::new(egui::Id::unique("too big"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 56.0))
            .show(ctx, |ui| {
                let visuals = ui.visuals();
                egui::Frame::new()
                    .fill(visuals.extreme_bg_color)
                    .stroke(visuals.window_stroke)
                    .corner_radius(8.0)
                    .shadow(visuals.popup_shadow)
                    .inner_margin(egui::Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_max_width(card_width(ctx));
                        if let Some(warning) =
                            self.toast.as_ref().filter(|t| t.warning && t.until > now)
                        {
                            ui.label(RichText::new(&warning.text).size(14.0));
                            ui.add_space(4.0);
                        }
                        ui.label(
                            RichText::new(format!(
                                "Copied {}. At {} it is over Discord's 10 MB limit.",
                                too_big.name,
                                hdrshot_core::share::megabytes(too_big.size)
                            ))
                            .size(14.0),
                        );
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            if *working {
                                ui.spinner();
                                ui.label("Making a smaller copy…");
                            } else {
                                make_smaller = ui
                                    .button("Copy a smaller version")
                                    .on_hover_text(
                                        "Copy it at 1440p, or lower if needed, so it fits \
                                         in 10 MB. The saved PNGs stay as they are.",
                                    )
                                    .clicked();
                                close = ui
                                    .button("Keep this one")
                                    .on_hover_text("Keep the full-size copy on the clipboard")
                                    .clicked();
                            }
                        });
                        if !*working {
                            ui.add_space(2.0);
                            theme::checkbox(ui, &mut remember, "Remember my choice").on_hover_text(
                                "Do the same from now on, without asking. Settings \
                                 has it under After converting, as Over 10 MB.",
                            );
                        }
                    });
            });
        let chose = close || make_smaller;
        if remember && chose {
            self.settings.over_limit = if make_smaller {
                OverLimit::Smaller
            } else {
                OverLimit::Keep
            };
        }
        ctx.data_mut(|d| d.insert_temp(remember_id(), remember && !chose));
        if close {
            self.too_big = None;
            self.toast = None;
        } else if make_smaller {
            self.copy_smaller_version();
        }
    }

    /// "Removed 5 images" with Undo, for a few seconds after removing
    /// files; longer while the pointer is on it. Returns whether it shows.
    pub(crate) fn undo_ui(&mut self, ctx: &egui::Context) -> bool {
        let running = self.running();
        let Some(removed) = &mut self.removed else {
            return false;
        };
        let now = ctx.input(|i| i.time);
        if now >= removed.until || running {
            self.removed = None;
            return false;
        }
        let count = removed.rows.len();
        let mut undo = false;
        let area = egui::Area::new(egui::Id::unique("undo"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 56.0))
            .show(ctx, |ui| {
                let visuals = ui.visuals();
                egui::Frame::new()
                    .fill(visuals.extreme_bg_color)
                    .stroke(visuals.window_stroke)
                    .corner_radius(8.0)
                    .shadow(visuals.popup_shadow)
                    .inner_margin(egui::Margin::symmetric(14, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("Removed {}", images(count))).size(14.0),
                            );
                            ui.add_space(8.0);
                            let shortcut = if cfg!(target_os = "macos") {
                                "Cmd+Z"
                            } else {
                                "Ctrl+Z"
                            };
                            undo = ui
                                .button("Undo")
                                .on_hover_text(format!("Put them back ({shortcut})"))
                                .clicked();
                        });
                    });
            });
        if area.response.contains_pointer() {
            removed.until = removed.until.max(now + 2.0);
        }
        if undo {
            self.undo_remove();
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(removed.until - now));
        }
        true
    }

    /// Copies to the clipboard with `copy` on a thread of its own: reading,
    /// rewriting and maybe shrinking the PNG takes a moment.
    pub(crate) fn copy_in_background(&self, copy: impl FnOnce() -> Copied + Send + 'static) {
        self.events.in_background(move || AppEvent::Copied(copy()));
    }

    pub(crate) fn toast_ui(&mut self, ctx: &egui::Context) {
        if self.too_big.is_some() {
            self.too_big_ui(ctx);
            return;
        }
        // Below Undo, if it shows.
        let top = if self.undo_ui(ctx) { 104.0 } else { 56.0 };
        let Some(toast) = &self.toast else { return };
        let left = toast.until - ctx.input(|i| i.time);
        if left <= 0.0 {
            self.toast = None;
            return;
        }
        // Fade out over the last half second.
        let opacity = (left / 0.5).min(1.0) as f32;
        egui::Area::new(egui::Id::unique("toast"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, top))
            .interactable(false)
            .show(ctx, |ui| {
                ui.set_opacity(opacity);
                let visuals = ui.visuals();
                egui::Frame::new()
                    .fill(visuals.extreme_bg_color)
                    .stroke(visuals.window_stroke)
                    .corner_radius(8.0)
                    .shadow(visuals.popup_shadow)
                    .inner_margin(egui::Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_max_width(card_width(ctx));
                        ui.label(RichText::new(&toast.text).size(14.0));
                    });
            });
        ctx.request_repaint();
    }
}

pub(crate) struct Toast {
    pub(crate) text: String,
    /// `egui` time at which it disappears.
    pub(crate) until: f64,
    /// Whether it warns about something, so that a toast coming after it
    /// doesn't hide it.
    pub(crate) warning: bool,
}

pub(crate) const TOAST_SECONDS: f64 = 3.0;

/// Where the card for a large copy keeps its Remember my choice tick, for
/// that card only: a choice made with it ticked goes into the settings.
fn remember_id() -> egui::Id {
    egui::Id::unique("remember too big choice")
}

/// Widest a toast may be: the window's width less a margin on each side,
/// so long file names wrap instead of running off the window.
pub(crate) fn card_width(ctx: &egui::Context) -> f32 {
    (ctx.content_rect().width() - 2.0 * 16.0 - 2.0 * 14.0).max(120.0)
}
