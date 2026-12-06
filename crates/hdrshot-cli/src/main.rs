use std::collections::HashSet;
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use clap::{CommandFactory, Parser};
use hdrshot_core::capture;
use hdrshot_core::{
    AvifOptions, ConvertOptions, Existing, HdrFormat, HdrOptions, InputOptions, Naming, OutputMode,
    Outputs, SdrFormat, SdrOptions,
};
use rayon::prelude::*;

/// Convert HDR images (JPEG XR, OpenEXR, Radiance HDR, HDR PNG, JPEG XL, HDR
/// AVIF, and phone HDR photos: gain map JPEG, HEIC and AVIF) to HDR PNG,
/// AVIF, Ultra HDR JPEG or JPEG XL and tone-mapped SDR PNG or JPEG files.
#[derive(Parser, Debug)]
#[command(version, about)]
struct Args {
    /// Input images or folders. Wildcards such as *.jxr also work in cmd and
    /// PowerShell. Folders are searched for .jxr, .exr, .hdr, .jxl and .heic
    /// files and for JPEGs and AVIFs with a gain map (phone HDR photos); give
    /// HDR PNGs and other AVIFs by name.
    #[arg(required_unless_present_any = ["watch", "capture", "shortcuts", "diagnostics"])]
    inputs: Vec<PathBuf>,

    /// Watch this folder and its subfolders, such as the Game Bar captures
    /// folder or the NVIDIA app's, and convert each new image saved there
    /// until Ctrl+C. Images already in it are left alone; any inputs given
    /// are converted first.
    #[arg(long, value_name = "FOLDER")]
    watch: Option<PathBuf>,

    /// Also convert images in subfolders of the given folders.
    #[arg(short, long)]
    recursive: bool,

    /// Write only the HDR image, in the --format chosen (the default).
    #[arg(long)]
    hdr: bool,

    /// Write only the tone-mapped SDR image (8-bit sRGB).
    #[arg(long)]
    sdr: bool,

    /// Write both the HDR image and the tone-mapped SDR image, as
    /// --hdr --sdr does.
    #[arg(long)]
    both: bool,

    /// Print the details a bug report needs and exit: the version, the
    /// system, each screen's HDR state and the options given. Paste them
    /// into the report at
    /// https://github.com/snaketech-tu/hdrshot/issues/new?template=bug.yml
    #[arg(long)]
    diagnostics: bool,

    /// Say what each input file is instead of converting it: its format,
    /// whether it is HDR and how (PQ, HLG, gain map), its peak brightness,
    /// where its format shows in HDR and anything that makes viewers show
    /// it in SDR. Works on hdrshot's outputs too.
    #[arg(long)]
    info: bool,

    /// Show what would be saved for each input, with each file's type and
    /// whether it already exists, and what happens to the original, without
    /// writing anything. Screenshots, --watch and --copy are skipped.
    #[arg(long)]
    dry_run: bool,

    /// File format of the HDR output: png (16-bit, lossless), avif (10-bit,
    /// about a twentieth of the size), ultrahdr (a JPEG that is SDR in
    /// every viewer and HDR in those that read gain maps) or jxl (JPEG XL,
    /// lossless, smaller than the PNG for game screenshots and photos).
    #[arg(long, value_enum, default_value_t = Format::Png)]
    format: Format,

