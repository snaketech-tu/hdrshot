//! Starting and following a batch of conversions.

use super::{
    AfterShot, App, ConvertOptions, Event, Existing, InputOptions, Job, Moved, Originals, Outputs,
    OverLimit, Path, PathBuf, RichText, SdrOptions, Status, saved_summary, show_in_folder,
};

impl App {
    pub(crate) fn convert_options(&self, existing: Existing) -> ConvertOptions {
        let t = &self.tuning;
        ConvertOptions {
            output: self.settings.output,
            input: InputOptions {
                white_nits: t.fixed_input_white.then_some(t.input_white),
            },
            output_dir: if self.settings.save_to_folder {
                self.settings.output_dir.clone()
            } else {
                None
            },
            naming: self.settings.naming(),
            hdr_peak_nits: t.limit_hdr_peak.then_some(t.hdr_peak),
            sdr: SdrOptions {
                white_nits: t.sdr_white,
                peak_nits: t.fixed_sdr_peak.then_some(t.sdr_peak),
            },
            max_height: self.max_height,
            crop: None,
            existing,
            keep_date: self.settings.keep_date,
            originals_folder: false,
        }
    }

    /// The options for a batch: the screenshots hdrshot took get their own
    /// output, if one is chosen.
    pub(crate) fn batch_options(&self, existing: Existing, screenshots: bool) -> ConvertOptions {
        let options = self.convert_options(existing);
        if screenshots {
            self.settings.screenshot_options(options)
        } else {
            options
        }
    }

    /// Rows not converted yet: waiting, or failed last time.
    pub(crate) fn pending(&self) -> Vec<usize> {
        (0..self.files.len())
            .filter(|&i| matches!(self.files[i].status, Status::Waiting | Status::Failed(_)))
            .collect()
    }

    pub(crate) fn can_convert(&self) -> bool {
        self.files.iter().any(|e| !e.original_gone)
            && !self.running()
            && self.asking.is_none()
            && !self.settings.save_folder_missing()
    }

    /// Converts every listed file.
    pub(crate) fn start(&mut self, ctx: &egui::Context) {
        self.start_some((0..self.files.len()).collect(), ctx);
    }

    /// Converts the files at `indices`, leaving the other rows as they are.
    /// If some of their PNGs already exist, asks first what to do. A file
    /// that would make the same output file as an earlier one in the batch
    /// fails instead of replacing that one's result.
    ///
    /// Screenshots hdrshot took have their own output and step after
    /// converting, so among other files they wait and are converted as a
    /// batch of their own once the others are done. That holds whenever
    /// they are converted, also again or from the list's menu.
    pub(crate) fn start_some(&mut self, mut indices: Vec<usize>, ctx: &egui::Context) {
        // Rows whose original is gone stand for an image already made.
        indices.retain(|&i| !self.files[i].original_gone);
        let (shots, others): (Vec<usize>, Vec<usize>) = indices
            .iter()
            .partition(|&&i| self.is_screenshot(&self.files[i].path));
        let screenshots = others.is_empty();
        if !screenshots && !shots.is_empty() {
            // Their rows keep their status until their batch starts, so a
            // Stop or Cancel before then leaves them as they were.
            for i in shots {
                let path = self.files[i].path.clone();
                if !self.deferred.contains(&path) {
                    self.deferred.push(path);
                }
            }
            indices = others;
        }
        let options = self.batch_options(Existing::Skip, screenshots);
        let paths: Vec<PathBuf> = indices
            .iter()
            .map(|&i| self.files[i].path.clone())
            .collect();
        let mut kept = Vec::with_capacity(indices.len());
        let mut conflicts = Vec::new();
        for (&i, conflict) in indices
            .iter()
            .zip(hdrshot_core::output_conflicts(&paths, &options))
        {
            match conflict {
                Some((output, earlier)) => conflicts.push((
                    i,
                    format!(
                        "Not converted: {} makes the same file, {}. Save to subfolders \
                         or convert them separately.",
                        paths[earlier].display(),
                        output.display()
                    ),
                )),
                None => kept.push(i),
            }
        }
        if kept.is_empty() {
            return;
        }
        let existing = existing_outputs(kept.iter().map(|&i| &self.files[i].path), &options);
        if existing.is_empty() {
            // Nothing to overwrite, so the choice doesn't matter.
            self.run(kept, conflicts, Existing::Skip, screenshots, ctx);
        } else {
            self.asking = Some(Asking {
                indices: kept,
                conflicts,
                existing,
                screenshots,
            });
        }
    }

