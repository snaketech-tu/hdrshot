//! The list of files, with their rows and menus.

use std::time::{Duration, Instant};

use super::{
    App, Batch, Color32, Command, Copied, CopyKind, Existing, Outputs, Page, Path, PathBuf,
    RichText, SdrOptions, Sense, Stroke, StrokeKind, THUMB_SIZE, TOAST_SECONDS, Thumb, Update,
    Vec2, convert, discord_copy_hint, dragout, icons, images, previews, theme,
};

impl App {
    pub(crate) fn failed(&self) -> Vec<usize> {
        (0..self.files.len())
            .filter(|&i| matches!(self.files[i].status, Status::Failed(_)))
            .collect()
    }

    /// Takes `rows` out of the list, keeping them for a few seconds so
    /// Undo can bring them back.
    pub(crate) fn remove(&mut self, mut rows: Vec<usize>, ctx: &egui::Context) {
        rows.sort_unstable();
        rows.dedup();
        if rows.is_empty() {
            return;
        }
        let mut removed: Vec<(usize, Entry)> = rows
            .iter()
            .rev()
            .map(|&i| (i, self.files.remove(i)))
            .collect();
        removed.reverse();
        // Screenshots set aside to follow the batch stay out too.
        self.deferred
            .retain(|p| !removed.iter().any(|(_, entry)| &entry.path == p));
        self.selection.after_removal(&rows);
        self.removed = Some(Removed {
            rows: removed,
            until: ctx.input(|i| i.time) + UNDO_SECONDS,
        });
        self.notice = None;
    }

    /// Puts the rows removed last back where they were.
    pub(crate) fn undo_remove(&mut self) {
        let Some(removed) = self.removed.take() else {
            return;
        };
        let mut restored = Vec::new();
        // In order, so each goes back to its old place.
        for (i, entry) in removed.rows {
            if self.files.iter().any(|e| e.path == entry.path) {
                continue;
            }
            let at = i.min(self.files.len());
            self.files.insert(at, entry);
            restored.push(at);
        }
        self.selection.set_all(restored);
    }

    /// Removes the files that converted, keeping the rest to retry or add to.
    pub(crate) fn clear_finished(&mut self, ctx: &egui::Context) {
        let done = (0..self.files.len())
            .filter(|&i| matches!(self.files[i].status, Status::Done(_)))
            .collect();
        self.remove(done, ctx);
        self.banner = false;
    }

    /// Empties the list.
    pub(crate) fn clear_all(&mut self, ctx: &egui::Context) {
        self.remove((0..self.files.len()).collect(), ctx);
        self.batch = Batch::default();
        self.banner = false;
    }

    /// Rows the selected row's actions apply to: all selected ones if `row`
    /// is one of them, else `row` alone.
    fn picked(&self, row: usize) -> Vec<usize> {
        if self.selection.contains(row) {
            self.selection.rows().to_vec()
        } else {
            vec![row]
        }
    }

    /// Copies row `i`'s image as `kind` says, in the background.
    pub(crate) fn copy_row(&mut self, i: usize, kind: CopyKind, ctx: &egui::Context) {
        if kind == CopyKind::Discord {
            return self.copy_for_discord(i, ctx);
        }
        let Status::Done(outputs) = &self.files[i].status else {
            self.show_toast("Convert it first to copy it".into(), ctx);
            return;
        };
        if let Some(saved) = outputs.hdr.clone().or_else(|| outputs.sdr.clone()) {
            self.copy_saved(saved, ctx);
        }
    }

    /// Copies row `i`'s image for Discord, in the background.
    pub(crate) fn copy_for_discord(&mut self, i: usize, ctx: &egui::Context) {
        let entry = &self.files[i];
        let Status::Done(outputs) = &entry.status else {
            self.show_toast("Convert it first to copy it".into(), ctx);
            return;
        };
        let Some(made) = outputs.hdr.as_ref().or(outputs.sdr.as_ref()) else {
            return;
        };
        if let Some(gone) = gone(made) {
            self.show_toast_for(gone, TOAST_SECONDS, true, ctx);
            return;
        }
        let (input, outputs) = (entry.path.clone(), outputs.clone());
        if convert::copy_makes_png(&outputs) {
            self.show_toast("Making the PNG for Discord…".into(), ctx);
        }
        let clipboard = self.clipboard.clone();
        // A screenshot's own output, such as its PNG precision, as the
        // copy right after taking it.
        let options = self.batch_options(Existing::Skip, self.is_screenshot(&input));
        self.copy_in_background(move || convert::copy(&clipboard, &input, &outputs, &options));
    }

    /// Puts the saved file `path` itself on the clipboard, unchanged, for
    /// pasting into apps that show it as saved (HDR viewers, Photos, a
    /// folder), unlike Copy for Discord's PNG.
    pub(crate) fn copy_saved(&mut self, path: PathBuf, ctx: &egui::Context) {
        if let Some(gone) = gone(&path) {
            self.show_toast_for(gone, TOAST_SECONDS, true, ctx);
            return;
        }
        let clipboard = self.clipboard.clone();
        self.copy_in_background(move || convert::copy_saved(&clipboard, path));
    }

    /// Opens `path` in its app, or says that it isn't there anymore: the
    /// shell would show an error box, or for Show in folder, open another
    /// folder.
    pub(crate) fn open_file(&mut self, path: &Path, ctx: &egui::Context) {
        match gone(path) {
            Some(gone) => self.show_toast_for(gone, TOAST_SECONDS, true, ctx),
            None => open(path),
        }
    }

    /// Shows `path` in its folder, or says that it isn't there anymore:
    /// Explorer, given a file that doesn't exist, opens Documents instead.
    pub(crate) fn show_file_in_folder(&mut self, path: &Path, ctx: &egui::Context) {
        match gone(path) {
            Some(gone) => self.show_toast_for(gone, TOAST_SECONDS, true, ctx),
            None => show_in_folder(path),
        }
    }

