//! The settings: chips under the file list that sum them up, each with a
//! menu for its choices, and the Settings page holding all of them.

use super::{
    App, AvifOptions, COPY_FILE_HINT, ConvertOptions, Deserialize, Entry, Existing, HdrFormat,
    Naming, NamingError, Output, OutputKind, Page, Path, PathBuf, Precision, RECYCLE_BIN, RichText,
    SdrFormat, SdrOptions, Serialize, Vec2, View, assoc, discord_copy_hint, folder_name, icons,
    msix, output_kind, screenshot, theme, tray, watching, window,
};

/// How many folders saved into before the save menu offers.
const RECENT_DIRS: usize = 3;

/// What Settings > Viewing > Open images full screen does.
const VIEWING_EXPLAINED: &str = if cfg!(target_os = "macos") {
    "Clicking an image shows it in true HDR on an HDR display. Off: in a window you can move \
     and resize. On: full screen. F, Control-Command-F or a double-click switches while it is \
     open, and that choice is kept for the next time."
} else {
    "Clicking an image shows it in true HDR on an HDR display. Off: in a window you can move \
     and resize. On: full screen. F, F11, Alt+Enter or a double-click switches while it is \
     open, and that choice is kept for the next time."
};

/// Height limits offered for the output, `None` keeping the source size.
const HEIGHTS: [Option<u32>; 5] = [None, Some(2160), Some(1440), Some(1080), Some(720)];

impl App {
    /// The row of chips under the file list.
    pub(crate) fn summary_chips(&mut self, ui: &mut egui::Ui) {
        let ids: Vec<egui::Id> = ["output", "save", "size", "after"]
            .iter()
            .map(|salt| ui.scope_id().with(("settings strip", *salt)))
            .collect();
        let is_open = |i: usize| egui::Popup::is_id_open(ui.ctx(), ids[i]);
        let items = self.chip_items(&is_open);
        let tuned = items.len() > 4;
        let hints = [
            "What to create",
            "Where to save",
            "Largest output size",
            "What happens after converting",
        ];
        let responses = theme::strip(ui, &items);
        for (i, response) in responses.iter().enumerate().take(4) {
            let response = if items[i].open {
                response.clone()
            } else {
                response.clone().on_hover_text(hints[i])
            };
            strip_menu(&response, ids[i], |ui| match i {
                0 => settings_grid(ui, "output menu", |ui| self.output_rows(ui)),
                1 => {
                    if self.save_menu(ui) {
                        ui.close();
                    }
                }
                2 => self.size_menu(ui),
                _ => settings_grid(ui, "after menu", |ui| self.after_rows(ui)),
            });
        }
        if tuned
            && responses[4]
                .clone()
                .on_hover_text(
                    "Fine-tuning is changed for this session. Click to see it in Settings.",
                )
                .clicked()
        {
            self.page = Page::Settings;
        }
    }

    /// The chips, one per menu, and "Tuning" when fine-tuning is changed.
    fn chip_items(&self, is_open: &dyn Fn(usize) -> bool) -> Vec<theme::StripItem> {
        let save = self.settings.save_summary();
        let save = save.strip_prefix("In ").unwrap_or(&save).to_owned();
        let no_folder = self.settings.save_to_folder && self.settings.output_dir.is_none();
        let size = size_value(self.max_height);
        let mut items = vec![
            theme::StripItem {
                label: "Format",
                value: self.settings.output.label(),
                accented: false,
                open: is_open(0),
            },
            theme::StripItem {
                label: "Save to",
                value: save,
                accented: no_folder,
                open: is_open(1),
            },
            theme::StripItem {
                label: "Size",
                value: size,
                accented: false,
                open: is_open(2),
            },
            theme::StripItem {
                label: "After",
                value: self.settings.after_summary(),
                accented: false,
                open: is_open(3),
            },
        ];
        if !self.tuning.is_default() {
            items.push(theme::StripItem {
                label: "Tuning",
                value: "Custom".to_owned(),
                accented: true,
                open: false,
            });
        }
        items
    }

    /// The Size chip's menu: the height limits.
    fn size_menu(&mut self, ui: &mut egui::Ui) {
        ui.set_max_width(260.0);
        let labels: Vec<_> = HEIGHTS
            .iter()
            .map(|&h| (h, self.resolution_label(h)))
            .collect();
        for (h, label) in labels {
            if ui
                .selectable_value(&mut self.max_height, h, label)
                .clicked()
            {
                ui.close();
            }
        }
        ui.label(
            RichText::new("Keeps the aspect ratio. Smaller images are never scaled up.")
                .weak()
                .size(12.0),
        );
    }

