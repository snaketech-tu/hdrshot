//! What the command line prints: results, `--info`, `--dry-run`,
//! `--json` lines and warnings.

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use clap::parser::ValueSource;
use hdrshot_core::{ConvertOptions, Existing, HdrFormat, Output, Outputs, SdrFormat};
use serde_json::{Value, json};

use crate::Args;
use crate::run::Shots;

/// Prints `value` as one line of JSON.
pub fn json_line(value: &Value) {
    println!("{value}");
}

fn path(path: &Path) -> Value {
    Value::from(path.display().to_string())
}

pub fn error(args: &Args, input: &Path, error: &str) {
    if args.json {
        json_line(&json!({ "input": path(input), "error": error }));
    } else {
        eprintln!("{}: {error}", input.display());
    }
}

/// Prints results as files finish, a progress line on a terminal, and a
/// summary.
pub struct Report<'a> {
    args: &'a Args,
    total: usize,
    progress: bool,
    /// Files done and failed.
    state: Mutex<(usize, usize)>,
    /// Files left alone on purpose ([`Self::skipped`]).
    skipped: Mutex<usize>,
}

impl<'a> Report<'a> {
    pub fn new(args: &'a Args, total: usize) -> Self {
        Self {
            args,
            total,
            progress: total > 1 && args.chatty() && std::io::stderr().is_terminal(),
            state: Mutex::new((0, 0)),
            skipped: Mutex::new(0),
        }
    }

    pub fn file(&self, input: &Path, result: Result<Outputs, String>) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let (done, failed) = &mut *state;
        *done += 1;
        self.clear_progress();
        match result {
            Ok(outputs) => self.print_outputs(input, &outputs),
            Err(e) => {
                *failed += 1;
                error(self.args, input, &e);
            }
        }
        if self.progress && *done < self.total {
            eprint!("{}", self.progress_line(*done));
            let _ = std::io::stderr().flush();
        }
    }

    /// Leaves out the progress line, e.g. while a window is open for each
    /// file.
    pub const fn without_progress(mut self) -> Self {
        self.progress = false;
        self
    }

    /// Notes a file that was left alone on purpose: not a failure.
    pub fn skipped(&self, input: &Path, why: &str) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.0 += 1;
        *self.skipped.lock().unwrap_or_else(PoisonError::into_inner) += 1;
        if self.args.json {
            json_line(&json!({
                "input": path(input),
                "written": [],
                "skipped": [],
                "sdr_input": false,
                "black": false,
                "skipped_because": why,
            }));
        } else if !self.args.quiet {
            println!("{}: {why}", input.display());
        }
    }

    fn progress_line(&self, done: usize) -> String {
        format!("[{done}/{}] converting...", self.total)
    }

    fn print_outputs(&self, input: &Path, outputs: &Outputs) {
        let written = [&outputs.hdr, &outputs.sdr].into_iter().flatten();
        let name = input.display();
        if self.args.json {
            json_line(&json!({
                "input": path(input),
                "written": written.map(|p| path(p)).collect::<Vec<_>>(),
                "skipped": outputs.skipped.iter().map(|p| path(p)).collect::<Vec<_>>(),
                "sdr_input": outputs.sdr_input,
                "black": outputs.black,
            }));
            return;
        }
        if self.args.quiet {
            return;
        }
        if outputs.sdr_input && (!self.args.sdr || self.args.hdr) {
            println!("{name}: an SDR image, so only the SDR image is made");
        }
        for output in written {
            println!("{name} -> {}", output.display());
        }
        if outputs.black {
            eprintln!(
                "warning: {name}: the image is only black, so the files made from it are too"
            );
        }
        for skipped in &outputs.skipped {
            println!(
                "{name}: skipped {}, which already exists (--overwrite replaces it)",
                skipped.display()
            );
        }
    }

    /// Clears the progress line with spaces: the ANSI code for it shows up
    /// as text in the classic Windows console.
    fn clear_progress(&self) {
        if self.progress {
            let width = self.progress_line(self.total).len();
            eprint!("\r{:width$}\r", "");
        }
    }

    /// Prints the summary and returns how many files failed.
    pub fn finish(self) -> usize {
        let (_, failed) = self
            .state
            .into_inner()
            .unwrap_or_else(PoisonError::into_inner);
        let skipped = self
            .skipped
            .into_inner()
            .unwrap_or_else(PoisonError::into_inner);
        if failed > 0 && !self.args.json {
            eprintln!("{failed} of {} files failed", self.total);
        } else if skipped > 0 && self.total > 1 && self.args.chatty() {
            eprintln!("Cropped {} of {} files", self.total - skipped, self.total);
        } else if self.total > 1 && self.args.chatty() {
            eprintln!("Converted {} files", self.total);
        }
        failed
    }
}