    /// Drags the images of row `i`, or of the selection it is in, out of
    /// the window, as the files Copy for Discord gives. An AVIF, Ultra HDR
    /// or JPEG XL image may need its PNG for Discord made first, which takes a
    /// moment, so then that is made in the background and the drag is left
    /// for the next try.
    pub(crate) fn drag_out(&mut self, i: usize, ctx: &egui::Context) {
        let (slow, quick): (Vec<_>, Vec<_>) = self
            .picked(i)
            .into_iter()
            .filter_map(|row| match &self.files[row].status {
                Status::Done(outputs) if outputs.hdr.is_some() || outputs.sdr.is_some() => {
                    let input = self.files[row].path.clone();
                    let options = self.batch_options(Existing::Skip, self.is_screenshot(&input));
                    Some((input, outputs.clone(), options))
                }
                Status::Waiting | Status::Converting | Status::Done(_) | Status::Failed(_) => None,
            })
            .partition(|(_, outputs, _)| convert::copy_makes_png(outputs));
        if !slow.is_empty() {
            self.show_toast("Making the PNG for Discord…".into(), ctx);
            self.copy_in_background(move || {
                let made = slow.iter().all(|(input, outputs, options)| {
                    convert::discord_file(input, outputs, options).is_ok()
                });
                Copied::from(if made {
                    "Ready to drag into Discord".to_owned()
                } else {
                    "Could not make the PNG for Discord".to_owned()
                })
            });
            return;
        }
        let mut files = Vec::new();
        for (input, outputs, options) in &quick {
            match convert::discord_file(input, outputs, options) {
                Ok((file, _)) => files.push(file),
                Err(e) => {
                    self.show_toast(format!("Could not drag {}: {e}", input.display()), ctx);
                    return;
                }
            }
        }
        if !files.is_empty() {
            dragout::start(files);
        }
    }