    /// The Settings page over the window, `shown` of the way in: it slides
    /// in from the right as it fades in. Only in place does it take clicks.
    pub(crate) fn settings_layer(&mut self, ctx: &egui::Context, frame: egui::Frame, shown: f32) {
        let screen = ctx.content_rect();
        let offset = (1.0 - shown) * screen.width() * 0.15;
        egui::Area::new(egui::Id::unique("settings page"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min + Vec2::new(offset, 0.0))
            .constrain(false)
            .fade_in(false)
            .interactable(self.settings_shown())
            .show(ctx, |ui| {
                ui.set_opacity(shown);
                frame.show(ui, |ui| {
                    let size = screen.size() - frame.total_margin().sum();
                    ui.set_min_size(size);
                    ui.set_max_size(size);
                    self.settings_page(ui);
                });
            });
    }

    pub(crate) fn settings_page(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if theme::icon_button(ui, icons::back)
                .on_hover_text("Back to the files (Esc)")
                .clicked()
            {
                self.page = Page::Main;
            }
            ui.add_space(2.0);
            ui.label(RichText::new("Settings").font(theme::semibold(18.0)));
        });
        ui.add_space(4.0);
        // The scroll bar floats over the content by default; keep the
        // cards' right edge clear of it.
        let scroll = &mut ui.spacing_mut().scroll;
        scroll.floating_allocated_width =
            scroll.bar_inner_margin + scroll.bar_width + scroll.bar_outer_margin;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| self.settings_sections(ui));
    }

    /// Every section of the Settings page.
    fn settings_sections(&mut self, ui: &mut egui::Ui) {
        if self.running() {
            ui.weak("Settings can be changed once the images are converted.");
        }
        // Ordered by job: taking screenshots first, as most use the
        // app for that, then converting files, then the app itself,
        // and settings few need last.
        ui.add_enabled_ui(!self.running(), |ui| {
            if screenshot::SUPPORTED || ALL_SECTIONS {
                theme::section(ui, "Screenshots");
                theme::card(ui, |ui| self.screenshot_ui(ui));
                theme::subsection(ui, "Saving screenshots");
                theme::card(ui, |ui| self.screenshot_saving_ui(ui));
                theme::subsection(ui, "After a screenshot");
                theme::card(ui, |ui| {
                    settings_grid(ui, "after screenshot", |ui| {
                        self.screenshot_after_rows(ui);
                    });
                });
            }
            theme::section(ui, "Converting files");
            theme::card(ui, |ui| {
                settings_grid(ui, "output", |ui| {
                    self.output_rows(ui);
                    self.resolution_row(ui);
                });
                self.what_gets_saved_ui(ui, OutputFor::Converting);
            });
            theme::subsection(ui, "Saving");
            theme::card(ui, |ui| self.saving_ui(ui));
            theme::subsection(ui, "After converting");
            theme::card(ui, |ui| {
                settings_grid(ui, "after", |ui| self.after_rows(ui));
            });
            theme::section(ui, "Watch folder");
            theme::card(ui, |ui| self.watch_ui(ui));
        });
        if hdrshot_platform::view::AVAILABLE || ALL_SECTIONS {
            theme::section(ui, "Viewing");
            theme::card(ui, |ui| {
                settings_grid(ui, "viewing", |ui| self.viewing_rows(ui));
            });
        }
        theme::section(ui, "App");
        theme::card(ui, |ui| {
            settings_grid(ui, "general", |ui| self.general_rows(ui));
        });
        if tray::SUPPORTED || ALL_SECTIONS {
            theme::subsection(ui, "Background");
            theme::card(ui, |ui| {
                settings_grid(ui, "background", |ui| self.background_rows(ui));
            });
        }
        ui.add_enabled_ui(!self.running(), |ui| {
            theme::section(ui, "Advanced");
            theme::subsection(ui, "File names");
            theme::card(ui, |ui| self.names_ui(ui));
            theme::subsection(ui, "Fine-tuning");
            theme::card(ui, |ui| self.tuning_ui(ui));
        });
    }

    /// How the HDR viewer opens: a row of a two-column grid.
    fn viewing_rows(&mut self, ui: &mut egui::Ui) {
        theme::row_label(ui, "HDR viewer");
        theme::explained(ui, VIEWING_EXPLAINED, |ui| {
            theme::checkbox(
                ui,
                &mut self.settings.view_full_screen,
                "Open images full screen",
            )
        });
        ui.end_row();
    }

    /// The theme, the weekly update check and the default app: rows of a
    /// two-column grid.
    fn general_rows(&mut self, ui: &mut egui::Ui) {
        theme::row_label(ui, "Theme");
        if theme::segmented(
            ui,
            &mut self.settings.theme,
            &[
                (
                    ThemeChoice::System,
                    "System",
                    "Light or dark, as the system is set",
                ),
                (ThemeChoice::Light, "Light", "Always light"),
                (ThemeChoice::Dark, "Dark", "Always dark"),
            ],
        ) {
            self.settings.theme.apply(ui.ctx());
        }
        ui.end_row();

        // The Store updates its copies itself.
        if !msix::packaged() {
            theme::row_label(ui, "Updates");
            theme::explained(
                ui,
                "When hdrshot starts, ask GitHub for its latest release at most once \
                 a week. If there is a newer one, the link at the bottom of the window \
                 offers it; nothing is downloaded until you choose Update. This also \
                 asks GitHub about once a day how many stars hdrshot has, to show \
                 by the GitHub logo.",
                |ui| {
                    theme::checkbox(
                        ui,
                        &mut self.settings.update_check,
                        "Check for updates once a week",
                    )
                },
            );
            ui.end_row();
        }

        if assoc::SUPPORTED {
            theme::row_label(ui, "Files");
            self.default_app_ui(ui);
            ui.end_row();
        }

        theme::row_label(ui, "Feedback");
        ui.horizontal_wrapped(|ui| {
            // A link that doesn't fit goes on the next line whole.
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            if ui
                .hyperlink_to("Report a problem", report_url())
                .on_hover_text(
                    "Copies the details a report needs (see Copy diagnostics), then opens \
                     a bug report on GitHub with this version filled in. Paste them there, \
                     and attach the file you saw the problem with.",
                )
                .clicked()
            {
                self.copy_diagnostics(ui.ctx());
            }
            ui.add_space(12.0);
            if ui
                .link("Copy diagnostics")
                .on_hover_text(
                    "Copies the version, Windows version, each screen's HDR state, your \
                     settings and how the last screenshots went, to paste into a bug \
                     report. No images or folder names are included.",
                )
                .clicked()
            {
                self.copy_diagnostics(ui.ctx());
            }
            ui.add_space(12.0);
            ui.hyperlink_to("Ask a question", DISCUSSIONS_URL)
                .on_hover_text("Opens hdrshot's Discussions on GitHub");
        });
        ui.end_row();
    }

    /// Puts the details a bug report needs on the clipboard, and says so.
    pub(crate) fn copy_diagnostics(&mut self, ctx: &egui::Context) {
        let report =
            hdrshot_platform::diagnostics::report("Desktop app", &self.diagnostic_settings());
        ctx.copy_text(report);
        self.show_toast(
            "Copied the diagnostics. Paste them into the bug report.".to_owned(),
            ctx,
        );
    }

    /// The settings a bug report needs, in plain words.
    fn diagnostic_settings(&self) -> Vec<(&'static str, String)> {
        let s = &self.settings;
        let on = |b: bool| if b { "on" } else { "off" }.to_owned();
        let mut list = vec![
            ("Output", s.output.label()),
            ("Save to", s.save_summary()),
            ("After converting", s.after_summary()),
            ("Resolution", size_value(self.max_height)),
            (
                "Fine-tuning",
                if self.tuning.is_default() {
                    "automatic"
                } else {
                    "changed"
                }
                .to_owned(),
            ),
            (
                "Full 16-bit",
                on(s.output.hdr().and_then(HdrFormat::precision) == Some(Precision::Full)),
            ),
            ("Watch folder", on(self.watch.watching().is_some())),
        ];
        if screenshot::SUPPORTED {
            list.extend([
                ("Screenshot output", s.screenshot_summary()),
                ("Screenshot area", s.screenshot_area.label().to_owned()),
                ("Screenshot shortcut", s.screenshot_shortcut.to_string()),
                ("Region shortcut", s.region_shortcut.to_string()),
                ("Copy region shortcut", s.region_copy_shortcut.to_string()),
                ("Live region", on(s.live_region)),
                ("Controller", s.controller_shortcut.to_string()),
                ("Shutter sound", on(s.shutter_sound)),
                ("Shutter sound file", on(s.shutter_sound_file.is_some())),
                ("Wait", format!("{} s", s.screenshot_delay)),
                ("Afterwards", s.after_shot.label().to_owned()),
            ]);
        }
        if tray::SUPPORTED {
            list.push(("Tray", on(s.tray)));
        }
        list
    }

    /// What to create, in which formats, with each format's own settings
    /// right under it: rows of a two-column grid. Only the settings of the
    /// formats made show, so none looks like it applies when it doesn't.
    /// The same on the Settings page and in the Output menu under the list.
    pub(crate) fn output_rows(&mut self, ui: &mut egui::Ui) {
        output_rows(ui, &mut self.settings.output);
    }
    /// The Resolution row of the Settings page's grid.
    pub(crate) fn resolution_row(&mut self, ui: &mut egui::Ui) {
        theme::row_label(ui, "Resolution");
        let selected = self.resolution_label(self.max_height);
        let labels: Vec<_> = HEIGHTS
            .iter()
            .map(|&h| (h, self.resolution_label(h)))
            .collect();
        theme::explained(ui, RESOLUTION_HINT, |ui| {
            egui::ComboBox::from_id_salt("resolution")
                .selected_text(selected)
                .show_ui(ui, |ui| {
                    for (h, label) in labels {
                        ui.selectable_value(&mut self.max_height, h, label);
                    }
                })
                .response
        });
        ui.end_row();
    }

    /// A height limit's name, with the size the listed files come out at.
    pub(crate) fn resolution_label(&self, max_height: Option<u32>) -> String {
        let name = max_height.map_or_else(|| "Source".to_owned(), |h| format!("{h}p"));
        match output_size(&self.files, max_height) {
            OutputSize::Unknown => name,
            OutputSize::Same(w, h) => format!("{name} ({w}×{h})"),
            OutputSize::Varies => format!("{name} (sizes vary)"),
        }
    }

    /// The choices of where to save: next to each original, one of the
    /// folders chosen lately, or a new one. Returns whether one was made.
    pub(crate) fn save_menu(&mut self, ui: &mut egui::Ui) -> bool {
        let mut chosen = false;
        let folders = self.settings.save_folders();
        let s = &mut self.settings;
        if ui
            .selectable_label(!s.save_to_folder, "Next to each original")
            .on_hover_text("Save the new files in the folder of the image they come from")
            .clicked()
        {
            s.save_to_folder = false;
            chosen = true;
        }
        for dir in folders {
            let selected = s.save_to_folder && s.output_dir.as_ref() == Some(&dir);
            if ui
                .selectable_label(selected, folder_name(&dir))
                .on_hover_text(dir.display().to_string())
                .clicked()
            {
                s.use_output_dir(dir);
                chosen = true;
            }
        }
        ui.separator();
        if ui.button("Choose a folder…").clicked() {
            let mut dialog = rfd::FileDialog::new().set_title("Save images to");
            if let Some(dir) = &s.output_dir {
                dialog = dialog.set_directory(dir);
            }
            if let Some(dir) = dialog.pick_folder() {
                s.use_output_dir(dir);
            }
            chosen = true;
        }
        chosen
    }

    /// Where the images go and how they are named.
    pub(crate) fn saving_ui(&mut self, ui: &mut egui::Ui) {
        settings_grid(ui, "saving", |ui| {
            theme::row_label(ui, "Save to");
            let selected = match (&self.settings.output_dir, self.settings.save_to_folder) {
                (_, false) => "Next to each original".to_owned(),
                (Some(dir), true) => dir.display().to_string(),
                (None, true) => "Choose a folder…".to_owned(),
            };
            egui::ComboBox::from_id_salt("save to")
                .selected_text(selected)
                .width(ui.available_width().min(300.0))
                .truncate()
                .show_ui(ui, |ui| self.save_menu(ui));
            ui.end_row();
        });
        ui.add_space(4.0);
        theme::explained(
            ui,
            "Give each PNG the date of its screenshot, so folders sorted \
             by date stay in capture order",
            |ui| theme::checkbox(ui, &mut self.settings.keep_date, "Keep the capture date"),
        );
    }

    /// How the files are named: subfolders, the _hdr and _sdr endings and a
    /// custom pattern, under Advanced.
    fn names_ui(&mut self, ui: &mut egui::Ui) {
        let s = &mut self.settings;
        theme::explained(ui, "Put them in folders named hdr and sdr", |ui| {
            theme::checkbox(
                ui,
                &mut s.subfolders,
                "Save HDR and SDR images in subfolders",
            )
        });
        let needed = s.suffix_needed();
        let mut suffix = s.type_suffix || needed;
        ui.add_enabled_ui(!needed && !s.custom_names, |ui| {
            if theme::explained(ui, "Off: shot.jxr becomes shot.png", |ui| {
                theme::checkbox(ui, &mut suffix, "End file names in _hdr and _sdr")
            })
            .on_disabled_hover_text(
                "Needed to tell the two PNGs apart when both are saved in the \
                     same folder",
            )
            .changed()
            {
                s.type_suffix = suffix;
            }
        });
        ui.horizontal(|ui| {
            theme::checkbox(ui, &mut s.custom_names, "Custom file names");
            theme::info_icon(
                ui,
                "Name files by a pattern: {name} is the original's name, {type} is \
                 hdr or sdr",
            );
            ui.add_enabled(
                s.custom_names,
                egui::TextEdit::singleline(&mut s.name_pattern)
                    .desired_width(180.0)
                    .hint_text(Naming::DEFAULT_PATTERN),
            );
        });
        let problems: Vec<String> = [Some(s.output), s.screenshot_output]
            .into_iter()
            .flatten()
            .filter_map(|output| Some(s.custom_naming(output)?.err()?.to_string()))
            .collect();
        if let Some(problem) = problems.first() {
            let mut text = problem.clone();
            if let Some(first) = text.get(..1) {
                text = first.to_uppercase() + &text[1..];
            }
            ui.label(
                RichText::new(format!("{text}. The usual names are used until then."))
                    .color(ui.visuals().error_fg_color),
            );
        }
    }

    /// What gets saved for one image with the current settings: the exact
    /// names of the files made, where they go and what happens to the
    /// original, using the first listed image or a sample name; for
    /// screenshots, a sample screenshot. Shown right under the output
    /// choices, so a change there shows its effect at once.
    pub(crate) fn what_gets_saved_ui(&self, ui: &mut egui::Ui, which: OutputFor) {
        let (input, names, original) = match which {
            OutputFor::Converting => {
                let input = self
                    .files
                    .iter()
                    .find(|e| !self.is_screenshot(&e.path))
                    .map_or_else(|| PathBuf::from(SAMPLE_INPUT), |entry| entry.path.clone());
                let options = self.convert_options(Existing::Skip);
                let original = if self.settings.trash_originals {
                    format!("The original goes to the {RECYCLE_BIN}.")
                } else {
                    "The original stays where it is.".to_owned()
                };
                (input.clone(), saved_names(&input, &options), original)
            }
            OutputFor::Screenshots => {
                let dir = self.screenshot_dir().unwrap_or_default();
                let dir = if self.settings.screenshot_game_folders {
                    dir.join(SAMPLE_GAME)
                } else {
                    dir
                };
                let originals = self.settings.keep_originals;
                let jxr_dir = if originals {
                    dir.join(hdrshot_core::ORIGINALS_FOLDER)
                } else {
                    dir
                };
                let input = jxr_dir.join(format!("{SAMPLE_GAME} {SAMPLE_TIME}.jxr"));
                let options = self.batch_options(Existing::Skip, true);
                let original = if originals {
                    format!(
                        "The original JPEG XR is kept in the {} folder, to convert it \
                         again later.",
                        hdrshot_core::ORIGINALS_FOLDER
                    )
                } else {
                    "The JPEG XR screenshot goes to the Recycle Bin once converted.".to_owned()
                };
                (input.clone(), saved_names(&input, &options), original)
            }
        };
        ui.add_space(6.0);
        // The page's color, set into the card.
        egui::Frame::new()
            .fill(ui.visuals().panel_fill)
            .corner_radius(6.0)
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 3.0;
                let source = input.file_name().unwrap_or_default().to_string_lossy();
                ui.label(
                    RichText::new(format!("What gets saved: {source} becomes"))
                        .size(12.0)
                        .weak(),
                );
                for name in names {
                    ui.add(egui::Label::new(RichText::new(name).size(13.0)).truncate());
                }
                ui.label(RichText::new(original).size(12.0).weak());
            });
    }

    /// The clipboard copy and the Recycle Bin: rows of a two-column grid.
    pub(crate) fn after_rows(&mut self, ui: &mut egui::Ui) {
        theme::row_label(ui, "Clipboard");
        let hint = if screenshot::SUPPORTED {
            "After converting, copy the last image to the clipboard as a file \
             (the HDR one if made), as Copy gives says. Screenshots follow \
             Afterwards under Screenshots instead."
        } else {
            "After converting, copy the last image to the clipboard as a file \
             (the HDR one if made), as Copy gives says"
        };
        theme::explained(ui, hint, |ui| {
            theme::checkbox(
                ui,
                &mut self.settings.copy_to_clipboard,
                "Copy the last converted image",
            )
        });
        ui.end_row();

        // Segments rather than a drop-down: these rows also show in the
        // strip's After menu, which a drop-down's list, opening outside
        // it, would close.
        theme::row_label(ui, "Copy gives");
        let discord = discord_copy_hint();
        theme::segmented(
            ui,
            &mut self.settings.copy_kind,
            &[
                (CopyKind::Discord, "PNG for Discord", discord.as_str()),
                (CopyKind::File, "The saved file", COPY_FILE_HINT),
            ],
        );
        ui.end_row();

        theme::row_label(ui, "Over 10 MB");
        theme::segmented(
            ui,
            &mut self.settings.over_limit,
            &[
                (
                    OverLimit::Ask,
                    "Ask",
                    "When a copy for Discord is over its 10 MB upload limit, offer \
                     a smaller version or to keep this one",
                ),
                (
                    OverLimit::Smaller,
                    "Copy smaller",
                    "Copy it at 1440p, or lower if needed, so it fits in the 10 MB \
                     that accounts without Nitro can upload. The saved files stay \
                     as they are.",
                ),
                (
                    OverLimit::Keep,
                    "Keep full size",
                    "Keep the full-size copy, for Nitro, which takes larger files",
                ),
            ],
        );
        ui.end_row();

        theme::row_label(ui, "Originals");
        let hint = format!(
            "Once all of an image's files are saved, move the original to the \
             {RECYCLE_BIN}, so only the converted files are left. It can \
             be restored from there. Images that fail, or whose files already \
             existed, are kept, and so is everything when you stop the batch."
        );
        theme::explained(ui, &hint, |ui| {
            theme::checkbox(
                ui,
                &mut self.settings.trash_originals,
                format!("Move the original to the {RECYCLE_BIN}"),
            )
        });
        ui.end_row();
    }

    pub(crate) fn tuning_ui(&mut self, ui: &mut egui::Ui) {
        ui.label(
            RichText::new(
                "Not needed normally: by default the results match the original \
                 image. Use these only to fine-tune the result. They reset when \
                 hdrshot closes.",
            )
            .weak(),
        );
        let t = &mut self.tuning;
        let hdr = self.settings.output.hdr().is_some();
        fn nits(value: &mut f32, min: f32) -> egui::DragValue<'_> {
            egui::DragValue::new(value)
                .range(min..=10_000.0)
                .speed(5.0)
                .suffix(" nits")
        }
        egui::Grid::new("tuning")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                // The checkboxes are in the first column.
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                ui.add_enabled_ui(hdr, |ui| {
                    theme::explained(
                        ui,
                        "Roll off highlights brighter than this in the HDR image. \
                         Off keeps the original brightness.",
                        |ui| theme::checkbox(ui, &mut t.limit_hdr_peak, "Limit HDR peak"),
                    );
                });
                ui.add_enabled(hdr && t.limit_hdr_peak, nits(&mut t.hdr_peak, 100.0));
                ui.end_row();

                theme::explained(
                    ui,
                    "HDR brightness that becomes white in the SDR image. \
                     Lower makes the SDR picture brighter. At the default, 80, \
                     hdrshot's screenshots use the screen's SDR content \
                     brightness, and phone photos keep their own SDR white.",
                    // Lined up with the labels of the checkboxes around it.
                    |ui| {
                        let s = ui.spacing();
                        ui.add_space(s.icon_width + s.icon_spacing);
                        ui.label("SDR white")
                    },
                );
                ui.horizontal(|ui| {
                    ui.add(nits(&mut t.sdr_white, 10.0));
                    let default = SdrOptions::default().white_nits;
                    if t.sdr_white != default && ui.small_button("Reset").clicked() {
                        t.sdr_white = default;
                    }
                });
                ui.end_row();

                theme::explained(
                    ui,
                    "HDR brightness that maps to full SDR white. \
                     Off uses the brightest 0.1% of each image.",
                    |ui| theme::checkbox(ui, &mut t.fixed_sdr_peak, "Fixed SDR peak"),
                );
                ui.add_enabled(t.fixed_sdr_peak, nits(&mut t.sdr_peak, 10.0));
                ui.end_row();

                theme::explained(
                    ui,
                    "For OpenEXR, Radiance and float JPEG XL files: the \
                     brightness of a value of 1.0. Off uses the file's own value, or 80 nits. \
                     For phone photos: the brightness of SDR white. Off uses 203 nits.",
                    |ui| theme::checkbox(ui, &mut t.fixed_input_white, "Render white"),
                );
                ui.add_enabled(t.fixed_input_white, nits(&mut t.input_white, 1.0));
                ui.end_row();
            });
        if !t.is_default() && ui.button("Back to automatic").clicked() {
            *t = Tuning::default();
        }
    }
}