/// `--info`: says what each of `files` is. Returns whether any can't be
/// read.
pub fn info(files: &[PathBuf], args: &Args) -> bool {
    let mut failed = false;
    for file in files {
        match hdrshot_core::inspect::inspect(file) {
            Ok(info) if args.json => {
                let nits = |n: Option<f32>| n.map(|n| n.round() as i64);
                json_line(&json!({
                    "input": path(file),
                    "format": info.format,
                    "width": info.width,
                    "height": info.height,
                    "hdr": info.hdr,
                    "encoding": info.encoding,
                    "peak_nits": nits(info.peak_nits),
                    "stated_peak_nits": nits(info.stated_peak_nits),
                    "warnings": info.warnings,
                }));
            }
            Ok(info) => {
                println!("{}: {}", file.display(), info.summary());
                println!("  {} × {}", info.width, info.height);
                if let Some(stated) = info.stated_peak_nits {
                    println!(
                        "  says its brightest pixel is {} nits (cLLI)",
                        stated.round()
                    );
                }
                let format = HdrFormat::ALL
                    .into_iter()
                    .find(|f| info.hdr && info.format.ends_with(f.name()));
                if let Some(format) = format.filter(|_| info.warnings.is_empty()) {
                    println!("  {}", format.shows_hdr_in());
                }
                for warning in &info.warnings {
                    println!("  warning: {warning}");
                }
            }
            Err(e) => {
                error(args, file, &e.to_string());
                failed = true;
            }
        }
    }
    failed
}

/// `--dry-run`: prints each file every input would get, with its type and
/// whether it exists already, and what happens to the original.
pub fn dry_run(files: &[PathBuf], options: &ConvertOptions, args: &Args, shots: &Shots) {
    let conflicts = hdrshot_core::output_conflicts_by(files, |f| shots.options_for(f, options));
    for (input, conflict) in files.iter().zip(conflicts) {
        let name = input.display();
        if conflict.is_some() {
            println!("{name}: not converted, as another input makes the same file");
            continue;
        }
        let mut options = shots.options_for(input, options).clone();
        // An SDR original gets only the SDR image, as converting does;
        // that takes reading it.
        let sdr_input = std::fs::read(input)
            .ok()
            .and_then(|bytes| hdrshot_core::input::decode(&bytes, &options.input).ok())
            .is_some_and(|image| !image.hdr);
        if sdr_input && options.output.hdr().is_some() {
            println!("{name}: an SDR image, so only the SDR image is made");
            options.output = Output::Sdr(options.output.sdr().unwrap_or(SdrFormat::Png));
        }
        let outputs = hdrshot_core::output_paths(input, &options);
        let kinds = [
            (outputs.hdr, options.output.hdr().map(HdrFormat::label)),
            (
                outputs.sdr,
                options.output.sdr().map(|f| f.label().to_owned()),
            ),
        ];
        for (output, kind) in kinds {
            let (Some(output), Some(kind)) = (output, kind) else {
                continue;
            };
            let exists = match (output.exists(), options.existing) {
                (false, _) => "",
                (true, Existing::Replace) => ", replacing the existing file",
                (true, Existing::Skip) => ", skipped: it already exists",
                (true, Existing::KeepBoth) => ", saved with a number: the name is taken",
            };
            println!("{name} -> {} ({kind}{exists})", output.display());
        }
        let original = if args.trash_originals && !shots.contains(input) {
            "goes to the Recycle Bin"
        } else {
            "is kept"
        };
        println!("{name}: the original {original}");
    }
}