    /// Whether Enter was pressed, taking the press (see [`EnterKey`]).
    fn enter_pressed(&mut self, ctx: &egui::Context) -> bool {
        let (pressed, down, released) = ctx.input_mut(|i| {
            let released = i.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::Key {
                        key: egui::Key::Enter,
                        pressed: false,
                        ..
                    }
                )
            });
            let down = i.key_down(egui::Key::Enter);
            let pressed = i.consume_key(egui::Modifiers::NONE, egui::Key::Enter);
            (pressed, down, released)
        });
        let EnterKey::Held(seen) = self.enter else {
            return pressed;
        };
        if released {
            self.enter = EnterKey::Free;
        } else if seen.elapsed() > ENTER_LET_GO {
            // A new press after a long enough pause.
            self.enter = EnterKey::Free;
            return pressed;
        } else if pressed || down {
            self.enter = EnterKey::held();
        }
        false
    }

    /// The keyboard shortcuts of the list, not while a text field has
    /// focus or a menu or dialog is open:
    /// - Delete removes the selected rows and Ctrl+Z (Cmd+Z on macOS)
    ///   brings them back; neither while a batch runs.
    /// - Enter converts the files not converted yet.
    /// - The arrow keys move the selection, Ctrl+A selects every row and
    ///   Escape none.
    /// - Space shows the large preview of the selected row.
    /// - Ctrl+C copies the selected row's image for Discord, Ctrl+O adds
    ///   files.
    ///
    /// On the Settings page, Escape goes back to the files.
    pub(crate) fn shortcuts(&mut self, ctx: &egui::Context) {
        // A menu or dialog gets the keys, so Escape closes it.
        let dialog = matches!(
            self.update,
            Update::Available { .. } | Update::Installing(_) | Update::Opened
        );
        if self.asking.is_some() || dialog || egui::Popup::is_any_open(ctx) {
            return;
        }
        // The crop view has no text to type in; its shape buttons keep
        // the focus once clicked, which mustn't stop Enter and Escape.
        if self.cropper.is_some() {
            self.cropper_shortcuts(ctx);
            return;
        }
        if ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        let pressed = |key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
        let command = |key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, key));
        if self.settings_shown() {
            if pressed(egui::Key::Escape) {
                self.page = Page::Main;
            }
            return;
        }
        if self.viewer.is_some() {
            self.viewer_shortcuts(ctx);
            return;
        }
        if command(egui::Key::O) {
            self.choose_files();
        }
        // The rest act on the file list.
        if self.showing_gallery() {
            return;
        }
        if command(egui::Key::A) {
            self.selection.all(self.files.len());
        }
        // egui turns Ctrl+C into a copy event rather than a key press.
        let copy = ctx.input_mut(|i| {
            let before = i.events.len();
            i.events.retain(|e| !matches!(e, egui::Event::Copy));
            i.events.len() < before
        });
        if (copy || command(egui::Key::C))
            && let Some(row) = self.selection.anchor()
        {
            self.copy_row(row, self.settings.copy_kind, ctx);
        }
        if pressed(egui::Key::Space)
            && let Some(row) = self.selection.anchor()
        {
            self.open_image(crate::viewer::Source::Files, row, ctx);
        }
        if pressed(egui::Key::ArrowDown) {
            self.selection.step(true, self.files.len());
        }
        if pressed(egui::Key::ArrowUp) {
            self.selection.step(false, self.files.len());
        }
        if pressed(egui::Key::Escape) {
            self.selection.clear();
        }
        if self.running() {
            return;
        }
        if command(egui::Key::Z) {
            self.undo_remove();
        }
        if pressed(egui::Key::Delete) || pressed(egui::Key::Backspace) {
            let rows = self.selection.rows().to_vec();
            self.remove(rows, ctx);
        }
        if self.enter_pressed(ctx) && self.can_convert() {
            let pending = self.pending();
            if !pending.is_empty() {
                self.start_some(pending, ctx);
            }
        }
    }

    /// Folder the last batch wrote to, if there is a single one.
    /// With HDR and SDR subfolders, the folder holding both.
    pub(crate) fn output_folder(&self) -> Option<PathBuf> {
        let dirs: Vec<&Path> = self
            .files
            .iter()
            .filter_map(|e| match &e.status {
                Status::Done(o) => Some([&o.hdr, &o.sdr]),
                Status::Waiting | Status::Converting | Status::Failed(_) => None,
            })
            .flatten()
            .flatten()
            .filter_map(|p| p.parent())
            .collect();
        common_folder(&dirs)
            .or_else(|| {
                let parents: Option<Vec<&Path>> = dirs
                    .iter()
                    .map(|d| {
                        let kind = d.file_name()?;
                        (kind == "hdr" || kind == "sdr").then(|| d.parent())?
                    })
                    .collect();
                common_folder(&parents?)
            })
            .map(Path::to_path_buf)
    }

    pub(crate) fn file_list(&mut self, ui: &mut egui::Ui) {
        let colors = RowColors::of(ui.visuals());
        let mut action = None;
        let mut hovered_thumb = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                for (i, entry) in self.files.iter().enumerate() {
                    let (row_action, thumb_hovered) = self.row_ui(ui, i, entry, &colors);
                    if row_action.is_some() {
                        action = row_action;
                    }
                    if thumb_hovered {
                        hovered_thumb = Some(i);
                    }
                }
            });
        let ctx = ui.ctx().clone();
        self.update_shown(hovered_thumb, &ctx);
        if let Some(action) = action {
            self.row_action(action, &ctx);
        }
    }

    /// Row `i`, showing `entry`: what the user did with it, and whether
    /// the pointer is on its thumbnail.
    fn row_ui(
        &self,
        ui: &mut egui::Ui,
        i: usize,
        entry: &Entry,
        colors: &RowColors,
    ) -> (Option<RowAction>, bool) {
        let converted = matches!(entry.status, Status::Done(_));
        let sense = if converted && dragout::SUPPORTED {
            Sense::click_and_drag()
        } else {
            Sense::click()
        };
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_HEIGHT), sense);
        if !ui.is_rect_visible(rect) {
            return (None, false);
        }
        let outputs = match &entry.status {
            Status::Done(outputs) if outputs.hdr.is_some() || outputs.sdr.is_some() => {
                Some(outputs)
            }
            Status::Waiting | Status::Converting | Status::Done(_) | Status::Failed(_) => None,
        };
        let row = Row {
            i,
            entry,
            outputs,
            primary: outputs.and_then(|o| o.hdr.as_ref().or(o.sdr.as_ref())),
            // The row's buttons take the hover from the row itself.
            pointed: ui.rect_contains_pointer(rect),
            selected: self.selection.contains(i),
            id: response.id,
        };
        colors.paint(ui, rect, &row);
        let mut action = self.row_clicks(ui, &response, &row);
        let inner = egui::UiBuilder::new()
            .max_rect(rect.shrink2(Vec2::new(8.0, 0.0)))
            .layout(egui::Layout::right_to_left(egui::Align::Center));
        let mut thumb_hovered = false;
        ui.scope_builder(inner, |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.add_space(4.0);
            status_icon(ui, &entry.status);
            ui.add_space(4.0);
            if let Some(button) = self.row_buttons(ui, &row) {
                action = Some(button);
            }
            ui.add_space(8.0);
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add_space(2.0);
                let shown = self.shown.as_ref().filter(|s| s.path == entry.path);
                let thumb = thumb_ui(ui, &entry.thumb, shown);
                thumb_hovered = thumb.hovered();
                if thumb.clicked() {
                    action = Some(RowAction::View(i));
                }
                ui.add_space(8.0);
                row_text(ui, entry);
            });
        });
        (action, thumb_hovered)
    }

    /// What a click, double click, drag or right-click menu on the row
    /// asks for.
    fn row_clicks(
        &self,
        ui: &egui::Ui,
        response: &egui::Response,
        row: &Row<'_>,
    ) -> Option<RowAction> {
        let mut action = response
            .clicked()
            .then(|| RowAction::Click(row.i, ui.input(|i| i.modifiers)));
        if response.secondary_clicked() && !row.selected {
            action = Some(RowAction::Click(row.i, egui::Modifiers::NONE));
        }
        if response.double_clicked()
            && let Some(path) = row.primary
        {
            action = Some(RowAction::Open(path.clone()));
        }
        if response.drag_started_by(egui::PointerButton::Primary) {
            action = Some(RowAction::DragOut(row.i));
        }
        response.context_menu(|ui| {
            let picked = self.picked(row.i);
            if let Some(menu) = row_menu(ui, row.i, row.entry, &picked, self.running()) {
                action = Some(menu);
            }
        });
        action
    }

    /// The buttons at the right of the row, laid out right to left: Remove,
    /// Show in folder and Open for the row pointed at, or picked alone, or
    /// whose Copy menu is open; Copy and Retry when they apply.
    fn row_buttons(&self, ui: &mut egui::Ui, row: &Row<'_>) -> Option<RowAction> {
        let running = self.running();
        let mut action = None;
        let copy_id = row.id.with("copy kind");
        let full = row.pointed
            || (row.selected && self.selection.len() == 1)
            || copy_menu_open(ui.ctx(), copy_id);
        if full && !running && row_button(ui, icons::cross, "Remove from the list") {
            action = Some(RowAction::Remove(vec![row.i]));
        }
        // The output once there is one, else the original.
        let shown = row.primary.unwrap_or(&row.entry.path);
        if full && row_button(ui, icons::folder, "Show in folder") {
            action = Some(RowAction::ShowInFolder(shown.clone()));
        }
        if full && let Some(path) = row.primary {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if row_button(ui, icons::open, &format!("Open {name}")) {
                action = Some(RowAction::Open(path.clone()));
            }
        }
        // The newest result keeps its button, ready to share.
        let latest = self.last_converted.as_ref() == Some(&row.entry.path);
        let copy = row.outputs.is_some() && (full || latest);
        let retry = matches!(row.entry.status, Status::Failed(_)) && !running;
        // Room for the buttons above while they're hidden, so pointing at
        // the row doesn't move Copy for Discord.
        if !full && (copy || retry) {
            let icons = usize::from(!running) + 1 + usize::from(row.primary.is_some());
            ui.add_space(icons as f32 * (24.0 + ui.spacing().item_spacing.x));
        }
        if copy {
            ui.add_space(4.0);
            if let Some(kind) = copy_split_button(ui, self.settings.copy_kind, copy_id) {
                action = Some(RowAction::Copy(row.i, kind));
            }
        }
        if retry {
            ui.add_space(4.0);
            if ui
                .small_button("Retry")
                .on_hover_text("Convert it again")
                .clicked()
            {
                action = Some(RowAction::Convert(vec![row.i]));
            }
        }
        action
    }

    fn row_action(&mut self, action: RowAction, ctx: &egui::Context) {
        match action {
            RowAction::Click(i, modifiers) => {
                if modifiers.shift {
                    self.selection.extend_to(i);
                } else if modifiers.command {
                    self.selection.toggle(i);
                } else {
                    self.selection.set(i);
                }
            }
            RowAction::View(i) => self.open_image(crate::viewer::Source::Files, i, ctx),
            RowAction::Open(path) => self.open_file(&path, ctx),
            RowAction::ShowInFolder(path) => self.show_file_in_folder(&path, ctx),
            RowAction::Copy(i, kind) => {
                self.settings.copy_kind = kind;
                self.copy_row(i, kind, ctx);
            }
            RowAction::CopyFile(path) => self.copy_saved(path, ctx),
            RowAction::DragOut(i) => self.drag_out(i, ctx),
            RowAction::Crop(i) => self.crop_row(i, ctx),
            RowAction::Convert(rows) => self.start_some(rows, ctx),
            RowAction::Remove(rows) => self.remove(rows, ctx),
        }
    }

    /// Prepares the large preview of row `hovered` with the current
    /// settings; it shows from the next frame.
    pub(crate) fn update_shown(&mut self, hovered: Option<usize>, ctx: &egui::Context) {
        let Some(entry) = hovered.map(|i| &self.files[i]) else {
            return;
        };
        let Thumb::Ready { preview, .. } = &entry.thumb else {
            return;
        };
        let sdr = self.convert_options(Existing::Skip).sdr;
        if self
            .shown
            .as_ref()
            .is_some_and(|s| s.path == entry.path && s.sdr == sdr)
        {
            return;
        }
        let auto = SdrOptions::default();
        let preview = preview.restore();
        self.shown = Some(Shown {
            path: entry.path.clone(),
            sdr,
            auto: previews::texture(ctx, "preview", &preview, &auto),
            tuned: (sdr != auto).then(|| previews::texture(ctx, "preview-tuned", &preview, &sdr)),
        });
        ctx.request_repaint();
    }
}