/// The choices for what to create.
pub(crate) const KIND_CHOICES: [(OutputKind, &str, &str); 3] = [
    (
        OutputKind::Both,
        "HDR + SDR",
        "Two files per image: the HDR image and a tone-mapped SDR copy",
    ),
    (
        OutputKind::Hdr,
        "HDR only",
        "One file per image: the HDR image, in the format chosen below",
    ),
    (
        OutputKind::Sdr,
        "SDR only",
        "One file per image: a tone-mapped 8-bit image that looks right everywhere",
    ),
];

/// Which output the "What gets saved" panel shows: the one for
/// converting, or the screenshots' own.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum OutputFor {
    Converting,
    Screenshots,
}

/// What to create, and each format made with its settings right under
/// it, so no setting shows that would do nothing: rows of a grid.
pub(crate) fn output_rows(ui: &mut egui::Ui, output: &mut Output) {
    theme::row_label(ui, "Create");
    let mut kind = output.kind();
    if theme::segmented(ui, &mut kind, &KIND_CHOICES) {
        *output = output.with_kind(kind);
    }
    ui.end_row();
    if let Some(hdr) = output.hdr_mut() {
        theme::row_label(ui, "HDR format");
        hdr_format_choice(ui, hdr);
        ui.end_row();
        ui.label("");
        ui.add(egui::Label::new(RichText::new(hdr.shows_hdr_in()).weak().size(12.0)).wrap());
        ui.end_row();
        hdr_detail_rows(ui, hdr);
    }
    if let Some(sdr) = output.sdr_mut() {
        theme::row_label(ui, "SDR format");
        sdr_format_choice(ui, sdr);
        ui.end_row();
        if let SdrFormat::Jpeg { quality } = sdr {
            theme::row_label(ui, "SDR JPEG quality");
            quality_slider(
                ui,
                quality,
                1..=100,
                SdrFormat::DEFAULT_JPEG_QUALITY,
                "Quality of SDR JPEGs; higher is sharper and larger",
            );
            ui.end_row();
        }
    }
}