    /// Converts the rows `indices` and marks the rows `conflicts` failed.
    /// With `screenshots`, they are screenshots hdrshot took: they get the
    /// screenshot output, and After a screenshot replaces the clipboard
    /// copy.
    pub(crate) fn run(
        &mut self,
        indices: Vec<usize>,
        conflicts: Vec<(usize, String)>,
        existing: Existing,
        screenshots: bool,
        ctx: &egui::Context,
    ) {
        for (i, reason) in conflicts {
            self.files[i].status = Status::Failed(reason);
        }
        let files: Vec<_> = indices
            .into_iter()
            .map(|i| {
                let entry = &mut self.files[i];
                entry.status = Status::Waiting;
                (i, entry.path.clone())
            })
            .collect();
        let place = match (&self.settings.output_dir, self.settings.save_to_folder) {
            (Some(dir), true) => format!("in {}", folder_name(dir)),
            _ if files.len() == 1 => "next to the original".to_owned(),
            _ => "next to the originals".to_owned(),
        };
        self.batch = Batch {
            total: files.len(),
            place,
            started: ctx.input(|i| i.time),
            screenshots,
            ..Default::default()
        };
        self.banner = false;
        self.notice = None;
        // Undo would put rows back between the batch's rows.
        self.removed = None;
        // Screenshots set aside from a batch that copied leave its copy
        // on the clipboard.
        let keep_clipboard = std::mem::take(&mut self.keep_clipboard);
        let copy = if screenshots {
            self.settings.after_shot == AfterShot::Copy && !keep_clipboard
        } else {
            self.settings.copy_to_clipboard
        };
        self.batch.copies = copy;
        let (kind, over_limit) = (self.settings.copy_kind, self.settings.over_limit);
        let clipboard = copy.then(|| (self.clipboard.clone(), kind, over_limit));
        // The JPEG XR files of screenshots hdrshot just took go to the
        // Recycle Bin, unless they are to be kept. Each is only in one
        // batch: converted again, even after a stopped batch, it stays.
        // Other originals go to the Recycle Bin when asked to.
        let originals = if screenshots {
            let keep = self.settings.keep_originals;
            Originals::of_screenshots(
                files.iter().map(|(_, path)| path),
                keep,
                self.captured_shots(),
            )
        } else {
            Originals::of_files(self.settings.trash_originals)
        };
        self.job = Some(Job::start(
            files,
            self.batch_options(existing, screenshots),
            clipboard,
            originals,
            ctx.clone(),
        ));
    }

    pub(crate) fn poll_job(&mut self, ctx: &egui::Context) {
        let Some(job) = self.job.take() else { return };
        let mut done = false;
        let mut copied_message = None;
        let now = ctx.input(|i| i.time);
        while let Ok(event) = job.events.try_recv() {
            match event {
                Event::Started(i) => self.files[i].status = Status::Converting,
                Event::Finished(i, result) => self.on_finished(i, result, now),
                Event::Trashed(i, why, result) => {
                    let entry = &mut self.files[i];
                    let gone = self.batch.original_moved(&entry.path, why, result);
                    if gone {
                        let latest = self.last_converted.as_ref() == Some(&entry.path);
                        entry.lose_original();
                        if latest {
                            self.last_converted = Some(entry.path.clone());
                        }
                    }
                }
                Event::Done(copied) => {
                    done = true;
                    if let Some(copied) = copied {
                        self.shot_copied_note(&copied, ctx);
                        // A screenshot's note names the copy with its files,
                        // as it does a large one the user keeps without asking.
                        let kept = self.settings.over_limit == OverLimit::Keep;
                        let named = self.batch.screenshots
                            && (copied.too_big.is_none() || kept)
                            && self.batch.outcome() == Outcome::Done;
                        if named {
                            copied_message = Some(copied.message);
                        } else {
                            self.copied_ui(copied, ctx);
                        }
                    }
                }
            }
        }
        if done {
            self.batch.stopped = job.is_cancelled();
            self.on_batch_done(copied_message, ctx);
        } else {
            // For the time left and the progress between files.
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
            self.job = Some(job);
        }
    }