pub(crate) enum Status {
    Waiting,
    Converting,
    Done(Outputs),
    Failed(String),
}

pub(crate) struct Entry {
    pub(crate) path: PathBuf,
    pub(crate) status: Status,
    /// Source width and height, if the file's header could be read.
    pub(crate) size: Option<(u32, u32)>,
    /// What the row says about the original, e.g. "3840 × 2160 · JXR ·
    /// 24.1 MB".
    pub(crate) info: String,
    /// What the row says once converted, e.g. "HDR PNG 10.2 MB · SDR PNG
    /// 2.1 MB".
    pub(crate) saved: String,
    pub(crate) thumb: Thumb,
    /// Its original went to the Recycle Bin once converted: `path` is
    /// then the image made, which isn't converted again.
    pub(crate) original_gone: bool,
}

impl Entry {
    /// After its original went to the Recycle Bin: the row stands for the
    /// image made from it, the HDR one if made, to preview, show and copy.
    pub(crate) fn lose_original(&mut self) {
        if let Status::Done(outputs) = &self.status
            && let Some(made) = outputs.hdr.clone().or_else(|| outputs.sdr.clone())
        {
            self.path = made;
        }
        self.original_gone = true;
    }
}

/// Height of a row in the list.
const ROW_HEIGHT: f32 = 58.0;

/// The second line of a row and its color.
fn detail(ui: &egui::Ui, entry: &Entry) -> (String, Color32) {
    let weak = ui.visuals().weak_text_color();
    match &entry.status {
        Status::Waiting => (entry.info.clone(), weak),
        Status::Converting => ("Converting…".to_owned(), theme::accent(ui)),
        Status::Done(_) => (entry.saved.clone(), weak),
        Status::Failed(error) => (format!("Failed: {error}"), ui.visuals().error_fg_color),
    }
}

/// What a row says about an original: its size in pixels, type and size
/// on disk, as far as known.
pub(crate) fn input_info(path: &Path, size: Option<(u32, u32)>, bytes: Option<u64>) -> String {
    let mut parts = Vec::new();
    if let Some((w, h)) = size {
        parts.push(format!("{w} × {h}"));
    }
    // Only the file format: the file may be HDR or SDR.
    if let Some(format) = hdrshot_core::input::InputFormat::from_path(path) {
        parts.push(format.container().to_owned());
    } else if let Some(ext) = path.extension() {
        parts.push(ext.to_string_lossy().to_uppercase());
    }
    if let Some(bytes) = bytes {
        parts.push(hdrshot_core::share::megabytes(bytes));
    }
    parts.join(" · ")
}

/// What a row says once its original is converted, and the size of the
/// files written.
pub(crate) fn saved_summary(outputs: &Outputs) -> (String, u64) {
    let mut parts = Vec::new();
    let mut total = 0;
    for (path, hdr) in [(&outputs.hdr, true), (&outputs.sdr, false)] {
        let Some(path) = path else { continue };
        let kind = output_kind(path, hdr);
        match std::fs::metadata(path) {
            Ok(meta) => {
                total += meta.len();
                parts.push(format!(
                    "{kind} {}",
                    hdrshot_core::share::megabytes(meta.len())
                ));
            }
            Err(_) => parts.push(kind),
        }
    }
    let kept = outputs.skipped.len();
    if parts.is_empty() {
        parts.push("Already there, left alone".to_owned());
    } else if kept > 0 {
        parts.push(format!(
            "{kept} existing file{} kept",
            if kept == 1 { "" } else { "s" }
        ));
    }
    if outputs.sdr_input {
        parts.push("the original is SDR".to_owned());
    }
    if outputs.black {
        parts.push(BLACK_IMAGE.to_owned());
    }
    (parts.join(" · "), total)
}

/// What a row and a toast say about an image that is only black.
pub(crate) const BLACK_IMAGE: &str = "the image is only black";