/// A slider with an explanation, and a Reset button once moved.
fn quality_slider(
    ui: &mut egui::Ui,
    value: &mut u8,
    range: std::ops::RangeInclusive<u8>,
    default: u8,
    hint: &str,
) {
    ui.horizontal(|ui| {
        ui.add(egui::Slider::new(value, range));
        theme::info_icon(ui, hint);
        if *value != default && ui.small_button("Reset").clicked() {
            *value = default;
        }
    });
}

/// The settings of the HDR format, under its choice.
fn hdr_detail_rows(ui: &mut egui::Ui, format: &mut HdrFormat) {
    let note = |ui: &mut egui::Ui, text: &str| {
        ui.label("");
        ui.label(RichText::new(text).weak());
        ui.end_row();
    };
    match format {
        HdrFormat::Avif(avif) => {
            let defaults = AvifOptions::DEFAULT;
            theme::row_label(ui, "AVIF quality");
            quality_slider(
                ui,
                &mut avif.quality,
                1..=100,
                defaults.quality,
                "Higher is closer to the original and larger",
            );
            ui.end_row();
            theme::row_label(ui, "AVIF speed");
            quality_slider(
                ui,
                &mut avif.speed,
                0..=10,
                defaults.speed,
                "0 is the slowest and gives the smallest file, 10 the fastest",
            );
            ui.end_row();
            ui.label("");
            let mut half = !avif.full_color;
            theme::explained(
                ui,
                "Store color at half resolution: smaller files, but colored text and \
                 thin colored edges get softer",
                |ui| theme::checkbox(ui, &mut half, "Smaller AVIF color (4:2:0)"),
            );
            avif.full_color = !half;
            ui.end_row();
        }
        HdrFormat::UltraHdr => note(ui, "Its quality is set for screenshots, with sharp text."),
        HdrFormat::Png(png) => {
            note(ui, "Lossless, so there is no quality to set.");
            ui.label("");
            theme::explained(ui, ELECTRON_DISCORD_HINT, |ui| {
                theme::checkbox(
                    ui,
                    &mut png.for_discord,
                    "PNG for Discord's Electron client",
                )
            });
            ui.end_row();
            if png.for_discord {
                ui.label("");
                ui.label(
                    RichText::new("Windows Photos and most HDR viewers show these PNGs in SDR.")
                        .color(ui.visuals().warn_fg_color),
                );
                ui.end_row();
            }
            precision_row(
                ui,
                &mut png.precision,
                "Full 16-bit HDR PNG",
                PNG_16BIT_HINT,
                (Precision::Full, "Files about twice as large."),
            );
        }
        HdrFormat::Jxl(precision) => {
            note(ui, "Lossless, so there is no quality to set.");
            precision_row(
                ui,
                precision,
                "Full 16-bit JPEG XL",
                JXL_16BIT_HINT,
                (Precision::TenBit, "BandiView shows these files in SDR."),
            );
        }
    }
}

const ELECTRON_DISCORD_HINT: &str = "Saves HDR PNGs without their cICP and mDCV chunks. \
     Discord's Electron client turns PNGs with cICP yellow; without it, that client shows them \
     in HDR with the right colors. The new Phoenix client (Rust) shows PNGs with cICP correctly \
     and doesn't need this anymore.\n\n\
     Windows Photos and most other HDR viewers need cICP to show HDR, so they show these PNGs in \
     SDR only. Leave this off unless you upload the saved files to the Electron client yourself: \
     Copy for Discord already copies a version it shows correctly.";

const PNG_16BIT_HINT: &str = "Keep all 16 bits of brightness steps instead of 10, the precision \
     HDR screens show. The files get about twice as large for a difference you won't see; for \
     editing, the JPEG XR original keeps everything anyway.";

const JXL_16BIT_HINT: &str = "Keep all 16 bits of brightness steps instead of 10, the precision \
     HDR screens show. BandiView needs them: it shows 10-bit JPEG XL files washed out, in SDR. \
     Turn this off for files about half the size if your viewers show 10-bit files in HDR, as \
     Chrome does.";