/// Format options given that no output uses, such as --jpeg-quality
/// without an SDR JPEG, so they don't look like they did something.
pub fn unused_options(matches: &clap::ArgMatches, used: &[&ConvertOptions]) -> Vec<String> {
    let hdr = || used.iter().filter_map(|o| o.output.hdr());
    let avif = hdr().any(|f| matches!(f, HdrFormat::Avif(_)));
    let png = hdr().any(|f| matches!(f, HdrFormat::Png(_)));
    let jxl = hdr().any(|f| matches!(f, HdrFormat::Jxl(_)));
    let sdr_jpeg = used
        .iter()
        .any(|o| matches!(o.output.sdr(), Some(SdrFormat::Jpeg { .. })));
    let made = used
        .iter()
        .map(|o| o.output.label())
        .collect::<Vec<_>>()
        .join(", screenshots: ");
    let sdr_jpeg_needs = "SDR JPEG (--sdr-format jpeg with --sdr or --both)";
    [
        ("avif_quality", avif, "HDR AVIF"),
        ("avif_speed", avif, "HDR AVIF"),
        ("avif_420", avif, "HDR AVIF"),
        ("jpeg_quality", sdr_jpeg, sdr_jpeg_needs),
        ("for_discord", png, "HDR PNG"),
        ("png_16bit", png, "HDR PNG"),
        ("jxl_10bit", jxl, "HDR JPEG XL"),
    ]
    .into_iter()
    .filter(|&(id, used, _)| !used && matches.value_source(id) == Some(ValueSource::CommandLine))
    .map(|(id, _, needs)| {
        let flag = id.replace('_', "-");
        format!("--{flag} has no effect: it applies to {needs}, and the output is {made}")
    })
    .collect()
}

/// The options given, for `--diagnostics`, with paths by their name alone
/// so the report shows no folders.
pub fn given_options(matches: &clap::ArgMatches) -> String {
    let mut command = <Args as clap::CommandFactory>::command();
    command.build();
    let path_parser = clap::builder::ValueParser::path_buf().type_id();
    let name_of = |value: &std::ffi::OsStr| {
        let value = value.to_string_lossy();
        let separators = ['/', '\\'];
        let name = value.trim_end_matches(separators).rsplit(separators).next();
        name.unwrap_or(&value).to_owned()
    };
    let mut words = Vec::new();
    for arg in command.get_arguments() {
        let id = arg.get_id().as_str();
        if matches.value_source(id) != Some(ValueSource::CommandLine) {
            continue;
        }
        let is_path = arg.get_value_parser().type_id() == path_parser;
        let values: Vec<String> = matches
            .get_raw(id)
            .into_iter()
            .flatten()
            .map(|v| {
                if is_path {
                    name_of(v)
                } else {
                    v.to_string_lossy().into_owned()
                }
            })
            .collect();
        let takes_values = arg.get_num_args().is_some_and(|n| n.takes_values());
        match arg.get_long() {
            Some(long) if takes_values => {
                words.extend(values.into_iter().flat_map(|v| [format!("--{long}"), v]));
            }
            Some(long) => words.push(format!("--{long}")),
            None => words.extend(values),
        }
    }
    words.join(" ")
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;

    #[test]
    fn diagnostics_shorten_only_paths() {
        let given = |args: &[&str]| {
            let matches = Args::command().get_matches_from(args);
            given_options(&matches)
        };
        assert_eq!(
            given(&[
                "hdrshot",
                "--name",
                "{game}/{name}",
                "-oC:\\out\\x",
                "C:\\in\\a.jxr",
                "--watch=/home/me/shots/",
                "--both",
            ]),
            "a.jxr --watch shots --both --output x --name {game}/{name}"
        );
    }
}