/// "HDR PNG", "Ultra HDR JPEG", "HDR JPEG XL", "SDR JPEG" and so on, from the file's
/// extension.
pub(crate) fn output_kind(path: &Path, hdr: bool) -> String {
    let ext = path
        .extension()
        .map_or_default(|e| e.to_string_lossy().to_lowercase());
    match (hdr, ext.as_str()) {
        (true, "jpg" | "jpeg") => "Ultra HDR JPEG".to_owned(),
        (true, "jxl") => "HDR JPEG XL".to_owned(),
        (false, "jpg" | "jpeg") => "SDR JPEG".to_owned(),
        (true, ext) => format!("HDR {}", ext.to_uppercase()),
        (false, ext) => format!("SDR {}", ext.to_uppercase()),
    }
}

/// The large preview of the row under the mouse, tone-mapped automatically
/// and, if the fine-tuning settings are changed, with them.
pub(crate) struct Shown {
    pub(crate) path: PathBuf,
    pub(crate) sdr: SdrOptions,
    pub(crate) auto: egui::TextureHandle,
    pub(crate) tuned: Option<egui::TextureHandle>,
}

/// Something done to rows of the file list.
/// A row of the file list, as drawn this frame.
struct Row<'a> {
    i: usize,
    entry: &'a Entry,
    /// Its outputs, once converted with at least one written.
    outputs: Option<&'a Outputs>,
    /// The output that Open and double click open: the HDR one if made.
    primary: Option<&'a PathBuf>,
    pointed: bool,
    selected: bool,
    id: egui::Id,
}

/// The colors of the rows, looked up once per frame.
struct RowColors {
    card: Color32,
    selection: Color32,
    hover: Color32,
    edge: Color32,
    accent_edge: Color32,
    dark: bool,
}

impl RowColors {
    fn of(visuals: &egui::Visuals) -> Self {
        let edge = visuals.widgets.noninteractive.bg_stroke.color;
        Self {
            card: visuals.faint_bg_color,
            selection: visuals.selection.bg_fill.gamma_multiply(0.25),
            hover: visuals.widgets.inactive.weak_bg_fill,
            edge,
            accent_edge: theme::mix(edge, visuals.selection.bg_fill, 0.55),
            dark: visuals.dark_mode,
        }
    }

    /// The row's card, fading to the hover colors while pointed at.
    fn paint(&self, ui: &egui::Ui, rect: egui::Rect, row: &Row<'_>) {
        let t = theme::fade(ui, row.id, row.pointed);
        let (fill, edge) = if row.selected {
            (self.selection, self.accent_edge)
        } else {
            (
                theme::mix(self.card, self.hover, t),
                theme::mix(self.edge, self.accent_edge, t),
            )
        };
        theme::surface(ui.painter(), rect, 11.0, fill, edge, self.dark);
    }
}

/// A small icon button with `hint`; whether it was clicked.
fn row_button(ui: &mut egui::Ui, icon: icons::Icon, hint: &str) -> bool {
    theme::small_icon_button(ui, icon)
        .on_hover_text(hint)
        .clicked()
}

/// The file's name and, under it, its status, sized to the two lines so
/// that the row centers them.
fn row_text(ui: &mut egui::Ui, entry: &Entry) {
    let name_font = egui::FontId::proportional(14.0);
    let detail_font = egui::FontId::proportional(12.0);
    let height = ui
        .ctx()
        .fonts_mut(|f| f.row_height(&name_font) + f.row_height(&detail_font))
        + 3.0;
    let size = Vec2::new(ui.available_width(), height);
    let layout = egui::Layout::top_down(egui::Align::Min);
    ui.allocate_ui_with_layout(size, layout, |ui| {
        ui.spacing_mut().item_spacing.y = 3.0;
        let name = entry.path.file_name().unwrap_or_default().to_string_lossy();
        ui.add(
            egui::Label::new(RichText::new(name.as_ref()).font(name_font))
                .truncate()
                .selectable(false),
        )
        .on_hover_text(entry.path.display().to_string());
        let (detail, color) = detail(ui, entry);
        let label = ui.add(
            egui::Label::new(RichText::new(&detail).font(detail_font).color(color))
                .truncate()
                .selectable(false),
        );
        if matches!(entry.status, Status::Failed(_)) {
            label.on_hover_text(detail);
        }
    });
}

pub(crate) enum RowAction {
    /// A click on a row, with the keys held down.
    Click(usize, egui::Modifiers),
    /// Show the row's large preview.
    View(usize),
    Open(PathBuf),
    ShowInFolder(PathBuf),
    /// Copy the row's image as this, which becomes what the Copy button
    /// gives.
    Copy(usize, CopyKind),
    /// Copy this saved file as it is.
    CopyFile(PathBuf),
    /// Drag the row's image out of the window, with the other selected
    /// ones if it is selected.
    DragOut(usize),
    /// Open the crop view on the row's image.
    Crop(usize),
    Convert(Vec<usize>),
    Remove(Vec<usize>),
}

/// Rows just removed, kept for a few seconds so Undo can bring them back.
pub(crate) struct Removed {
    /// Each with the place it had, in order.
    pub(crate) rows: Vec<(usize, Entry)>,
    /// `egui` time at which Undo disappears.
    pub(crate) until: f64,
}

/// How long Undo shows after removing files.
pub(crate) const UNDO_SECONDS: f64 = 6.0;

/// The folder all of `dirs` are, if they are the same one.
pub(crate) fn common_folder<'a>(dirs: &[&'a Path]) -> Option<&'a Path> {
    let first = *dirs.first()?;
    dirs.iter().all(|&d| d == first).then_some(first)
}