/// The Full 16-bit checkbox, with `note` below it while the precision is
/// the one it names.
fn precision_row(
    ui: &mut egui::Ui,
    precision: &mut Precision,
    label: &str,
    hint: &str,
    note: (Precision, &str),
) {
    ui.label("");
    let mut full = *precision == Precision::Full;
    theme::explained(ui, hint, |ui| theme::checkbox(ui, &mut full, label));
    *precision = if full {
        Precision::Full
    } else {
        Precision::TenBit
    };
    ui.end_row();
    if *precision == note.0 {
        ui.label("");
        ui.label(RichText::new(note.1).weak());
        ui.end_row();
    }
}

/// The HDR format choice: picking another format starts from its
/// defaults.
pub(crate) fn hdr_format_choice(ui: &mut egui::Ui, format: &mut HdrFormat) {
    const HINTS: [&str; 4] = [
        "Lossless PNG. The largest files, shown in HDR almost everywhere.",
        "10-bit AVIF, about a twentieth of the PNG's size. Takes a few seconds per image.",
        "A JPEG with a gain map: SDR in every app, HDR where gain maps are read.",
        "Lossless JPEG XL. In 16 bits, which BandiView needs for HDR, larger than \
         the PNG; in 10 bits, smaller than the PNG for games and photos.",
    ];
    let choices: Vec<(usize, &str, &str)> = HdrFormat::ALL
        .iter()
        .zip(HINTS)
        .map(|(f, hint)| (f.index(), f.name(), hint))
        .collect();
    let mut index = format.index();
    if theme::segmented(ui, &mut index, &choices) {
        *format = HdrFormat::ALL[index];
    }
}

/// The SDR format choice.
pub(crate) fn sdr_format_choice(ui: &mut egui::Ui, format: &mut SdrFormat) {
    let mut jpeg = matches!(format, SdrFormat::Jpeg { .. });
    let changed = theme::segmented(
        ui,
        &mut jpeg,
        &[
            (
                false,
                "PNG",
                "8-bit lossless PNG, the exact tone-mapped picture",
            ),
            (
                true,
                "JPEG",
                "JPEG, a fraction of the PNG's size, for chats and forums \
                 that don't show HDR. Transparency is lost.",
            ),
        ],
    );
    if changed {
        *format = if jpeg {
            SdrFormat::JPEG
        } else {
            SdrFormat::Png
        };
    }
}

/// Whether the Settings page also shows the sections of features this
/// platform lacks, so the layout tests can check that they fit.
const ALL_SECTIONS: bool = cfg!(test);

const RESOLUTION_HINT: &str = "Scale images taller than this down to this height, keeping the \
     aspect ratio, so ultrawide images stay ultrawide. Smaller images are never scaled up. \
     The size in brackets is what the listed files come out at.";

/// The image whose names the Settings page shows while the list is empty.
const SAMPLE_INPUT: &str = "Screenshot 2026-10-14 212314.jxr";

/// The screenshot whose files the Screenshots settings show.
const SAMPLE_GAME: &str = "Game";
const SAMPLE_TIME: &str = "2026-12-06 00-45-28";

/// The files `input` becomes with `options`, each with its type, e.g.
/// "shot_hdr.jxl (HDR JPEG XL)", and the folder they go to when it isn't
/// the original's.
pub(crate) fn saved_names(input: &Path, options: &ConvertOptions) -> Vec<String> {
    let outputs = hdrshot_core::output_paths(input, options);
    let kinds = [(outputs.hdr.as_ref(), true), (outputs.sdr.as_ref(), false)]
        .into_iter()
        .filter_map(|(path, hdr)| path.map(|p| output_kind(p, hdr)));
    let mut names: Vec<String> = name_preview(input, options)
        .into_iter()
        .zip(kinds)
        .map(|(name, kind)| format!("{name} ({kind})"))
        .collect();
    if let Some(dir) = &options.output_dir {
        names.push(format!("in {}", dir.display()));
    }
    names
}

/// The files `input` becomes with `options`, as paths from the folder they
/// are saved in, e.g. `hdr/shot_hdr.png` with subfolders.
pub(crate) fn name_preview(input: &Path, options: &ConvertOptions) -> Vec<String> {
    let outputs = hdrshot_core::output_paths(input, options);
    let dir = options
        .output_dir
        .clone()
        .or_else(|| input.parent().map(Path::to_path_buf))
        .unwrap_or_default();
    [outputs.hdr, outputs.sdr]
        .into_iter()
        .flatten()
        .map(|path| {
            let path = path.strip_prefix(&dir).unwrap_or(&path);
            path.components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/")
        })
        .collect()
}

/// A two-column grid of labelled settings.
const DISCUSSIONS_URL: &str = "https://github.com/snaketech-tu/hdrshot/discussions";

/// A new bug report on GitHub, with the version, the desktop app and, where
/// it is clear, the operating system already filled in.
pub(crate) fn report_url() -> String {
    let os = match std::env::consts::OS {
        "macos" => "&os=macOS",
        "linux" => "&os=Linux",
        _ => "",
    };
    format!(
        "https://github.com/snaketech-tu/hdrshot/issues/new?template=bug.yml&version={}&surface=Desktop%20app{os}",
        env!("CARGO_PKG_VERSION")
    )
}

pub(crate) fn settings_grid(ui: &mut egui::Ui, id: &str, add_rows: impl FnOnce(&mut egui::Ui)) {
    egui::Grid::new(id)
        .num_columns(2)
        .spacing([16.0, 10.0])
        .show(ui, add_rows);
}

/// Opens `menu` above a part of the settings strip when it is clicked.
fn strip_menu(response: &egui::Response, id: egui::Id, menu: impl FnOnce(&mut egui::Ui)) {
    egui::Popup::from_toggle_button_response(response)
        .id(id)
        .align(egui::RectAlign::TOP_START)
        .gap(6.0)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_min_width(220.0);
            menu(ui);
        });
}

/// What the settings strip says under Size.
pub(crate) fn size_value(max_height: Option<u32>) -> String {
    max_height.map_or_else(|| "Source".to_owned(), |h| format!("Up to {h}p"))
}

/// Saves whole seconds as such, as versions before 2.12 need to read any of
/// the settings.
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "the signature serde calls"
)]
fn write_delay<S: serde::Serializer>(seconds: &f64, serializer: S) -> Result<S::Ok, S::Error> {
    if seconds.fract() == 0.0 && (0.0..=60.0).contains(seconds) {
        serializer.serialize_u8(*seconds as u8)
    } else {
        serializer.serialize_f64(*seconds)
    }
}

/// Older versions saved whole seconds. Ignore an unreadable wait without
/// losing the rest of the settings.
fn read_delay<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Wait {
        Seconds(f64),
        Other(serde::de::IgnoredAny),
    }
    Ok(match Wait::deserialize(deserializer)? {
        Wait::Seconds(s) if s.is_finite() => (s.clamp(0.0, 60.0) * 1000.0).round() / 1000.0,
        Wait::Seconds(_) | Wait::Other(_) => 0.0,
    })
}