    /// One file of the batch converted, or failed to.
    fn on_finished(&mut self, i: usize, result: Result<Outputs, String>, now: f64) {
        let entry = &mut self.files[i];
        let made = result
            .as_ref()
            .ok()
            .and_then(|o| o.hdr.as_ref().or(o.sdr.as_ref()));
        let converted = made.map(|made| (entry.path.clone(), made.clone()));
        entry.status = match result {
            Ok(outputs) => {
                let (saved, bytes) = saved_summary(&outputs);
                entry.saved = saved;
                self.batch.bytes += bytes;
                self.batch
                    .results
                    .push((entry.path.clone(), outputs.clone()));
                if outputs.hdr.is_none() && outputs.sdr.is_none() {
                    self.batch.skipped += 1;
                } else {
                    self.last_converted = Some(entry.path.clone());
                    self.batch.last_output = outputs.hdr.clone().or_else(|| outputs.sdr.clone());
                }
                Status::Done(outputs)
            }
            Err(e) => {
                self.batch.failed += 1;
                Status::Failed(e)
            }
        };
        self.batch.done += 1;
        self.batch.last_finished = now;
        if let Some((path, made)) = converted {
            self.shot_converted(&path, &made);
        }
    }

    /// The batch has ended: rescan, reveal, notify, start what waited.
    fn on_batch_done(&mut self, copied_message: Option<String>, ctx: &egui::Context) {
        // The Screenshots view shows the images made, and a screenshot
        // whose JPEG XR was deleted by its image.
        if self.batch.screenshots {
            self.rescan_gallery(ctx);
        }
        // A screenshot's capture was announced already, and its
        // folder is wanted only once it has gone well.
        let quiet = self.batch.screenshots && self.batch.outcome() != Outcome::Problem;
        if self.batch.screenshots
            && !self.batch.stopped
            && self.settings.after_shot == AfterShot::Reveal
            && let Some(output) = &self.batch.last_output
        {
            show_in_folder(output);
        }
        // Flash the taskbar button (bounce the Dock icon on macOS) if
        // the user switched to something else meanwhile.
        if !quiet && !self.in_tray() && !ctx.input(|i| i.focused) {
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                egui::UserAttentionType::Informational,
            ));
        }
        self.banner = true;
        // A stopped screenshot batch gets the usual note too, as its
        // screenshot's own note waited for the conversion.
        if !quiet || self.batch.stopped {
            self.notify_batch(ctx);
            self.forget_screenshot_notes();
        } else {
            self.screenshot_files_note(copied_message, ctx);
        }
        self.start_deferred(ctx);
    }

    /// Once a batch has ended, converts the screenshots set aside from it
    /// as a batch of their own: those still listed and not converting, and none
    /// if it was stopped.
    fn start_deferred(&mut self, ctx: &egui::Context) {
        let deferred = std::mem::take(&mut self.deferred);
        if self.batch.stopped || deferred.is_empty() {
            return;
        }
        let indices: Vec<usize> = deferred
            .iter()
            .filter_map(|p| self.files.iter().position(|e| &e.path == p))
            .filter(|&i| !matches!(self.files[i].status, Status::Converting))
            .collect();
        if indices.is_empty() || !self.can_convert() {
            return;
        }
        self.keep_clipboard = self.batch.copies;
        self.start_some(indices, ctx);
        if self.asking.is_none() {
            // Taken by the batch, or none started.
            self.keep_clipboard = false;
        }
    }

    /// Asks once per batch what to do with PNGs that already exist.
    pub(crate) fn existing_dialog(&mut self, ctx: &egui::Context) {
        let Some(asking) = &self.asking else { return };
        let mut choice = None;
        let mut cancel = false;
        let modal = egui::Modal::new(egui::Id::unique("existing"))
            .frame(egui::Frame::popup(&ctx.global_style()).inner_margin(16))
            .show(ctx, |ui| {
                ui.set_max_width(360.0);
                let count = asking.existing.len();
                let title = if count == 1 {
                    let name = asking.existing[0].file_name().unwrap_or_default();
                    format!("{} already exists", name.to_string_lossy())
                } else {
                    format!("{count} files already exist")
                };
                ui.label(RichText::new(title).strong().size(15.0));
                ui.label("What should happen to the files that are already there?");
                if count > 1 {
                    let names: Vec<String> = asking
                        .existing
                        .iter()
                        .map(|p| p.display().to_string())
                        .collect();
                    ui.weak("Show files").on_hover_text(names.join("\n"));
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui
                        .button("Replace")
                        .on_hover_text("Overwrite them with the new files")
                        .clicked()
                    {
                        choice = Some(Existing::Replace);
                    }
                    if ui
                        .button("Keep both")
                        .on_hover_text("Save the new files with a number, e.g. shot_hdr (2).png")
                        .clicked()
                    {
                        choice = Some(Existing::KeepBoth);
                    }
                    if ui
                        .button("Skip")
                        .on_hover_text("Leave them alone and only make the files that are missing")
                        .clicked()
                    {
                        choice = Some(Existing::Skip);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        cancel = ui.button("Cancel").clicked();
                    });
                });
            });
        if let Some(existing) = choice
            && let Some(asking) = self.asking.take()
        {
            self.run(
                asking.indices,
                asking.conflicts,
                existing,
                asking.screenshots,
                ctx,
            );
        } else if cancel || modal.should_close() {
            self.asking = None;
            // Nor the screenshots that were to follow it.
            self.deferred.clear();
            self.keep_clipboard = false;
        }
    }
}