/// The thumbnail at the start of a row, filling its box and cropped to it,
/// with the preview `shown` (if it is this row's) when hovered. Clicking
/// it opens the large preview.
pub(crate) fn thumb_ui(ui: &mut egui::Ui, thumb: &Thumb, shown: Option<&Shown>) -> egui::Response {
    let box_size = Vec2::new(THUMB_SIZE.0 as f32, THUMB_SIZE.1 as f32);
    let radius = 7.0;
    let (rect, response) = ui.allocate_exact_size(box_size, Sense::click());
    let Thumb::Ready { texture, .. } = thumb else {
        let visuals = ui.visuals();
        ui.painter()
            .rect_filled(rect, radius, visuals.widgets.inactive.bg_fill);
        if matches!(thumb, Thumb::Failed) {
            let icon = egui::Rect::from_center_size(rect.center(), Vec2::splat(18.0));
            icons::image(ui.painter(), icon, visuals.weak_text_color());
        }
        return response;
    };
    let [w, h] = texture.resolution();
    let uv = cover_uv(w as f32 / h.max(1) as f32, box_size.x / box_size.y);
    egui::Image::new((texture.id(), box_size))
        .uv(uv)
        .corner_radius(radius)
        .paint_at(ui, rect);
    let response = response.on_hover_cursor(egui::CursorIcon::ZoomIn);
    if let Some(shown) = shown {
        response.clone().on_hover_ui(|ui| {
            let show = |ui: &mut egui::Ui, texture: &egui::TextureHandle| {
                let [w, h] = texture.resolution();
                ui.image((texture.id(), Vec2::new(w as f32, h as f32)));
            };
            match &shown.tuned {
                Some(tuned) => {
                    ui.label("Automatic");
                    show(ui, &shown.auto);
                    ui.label("With your fine-tuning");
                    show(ui, tuned);
                }
                None => show(ui, &shown.auto),
            }
            ui.weak("SDR preview; the HDR image keeps the full brightness.");
            ui.weak(if hdrshot_platform::view::AVAILABLE {
                "Click to view it in HDR."
            } else {
                "Click for a larger one."
            });
        });
    }
    response
}

/// The part of an image with aspect ratio `image` that fills a box with
/// aspect ratio `fill`, centered, in texture coordinates.
pub(crate) fn cover_uv(image: f32, fill: f32) -> egui::Rect {
    if image > fill {
        let crop = (1.0 - fill / image) / 2.0;
        egui::Rect::from_min_max(egui::pos2(crop, 0.0), egui::pos2(1.0 - crop, 1.0))
    } else {
        let crop = (1.0 - image / fill) / 2.0;
        egui::Rect::from_min_max(egui::pos2(0.0, crop), egui::pos2(1.0, 1.0 - crop))
    }
}

/// The right-click menu of row `i`, acting on the `picked` rows when
/// several are selected.
pub(crate) fn row_menu(
    ui: &mut egui::Ui,
    i: usize,
    entry: &Entry,
    picked: &[usize],
    running: bool,
) -> Option<RowAction> {
    let action = if picked.len() > 1 {
        selection_menu(ui, picked, running)
    } else {
        one_row_menu(ui, i, entry, running)
    };
    if action.is_some() {
        ui.close();
    }
    action
}

/// The right-click menu of several selected rows, `picked`.
fn selection_menu(ui: &mut egui::Ui, picked: &[usize], running: bool) -> Option<RowAction> {
    if running {
        return None;
    }
    let mut action = None;
    if ui
        .button(format!("Convert {}", images(picked.len())))
        .clicked()
    {
        action = Some(RowAction::Convert(picked.to_vec()));
    }
    if ui
        .button(format!("Remove {} from list", images(picked.len())))
        .clicked()
    {
        action = Some(RowAction::Remove(picked.to_vec()));
    }
    action
}

/// The right-click menu of row `i` alone.
fn one_row_menu(ui: &mut egui::Ui, i: usize, entry: &Entry, running: bool) -> Option<RowAction> {
    let mut action = None;
    let outputs = match &entry.status {
        Status::Done(outputs) if outputs.hdr.is_some() || outputs.sdr.is_some() => Some(outputs),
        Status::Waiting | Status::Converting | Status::Done(_) | Status::Failed(_) => None,
    };
    let hdr = outputs.and_then(|o| o.hdr.clone());
    let sdr = outputs.and_then(|o| o.sdr.clone());
    if ui
        .add_enabled(hdr.is_some(), egui::Button::new("Open HDR image"))
        .clicked()
    {
        action = hdr.clone().map(RowAction::Open);
    }
    if ui
        .add_enabled(sdr.is_some(), egui::Button::new("Open SDR image"))
        .clicked()
    {
        action = sdr.clone().map(RowAction::Open);
    }
    if outputs.is_some()
        && ui
            .button("Copy for Discord")
            .on_hover_text(discord_copy_hint())
            .clicked()
    {
        action = Some(RowAction::Copy(i, CopyKind::Discord));
    }
    if ui
        .add_enabled(hdr.is_some(), egui::Button::new("Copy HDR image"))
        .on_hover_text(COPY_FILE_HINT)
        .clicked()
    {
        action = hdr.clone().map(RowAction::CopyFile);
    }
    if ui
        .add_enabled(sdr.is_some(), egui::Button::new("Copy SDR image"))
        .on_hover_text(COPY_FILE_HINT)
        .clicked()
    {
        action = sdr.clone().map(RowAction::CopyFile);
    }
    if matches!(entry.thumb, Thumb::Ready { .. }) && ui.button("View").clicked() {
        action = Some(RowAction::View(i));
    }
    if matches!(entry.thumb, Thumb::Ready { .. })
        && ui
            .button("Crop")
            .on_hover_text(crate::crop::CROP_HINT)
            .clicked()
    {
        action = Some(RowAction::Crop(i));
    }
    ui.separator();
    if ui.button("Show in folder").clicked() {
        // The PNG once there is one, else the JXR itself.
        let path = hdr.or(sdr).unwrap_or_else(|| entry.path.clone());
        action = Some(RowAction::ShowInFolder(path));
    }
    if !running {
        let again = if outputs.is_some() {
            "Convert again"
        } else {
            "Convert"
        };
        if !entry.original_gone && ui.button(again).clicked() {
            action = Some(RowAction::Convert(vec![i]));
        }
        if ui.button("Remove from list").clicked() {
            action = Some(RowAction::Remove(vec![i]));
        }
    }
    action
}