    /// AVIF quality from 1 to 100; higher is closer to the original and
    /// larger.
    #[arg(long, value_name = "1-100", default_value_t = AvifOptions::default().quality,
          value_parser = clap::value_parser!(u8).range(1..=100))]
    avif_quality: u8,

    /// AVIF encoder speed from 0 (slowest, smallest file) to 10 (fastest).
    #[arg(long, value_name = "0-10", default_value_t = AvifOptions::default().speed,
          value_parser = clap::value_parser!(u8).range(0..=10))]
    avif_speed: u8,

    /// Store AVIF color at half resolution (4:2:0): smaller, but colored
    /// text and thin colored edges get softer.
    #[arg(long)]
    avif_420: bool,

    /// File format of the SDR output: png (lossless) or jpeg (a fraction of
    /// the size; transparency is lost).
    #[arg(long, value_enum, default_value_t = SdrFileFormat::Png)]
    sdr_format: SdrFileFormat,

    /// JPEG quality of the SDR output from 1 to 100, with --sdr-format jpeg.
    /// HDR PNG and JPEG XL are lossless and have no quality setting.
    #[arg(long, value_name = "1-100", default_value_t = SdrFormat::DEFAULT_JPEG_QUALITY,
          value_parser = clap::value_parser!(u8).range(1..=100))]
    jpeg_quality: u8,

    /// Write HDR PNGs that Discord shows correctly, by leaving out their
    /// cICP and mDCV chunks. Windows Photos and most HDR viewers need cICP
    /// and show such PNGs in SDR.
    #[arg(long)]
    for_discord: bool,

    /// Keep all 16 bits of brightness steps in HDR PNG and JPEG XL files
    /// instead of 10, the precision HDR screens show. The files get about
    /// twice as large.
    #[arg(long)]
    png_16bit: bool,

    /// Output directory (defaults to each input's directory).
    #[arg(short, long)]
    output: Option<PathBuf>,

    /// Output file name without extension: {name} is the input's name,
    /// {type} is hdr or sdr.
    #[arg(long, value_name = "PATTERN", default_value = Naming::DEFAULT_PATTERN)]
    name: String,

    /// Put HDR and SDR images into hdr and sdr subfolders.
    #[arg(long)]
    subfolders: bool,

    /// Limit the HDR image's brightest highlight to this many nits; brighter
    /// parts roll off smoothly. By default the original brightness is kept.
    #[arg(long, value_name = "NITS", value_parser = nits)]
    hdr_peak: Option<f32>,

    /// HDR brightness, in nits, that becomes white in the SDR PNG. At the
    /// default, phone photos keep their own SDR white.
    #[arg(long, value_name = "NITS", value_parser = nits,
          default_value_t = SdrOptions::default().white_nits)]
    sdr_white: f32,

    /// HDR brightness, in nits, that maps to the SDR maximum
    /// (defaults to the image's 99.9th percentile).
    #[arg(long, value_name = "NITS", value_parser = nits)]
    sdr_peak: Option<f32>,

    /// Brightness, in nits, of 1.0 in OpenEXR, Radiance and float JPEG XL
    /// files. By default the file's own value is used, or 80 nits if it has
    /// none. For phone photos (gain map JPEG, HEIC and AVIF), the brightness
    /// of SDR white, 203 nits by default.
    #[arg(long, value_name = "NITS", value_parser = nits)]
    input_white: Option<f32>,

    /// Scale images taller than this down to this height in pixels, keeping
    /// the aspect ratio (e.g. 1080). By default the source resolution is
    /// kept.
    #[arg(long, value_name = "PIXELS")]
    max_height: Option<u32>,

    /// Move each input to the Recycle Bin (Trash on macOS and Linux) once
    /// all of its outputs are written. Inputs that failed, or whose outputs
    /// already existed, are kept.
    #[arg(long)]
    trash_originals: bool,

    /// Replace output files that already exist. By default they are skipped.
    #[arg(long)]
    overwrite: bool,

    /// Keep output files that already exist and save the new ones next to
    /// them with a number, e.g. shot_hdr (2).png.
    #[arg(long, conflicts_with = "overwrite")]
    keep_both: bool,

    /// Give the output files the current time instead of the input's
    /// modified time.
    #[arg(long)]
    no_keep_date: bool,

    /// Print only errors.
    #[arg(short, long, conflicts_with = "json")]
    quiet: bool,

    /// Print one JSON object per input file instead of text.
    #[arg(long)]
    json: bool,

    /// Copy the last file's PNG (the HDR one if made) to the clipboard, to
    /// paste into Discord or a folder. The copy leaves out the cICP chunk,
    /// which Discord turns yellow. AVIF, Ultra HDR and JPEG XL results are
    /// copied as such a PNG, since Discord can't show them in HDR.
    #[arg(long)]
    copy: bool,

    /// Like --copy, but if the PNG is over Discord's 10 MB limit, copy it
    /// at 1440p or lower so it fits. The saved PNGs stay as they are.
    #[arg(long)]
    copy_small: bool,

    /// Copy the last file's saved image (the HDR one if made) to the
    /// clipboard as it is, to paste into an HDR viewer, Photos or a folder.
    /// For Discord, use --copy.
    #[arg(long, conflicts_with_all = ["copy", "copy_small"])]
    copy_file: bool,

    /// Show the last image made in its folder, in Explorer, Finder or the
    /// file manager. With --watch or --shortcuts, after each image.
    #[arg(long)]
    reveal: bool,

    /// Take an HDR screenshot now (Windows), save it as a JPEG XR file like
    /// Game Bar's in the screenshot folder, and convert it with the options
    /// given. --area says what it shows.
    #[arg(long, help_heading = SCREENSHOTS)]
    capture: bool,

    /// What --capture and the screenshot shortcut take: window (only the
    /// window in front, such as the game), screen (the whole screen it is
    /// on), all (every screen in one picture) or region (all screens freeze:
    /// drag a box, or click a window; Escape cancels).
    #[arg(long, value_enum, default_value_t = CaptureArea::Window, help_heading = SCREENSHOTS)]
    area: CaptureArea,

    /// Wait this many seconds before --capture, e.g. to switch to the game,
    /// and with --shortcuts after each press, e.g. to open a menu first.
    #[arg(long, value_name = "SECONDS", default_value_t = 0.0, value_parser = seconds,
          help_heading = SCREENSHOTS)]
    delay: f64,

    /// Keep running and take an HDR screenshot whenever a shortcut is
    /// pressed, also in games, until Ctrl+C (Windows). Each is converted as
    /// it is saved.
    #[arg(long, help_heading = SCREENSHOTS)]
    shortcuts: bool,

    /// The shortcut that takes a screenshot with --shortcuts.
    #[arg(long, value_enum, value_name = "KEYS", default_value_t = ShortcutKeys::CtrlShiftPrtscn,
          help_heading = SCREENSHOTS)]
    screenshot_shortcut: ShortcutKeys,

    /// The shortcut that takes a region screenshot with --shortcuts.
    #[arg(long, value_enum, value_name = "KEYS", default_value_t = ShortcutKeys::CtrlAltPrtscn,
          help_heading = SCREENSHOTS)]
    region_shortcut: ShortcutKeys,

    /// The buttons on a game controller that take a screenshot with
    /// --shortcuts: two or three of A, B, X, Y, LB, RB, LT, RT, View, Menu,
    /// LS, RS, Up, Down, Left, Right joined with +, or off. The Xbox button
    /// is kept by Windows for Game Bar.
    #[arg(long, value_name = "BUTTONS", default_value = "view+rb", value_parser = buttons,
          help_heading = SCREENSHOTS)]
    controller_shortcut: capture::controller::Buttons,

    /// The folder screenshots are saved in (defaults to hdrshot in
    /// Pictures). JPEG XR files in it, also when given as inputs or seen by
    /// --watch, get the screenshot output and are never moved to the
    /// Recycle Bin.
    #[arg(long, value_name = "FOLDER", help_heading = SCREENSHOTS)]
    screenshot_dir: Option<PathBuf>,

    /// Save screenshots in the screenshot folder itself, not in a subfolder
    /// named after each game.
    #[arg(long, help_heading = SCREENSHOTS)]
    no_game_folders: bool,

    /// Save screenshots in a subfolder per month, such as 2026-12, inside
    /// the game's subfolder unless --no-game-folders.
    #[arg(long, help_heading = SCREENSHOTS)]
    month_folders: bool,

    /// Keep screenshots' JPEG XR files once converted, in an "originals"
    /// subfolder of the folder their images go to, to convert them again
    /// later. By default those this run takes go to the Recycle Bin once
    /// converted.
    #[arg(long, help_heading = SCREENSHOTS)]
    keep_originals: bool,

    /// What screenshots are converted to: both, hdr or sdr. By default the
    /// same as other images.
    #[arg(long, value_enum, value_name = "OUTPUT", help_heading = SCREENSHOTS)]
    screenshot_output: Option<OutputKind>,

    /// File format of screenshots' HDR output, like --format. By default
    /// the same as other images.
    #[arg(long, value_enum, value_name = "FORMAT", help_heading = SCREENSHOTS)]
    screenshot_format: Option<Format>,

    /// File format of screenshots' SDR output, like --sdr-format. By
    /// default the same as other images.
    #[arg(long, value_enum, value_name = "FORMAT", help_heading = SCREENSHOTS)]
    screenshot_sdr_format: Option<SdrFileFormat>,

    /// Play a soft click when a screenshot is taken.
    #[arg(long, help_heading = SCREENSHOTS)]
    shutter_sound: bool,
}

/// The help section of the screenshot options.
const SCREENSHOTS: &str = "Screenshots (Windows)";

// Internal commands, kept out of `Args` so they don't show up in the help,
// completions or man page. Each is the first argument, followed by one
// value.

/// `--hold-clipboard <PNG>`: keeps a copied file on the Linux clipboard,
/// which only holds it while a program offers it.
const HOLD_CLIPBOARD: &str = "--hold-clipboard";
/// `--generate <WHAT>`: prints a shell completion script (bash, zsh, fish,
/// powershell, elvish) or the man page (man), for packaging.
const GENERATE: &str = "--generate";

#[derive(clap::ValueEnum, Clone, Copy, Debug)]
enum Format {
    Png,
    Avif,
    #[value(name = "ultrahdr")]
    UltraHdr,
    Jxl,
}

#[derive(clap::ValueEnum, Clone, Copy, Debug)]
enum SdrFileFormat {
    Png,
    Jpeg,
}

#[derive(clap::ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
enum CaptureArea {
    Window,
    Screen,
    All,
    Region,
}

impl CaptureArea {
    /// The screenshot shortcut's area: all but a region.
    fn shot(self) -> capture::Area {
        match self {
            Self::Screen => capture::Area::Screen,
            Self::All => capture::Area::All,
            _ => capture::Area::Window,
        }
    }
}

#[derive(clap::ValueEnum, Clone, Copy, Debug)]
enum OutputKind {
    Both,
    Hdr,
    Sdr,
}

#[derive(clap::ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
enum ShortcutKeys {
    CtrlShiftPrtscn,
    CtrlPrtscn,
    ShiftPrtscn,
    CtrlAltPrtscn,
    Off,
}

impl From<ShortcutKeys> for capture::Shortcut {
    fn from(keys: ShortcutKeys) -> Self {
        match keys {
            ShortcutKeys::CtrlShiftPrtscn => Self::CtrlShiftPrintScreen,
            ShortcutKeys::CtrlPrtscn => Self::CtrlPrintScreen,
            ShortcutKeys::ShiftPrtscn => Self::ShiftPrintScreen,
            ShortcutKeys::CtrlAltPrtscn => Self::CtrlAltPrintScreen,
            ShortcutKeys::Off => Self::Off,
        }
    }
}

#[derive(clap::ValueEnum, Clone, Copy, Debug)]
enum Generate {
    Bash,
    Zsh,
    Fish,
    Powershell,
    Elvish,
    Man,
}

/// A brightness option's value: a positive number of nits.
fn nits(value: &str) -> Result<f32, String> {
    match value.parse::<f32>() {
        Ok(nits) if nits.is_finite() && nits > 0.0 => Ok(nits),
        _ => Err("expected a number of nits above 0".into()),
    }
}

/// A controller shortcut's value, such as `view+rb`.
fn buttons(value: &str) -> Result<capture::controller::Buttons, String> {
    value.parse()
}

/// A delay's value: a number of seconds, 0 or more.
fn seconds(value: &str) -> Result<f64, String> {
    match value.parse::<f64>() {
        Ok(s) if s.is_finite() && (0.0..=3600.0).contains(&s) => Ok(s),
        _ => Err("expected a number of seconds from 0 to 3600".into()),
    }
}