/// What the system calls the place deleted files go.
pub(crate) const RECYCLE_BIN: &str = if cfg!(windows) {
    "Recycle Bin"
} else {
    "Trash"
};

/// The running batch, or the last one: what the progress and the banner
/// after it show.
#[derive(Default)]
pub(crate) struct Batch {
    pub(crate) total: usize,
    /// Files finished, however they went.
    pub(crate) done: usize,
    pub(crate) failed: usize,
    /// Files whose outputs all existed already.
    pub(crate) skipped: usize,
    /// Size of the files written.
    pub(crate) bytes: u64,
    /// Originals moved to the Recycle Bin, and why others couldn't be.
    pub(crate) trashed: usize,
    pub(crate) trash_errors: Vec<String>,
    pub(crate) stopped: bool,
    /// Where the files went, e.g. "next to the originals".
    pub(crate) place: String,
    /// `egui` times the batch started and its last file finished.
    pub(crate) started: f64,
    pub(crate) last_finished: f64,
    /// Whether the batch is of screenshots hdrshot took.
    pub(crate) screenshots: bool,
    /// The last file written, the HDR one if made.
    pub(crate) last_output: Option<PathBuf>,
    /// Whether the batch puts its last image on the clipboard.
    pub(crate) copies: bool,
    /// Each original converted and the files made from it, to name them
    /// once a screenshot is saved.
    pub(crate) results: Vec<(PathBuf, Outputs)>,
}

/// How a batch went, for the banner's icon.
#[derive(Debug, PartialEq)]
pub(crate) enum Outcome {
    Done,
    Problem,
    Nothing,
}

impl Batch {
    /// Notes that the original at `path` went to the Recycle Bin, as `why`
    /// says, or why it couldn't; whether it went. Only originals moved
    /// because asked to count in the summary.
    pub(crate) fn original_moved(
        &mut self,
        path: &Path,
        why: Moved,
        result: Result<(), String>,
    ) -> bool {
        match result {
            Ok(()) => {
                if why == Moved::Asked {
                    self.trashed += 1;
                }
                true
            }
            Err(e) => {
                self.trash_errors.push(format!("{}: {e}", path.display()));
                false
            }
        }
    }