/// The drawn icon at the end of a row: a ring of dots while waiting, a
/// spinner while converting, a check once done and a "!" if it failed.
/// Hovering it lists the files saved, or the error.
pub(crate) fn status_icon(ui: &mut egui::Ui, status: &Status) {
    let size = Vec2::splat(20.0);
    let radius = 9.0;
    if matches!(status, Status::Converting) {
        ui.add_sized(
            size,
            egui::Spinner::new().size(16.0).color(theme::accent(ui)),
        );
        return;
    }
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let center = rect.center();
    let painter = ui.painter();
    let weak = ui.visuals().weak_text_color();
    match status {
        Status::Converting => {}
        Status::Waiting => {
            icons::waiting(painter, center, radius * 0.8, weak);
            response.on_hover_text("Waiting to be converted");
        }
        Status::Done(outputs) => {
            let list = |paths: &mut dyn Iterator<Item = &PathBuf>| {
                paths
                    .map(|p| p.display().to_string())
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            let saved = list(&mut [&outputs.hdr, &outputs.sdr].into_iter().flatten());
            let kept = list(&mut outputs.skipped.iter());
            let mut tooltip = match (saved.is_empty(), kept.is_empty()) {
                (false, true) => format!("Saved:\n{saved}"),
                (true, _) => format!("Already there, left alone:\n{kept}"),
                (false, false) => {
                    format!("Saved:\n{saved}\n\nAlready there, left alone:\n{kept}")
                }
            };
            if outputs.sdr_input {
                tooltip =
                    format!("This is an SDR image, so only the SDR image was made.\n\n{tooltip}");
            }
            if outputs.black {
                tooltip = format!(
                    "Every pixel of this image is black, so the files made from it are \
                     black too.\n\n{tooltip}"
                );
            }
            if saved.is_empty() {
                icons::skipped(painter, center, radius, weak);
            } else if outputs.black {
                icons::done(painter, center, radius, ui.visuals().warn_fg_color);
            } else {
                icons::done(painter, center, radius, ok_color(ui));
            }
            response.on_hover_text(tooltip);
        }
        Status::Failed(error) => {
            icons::failed(painter, center, radius, ui.visuals().error_fg_color);
            response.on_hover_text(error);
        }
    }
}

/// A rounded rectangle's outline as dashes, for the empty drop zone.
pub(crate) fn dashed_outline(
    painter: &egui::Painter,
    rect: egui::Rect,
    radius: f32,
    stroke: Stroke,
) {
    let mut points = Vec::new();
    let corners = [
        (rect.right_top() + Vec2::new(-radius, radius), -90.0_f32),
        (rect.right_bottom() + Vec2::new(-radius, -radius), 0.0),
        (rect.left_bottom() + Vec2::new(radius, -radius), 90.0),
        (rect.left_top() + Vec2::new(radius, radius), 180.0),
    ];
    for (center, start) in corners {
        for step in 0..=8 {
            let angle = (start + step as f32 * 90.0 / 8.0).to_radians();
            points.push(center + radius * Vec2::new(angle.cos(), angle.sin()));
        }
    }
    points.push(points[0]);
    painter.extend(egui::Shape::dashed_line(&points, stroke, 7.0, 5.0));
}

pub(crate) fn ok_color(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(120, 200, 120)
    } else {
        Color32::from_rgb(30, 130, 50)
    }
}

/// Whether the menu of the Copy button with this `id` is open, which keeps
/// the button shown while the pointer moves into its menu.
pub(crate) fn copy_menu_open(ctx: &egui::Context, id: egui::Id) -> bool {
    // The id `Popup::menu` gives the menu of a response with this id.
    egui::Popup::is_id_open(ctx, id.with("popup"))
}

/// The Copy button, drawn as one split button: a click on "Copy" copies as
/// `kind`; the arrow on its right opens a menu to copy for Discord or the
/// saved file, which then stays the button's choice. Returns the kind to
/// copy as, if clicked. `id` must stay the same from frame to frame.
pub(crate) fn copy_split_button(
    ui: &mut egui::Ui,
    kind: CopyKind,
    id: egui::Id,
) -> Option<CopyKind> {
    const HEIGHT: f32 = 24.0;
    const ARROW_WIDTH: f32 = 22.0;
    const RADIUS: u8 = 6;
    let font = egui::FontId::proportional(13.0);
    let text_color = ui.visuals().text_color();
    let galley = ui
        .painter()
        .layout_no_wrap("Copy".to_owned(), font, text_color);
    let text_width = galley.size().x + 22.0;
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(text_width + ARROW_WIDTH, HEIGHT), Sense::hover());
    let text_rect = egui::Rect::from_min_size(rect.min, Vec2::new(text_width, HEIGHT));
    let arrow_rect = egui::Rect::from_min_max(egui::pos2(text_rect.right(), rect.top()), rect.max);
    let text = ui
        .interact(text_rect, id.with("text"), Sense::click())
        .on_hover_text(kind.hint())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let arrow = ui
        .interact(arrow_rect, id, Sense::click())
        .on_hover_text("Copy for Discord or the saved file")
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let open = copy_menu_open(ui.ctx(), id);

    let visuals = ui.visuals();
    let edge = theme::mix(
        visuals.widgets.noninteractive.bg_stroke.color,
        visuals.text_color(),
        0.3,
    );
    let rest = visuals.widgets.inactive.weak_bg_fill;
    let fill = |response: &egui::Response, held: bool| {
        if response.is_pointer_button_down_on() || held {
            visuals.widgets.active.weak_bg_fill
        } else if response.hovered() {
            visuals.widgets.hovered.weak_bg_fill
        } else {
            rest
        }
    };
    let (text_fill, arrow_fill) = (fill(&text, false), fill(&arrow, open));
    let painter = ui.painter();
    let left = egui::CornerRadius {
        nw: RADIUS,
        sw: RADIUS,
        ne: 0,
        se: 0,
    };
    let right = egui::CornerRadius {
        nw: 0,
        sw: 0,
        ne: RADIUS,
        se: RADIUS,
    };
    painter.rect_filled(text_rect, left, text_fill);
    painter.rect_filled(arrow_rect, right, arrow_fill);
    painter.vline(text_rect.right(), rect.y_range(), Stroke::new(1.0, edge));
    painter.rect_stroke(rect, RADIUS, Stroke::new(1.0, edge), StrokeKind::Inside);
    painter.galley(text_rect.center() - galley.size() / 2.0, galley, text_color);
    icons::down(
        painter,
        egui::Rect::from_center_size(arrow_rect.center(), Vec2::splat(10.0)),
        text_color,
    );
    theme::focus_ring(ui, &text, f32::from(RADIUS));
    theme::focus_ring(ui, &arrow, f32::from(RADIUS));

    let mut picked = text.clicked().then_some(kind);
    egui::Popup::menu(&arrow).show(|ui| {
        for choice in CopyKind::ALL {
            // The button's current choice shows selected.
            if ui
                .add(egui::Button::selectable(choice == kind, choice.choice()))
                .on_hover_text(choice.hint())
                .clicked()
            {
                picked = Some(choice);
            }
        }
    });
    picked
}