/// Writes what `what` asks for to `out`.
fn generate(what: Generate, out: &mut dyn Write) -> std::io::Result<()> {
    use clap_complete::Shell;
    let mut command = Args::command();
    let shell = match what {
        Generate::Bash => Shell::Bash,
        Generate::Zsh => Shell::Zsh,
        Generate::Fish => Shell::Fish,
        Generate::Powershell => Shell::PowerShell,
        Generate::Elvish => Shell::Elvish,
        Generate::Man => {
            return clap_mangen::Man::new(command).render(out);
        }
    };
    clap_complete::generate(shell, &mut command, "hdrshot", out);
    Ok(())
}

/// How many files to convert at once. Decoding and PNG compression are
/// mostly single-threaded, so files in parallel are much faster, but each
/// 4K capture needs a few hundred MB while it's converted.
const MAX_PARALLEL_FILES: usize = 8;

fn main() -> ExitCode {
    // Windows shells pass wildcards through unexpanded; `wild` expands them.
    let raw: Vec<std::ffi::OsString> = wild::args_os().collect();
    if let [_, command, value] = &raw[..] {
        if command == HOLD_CLIPBOARD {
            return clipboard::hold(Path::new(value));
        }
        if command == GENERATE {
            use clap::ValueEnum;
            let what = value
                .to_str()
                .and_then(|v| Generate::from_str(v, true).ok());
            let Some(what) = what else {
                eprintln!("{GENERATE}: unknown value {}", value.display());
                return ExitCode::from(2);
            };
            return match generate(what, &mut std::io::stdout()) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::FAILURE
                }
            };
        }
    }
    let matches = <Args as clap::CommandFactory>::command().get_matches_from(raw);
    let args = match <Args as clap::FromArgMatches>::from_arg_matches(&matches) {
        Ok(args) => args,
        Err(e) => e.exit(),
    };
    let options = convert_options(&args);
    if args.diagnostics {
        let settings = [
            ("Output", output_summary(&options)),
            ("Options given", given_options(std::env::args_os().skip(1))),
        ];
        println!(
            "{}",
            hdrshot_core::diagnostics::report("Command line", &settings)
        );
        return ExitCode::SUCCESS;
    }
    if let Err(e) = options.naming.check(options.mode) {
        eprintln!("--name: {e}");
        return ExitCode::from(2);
    }
    let shots = Shots::new(&args, &options);
    if let Err(e) = shots.convert.naming.check(shots.convert.mode) {
        eprintln!("--name: {e} (with --screenshot-output)");
        return ExitCode::from(2);
    }
    if let Err(e) = shots.check(&args) {
        eprintln!("{e}");
        return ExitCode::from(2);
    }
    capture::sound::set_shutter(args.shutter_sound);
    if !args.quiet && !args.json {
        // Screenshots taken, watched or given get the screenshot output.
        let screenshots = args.capture
            || args.shortcuts
            || args.watch.is_some()
            || args.inputs.iter().any(|input| shots.contains(input));
        let outputs: Vec<&ConvertOptions> = if screenshots {
            vec![&options, &shots.convert]
        } else {
            vec![&options]
        };
        for warning in unused_options(&matches, &outputs) {
            eprintln!("warning: {warning}");
        }
    }

    let mut missing = false;
    let mut files = Vec::new();
    for input in &args.inputs {
        if input.is_dir() {
            let found = hdrshot_core::find_inputs(input, args.recursive);
            if found.is_empty() && !args.quiet {
                eprintln!("{}: no images found", input.display());
            }
            files.extend(found);
        } else if input.exists() {
            files.push(input.clone());
        } else {
            report_error(&args, input, "file not found");
            missing = true;
        }
    }

    // The same file given twice, e.g. by name and in its folder, is
    // converted once.
    let mut seen = HashSet::new();
    files.retain(|file| seen.insert(file.canonicalize().unwrap_or_else(|_| file.clone())));
    if args.info {
        return print_info(&files, &args, missing);
    }
    let conflicts = hdrshot_core::output_conflicts(&files, &options);
    if args.dry_run {
        for (input, conflict) in files.iter().zip(&conflicts) {
            let options = shots.options_for(input, &options);
            for line in dry_run_lines(input, options, conflict.is_some(), &args, &shots) {
                println!("{line}");
            }
        }
        return if missing {
            ExitCode::FAILURE
        } else {
            ExitCode::SUCCESS
        };
    }

    let report = Report::new(&args, files.len());
    // Ctrl+C stops at once, without leaving the temporary files of the
    // images being written.
    let say_stopped = !args.quiet && !args.json;
    let _ = ctrlc::set_handler(move || {
        hdrshot_core::remove_unfinished_files();
        if say_stopped {
            eprintln!("\nStopped");
        }
        std::process::exit(130);
    });
    let threads = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(MAX_PARALLEL_FILES);
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build()
        .expect("thread pool");
    let results: Vec<Option<Outputs>> = pool.install(|| {
        files
            .par_iter()
            .zip(&conflicts)
            .with_max_len(1)
            .map(|(input, conflict)| {
                let result = match conflict {
                    Some((output, earlier)) => Err(format!(
                        "not converted, because {} also makes {}",
                        files[*earlier].display(),
                        output.display()
                    )),
                    None => hdrshot_core::convert_file(input, shots.options_for(input, &options))
                        .map_err(|e| e.to_string()),
                };
                let outputs = result.as_ref().ok().cloned();
                report.file(input, result);
                outputs
            })
            .collect()
    });
    let failed = report.finish();
    let mut copy_failed = false;
    if (args.copy || args.copy_small || args.copy_file) && !files.is_empty() {
        let last = files
            .iter()
            .zip(&results)
            .rev()
            .find_map(|(input, outputs)| {
                let options = shots.options_for(input, &options);
                Some((
                    input,
                    options,
                    clipboard::pick(input, outputs.as_ref()?, options)?,
                ))
            });
        let message = match last {
            Some((_, _, (saved, _))) if args.copy_file => clipboard::copy_saved(&saved),
            Some((input, options, (png, hdr))) => {
                clipboard::copy(input, &png, hdr, options, args.copy_small)
            }
            None => Err("nothing to copy".into()),
        };
        match message {
            Ok(message) if !args.quiet && !args.json => eprintln!("{message}"),
            Ok(_) => {}
            Err(e) => {
                let flag = if args.copy_file {
                    "--copy-file"
                } else {
                    "--copy"
                };
                eprintln!("{flag}: {e}");
                copy_failed = true;
            }
        }
    }
    if args.reveal
        && let Some(output) = results.iter().rev().flatten().find_map(last_output)
    {
        show_in_folder(&output);
    }
    // After the copy, which may still read the last input.
    let mut trash_failed = false;
    if args.trash_originals {
        for (input, outputs) in files.iter().zip(&results) {
            if outputs.as_ref().is_some_and(Outputs::complete)
                && !shots.contains(input)
                && let Err(e) = trash::delete(input)
            {
                eprintln!(
                    "{}: could not move to the Recycle Bin: {e}",
                    input.display()
                );
                trash_failed = true;
            }
        }
    }
    let run = Run {
        args: &args,
        options: &options,
        shots: &shots,
        captures: Default::default(),
    };
    let mut capture_failed = false;
    if args.capture {
        let taken = match args.area {
            CaptureArea::Region => capture::region::take(&shots.capture(capture::Area::Region))
                .unwrap_or_else(|| Err("cancelled".to_owned())),
            area => capture::take(capture::Target::Foreground, &shots.capture(area.shot())),
        };
        match taken {
            Ok(shot) => {
                run.saved(&shot);
                run.captures
                    .borrow_mut()
                    .taken(capture::comparable(&shot.path), Instant::now());
                capture_failed = !run.handle(&shot.path);
            }
            Err(e) => {
                eprintln!("--capture: {e}");
                capture_failed = true;
            }
        }
    }
    if args.watch.is_some() || args.shortcuts {
        return run.keep_running();
    }
    if failed > 0 || missing || copy_failed || trash_failed || capture_failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// The conversion options the arguments ask for.
