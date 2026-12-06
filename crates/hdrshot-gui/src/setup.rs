//! The first-run setup: a dialog a new install shows once, over either
//! view, that asks what Copy gives and which folder to watch, if any.
//! `--setup` on the command line shows it again.

use super::{App, CopyKind, Path, RichText, SetupStep, adding, theme, watching};

/// Shows the setup again when hdrshot starts with it.
pub(crate) const SETUP_FLAG: &str = "--setup";

/// The copy step's choices.
const COPY_CHOICES: [(CopyKind, &str); 2] = [
    (CopyKind::Discord, "PNG for Discord"),
    (CopyKind::File, "The saved file"),
];

/// A choice of the watch step.
#[derive(Clone, Copy)]
enum WatchChoice<'a> {
    /// A screenshot folder found on this computer.
    Folder(&'a Path),
    /// One chosen with the folder dialog.
    Other,
    None,
}

/// What the user did in the dialog this frame.
enum Action<'a> {
    Copy(CopyKind),
    Watch(WatchChoice<'a>),
    Back,
    Skip,
}

impl App {
    /// The setup dialog, while a step is left.
    pub(crate) fn setup_dialog(&mut self, ctx: &egui::Context) {
        let Some(step) = self.settings.setup else {
            return;
        };
        let folders = watching::capture_folders();
        let mut action = None;
        egui::Modal::new(egui::Id::unique("setup"))
            .frame(egui::Frame::popup(&ctx.global_style()).inner_margin(20))
            .show(ctx, |ui| {
                ui.set_width(360.0);
                ui.spacing_mut().item_spacing.y = 6.0;
                let (number, title, text) = match step {
                    SetupStep::Copy => (
                        1,
                        "What should Copy give?",
                        "PNG for Discord shows in HDR on Discord. The saved file is \
                         the image as saved, for HDR viewers, Windows Photos or a \
                         folder. Copy buttons, Ctrl+C and copying after converting \
                         use it.",
                    ),
                    SetupStep::Watch => (
                        2,
                        "Watch a folder for new screenshots?",
                        "While hdrshot runs, it converts each new image saved in \
                         the folder.",
                    ),
                };
                ui.label(
                    RichText::new(format!("Step {number} of 2"))
                        .size(12.0)
                        .weak(),
                );
                ui.label(RichText::new(title).font(theme::semibold(16.0)));
                ui.label(RichText::new(text).size(12.5).weak());
                ui.add_space(6.0);
                let choice = |ui: &mut egui::Ui, label: &str| {
                    ui.add_sized([ui.available_width(), 32.0], egui::Button::new(label))
                        .clicked()
                };
                match step {
                    SetupStep::Copy => {
                        for (kind, label) in COPY_CHOICES {
                            if choice(ui, label) {
                                action = Some(Action::Copy(kind));
                            }
                        }
                    }
                    SetupStep::Watch => {
                        for folder in folders {
                            if choice(ui, &format!("{} screenshots", folder.app)) {
                                action = Some(Action::Watch(WatchChoice::Folder(&folder.dir)));
                            }
                        }
                        if choice(ui, "Another folder…") {
                            action = Some(Action::Watch(WatchChoice::Other));
                        }
                        if choice(ui, "Don't watch a folder") {
                            action = Some(Action::Watch(WatchChoice::None));
                        }
                    }
                }
                ui.add_space(6.0);
                ui.label(
                    RichText::new("You can change this later in Settings.")
                        .size(12.0)
                        .weak(),
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if step == SetupStep::Watch && ui.button("Back").clicked() {
                        action = Some(Action::Back);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Skip setup").clicked() {
                            action = Some(Action::Skip);
                        }
                    });
                });
            });
        let Some(action) = action else { return };
        let s = &mut self.settings;
        let dir = match action {
            Action::Copy(kind) => {
                s.copy_kind = kind;
                s.setup = Some(SetupStep::Watch);
                return;
            }
            Action::Back => {
                s.setup = Some(SetupStep::Copy);
                return;
            }
            Action::Skip => {
                s.setup = None;
                return;
            }
            Action::Watch(WatchChoice::Folder(dir)) => Some(dir.to_path_buf()),
            // Cancelled: the step stays.
            Action::Watch(WatchChoice::Other) => match rfd::FileDialog::new()
                .set_title("Watch folder")
                .pick_folder()
            {
                Some(dir) => Some(dir),
                None => return,
            },
            Action::Watch(WatchChoice::None) => None,
        };
        s.setup = None;
        // Decided here, so the tip under the drop area doesn't ask again.
        s.hidden_tips.push(adding::WATCH_TIP.into());
        if let Some(dir) = dir {
            self.show_toast(format!("Watching {}", dir.display()), ctx);
            self.settings.watch_dir = Some(dir);
            self.settings.watch = true;
        }
    }
}