/// Tooltip for Copy HDR image and Copy SDR image.
pub(crate) const COPY_FILE_HINT: &str = "Copy the saved file as it is, to paste into an HDR \
     viewer, Photos or a folder. For Discord, use Copy for Discord.";

/// What a toast says when `path` was moved, renamed or deleted since it
/// was made; `None` while it is there.
pub(crate) fn gone(path: &Path) -> Option<String> {
    (!path.exists()).then(|| {
        format!(
            "{} isn't there anymore. It was moved, renamed or deleted.",
            path.file_name().unwrap_or_default().to_string_lossy()
        )
    })
}

/// Open `dir` in the system's file manager.
pub(crate) fn reveal(dir: &Path) {
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let _ = Command::new(program).arg(dir).spawn();
}

/// Open `file` in the app the system uses for it.
#[cfg(windows)]
pub(crate) fn open(file: &Path) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    // Straight to the shell: through `cmd /C start`, characters such as `&`
    // in a file name would be read as commands.
    let wide = |s: &std::ffi::OsStr| s.encode_wide().chain([0]).collect::<Vec<u16>>();
    let (verb, file) = (wide("open".as_ref()), wide(file.as_os_str()));
    // SAFETY: both strings are NUL-terminated and outlive the call; COM is
    // set up on the UI thread by winit.
    unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
    }
}

/// Open `file` in the app the system uses for it.
#[cfg(not(windows))]
pub(crate) fn open(file: &Path) {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let _ = Command::new(program).arg(file).spawn();
}

/// Show `file` selected in the system's file manager, or its folder where
/// selecting isn't supported.
pub(crate) fn show_in_folder(file: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Explorer reads its own command line, so the path is quoted by hand.
        let _ = Command::new("explorer")
            .raw_arg(format!("/select,\"{}\"", file.display()))
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("open").arg("-R").arg(file).spawn();
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    if let Some(dir) = file.parent() {
        reveal(dir);
    }
}

/// Whether Enter may start converting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnterKey {
    Free,
    /// Ignored until it is let go: a view that Enter closes handed back,
    /// and the system's repeats of a held Enter look like new presses once
    /// the focus is back. Holds when Enter was last seen; the release
    /// itself may have gone to the closed view's window.
    Held(Instant),
}

impl EnterKey {
    pub fn held() -> Self {
        Self::Held(Instant::now())
    }
}

/// How long Enter must stay unseen to count as let go: longer than the
/// systems' longest delay before a held key repeats.
const ENTER_LET_GO: Duration = Duration::from_secs(3);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_whose_original_went_stands_for_its_image() {
        let hdr = PathBuf::from("shots/Game 2026-11-28 09-05-02_hdr.png");
        let sdr = PathBuf::from("shots/Game 2026-11-28 09-05-02_sdr.jpg");
        let mut entry = Entry {
            path: PathBuf::from("shots/Game 2026-11-28 09-05-02.jxr"),
            status: Status::Done(Outputs {
                hdr: Some(hdr.clone()),
                sdr: Some(sdr.clone()),
                ..Outputs::default()
            }),
            size: None,
            info: String::new(),
            saved: String::new(),
            thumb: Thumb::Failed,
            original_gone: false,
        };
        entry.lose_original();
        assert_eq!(entry.path, hdr);
        assert!(entry.original_gone);
        // Only an SDR image made: the row shows that one.
        entry.path = PathBuf::from("shots/b.jxr");
        entry.status = Status::Done(Outputs {
            sdr: Some(sdr.clone()),
            ..Outputs::default()
        });
        entry.lose_original();
        assert_eq!(entry.path, sdr);
    }

    #[test]
    fn thumbnails_are_cropped_to_fill() {
        let wide = cover_uv(2.0, 1.0);
        assert_eq!(wide.min, egui::pos2(0.25, 0.0));
        assert_eq!(wide.max, egui::pos2(0.75, 1.0));
        let tall = cover_uv(0.5, 1.0);
        assert_eq!(tall.min, egui::pos2(0.0, 0.25));
        let same = cover_uv(16.0 / 9.0, 16.0 / 9.0);
        assert_eq!(
            same,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0))
        );
    }

    #[test]
    fn rows_describe_their_files() {
        let path = Path::new("shot.jxr");
        assert_eq!(
            input_info(path, Some((3840, 2160)), Some(24_100_000)),
            "3840 × 2160 · JPEG XR · 24.1 MB"
        );
        assert_eq!(input_info(path, None, None), "JPEG XR");
        // An SDR photo isn't called HDR before it is read.
        for (name, format) in [("a.png", "PNG"), ("a.jpg", "JPEG"), ("a.avif", "AVIF")] {
            assert_eq!(input_info(Path::new(name), None, None), format);
        }
        assert_eq!(output_kind(Path::new("a.jpg"), true), "Ultra HDR JPEG");
        assert_eq!(output_kind(Path::new("a.jxl"), true), "HDR JPEG XL");
        assert_eq!(output_kind(Path::new("a.avif"), true), "HDR AVIF");
        assert_eq!(output_kind(Path::new("a.jpg"), false), "SDR JPEG");
        let skipped = Outputs {
            skipped: vec![PathBuf::from("shot_hdr.png")],
            ..Default::default()
        };
        assert_eq!(
            saved_summary(&skipped),
            ("Already there, left alone".into(), 0)
        );
    }
}