fn convert_options(args: &Args) -> ConvertOptions {
    let mode = match (args.both, args.hdr, args.sdr) {
        (true, ..) | (false, true, true) => OutputMode::Both,
        (false, false, true) => OutputMode::Sdr,
        (false, ..) => OutputMode::Hdr,
    };
    ConvertOptions {
        mode,
        input: InputOptions {
            white_nits: args.input_white,
        },
        output_dir: args.output.clone(),
        naming: Naming {
            pattern: args.name.clone(),
            subfolders: args.subfolders,
        },
        hdr: HdrOptions {
            format: args.format.into(),
            avif: AvifOptions {
                quality: args.avif_quality,
                speed: args.avif_speed,
                full_color: !args.avif_420,
            },
            peak_nits: args.hdr_peak,
            for_discord: args.for_discord,
            full_precision: args.png_16bit,
        },
        sdr: SdrOptions {
            white_nits: args.sdr_white,
            peak_nits: args.sdr_peak,
        },
        sdr_format: sdr_format(args.sdr_format, args.jpeg_quality),
        max_height: args.max_height,
        existing: if args.overwrite {
            Existing::Replace
        } else if args.keep_both {
            Existing::KeepBoth
        } else {
            Existing::Skip
        },
        keep_date: !args.no_keep_date,
        originals_folder: false,
    }
}

impl From<Format> for HdrFormat {
    fn from(format: Format) -> Self {
        match format {
            Format::Png => Self::Png,
            Format::Avif => Self::Avif,
            Format::UltraHdr => Self::UltraHdr,
            Format::Jxl => Self::Jxl,
        }
    }
}

fn sdr_format(format: SdrFileFormat, quality: u8) -> SdrFormat {
    match format {
        SdrFileFormat::Png => SdrFormat::Png,
        SdrFileFormat::Jpeg => SdrFormat::Jpeg { quality },
    }
}

/// The image `outputs` show best: the HDR one if made.
fn last_output(outputs: &Outputs) -> Option<PathBuf> {
    outputs.hdr.clone().or_else(|| outputs.sdr.clone())
}

/// What to say when a screenshot was taken while Windows had HDR off.
const HDR_OFF: &str = "HDR is off on this screen, so the screenshot is SDR. Turn on HDR in \
                       Windows display settings for an HDR screenshot.";

/// --info: says what each of `files` is. Fails if any can't be read.
fn print_info(files: &[PathBuf], args: &Args, missing: bool) -> ExitCode {
    let mut failed = missing;
    for file in files {
        match hdrshot_core::inspect::inspect(file) {
            Ok(info) if args.json => {
                let warnings: Vec<String> = info.warnings.iter().map(|w| json(w)).collect();
                let number =
                    |n: Option<f32>| n.map_or("null".to_owned(), |n| n.round().to_string());
                println!(
                    "{{\"input\":{},\"format\":{},\"width\":{},\"height\":{},\"hdr\":{},\"encoding\":{},\"peak_nits\":{},\"stated_peak_nits\":{},\"warnings\":[{}]}}",
                    json(&file.display().to_string()),
                    json(info.format),
                    info.width,
                    info.height,
                    info.hdr,
                    json(&info.encoding),
                    number(info.peak_nits),
                    number(info.stated_peak_nits),
                    warnings.join(",")
                );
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
                report_error(args, file, &e.to_string());
                failed = true;
            }
        }
    }
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// The output `options` make, e.g. "HDR PNG + SDR JPEG".
fn output_summary(options: &ConvertOptions) -> String {
    let hdr = options.mode.hdr().then(|| options.hdr.format.label());
    let sdr = options.mode.sdr().then(|| match options.sdr_format {
        SdrFormat::Png => "SDR PNG".to_owned(),
        SdrFormat::Jpeg { .. } => "SDR JPEG".to_owned(),
    });
    [hdr, sdr]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" + ")
}

/// What --dry-run says about `input`: each file it would get, with its
/// type and whether it exists already, and what happens to the original.
fn dry_run_lines(
    input: &Path,
    options: &ConvertOptions,
    conflict: bool,
    args: &Args,
    shots: &Shots,
) -> Vec<String> {
    let name = input.display();
    if conflict {
        return vec![format!(
            "{name}: not converted, as another input makes the same file"
        )];
    }
    // An SDR original gets only the SDR image, as converting does; that
    // takes reading it.
    let sdr_input = std::fs::read(input)
        .ok()
        .and_then(|bytes| hdrshot_core::input::decode(&bytes, &options.input).ok())
        .is_some_and(|image| !image.hdr);
    let sdr_only;
    let options = if sdr_input && options.mode.hdr() {
        sdr_only = ConvertOptions {
            mode: OutputMode::Sdr,
            ..options.clone()
        };
        &sdr_only
    } else {
        options
    };
    let outputs = hdrshot_core::output_paths(input, options);
    let mut lines = Vec::new();
    if sdr_input {
        lines.push(format!(
            "{name}: an SDR image, so only the SDR image is made"
        ));
    }
    for (path, hdr) in [(&outputs.hdr, true), (&outputs.sdr, false)] {
        let Some(path) = path else { continue };
        let kind = match (hdr, path.extension().and_then(|e| e.to_str())) {
            (true, _) => options.hdr.format.label(),
            (false, Some("jpg")) => "SDR JPEG".to_owned(),
            (false, _) => "SDR PNG".to_owned(),
        };
        let exists = if !path.exists() {
            ""
        } else if matches!(options.existing, Existing::Replace) {
            ", replacing the existing file"
        } else if matches!(options.existing, Existing::Skip) {
            ", skipped: it already exists"
        } else {
            ", saved with a number: the name is taken"
        };
        lines.push(format!("{name} -> {} ({kind}{exists})", path.display()));
    }
    let original = if args.trash_originals && !shots.contains(input) {
        "goes to the Recycle Bin"
    } else {
        "is kept"
    };
    lines.push(format!("{name}: the original {original}"));
    lines
}

/// Format options given on the command line that no output uses, such as
/// --jpeg-quality without an SDR JPEG, so they don't look like they did
/// something. `outputs` are the options files are converted with.
fn unused_options(matches: &clap::ArgMatches, outputs: &[&ConvertOptions]) -> Vec<String> {
    let given = |id: &str| matches.value_source(id) == Some(clap::parser::ValueSource::CommandLine);
    let hdr = |format: HdrFormat| {
        outputs
            .iter()
            .any(|o| o.mode.hdr() && o.hdr.format == format)
    };
    let lossless = outputs
        .iter()
        .any(|o| o.mode.hdr() && o.hdr.format.lossless());
    let sdr_jpeg = outputs
        .iter()
        .any(|o| o.mode.sdr() && matches!(o.sdr_format, SdrFormat::Jpeg { .. }));
    let made = || {
        outputs
            .iter()
            .map(|o| output_summary(o))
            .collect::<Vec<_>>()
            .join(", screenshots: ")
    };
    let mut warnings = Vec::new();
    let mut check = |id: &str, flag: &str, used: bool, needs: &str| {
        if given(id) && !used {
            warnings.push(format!(
                "{flag} has no effect: it applies to {needs}, and the output is {}",
                made()
            ));
        }
    };
    let avif = hdr(HdrFormat::Avif);
    check("avif_quality", "--avif-quality", avif, "HDR AVIF");
    check("avif_speed", "--avif-speed", avif, "HDR AVIF");
    check("avif_420", "--avif-420", avif, "HDR AVIF");
    check(
        "jpeg_quality",
        "--jpeg-quality",
        sdr_jpeg,
        "SDR JPEG (--sdr-format jpeg with --sdr or --both)",
    );
    check(
        "for_discord",
        "--for-discord",
        hdr(HdrFormat::Png),
        "HDR PNG",
    );
    check("png_16bit", "--png-16bit", lossless, "HDR PNG and JPEG XL");
    warnings
}

/// Where screenshots go and what they are converted to.
struct Shots {
    /// The screenshot folder; `None` off Windows.
    dir: Option<PathBuf>,
    game_folders: bool,
    month_folders: bool,
    keep_originals: bool,
    delay: std::time::Duration,
    /// The options for converting screenshots: those for other images,
    /// with the screenshot output, if one is given.
    convert: ConvertOptions,
}