    /// The notification's title: one image, as from the watch folder, by
    /// the name of the file converted.
    pub(crate) fn notification_title(&self) -> String {
        let one = self
            .results
            .last()
            .and_then(|(path, _)| path.file_name())
            .filter(|_| self.total == 1 && self.written() == 1);
        match one {
            Some(name) => format!("Converted {}", name.to_string_lossy()),
            None => self.title(),
        }
    }

    /// Files written, at least partly.
    pub(crate) fn written(&self) -> usize {
        self.done - self.failed - self.skipped
    }

    /// Average time per file so far.
    fn seconds_per_file(&self) -> Option<f64> {
        (self.done > 0).then_some((self.last_finished - self.started) / self.done as f64)
    }

    /// How far along the batch is at `now`, from 0 to 1. The file being
    /// converted counts in part, by how long files have taken so far.
    pub(crate) fn fraction(&self, now: f64) -> f32 {
        let partial = self.seconds_per_file().map_or(0.0, |per_file| {
            ((now - self.last_finished) / per_file.max(0.001)).clamp(0.0, 0.9)
        });
        let done = (self.done as f64 + partial).min(self.total as f64);
        (done / self.total.max(1) as f64) as f32
    }

    /// "Converting 3 of 6 · about 40 s left", once a file has finished to
    /// go by.
    pub(crate) fn progress_text(&self, now: f64) -> String {
        let current = (self.done + 1).min(self.total);
        let mut text = format!("Converting {current} of {}", self.total);
        if let Some(per_file) = self.seconds_per_file() {
            let left = (self.total - self.done) as f64 * per_file - (now - self.last_finished);
            text = format!("{text} · {}", time_left(left));
        }
        text
    }

    pub(crate) fn outcome(&self) -> Outcome {
        if self.failed > 0 || !self.trash_errors.is_empty() {
            Outcome::Problem
        } else if self.stopped || self.written() == 0 {
            Outcome::Nothing
        } else {
            Outcome::Done
        }
    }

    /// The banner's title, e.g. "Converted 6 images".
    pub(crate) fn title(&self) -> String {
        let written = self.written();
        if self.stopped {
            if written == 0 {
                "Stopped".to_owned()
            } else {
                format!("Stopped after {}", images(written))
            }
        } else if written == 0 && self.failed > 0 {
            if self.failed == 1 {
                "Couldn't convert the image".to_owned()
            } else {
                format!("Couldn't convert {}", images(self.failed))
            }
        } else if written == 0 {
            "Nothing new to save".to_owned()
        } else {
            format!("Converted {}", images(written))
        }
    }

    /// The line under the banner's title: the size, where the files went
    /// and anything that didn't go to plan.
    pub(crate) fn details(&self) -> String {
        let plural = |n: usize, one: &str, many: &str| {
            if n == 1 {
                format!("1 {one}")
            } else {
                format!("{n} {many}")
            }
        };
        let mut parts = Vec::new();
        if self.bytes > 0 {
            parts.push(format!(
                "{}, saved {}",
                hdrshot_core::share::megabytes(self.bytes),
                self.place
            ));
        }
        if self.failed > 0 && self.written() == 0 && !self.stopped {
            // The title already says none could be converted.
            let why = if self.failed == 1 {
                "Its row says why"
            } else {
                "Their rows say why"
            };
            parts.push(why.to_owned());
        } else if self.failed > 0 {
            parts.push(plural(
                self.failed,
                "failed: its row says why",
                "failed: their rows say why",
            ));
        }
        if self.skipped > 0 {
            parts.push(plural(
                self.skipped,
                "skipped, as its files already exist",
                "skipped, as their files already exist",
            ));
        }
        if self.trashed > 0 {
            let originals = plural(self.trashed, "original", "originals");
            parts.push(format!("{originals} moved to the {RECYCLE_BIN}"));
        }
        if let Some(error) = self.trash_errors.first() {
            let originals = plural(self.trash_errors.len(), "original", "originals");
            parts.push(format!(
                "Couldn't move {originals} to the {RECYCLE_BIN}: {error}"
            ));
        }
        parts.join(" · ")
    }
}