/// What the user picked last time. Tuning options are deliberately not
/// remembered: every session starts out matching the original screenshots.
#[derive(Serialize, Deserialize)]
#[serde(default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent on/off preferences, each its own checkbox"
)]
pub(crate) struct Settings {
    /// What converting files makes, each format with its settings.
    pub(crate) output: Output,
    pub(crate) save_to_folder: bool,
    pub(crate) output_dir: Option<PathBuf>,
    pub(crate) copy_to_clipboard: bool,
    /// What copying puts on the clipboard.
    pub(crate) copy_kind: CopyKind,
    /// What happens to a copy for Discord over its 10 MB upload limit.
    pub(crate) over_limit: OverLimit,
    pub(crate) keep_date: bool,
    /// Put HDR and SDR PNGs into `hdr` and `sdr` subfolders.
    pub(crate) subfolders: bool,
    /// End file names in `_hdr` or `_sdr`. Always on when both types share
    /// a folder.
    pub(crate) type_suffix: bool,
    /// Move each original to the Recycle Bin once its outputs are written.
    pub(crate) trash_originals: bool,
    /// Convert new images saved to `watch_dir`.
    pub(crate) watch: bool,
    pub(crate) watch_dir: Option<PathBuf>,
    /// Folders saved into before, newest first, offered in the save menu.
    pub(crate) recent_dirs: Vec<PathBuf>,
    /// Tips of the empty window the user hid.
    pub(crate) hidden_tips: Vec<String>,
    pub(crate) theme: ThemeChoice,
    /// Look for a newer version once a week when hdrshot starts.
    pub(crate) update_check: bool,
    /// When a check for updates last succeeded, in seconds since 1970.
    pub(crate) last_update_check: u64,
    /// Where the window was when hdrshot last closed.
    pub(crate) window: Option<window::Place>,
    /// Keep running in the tray when the window is closed (Windows).
    pub(crate) tray: bool,
    /// Start in the tray when the user signs in.
    pub(crate) start_with_windows: bool,
    /// Say with a notification when images were converted while the
    /// window was hidden or in the background.
    pub(crate) notify: bool,
    /// Whether the note that hdrshot keeps running in the tray showed.
    pub(crate) tray_note_shown: bool,
    /// The step of the first-run setup the empty window shows. New
    /// installs start at the first; settings saved before the setup
    /// existed have none, and keep their choices.
    #[serde(default)]
    pub(crate) setup: Option<SetupStep>,
    /// The shortcut that takes an HDR screenshot (Windows).
    pub(crate) screenshot_shortcut: screenshot::Shortcut,
    /// The shortcut that takes a region screenshot (Windows).
    pub(crate) region_shortcut: screenshot::Shortcut,
    pub(crate) region_copy_shortcut: screenshot::Shortcut,
    pub(crate) live_region: bool,
    pub(crate) shutter_sound_file: Option<PathBuf>,
    /// Where screenshots are saved; `None` is `hdrshot` in Pictures.
    pub(crate) screenshot_dir: Option<PathBuf>,
    /// Whether screenshots show the window in front or the whole screen.
    pub(crate) screenshot_area: screenshot::Area,
    /// Save screenshots in a subfolder per game.
    pub(crate) screenshot_game_folders: bool,
    /// Save screenshots in a subfolder per month, inside the game's.
    pub(crate) screenshot_month_folders: bool,
    /// Keep screenshots' JPEG XR files once converted, in an `originals`
    /// subfolder; otherwise they are deleted once converted.
    pub(crate) keep_originals: bool,
    /// Open the HDR viewer full screen rather than in a window; switching
    /// in the viewer changes it too.
    pub(crate) view_full_screen: bool,
    /// Seconds to wait before taking a screenshot, 0 for none.
    #[serde(deserialize_with = "read_delay", serialize_with = "write_delay")]
    pub(crate) screenshot_delay: f64,
    /// The buttons on a game controller that take a screenshot (Windows).
    pub(crate) controller_shortcut: screenshot::Buttons,
    /// The view shown last: the file list or the Screenshots view.
    pub(crate) view: View,
    /// What screenshots are converted to; `None` is the same as other
    /// images.
    pub(crate) screenshot_output: Option<Output>,
    /// What happens once a screenshot is converted.
    pub(crate) after_shot: AfterShot,
    /// Play a click when a screenshot is taken.
    pub(crate) shutter_sound: bool,
    /// Name files with `name_pattern` instead of the type suffix choice.
    pub(crate) custom_names: bool,
    /// The file name pattern, as `--name`: `{name}` and `{type}`.
    pub(crate) name_pattern: String,
}

impl Settings {
    /// Whether the names need `_hdr`/`_sdr` to tell the two images apart.
    pub(crate) const fn suffix_needed(&self) -> bool {
        self.suffix_needed_for(self.output)
    }

    const fn suffix_needed_for(&self, output: Output) -> bool {
        matches!(output, Output::Both(..)) && !self.subfolders
    }

    pub(crate) fn naming(&self) -> Naming {
        self.naming_for(self.output)
    }

    /// The naming for images converted to `output`: the custom pattern
    /// when chosen and it works for `output`.
    fn naming_for(&self, output: Output) -> Naming {
        if let Some(Ok(naming)) = self.custom_naming(output) {
            return naming;
        }
        Naming {
            pattern: if self.type_suffix || self.suffix_needed_for(output) {
                Naming::DEFAULT_PATTERN.into()
            } else {
                "{name}".into()
            },
            subfolders: self.subfolders,
        }
    }

    /// The custom naming, when chosen, or why it can't name the files of
    /// `output`.
    pub(crate) fn custom_naming(&self, output: Output) -> Option<Result<Naming, NamingError>> {
        if !self.custom_names {
            return None;
        }
        let naming = Naming {
            pattern: self.name_pattern.trim().to_owned(),
            subfolders: self.subfolders,
        };
        Some(naming.check(output).map(|()| naming))
    }

    /// `options`, the ones for converting, changed for screenshots hdrshot
    /// took: their own output, if chosen.
    pub(crate) fn screenshot_options(&self, mut options: ConvertOptions) -> ConvertOptions {
        // Screenshots in an originals folder write their images above it,
        // also those kept there before the setting was turned off.
        options.originals_folder = true;
        if let Some(output) = self.screenshot_output {
            options.output = output;
            options.naming = self.naming_for(output);
        }
        options
    }

    /// Whether converted images go to a folder that isn't chosen yet, so
    /// nothing can be converted.
    pub(crate) fn save_folder_missing(&self) -> bool {
        self.save_to_folder && self.output_dir.is_none()
    }

    /// What screenshots are converted to, e.g. "HDR JPEG XL".
    pub(crate) fn screenshot_summary(&self) -> String {
        self.screenshot_output.unwrap_or(self.output).label()
    }

    /// What the save chip says: the folder's name, not its whole path.
    pub(crate) fn save_summary(&self) -> String {
        if !self.save_to_folder {
            return "Next to originals".to_owned();
        }
        match &self.output_dir {
            Some(dir) => format!("In {}", folder_name(dir)),
            None => "Choose a folder".to_owned(),
        }
    }

    /// Saves into `dir` from now on and puts it first in the save menu.
    pub(crate) fn use_output_dir(&mut self, dir: PathBuf) {
        self.recent_dirs.retain(|d| d != &dir);
        self.recent_dirs.insert(0, dir.clone());
        self.recent_dirs.truncate(RECENT_DIRS);
        self.output_dir = Some(dir);
        self.save_to_folder = true;
    }

    /// The folders the save menu offers: the chosen one and the recent
    /// ones that still exist.
    pub(crate) fn save_folders(&self) -> Vec<PathBuf> {
        let mut folders: Vec<PathBuf> = Vec::new();
        for dir in self.output_dir.iter().chain(&self.recent_dirs) {
            if !folders.contains(dir) && dir.is_dir() {
                folders.push(dir.clone());
            }
        }
        folders.truncate(RECENT_DIRS);
        folders
    }

    /// What the chip for the steps after converting says: what happens to
    /// the originals, and the clipboard copy only when it is off, so the
    /// chips fit one row in the default window.
    pub(crate) fn after_summary(&self) -> String {
        match (self.trash_originals, self.copy_to_clipboard) {
            (false, true) => "Keep originals",
            (true, true) => "Replace originals",
            (false, false) => "Keep originals, no clipboard",
            (true, false) => "Replace originals, no clipboard",
        }
        .to_owned()
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            output: Output::default(),
            save_to_folder: false,
            output_dir: None,
            copy_to_clipboard: true,
            copy_kind: CopyKind::Discord,
            over_limit: OverLimit::Ask,
            keep_date: true,
            subfolders: false,
            type_suffix: true,
            trash_originals: false,
            watch: false,
            watch_dir: watching::default_watch_dir(),
            recent_dirs: Vec::new(),
            hidden_tips: Vec::new(),
            theme: ThemeChoice::System,
            update_check: true,
            last_update_check: 0,
            window: None,
            tray: false,
            start_with_windows: false,
            notify: true,
            tray_note_shown: false,
            setup: Some(SetupStep::Copy),
            screenshot_shortcut: screenshot::Shortcut::CTRL_SHIFT_PRTSCN,
            region_shortcut: screenshot::Shortcut::CTRL_ALT_PRTSCN,
            region_copy_shortcut: screenshot::Shortcut::OFF,
            live_region: false,
            shutter_sound_file: None,
            screenshot_dir: None,
            screenshot_area: screenshot::Area::Window,
            screenshot_game_folders: true,
            screenshot_month_folders: false,
            keep_originals: false,
            view_full_screen: false,
            screenshot_delay: 0.0,
            controller_shortcut: screenshot::Buttons::DEFAULT,
            view: View::Files,
            screenshot_output: None,
            after_shot: AfterShot::Copy,
            shutter_sound: false,
            custom_names: false,
            name_pattern: Naming::DEFAULT_PATTERN.to_owned(),
        }
    }
}