impl Shots {
    fn new(args: &Args, options: &ConvertOptions) -> Self {
        let mut convert = options.clone();
        // Screenshots in an originals folder write their images above it,
        // also those kept there by an earlier run.
        convert.originals_folder = true;
        if let Some(output) = args.screenshot_output {
            convert.mode = match output {
                OutputKind::Both => OutputMode::Both,
                OutputKind::Hdr => OutputMode::Hdr,
                OutputKind::Sdr => OutputMode::Sdr,
            };
        }
        if let Some(format) = args.screenshot_format {
            convert.hdr.format = format.into();
        }
        if let Some(format) = args.screenshot_sdr_format {
            convert.sdr_format = sdr_format(format, args.jpeg_quality);
        }
        Self {
            dir: args.screenshot_dir.clone().or_else(capture::default_folder),
            game_folders: !args.no_game_folders,
            month_folders: args.month_folders,
            keep_originals: args.keep_originals,
            delay: std::time::Duration::from_secs_f64(args.delay),
            convert,
        }
    }

    /// Why the screenshot options can't work, if they can't.
    fn check(&self, args: &Args) -> Result<(), String> {
        if !(args.capture || args.shortcuts) {
            return Ok(());
        }
        let option = if args.capture {
            "--capture"
        } else {
            "--shortcuts"
        };
        if !capture::SUPPORTED {
            return Err(format!("{option}: {}", capture::NOT_SUPPORTED));
        }
        if self.dir.is_none() {
            return Err(format!(
                "{option}: no Pictures folder found; choose one with --screenshot-dir"
            ));
        }
        if args.shortcuts {
            if args.area == CaptureArea::Region {
                return Err(
                    "--area region: the screenshot shortcut takes a window, the screen \
                     or all screens; --region-shortcut takes a region"
                        .to_owned(),
                );
            }
            let (main, region) = (args.screenshot_shortcut, args.region_shortcut);
            if main == ShortcutKeys::Off
                && region == ShortcutKeys::Off
                && args.controller_shortcut.is_off()
            {
                return Err("--shortcuts: all shortcuts are off".to_owned());
            }
            if main == region && main != ShortcutKeys::Off {
                return Err(
                    "--region-shortcut: same as --screenshot-shortcut; choose another".to_owned(),
                );
            }
        }
        Ok(())
    }

    /// Whether `path` is a screenshot hdrshot took, which gets the
    /// screenshot output and is never moved to the Recycle Bin.
    fn contains(&self, path: &Path) -> bool {
        capture::is_screenshot_at(path, self.dir.as_deref())
    }

    /// The options to convert `input` with.
    fn options_for<'a>(&'a self, input: &Path, options: &'a ConvertOptions) -> &'a ConvertOptions {
        if self.contains(input) {
            &self.convert
        } else {
            options
        }
    }

    /// Where and how a screenshot of `area` is saved.
    fn capture(&self, area: capture::Area) -> capture::Options {
        capture::Options {
            folder: self.dir.clone().unwrap_or_default(),
            area,
            game_folders: self.game_folders,
            month_folders: self.month_folders,
            keep_originals: self.keep_originals,
            delay: self.delay,
        }
    }
}

/// What a run converts with, for images that come one at a time:
/// screenshots and new images in the watch folder.
struct Run<'a> {
    args: &'a Args,
    options: &'a ConvertOptions,
    shots: &'a Shots,
    /// Screenshots this run took, whose JPEG XR files go to the Recycle
    /// Bin once converted, and screenshots it converted.
    captures: std::cell::RefCell<Captures>,
}

/// Something that came while running: a new image in the watch folder or
/// a screenshot a shortcut took.
enum Event {
    File(PathBuf),
    Shot(capture::Taken),
}

impl Run<'_> {
    fn chatty(&self) -> bool {
        !self.args.quiet && !self.args.json
    }

    /// Says that `shot` was saved, and warns when it is SDR.
    fn saved(&self, shot: &capture::Shot) {
        if self.args.json {
            println!(
                "{{\"screenshot\":{},\"game\":{},\"hdr\":{}}}",
                json(&shot.path.display().to_string()),
                json(&shot.game),
                shot.hdr
            );
        } else if !self.args.quiet {
            println!("Saved screenshot {}", shot.path.display());
            if !shot.hdr {
                eprintln!("{HDR_OFF}");
            }
        }
    }

    /// Converts `input`, then copies, shows and moves it to the Recycle Bin
    /// as asked. Returns whether all went well.
    fn handle(&self, input: &Path) -> bool {
        let options = self.shots.options_for(input, self.options);
        let result = hdrshot_core::convert_file(input, options).map_err(|e| e.to_string());
        let outputs = result.as_ref().ok().cloned();
        Report::new(self.args, 1).file(input, result);
        let Some(outputs) = outputs else {
            (self.captures.borrow_mut()).failed(&capture::comparable(input));
            return false;
        };
        let mut ok = true;
        if (self.args.copy || self.args.copy_small || self.args.copy_file)
            && let Some((png, hdr)) = clipboard::pick(input, &outputs, options)
        {
            let copied = if self.args.copy_file {
                clipboard::copy_saved(&png)
            } else {
                clipboard::copy(input, &png, hdr, options, self.args.copy_small)
            };
            match copied {
                Ok(message) if self.chatty() => eprintln!("{message}"),
                Ok(_) => {}
                Err(e) => {
                    let flag = if self.args.copy_file {
                        "--copy-file"
                    } else {
                        "--copy"
                    };
                    eprintln!("{flag}: {e}");
                    ok = false;
                }
            }
        }
        if self.args.reveal
            && let Some(output) = last_output(&outputs)
        {
            show_in_folder(&output);
        }
        if !outputs.complete() {
            (self.captures.borrow_mut()).failed(&capture::comparable(input));
            return ok;
        }
        // The JPEG XR of a screenshot just taken goes once converted,
        // unless kept; other originals with --trash-originals, except
        // screenshots converted again.
        let taken =
            (self.captures.borrow_mut()).converted(capture::comparable(input), Instant::now());
        let goes = if taken {
            !self.shots.keep_originals
        } else {
            self.args.trash_originals && !self.shots.contains(input)
        };
        if goes {
            ok &= trash_original(input);
        }
        ok
    }

    /// `--watch` and `--shortcuts`: converts each new image saved in the
    /// watch folder and each screenshot taken, one at a time, until Ctrl+C.
    fn keep_running(&self) -> ExitCode {
        let (tx, rx) = std::sync::mpsc::channel();
        let _watching = match &self.args.watch {
            Some(dir) => {
                let tx = tx.clone();
                match hdrshot_core::watch::watch_folder(dir, move |path| {
                    let _ = tx.send(Event::File(path));
                }) {
                    Ok(watching) => Some(watching),
                    Err(e) => {
                        eprintln!("--watch: {}: {e}", dir.display());
                        return ExitCode::FAILURE;
                    }
                }
            }
            None => None,
        };
        let mut hotkeys = Vec::new();
        let mut _controller = None;
        if self.args.shortcuts {
            let area = self.args.area.shot();
            let buttons = self.args.controller_shortcut;
            if !buttons.is_off() {
                let tx = tx.clone();
                let options = self.shots.capture(area);
                let press = move || {
                    // It would capture the region overlay, dimmed.
                    if !capture::region::showing() {
                        let taken = capture::take(capture::Target::Foreground, &options);
                        let _ = tx.send(Event::Shot(taken));
                    }
                };
                match capture::controller::Listener::start(buttons, press) {
                    Ok(listener) => _controller = Some(listener),
                    Err(e) => {
                        eprintln!("--controller-shortcut: {e}");
                        return ExitCode::FAILURE;
                    }
                }
            }
            let keys = [
                (
                    "--screenshot-shortcut",
                    self.args.screenshot_shortcut,
                    capture::HotkeyKind::Screenshot,
                    self.shots.capture(area),
                ),
                (
                    "--region-shortcut",
                    self.args.region_shortcut,
                    capture::HotkeyKind::Region,
                    self.shots.capture(capture::Area::Region),
                ),
            ];
            for (option, keys, kind, options) in keys {
                if keys == ShortcutKeys::Off {
                    continue;
                }
                let tx = tx.clone();
                let press = move || {
                    let taken = match kind {
                        capture::HotkeyKind::Screenshot => {
                            // It would capture the region overlay, dimmed.
                            if capture::region::showing() {
                                return;
                            }
                            Some(capture::take(capture::Target::Foreground, &options))
                        }
                        // Nothing when the user cancelled.
                        capture::HotkeyKind::Region => capture::region::take(&options),
                    };
                    if let Some(taken) = taken {
                        let _ = tx.send(Event::Shot(taken));
                    }
                };
                match capture::Hotkey::register(keys.into(), kind, press) {
                    Ok(hotkey) => hotkeys.push(hotkey),
                    Err(e) => {
                        eprintln!("{option}: {e}");
                        return ExitCode::FAILURE;
                    }
                }
            }
        }
        drop(tx);
        if self.chatty() {
            if let Some(dir) = &self.args.watch {
                eprintln!("Watching {} for new images.", dir.display());
            }
            if self.args.shortcuts {
                let label = |keys: ShortcutKeys| capture::Shortcut::from(keys).label();
                let (main, region) = (self.args.screenshot_shortcut, self.args.region_shortcut);
                let mut presses = Vec::new();
                if main != ShortcutKeys::Off {
                    presses.push(format!("{} for a screenshot", label(main)));
                }
                if region != ShortcutKeys::Off {
                    presses.push(format!("{} for a region", label(region)));
                }
                let buttons = self.args.controller_shortcut;
                if !buttons.is_off() {
                    presses.push(format!("{buttons} on a controller for a screenshot"));
                }
                eprintln!("Press {}.", presses.join(", "));
            }
            eprintln!("Press Ctrl+C to stop.");
        }
        // Compared as full paths: `--watch .` holds screenshots too.
        let watched = self.args.watch.as_deref().map(capture::comparable);
        for event in rx {
            match event {
                Event::File(input) => {
                    self.handle(&input);
                }
                Event::Shot(Ok(shot)) => {
                    self.saved(&shot);
                    // The watch folder may have reported and converted it
                    // already: its original goes now.
                    let converted = (self.captures.borrow_mut())
                        .taken(capture::comparable(&shot.path), Instant::now());
                    if converted && !self.shots.keep_originals {
                        trash_original(&shot.path);
                    }
                    // The watch folder reports it too, as it includes
                    // subfolders, such as a game's.
                    if !watched
                        .as_deref()
                        .is_some_and(|dir| capture::comparable(&shot.path).starts_with(dir))
                    {
                        self.handle(&shot.path);
                    }
                }
                Event::Shot(Err(e)) => eprintln!("Screenshot not taken: {e}"),
            }
        }
        ExitCode::SUCCESS
    }
}