/// "1 image" or "3 images".
pub(crate) fn images(n: usize) -> String {
    if n == 1 {
        "1 image".to_owned()
    } else {
        format!("{n} images")
    }
}

/// A rough time left, rounded so it doesn't flicker.
pub(crate) fn time_left(seconds: f64) -> String {
    if seconds < 8.0 {
        "a few seconds left".to_owned()
    } else if seconds < 60.0 {
        format!("about {} s left", ((seconds / 5.0).round() * 5.0) as u32)
    } else {
        format!("about {} min left", (seconds / 60.0).ceil() as u32)
    }
}

/// A folder's name rather than its whole path, for short labels.
pub(crate) fn folder_name(dir: &Path) -> String {
    dir.file_name()
        .map_or_else(|| dir.display().to_string(), |n| n.to_string_lossy().into())
}

pub(crate) struct Asking {
    pub(crate) indices: Vec<usize>,
    /// Rows left out of the batch, and why (see `App::start_some`).
    pub(crate) conflicts: Vec<(usize, String)>,
    /// The output files that already exist.
    pub(crate) existing: Vec<PathBuf>,
    /// Whether they are screenshots hdrshot took.
    pub(crate) screenshots: bool,
}

/// The planned output files of `inputs` that already exist.
pub(crate) fn existing_outputs<'a>(
    inputs: impl Iterator<Item = &'a PathBuf>,
    options: &ConvertOptions,
) -> Vec<PathBuf> {
    inputs
        .flat_map(|input| {
            let planned = hdrshot_core::output_paths(input, options);
            [planned.hdr, planned.sdr]
        })
        .flatten()
        .filter(|p| p.exists())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use hdrshot_core::{Output, SdrFormat};

    #[test]
    fn own_screenshots_go_to_the_recycle_bin_without_a_word() {
        let shot = Path::new("shots/Game 2026-11-28 09-05-02.jxr");
        let mut batch = Batch {
            total: 1,
            done: 1,
            screenshots: true,
            ..Default::default()
        };
        assert!(batch.original_moved(shot, Moved::Captured, Ok(())));
        assert_eq!(batch.trashed, 0);
        assert!(
            !batch.details().contains(RECYCLE_BIN),
            "{}",
            batch.details()
        );
        // Asked to, it is said.
        assert!(batch.original_moved(shot, Moved::Asked, Ok(())));
        assert!(
            batch
                .details()
                .contains(&format!("1 original moved to the {RECYCLE_BIN}"))
        );
        // A failure says where it was going, also for a screenshot.
        assert!(!batch.original_moved(shot, Moved::Captured, Err("in use".into())));
        assert!(
            batch
                .details()
                .contains(&format!("Couldn't move 1 original to the {RECYCLE_BIN}")),
            "{}",
            batch.details()
        );
        assert!(!batch.details().contains("delete"));
    }

    #[test]
    fn notification_names_the_file_converted() {
        let input = PathBuf::from("photos/photo.jxr");
        let batch = Batch {
            total: 1,
            done: 1,
            results: vec![(
                input,
                Outputs {
                    hdr: Some(PathBuf::from("photos/photo_hdr.png")),
                    ..Outputs::default()
                },
            )],
            ..Default::default()
        };
        // Also once the row stands for its image, its original gone.
        assert_eq!(batch.notification_title(), "Converted photo.jxr");
    }

    #[test]
    fn only_screenshots_hdrshot_just_took_go() {
        let taken = PathBuf::from("shots/Game 2026-11-28 09-05-02.jxr");
        let there_before = PathBuf::from("shots/Game 2026-11-27 10-00-00.jxr");
        let batch = [taken.clone(), there_before.clone()];
        let place = hdrshot_core::capture::lexical;
        let mut captured = [place(&taken)].into();
        let originals = Originals::of_screenshots(&batch, false, &mut captured);
        assert!(originals.goes(&taken));
        // Another screenshot in the folder, or one of another app, stays.
        assert!(!originals.goes(&there_before));
        // Converted again, after a stopped batch too, it stays.
        assert!(captured.is_empty());
        let again = Originals::of_screenshots(&batch, false, &mut captured);
        assert!(!again.goes(&taken));
        // Spelled otherwise by the watch folder that added it.
        let watched = PathBuf::from("shots/./Game 2026-11-28 09-05-02.jxr");
        let mut captured = [place(&taken)].into();
        let originals = Originals::of_screenshots([&watched], false, &mut captured);
        assert!(originals.goes(&watched));
        // Spelled so it may be another file, as through a link: not sure,
        // so it stays.
        let linked = PathBuf::from("linked/Game 2026-11-28 09-05-02.jxr");
        let mut captured = [place(&taken)].into();
        let originals = Originals::of_screenshots([&linked], false, &mut captured);
        assert!(!originals.goes(&linked));
        // Keep the JPEG XR originals.
        let mut captured = [place(&taken)].into();
        let kept = Originals::of_screenshots(&batch, true, &mut captured);
        assert!(!kept.goes(&taken));
        assert!(captured.is_empty());
        // Move originals to the Recycle Bin is for other files only.
        let shots = Originals::of_screenshots(&batch, false, &mut Default::default());
        assert!(!shots.goes(&there_before));
        let files = Originals::of_files(true);
        assert!(files.goes(&there_before));
        let none = Originals::of_files(false);
        assert!(!none.goes(&there_before));
    }

    #[test]
    fn banner_sums_up_the_batch() {
        let mut batch = Batch {
            total: 6,
            done: 6,
            bytes: 48_200_000,
            place: "next to the originals".into(),
            ..Default::default()
        };
        assert_eq!(batch.title(), "Converted 6 images");
        assert_eq!(batch.details(), "48.2 MB, saved next to the originals");
        assert_eq!(batch.outcome(), Outcome::Done);

        batch.failed = 1;
        batch.skipped = 2;
        assert_eq!(batch.title(), "Converted 3 images");
        assert_eq!(
            batch.details(),
            "48.2 MB, saved next to the originals · 1 failed: its row says why · \
             2 skipped, as their files already exist"
        );
        assert_eq!(batch.outcome(), Outcome::Problem);

        let skipped = Batch {
            total: 1,
            done: 1,
            skipped: 1,
            ..Default::default()
        };
        assert_eq!(skipped.title(), "Nothing new to save");
        assert_eq!(skipped.outcome(), Outcome::Nothing);

        let failed = Batch {
            total: 2,
            done: 2,
            failed: 2,
            ..Default::default()
        };
        assert_eq!(failed.title(), "Couldn't convert 2 images");
        assert_eq!(failed.details(), "Their rows say why");

        let stopped = Batch {
            total: 5,
            done: 2,
            stopped: true,
            ..Default::default()
        };
        assert_eq!(stopped.title(), "Stopped after 2 images");
    }

    #[test]
    fn progress_counts_the_file_being_converted() {
        let mut batch = Batch {
            total: 4,
            ..Default::default()
        };
        assert_eq!(batch.progress_text(1.0), "Converting 1 of 4");
        assert_eq!(batch.fraction(1.0), 0.0);
        batch.done = 2;
        batch.last_finished = 20.0;
        // 10 s per file, 5 s into the third.
        assert_eq!(batch.fraction(25.0), 2.5 / 4.0);
        assert_eq!(
            batch.progress_text(25.0),
            "Converting 3 of 4 · about 15 s left"
        );
        assert_eq!(time_left(3.0), "a few seconds left");
        assert_eq!(time_left(61.0), "about 2 min left");
    }

    #[test]
    fn existing_outputs_lists_only_files_on_disk() {
        let dir = std::env::temp_dir().join(format!("hdrshot-gui-existing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a_hdr.png"), b"png").unwrap();
        let inputs = [dir.join("a.jxr"), dir.join("b.jxr")];
        let options = ConvertOptions::default();
        assert_eq!(
            existing_outputs(inputs.iter(), &options),
            [dir.join("a_hdr.png")]
        );
        let sdr_only = ConvertOptions {
            output: Output::Sdr(SdrFormat::Png),
            ..Default::default()
        };
        assert_eq!(
            existing_outputs(inputs.iter(), &sdr_only),
            [] as [PathBuf; 0]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