/// A step of the first-run setup, which a new install shows once, in the
/// empty window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum SetupStep {
    /// What Copy gives.
    Copy,
    /// Which folder to watch, if any.
    Watch,
}

/// What copying puts on the clipboard: the Copy buttons (whose arrow
/// changes it), Ctrl+C and the copy after converting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum CopyKind {
    /// A PNG made for Discord.
    #[default]
    Discord,
    /// The saved file as it is.
    File,
}

impl CopyKind {
    pub(crate) const ALL: [Self; 2] = [Self::Discord, Self::File];

    /// The choice in the Copy button's menu and in Settings.
    pub(crate) fn choice(self) -> &'static str {
        match self {
            Self::Discord => "Copy for Discord",
            Self::File => "Copy the saved file",
        }
    }

    pub(crate) fn hint(self) -> String {
        match self {
            Self::Discord => discord_copy_hint(),
            Self::File => COPY_FILE_HINT.to_owned(),
        }
    }
}

/// What happens to a copy for Discord over its 10 MB upload limit: what
/// its card asks, or the choice the user had it remember.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum OverLimit {
    /// Offer a smaller version or to keep this one.
    #[default]
    Ask,
    /// Copy a smaller version, as accounts without Nitro need.
    Smaller,
    /// Keep the full-size copy, which Nitro takes.
    Keep,
}

/// What happens once a screenshot is converted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum AfterShot {
    /// Copy it to the clipboard as [`CopyKind`] says.
    Copy,
    /// Show it in its folder.
    Reveal,
    Nothing,
}

impl AfterShot {
    pub(crate) const ALL: [Self; 3] = [Self::Copy, Self::Reveal, Self::Nothing];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Copy => "Copy to the clipboard",
            Self::Reveal => "Open the folder",
            Self::Nothing => "Nothing",
        }
    }
}

/// Light or dark, or as the system is set.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum ThemeChoice {
    System,
    Light,
    Dark,
}

impl ThemeChoice {
    /// Uses this theme for the window's contents and its title bar.
    pub(crate) fn apply(self, ctx: &egui::Context) {
        let (preference, title_bar) = match self {
            Self::System => (
                egui::ThemePreference::System,
                egui::SystemTheme::SystemDefault,
            ),
            Self::Light => (egui::ThemePreference::Light, egui::SystemTheme::Light),
            Self::Dark => (egui::ThemePreference::Dark, egui::SystemTheme::Dark),
        };
        ctx.set_theme(preference);
        ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(title_bar));
    }
}

/// Optional tuning, off by default.
pub(crate) struct Tuning {
    pub(crate) limit_hdr_peak: bool,
    pub(crate) hdr_peak: f32,
    pub(crate) sdr_white: f32,
    pub(crate) fixed_sdr_peak: bool,
    pub(crate) sdr_peak: f32,
    pub(crate) fixed_input_white: bool,
    pub(crate) input_white: f32,
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            limit_hdr_peak: false,
            hdr_peak: 1000.0,
            sdr_white: SdrOptions::default().white_nits,
            fixed_sdr_peak: false,
            sdr_peak: 1000.0,
            fixed_input_white: false,
            input_white: 80.0,
        }
    }
}

impl Tuning {
    pub(crate) fn is_default(&self) -> bool {
        !self.limit_hdr_peak
            && !self.fixed_sdr_peak
            && !self.fixed_input_white
            && self.sdr_white == SdrOptions::default().white_nits
    }
}

/// What size the listed files come out at with a given height limit.
#[derive(Debug, PartialEq)]
pub(crate) enum OutputSize {
    /// No file in the list, or none whose size could be read.
    Unknown,
    Same(u32, u32),
    Varies,
}