/// The options given, for `--diagnostics`: the values of path options and
/// the inputs by their name alone, so the report shows no folders, and any
/// file name, also one that isn't Unicode. Other values, such as a name
/// pattern, stay as given.
fn given_options(args: impl IntoIterator<Item = std::ffi::OsString>) -> String {
    let mut command = <Args as clap::CommandFactory>::command();
    // Fills in how many values each option takes.
    command.build();
    let path_parser = clap::builder::ValueParser::path_buf().type_id();
    let takes_value = |a: &clap::Arg| a.get_num_args().is_some_and(|n| n.takes_values());
    let is_path = |a: &clap::Arg| a.get_value_parser().type_id() == path_parser;
    let name_of = |value: &str| {
        let separators = ['/', '\\'];
        match value.trim_end_matches(separators).rsplit(separators).next() {
            Some(name) if value.contains(separators) => name.to_owned(),
            _ => value.to_owned(),
        }
    };
    let mut words = Vec::new();
    // Whether the word before was an option whose value follows, and if
    // that is a path.
    let mut value_next: Option<bool> = None;
    // After a bare `--`, all are inputs.
    let mut inputs_only = false;
    for arg in args {
        let arg = arg.to_string_lossy().into_owned();
        if inputs_only {
            words.push(name_of(&arg));
            continue;
        }
        if arg == "--" && value_next.is_none() {
            words.push(arg);
            inputs_only = true;
            continue;
        }
        if let Some(path) = value_next.take() {
            words.push(if path { name_of(&arg) } else { arg });
            continue;
        }
        if !arg.starts_with('-') || arg == "-" {
            // An input.
            words.push(name_of(&arg));
            continue;
        }
        if let Some(long) = arg.strip_prefix("--") {
            let (name, attached) = match long.split_once('=') {
                Some((name, value)) => (name, Some(value)),
                None => (long, None),
            };
            let option = command
                .get_arguments()
                .find(|a| a.get_long() == Some(name))
                .filter(|o| takes_value(o));
            match (option, attached) {
                (Some(option), None) => {
                    words.push(arg.clone());
                    value_next = Some(is_path(option));
                }
                // Not known to hold anything but a path: by its name.
                (option, Some(value)) => {
                    let path = option.is_none_or(is_path);
                    let value = if path {
                        name_of(value)
                    } else {
                        value.to_owned()
                    };
                    words.push(format!("--{name}={value}"));
                }
                (None, None) => words.push(arg.clone()),
            }
            continue;
        }
        // "-rq", "-oFOLDER", "-o=FOLDER", "-roFOLDER": short options, the
        // last maybe with its value attached.
        let mut word = String::from("-");
        for (at, c) in arg.char_indices().skip(1) {
            word.push(c);
            let rest = &arg[at + c.len_utf8()..];
            let option = command.get_arguments().find(|a| a.get_short() == Some(c));
            let path = match option {
                Some(option) if takes_value(option) => is_path(option),
                Some(_) => continue,
                // Not known: the rest may be anything.
                None => true,
            };
            if rest.is_empty() && option.is_some() {
                value_next = Some(path);
            }
            let (equals, value) = match rest.strip_prefix('=') {
                Some(value) => ("=", value),
                None => ("", rest),
            };
            word.push_str(equals);
            word.push_str(&if path {
                name_of(value)
            } else {
                value.to_owned()
            });
            break;
        }
        words.push(word);
    }
    words.join(" ")
}

/// Screenshots a run took and files it converted, as comparable paths. A
/// watch folder that holds screenshots may report one before the
/// screenshot's own event comes, or after: whichever comes second says it
/// goes.
#[derive(Default)]
struct Captures {
    /// Taken and not converted yet, and when: kept until it is converted
    /// or fails, or for [`Captures::WAIT`], as one deleted before the watch
    /// folder reports it never is.
    taken: std::collections::HashMap<PathBuf, Instant>,
    /// Files converted, not known to be taken by this run yet, and when.
    converted: std::collections::HashMap<PathBuf, Instant>,
}

impl Captures {
    /// How long a screenshot's own event may still come after the watch
    /// folder's: the events before it in line are converted first.
    /// Converted files are kept that long only, so a long `--watch` holds
    /// few, and a later screenshot of the same name isn't taken for one.
    const RACE: Duration = Duration::from_secs(5 * 60);

    /// How long a screenshot taken may wait for the watch folder to
    /// convert it, behind however many others.
    const WAIT: Duration = Duration::from_secs(60 * 60);

    /// This run took the screenshot at `path`; whether it was converted
    /// already, so its original goes now.
    fn taken(&mut self, path: PathBuf, now: Instant) -> bool {
        self.forget_before(now);
        self.converted.remove(&path).is_some() || {
            self.taken.insert(path, now);
            false
        }
    }

    /// The file at `path` was converted; whether this run took it as a
    /// screenshot, so its original goes now.
    fn converted(&mut self, path: PathBuf, now: Instant) -> bool {
        self.forget_before(now);
        self.taken.remove(&path).is_some() || {
            self.converted.insert(path, now);
            false
        }
    }

    /// The file at `path` wasn't converted: if this run took it, its
    /// original stays.
    fn failed(&mut self, path: &Path) {
        self.taken.remove(path);
    }

    fn forget_before(&mut self, now: Instant) {
        let within =
            |limit| move |_: &PathBuf, at: &mut Instant| now.saturating_duration_since(*at) < limit;
        self.converted.retain(within(Self::RACE));
        self.taken.retain(within(Self::WAIT));
    }
}

/// Moves `input` to the Recycle Bin, or says why it couldn't; whether it
/// went.
fn trash_original(input: &Path) -> bool {
    match trash::delete(input) {
        Ok(()) => true,
        Err(e) => {
            eprintln!(
                "{}: could not move to the Recycle Bin: {e}",
                input.display()
            );
            false
        }
    }
}

/// Shows `file` selected in its folder, in Explorer, Finder or the file
/// manager.
fn show_in_folder(file: &Path) {
    use std::process::Command;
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
        let _ = Command::new("xdg-open").arg(dir).spawn();
    }
}

fn report_error(args: &Args, input: &Path, error: &str) {
    if args.json {
        println!(
            "{{\"input\":{},\"error\":{}}}",
            json(&input.display().to_string()),
            json(error)
        );
    } else {
        eprintln!("{}: {error}", input.display());
    }
}

/// Prints results as files finish, a progress line on a terminal, and a
/// summary.
struct Report<'a> {
    args: &'a Args,
    total: usize,
    progress: bool,
    state: Mutex<(usize, usize)>,
}

impl<'a> Report<'a> {
    fn new(args: &'a Args, total: usize) -> Self {
        Self {
            args,
            total,
            progress: total > 1 && !args.quiet && !args.json && std::io::stderr().is_terminal(),
            state: Mutex::new((0, 0)),
        }
    }

    fn file(&self, input: &Path, result: Result<Outputs, String>) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let (done, failed) = &mut *state;
        *done += 1;
        self.clear_progress();
        match result {
            Ok(outputs) => self.print_outputs(input, &outputs),
            Err(e) => {
                *failed += 1;
                report_error(self.args, input, &e);
            }
        }
        if self.progress && *done < self.total {
            eprint!("{}", self.progress_line(*done));
            let _ = std::io::stderr().flush();
        }
    }

    fn progress_line(&self, done: usize) -> String {
        format!("[{done}/{}] converting...", self.total)
    }

    fn print_outputs(&self, input: &Path, outputs: &Outputs) {
        let written = [&outputs.hdr, &outputs.sdr].into_iter().flatten();
        if self.args.json {
            let list = |paths: &mut dyn Iterator<Item = &PathBuf>| {
                let items: Vec<String> = paths.map(|p| json(&p.display().to_string())).collect();
                format!("[{}]", items.join(","))
            };
            println!(
                "{{\"input\":{},\"written\":{},\"skipped\":{},\"sdr_input\":{},\"black\":{}}}",
                json(&input.display().to_string()),
                list(&mut written.into_iter()),
                list(&mut outputs.skipped.iter()),
                outputs.sdr_input,
                outputs.black
            );
        } else if !self.args.quiet {
            if outputs.sdr_input && !(self.args.sdr && !self.args.hdr) {
                println!(
                    "{}: an SDR image, so only the SDR image is made",
                    input.display()
                );
            }
            for path in written {
                println!("{} -> {}", input.display(), path.display());
            }
            if outputs.black {
                eprintln!(
                    "warning: {}: the image is only black, so the files made from it are too",
                    input.display()
                );
            }
            for path in &outputs.skipped {
                println!(
                    "{}: skipped {}, which already exists (--overwrite replaces it)",
                    input.display(),
                    path.display()
                );
            }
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
    fn finish(self) -> usize {
        let (_, failed) = self.state.into_inner().unwrap_or_else(|e| e.into_inner());
        if failed > 0 && !self.args.json {
            eprintln!("{failed} of {} files failed", self.total);
        } else if self.total > 1 && !self.args.quiet && !self.args.json {
            eprintln!("Converted {} files", self.total);
        }
        failed
    }
}

mod clipboard {
    use std::path::{Path, PathBuf};
    use std::process::ExitCode;

    use hdrshot_core::share::{self, DISCORD_LIMIT, megabytes};
    use hdrshot_core::{ConvertOptions, Outputs};

    /// The image of `input` to copy, preferring the HDR one, and whether it
    /// is HDR. A PNG skipped because it already existed counts too.
    pub fn pick(
        input: &Path,
        outputs: &Outputs,
        options: &ConvertOptions,
    ) -> Option<(PathBuf, bool)> {
        let planned = hdrshot_core::output_paths(input, options);
        let made = |written: &Option<PathBuf>, planned: Option<PathBuf>| {
            written
                .clone()
                .or(planned.filter(|p| outputs.skipped.contains(p)))
        };
        let hdr = (!outputs.sdr_input)
            .then(|| made(&outputs.hdr, planned.hdr))
            .flatten();
        match hdr {
            Some(hdr) => Some((hdr, true)),
            None => made(&outputs.sdr, planned.sdr).map(|sdr| (sdr, false)),
        }
    }

    /// Copies `png`, made from `input`, to the clipboard; with `small`, a
    /// version that fits Discord's limit. An AVIF, Ultra HDR or JPEG XL
    /// output is copied as an HDR PNG instead, since Discord shows AVIF too
    /// bright, Ultra HDR JPEGs in SDR only and JPEG XL not at all. Returns
    /// the message to print.
    pub fn copy(
        input: &Path,
        png: &Path,
        hdr: bool,
        options: &ConvertOptions,
        small: bool,
    ) -> Result<String, String> {
        let is_png = png
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("png"));
        // An HDR copy lacks the cICP chunk most viewers need, so it is
        // named as Discord's, never like the saved HDR file.
        let name = if hdr {
            share::discord_name(png)
        } else {
            png.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        };
        let (bytes, size) = if is_png {
            let bytes = std::fs::read(png).map_err(|e| format!("{}: {e}", png.display()))?;
            let size = if hdr {
                hdrshot_core::for_discord(&bytes).len()
            } else {
                bytes.len()
            };
            (bytes, size as u64)
        } else {
            let bytes = share::discord_png(input, options).map_err(|e| e.to_string())?;
            let size = bytes.len() as u64;
            (bytes, size)
        };
        let (bytes, message) = if size <= DISCORD_LIMIT {
            (bytes, format!("Copied {name} to the clipboard"))
        } else if small {
            let smaller = share::smaller_png(input, options, hdr, DISCORD_LIMIT)
                .map_err(|e| e.to_string())?
                .ok_or("even a 720p copy is larger than 10 MB")?;
            let message = format!(
                "Copied {name} at {}×{} ({}) to the clipboard",
                smaller.width,
                smaller.height,
                megabytes(smaller.png.len() as u64)
            );
            (smaller.png, message)
        } else {
            let message = format!(
                "Copied {name} to the clipboard; at {} it is over Discord's 10 MB limit \
                 (--copy-small copies a smaller version)",
                megabytes(size)
            );
            (bytes, message)
        };
        let file = share::clipboard_file(&name, &bytes, hdr).map_err(|e| e.to_string())?;
        set(&file)?;
        Ok(message)
    }

    /// Copies the saved file `path` itself to the clipboard, unchanged.
    /// Returns the message to print.
    pub fn copy_saved(path: &Path) -> Result<String, String> {
        if !path.exists() {
            return Err(format!("{} isn't there anymore", path.display()));
        }
        set(path)?;
        Ok(format!(
            "Copied {} to the clipboard",
            path.file_name().unwrap_or_default().to_string_lossy()
        ))
    }

    /// Windows and macOS keep the file on the clipboard after hdrshot exits.
    #[cfg(not(target_os = "linux"))]
    fn set(file: &Path) -> Result<(), String> {
        arboard::Clipboard::new()
            .and_then(|mut c| c.set().file_list(&[file]))
            .map_err(|e| e.to_string())
    }

    /// On Linux the clipboard only holds what a running program offers, so
    /// a background copy of hdrshot offers the file until something else
    /// is copied.
    #[cfg(target_os = "linux")]
    fn set(file: &Path) -> Result<(), String> {
        use std::process::{Command, Stdio};
        // Fails fast when there is no display to copy to.
        arboard::Clipboard::new().map_err(|e| e.to_string())?;
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        Command::new(exe)
            .arg(super::HOLD_CLIPBOARD)
            .arg(file)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(drop)
            .map_err(|e| e.to_string())
    }

    /// Offers `file` on the clipboard until something else is copied.
    pub fn hold(file: &Path) -> ExitCode {
        #[cfg(target_os = "linux")]
        {
            use arboard::SetExtLinux;
            let held =
                arboard::Clipboard::new().and_then(|mut c| c.set().wait().file_list(&[file]));
            if held.is_err() {
                return ExitCode::FAILURE;
            }
        }
        #[cfg(not(target_os = "linux"))]
        let _ = file;
        ExitCode::SUCCESS
    }
}