pub(crate) fn output_size(files: &[Entry], max_height: Option<u32>) -> OutputSize {
    let mut sizes = files
        .iter()
        .filter_map(|e| e.size)
        .map(|(w, h)| max_height.map_or((w, h), |max| hdrshot_core::resize::fit_height(w, h, max)));
    let Some(first) = sizes.next() else {
        return OutputSize::Unknown;
    };
    if sizes.all(|s| s == first) {
        OutputSize::Same(first.0, first.1)
    } else {
        OutputSize::Varies
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Status, Thumb};

    #[test]
    fn only_new_installs_get_the_setup() {
        assert_eq!(Settings::default().setup, Some(SetupStep::Copy));
        let saved: Settings = serde_json::from_str(r#"{"copy_to_clipboard": true}"#).unwrap();
        assert_eq!(saved.setup, None);
    }

    #[test]
    fn fractional_screenshot_wait_round_trips() {
        let old: Settings =
            ron::from_str(r#"(screenshot_delay:"bad",shutter_sound:true)"#).unwrap();
        assert!(old.shutter_sound);
        assert_eq!(old.screenshot_delay, 0.0);
        let s = Settings {
            screenshot_delay: 0.123,
            ..Settings::default()
        };
        let saved = ron::to_string(&s).unwrap();
        let back: Settings = ron::from_str(&saved).unwrap();
        assert_eq!(
            std::time::Duration::from_secs_f64(back.screenshot_delay).as_millis(),
            123
        );
        // As versions before 2.12 wrote and read it.
        let saved = ron::to_string(&Settings::default()).unwrap();
        assert!(saved.contains("screenshot_delay:0,"), "{saved}");
    }

    #[test]
    fn settings_from_2_7_keep_all_but_the_output() {
        // As 2.7.0 saved them, with a few choices changed.
        let old = r#"(mode:Both,hdr_format:Png,sdr_format:Png,save_to_folder:false,output_dir:None,copy_to_clipboard:true,keep_date:true,subfolders:false,type_suffix:true,discord_png:false,trash_originals:false,watch:true,watch_dir:Some("C:/watch"),recent_dirs:[],hidden_tips:[],theme:System,update_check:true,last_update_check:0,window:None,tray:true,start_with_windows:false,notify:true,tray_note_shown:false,screenshot_shortcut:CtrlShiftPrintScreen,screenshot_dir:None,screenshot_area:Window,screenshot_game_folders:false,screenshot_month_folders:false,screenshot_delay:3,controller_shortcut:"View+RB",hdr_png_16bit:false,view:Files,screenshot_mode:None,screenshot_hdr_format:Png,screenshot_sdr_format:Png,after_screenshot:None,shutter_sound:true,avif_quality:90,avif_speed:8,avif_420:false,jpeg_quality:90,custom_names:false,name_pattern:"{name}_{type}")"#;
        let saved: Settings = ron::from_str(old).unwrap();
        // Kept.
        assert!(saved.tray && saved.watch && saved.shutter_sound);
        assert_eq!(saved.watch_dir, Some(PathBuf::from("C:/watch")));
        assert_eq!(saved.screenshot_delay, 3.0);
        assert!(saved.region_copy_shortcut.is_off());
        assert!(!saved.live_region);
        assert!(saved.shutter_sound_file.is_none());
        assert!(!saved.screenshot_game_folders);
        // Saved in a new form, so back to the defaults once.
        assert_eq!(saved.output, Output::default());
        assert_eq!(saved.screenshot_output, None);
        assert!(!saved.keep_originals);
        // Not a new install, so no setup.
        assert_eq!(saved.setup, None);
    }

    fn entry(size: Option<(u32, u32)>) -> Entry {
        Entry {
            path: PathBuf::new(),
            status: Status::Waiting,
            size,
            info: String::new(),
            saved: String::new(),
            thumb: Thumb::Failed,
            original_gone: false,
        }
    }

    #[test]
    fn output_size_keeps_ultrawide_aspect() {
        let files = [entry(Some((3440, 1440))), entry(Some((3440, 1440)))];
        assert_eq!(output_size(&files, None), OutputSize::Same(3440, 1440));
        assert_eq!(
            output_size(&files, Some(1080)),
            OutputSize::Same(2580, 1080)
        );
        assert_eq!(
            output_size(&files, Some(2160)),
            OutputSize::Same(3440, 1440)
        );
    }

    #[test]
    fn output_size_varies_or_unknown() {
        let mixed = [entry(Some((3440, 1440))), entry(Some((3840, 2160)))];
        assert_eq!(output_size(&mixed, Some(1080)), OutputSize::Varies);
        // Both are 1440 or less tall, but their widths differ.
        assert_eq!(output_size(&mixed, Some(1440)), OutputSize::Varies);
        assert_eq!(output_size(&[], Some(1080)), OutputSize::Unknown);
        assert_eq!(output_size(&[entry(None)], None), OutputSize::Unknown);
    }

    #[test]
    fn recent_folders_come_newest_first() {
        let mut s = Settings::default();
        let base = std::env::temp_dir();
        for name in ["a", "b", "c", "d", "b"] {
            s.use_output_dir(base.join(name));
        }
        assert_eq!(
            s.recent_dirs,
            [base.join("b"), base.join("d"), base.join("c")]
        );
        assert_eq!(s.output_dir, Some(base.join("b")));
        // Only folders that exist are offered.
        s.recent_dirs.push(base.clone());
        s.output_dir = Some(base.clone());
        assert_eq!(s.save_folders(), [base]);
    }

    /// Every saved setting is in the table of app and command-line
    /// features, so a new one comes with its command-line counterpart, or
    /// a reason for none.
    #[test]
    fn every_setting_is_in_the_parity_table() {
        let table = include_str!("../../../docs/feature-parity.md");
        let settings = Settings::default();
        let saved = serde_json::to_value(&settings).unwrap();
        let missing: Vec<&String> = saved
            .as_object()
            .unwrap()
            .keys()
            .filter(|field| !table.contains(&format!("`{field}`")))
            .collect();
        assert!(
            missing.is_empty(),
            "add {missing:?} to docs/feature-parity.md, with the command line's \
             counterpart (the rule is in CONTRIBUTING.md)"
        );
    }

    #[test]
    fn custom_names_and_quality() {
        let mut s = Settings {
            output: Output::Both(HdrFormat::default(), SdrFormat::Png),
            custom_names: true,
            name_pattern: "{name}-{type}".into(),
            ..Settings::default()
        };
        assert_eq!(s.naming().pattern, "{name}-{type}");
        // Unusable for both types in one folder: the usual names.
        s.name_pattern = "{name}".into();
        assert!(matches!(s.custom_naming(s.output), Some(Err(_))));
        assert_eq!(s.naming().pattern, Naming::DEFAULT_PATTERN);
        s.output = s.output.with_kind(OutputKind::Hdr);
        assert_eq!(s.naming().pattern, "{name}");
    }

    #[test]
    fn name_preview_lists_the_files() {
        let input = Path::new("shots").join("Screenshot 1.jxr");
        let mut s = Settings {
            output: Output::Both(HdrFormat::default(), SdrFormat::Png),
            ..Settings::default()
        };
        let names = |s: &Settings| {
            let options = ConvertOptions {
                output: s.output,
                output_dir: s.save_to_folder.then(|| s.output_dir.clone()).flatten(),
                naming: s.naming(),
                ..Default::default()
            };
            name_preview(&input, &options)
        };
        assert_eq!(names(&s), ["Screenshot 1_hdr.png", "Screenshot 1_sdr.png"]);
        s.subfolders = true;
        s.type_suffix = false;
        s.output = Output::Both(HdrFormat::ALL[1], SdrFormat::JPEG);
        assert_eq!(names(&s), ["hdr/Screenshot 1.avif", "sdr/Screenshot 1.jpg"]);
        s.output = s.output.with_kind(OutputKind::Hdr);
        s.save_to_folder = true;
        s.output_dir = Some(std::env::temp_dir().join("out"));
        assert_eq!(names(&s), ["hdr/Screenshot 1.avif"]);
    }

    #[test]
    fn screenshots_get_their_own_output() {
        let mut s = Settings {
            type_suffix: false,
            keep_date: false,
            save_to_folder: true,
            output_dir: Some(PathBuf::from("out")),
            ..Default::default()
        };
        let batch = ConvertOptions {
            output: s.output,
            output_dir: s.output_dir.clone(),
            naming: s.naming(),
            keep_date: s.keep_date,
            max_height: Some(1440),
            ..Default::default()
        };
        // Same as converting.
        let same = s.screenshot_options(batch.clone());
        assert_eq!(same.output, Output::default());
        assert_eq!(same.naming, batch.naming);

        s.screenshot_output = Some(Output::Both(HdrFormat::ALL[1], SdrFormat::JPEG));
        let own = s.screenshot_options(batch.clone());
        assert_eq!(own.output, Output::Both(HdrFormat::ALL[1], SdrFormat::JPEG));
        // Both in one folder need the suffixes, whatever the batch's names.
        assert_eq!(own.naming.pattern, Naming::DEFAULT_PATTERN);
        // Where and how they are saved stays.
        assert_eq!(own.output_dir, batch.output_dir);
        assert_eq!(own.max_height, Some(1440));
        assert!(!own.keep_date);
        let input = Path::new("shots").join("Game 2026-11-28 20-15-00.jxr");
        assert_eq!(
            name_preview(&input, &own),
            [
                "Game 2026-11-28 20-15-00_hdr.avif",
                "Game 2026-11-28 20-15-00_sdr.jpg"
            ]
        );

        s.screenshot_output = Some(Output::Sdr(SdrFormat::JPEG));
        let sdr = s.screenshot_options(batch);
        assert_eq!(name_preview(&input, &sdr), ["Game 2026-11-28 20-15-00.jpg"]);
    }

    #[test]
    fn controller_shortcut_is_saved_and_never_breaks_loading() {
        use crate::screenshot::Buttons;
        let mut s = Settings::default();
        assert_eq!(s.controller_shortcut, Buttons::DEFAULT);
        s.controller_shortcut = "LT+RT+Y".parse().unwrap();
        s.screenshot_month_folders = true;
        let saved = ron::to_string(&s).unwrap();
        assert!(saved.contains("controller_shortcut:\"LT+RT+Y\""), "{saved}");
        let back: Settings = ron::from_str(&saved).unwrap();
        assert_eq!(back.controller_shortcut, s.controller_shortcut);
        assert!(back.screenshot_month_folders);
        // A shortcut this version can't read keeps the other settings.
        let odd = saved.replace("\"LT+RT+Y\"", "\"Guide+Share\"");
        let back: Settings = ron::from_str(&odd).unwrap();
        assert_eq!(back.controller_shortcut, Buttons::DEFAULT);
        assert!(back.screenshot_month_folders);
        let off: Settings = serde_json::from_str(r#"{"controller_shortcut": "Off"}"#).unwrap();
        assert!(off.controller_shortcut.is_off());
    }

    #[test]
    fn report_url_fills_in_the_version() {
        let url = report_url();
        assert!(
            url.starts_with("https://github.com/snaketech-tu/hdrshot/issues/new?template=bug.yml&")
        );
        assert!(url.contains(&format!("version={}", env!("CARGO_PKG_VERSION"))));
        assert!(!url.contains(' '));
    }

    #[test]
    fn chips_sum_up_the_settings() {
        let mut s = Settings::default();
        // HDR only by default.
        assert_eq!(s.output.label(), "HDR PNG");
        s.output = s.output.with_kind(OutputKind::Both);
        assert_eq!(s.output.label(), "HDR PNG + SDR PNG");
        assert_eq!(s.save_summary(), "Next to originals");
        assert_eq!(s.after_summary(), "Keep originals");
        assert_eq!(size_value(None), "Source");
        assert_eq!(size_value(Some(1440)), "Up to 1440p");

        s.output = Output::Hdr(HdrFormat::ALL[1]);
        assert_eq!(s.output.label(), "HDR AVIF");
        s.output = Output::Sdr(SdrFormat::JPEG);
        assert_eq!(s.output.label(), "SDR JPEG");

        s.save_to_folder = true;
        s.output_dir = None;
        assert_eq!(s.save_summary(), "Choose a folder");
        s.output_dir = Some(PathBuf::from("shots").join("HDR"));
        assert_eq!(s.save_summary(), "In HDR");

        s.trash_originals = true;
        assert_eq!(s.after_summary(), "Replace originals");
        s.copy_to_clipboard = false;
        assert_eq!(s.after_summary(), "Replace originals, no clipboard");
        s.trash_originals = false;
        assert_eq!(s.after_summary(), "Keep originals, no clipboard");
    }
}