/// `s` as a JSON string literal.
fn json(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_screenshot_goes_whichever_event_comes_first() {
        let shot = PathBuf::from("shots/Game 2026-11-29 10-00-00.jxr");
        // The screenshot's event, then the watch folder's.
        let now = Instant::now();
        let mut captures = Captures::default();
        assert!(!captures.taken(shot.clone(), now));
        assert!(captures.converted(shot.clone(), now));
        // The watch folder's first.
        let mut captures = Captures::default();
        assert!(!captures.converted(shot.clone(), now));
        assert!(captures.taken(shot.clone(), now));
        // Each only once: converted again, it stays.
        assert!(!captures.converted(shot.clone(), now));
        // A screenshot this run didn't take stays.
        let mut captures = Captures::default();
        assert!(!captures.converted(shot, now));
    }

    #[test]
    fn a_long_watch_forgets_what_it_converted() {
        let start = Instant::now();
        let mut captures = Captures::default();
        for i in 0..1000 {
            let file = PathBuf::from(format!("watched/{i}.jxr"));
            assert!(!captures.converted(file, start));
        }
        let later = start + Captures::RACE;
        let shot = PathBuf::from("watched/0.jxr");
        // A screenshot saved later under a name converted long ago is new:
        // it waits for its own conversion.
        assert!(!captures.taken(shot.clone(), later));
        assert!(
            captures.converted.is_empty(),
            "{}",
            captures.converted.len()
        );
        assert!(captures.converted(shot, later));
        // Taken, its watch folder event behind many others in line: still
        // known once converted, however late.
        let slow = PathBuf::from("watched/slow.jxr");
        assert!(!captures.taken(slow.clone(), start));
        let much_later = later + Captures::RACE * 10;
        assert!(!captures.converted(PathBuf::from("watched/x.jxr"), much_later));
        assert!(captures.converted(slow, much_later));
        // Deleted before the watch folder reported it: forgotten in time.
        let deleted = PathBuf::from("watched/deleted.jxr");
        assert!(!captures.taken(deleted.clone(), much_later));
        let next_day = much_later + Captures::WAIT;
        assert!(!captures.converted(PathBuf::from("watched/y.jxr"), next_day));
        assert!(
            !captures.taken.contains_key(&deleted),
            "{:?}",
            captures.taken
        );
        // Not converted: its original stays when the watch folder converts
        // it later.
        let failed = PathBuf::from("watched/failed.jxr");
        assert!(!captures.taken(failed.clone(), later));
        captures.failed(&failed);
        assert!(!captures.converted(failed, later));
    }

    #[test]
    fn a_screenshot_goes_however_the_watch_folder_spells_it() {
        let dir = std::env::temp_dir().join(format!("hdrshot-spelling-{}", std::process::id()));
        let game = dir.join("Game");
        std::fs::create_dir_all(&game).unwrap();
        let shot = game.join("Game 2026-11-29 10-00-00.jxr");
        std::fs::write(&shot, b"").unwrap();
        // Reported through a `..`, and on Windows in other case.
        let reported = dir
            .join("Game")
            .join("..")
            .join("Game")
            .join("Game 2026-11-29 10-00-00.jxr");
        #[cfg(windows)]
        let reported = PathBuf::from(reported.to_string_lossy().to_uppercase());
        assert!(capture::is_screenshot_at(&reported, Some(&dir)));
        let now = Instant::now();
        let mut captures = Captures::default();
        assert!(!captures.taken(capture::comparable(&shot), now));
        assert!(captures.converted(capture::comparable(&reported), now));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn diagnostics_shorten_only_paths() {
        let given = |args: &[&str]| given_options(args.iter().map(std::ffi::OsString::from));
        assert_eq!(
            given(&[
                "--name",
                "{game}/{name}",
                "-oC:\\out\\x",
                "C:\\in\\a.jxr",
                "--watch=/home/me/shots/",
                "--screenshot-dir",
                "D:\\Pictures",
                "--name={game}/{name}_{type}",
                "--both",
            ]),
            "--name {game}/{name} -ox a.jxr --watch=shots --screenshot-dir Pictures \
             --name={game}/{name}_{type} --both"
        );
        // Short options together, the last with its value.
        assert_eq!(
            given(&[
                "-roC:\\Users\\me\\out",
                "-rq",
                "-o=C:\\x\\y",
                "-ro",
                "D:\\z\\w",
            ]),
            "-roout -rq -o=y -ro w"
        );
        // Not known: anything that may be a path goes by its name.
        assert_eq!(
            given(&[
                "--bogus=C:\\Users\\me\\a",
                "-zC:\\Users\\me\\b",
                "--bogus",
                "/home/me/c",
            ]),
            "--bogus=a -zb --bogus c"
        );
        // After `--`, inputs alone, whatever they start with.
        assert_eq!(
            given(&[
                "-q",
                "--",
                "-oC:\\x\\y.jxr",
                "--watch=/a/b.jxr",
                "C:\\in\\c.jxr",
            ]),
            "-q -- y.jxr b.jxr c.jxr"
        );
    }

    #[test]
    fn arguments_are_consistent() {
        Args::command().debug_assert();
    }

    #[test]
    fn generates_completions_and_man_page() {
        for (what, expect) in [
            (Generate::Bash, "--copy-small"),
            (Generate::Powershell, "--copy-small"),
            (Generate::Man, ".TH hdrshot"),
        ] {
            let mut out = Vec::new();
            generate(what, &mut out).unwrap();
            let text = String::from_utf8(out).unwrap();
            assert!(text.contains(expect), "{what:?}");
            assert!(!text.contains("hold-clipboard"), "{what:?}");
        }
    }

    /// Every option is in the table of app and command-line features, so a
    /// new one comes with its app counterpart, or a reason for none.
    #[test]
    fn every_option_is_in_the_parity_table() {
        let table = include_str!("../../../docs/feature-parity.md");
        let mut missing = Vec::new();
        for arg in Args::command().get_arguments() {
            if let Some(long) = arg.get_long()
                && !table.contains(&format!("`--{long}`"))
            {
                missing.push(format!("--{long}"));
            }
        }
        assert!(table.contains(&format!("`{GENERATE}`")), "{GENERATE}");
        assert!(
            missing.is_empty(),
            "add {missing:?} to docs/feature-parity.md, with the desktop app's \
             counterpart (the rule is in CONTRIBUTING.md)"
        );
    }

    #[test]
    fn nits_must_be_positive() {
        assert_eq!(nits("203"), Ok(203.0));
        for bad in ["0", "-5", "nan", "inf", "bright"] {
            assert!(nits(bad).is_err(), "{bad}");
        }
        assert!(Args::try_parse_from(["hdrshot", "--sdr-white", "0", "a.jxr"]).is_err());
    }

    #[test]
    fn json_escapes() {
        assert_eq!(json(r"C:\shots\a.jxr"), r#""C:\\shots\\a.jxr""#);
        assert_eq!(json("say \"hi\"\n"), r#""say \"hi\"\n""#);
        assert_eq!(json("\u{1}"), r#""\u0001""#);
    }
}
