mod clipboard;
mod report;
mod run;

use std::collections::HashSet;
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{CommandFactory, FromArgMatches, Parser};
use hdrshot_core::{
    AvifOptions, ConvertOptions, Crop, Existing, HdrFormat, InputOptions, Naming, Output, Outputs,
    PngOptions, Precision, SdrFormat, SdrOptions,
};
use hdrshot_platform::capture;
use rayon::prelude::*;

use crate::report::Report;
use crate::run::{Run, Shots};

/// Convert HDR images (JPEG XR, OpenEXR, Radiance HDR, HDR PNG, JPEG XL, HDR
/// AVIF, and phone HDR photos: gain map JPEG, HEIC and AVIF) to HDR PNG,
/// AVIF, Ultra HDR JPEG or JPEG XL and tone-mapped SDR PNG or JPEG files.
#[derive(Parser, Debug)]
#[command(version, about)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a command-line switch"
)]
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

    /// Show the inputs in a window instead of converting them, in true HDR
    /// on an HDR display (Windows and macOS). Folders show every image in
    /// them, converted ones too. Left and Right step through the images,
    /// the wheel zooms, 0 fits, 1 shows 100%, F or a double-click switches
    /// full screen, T fits highlights brighter than
    /// the display to it, I keeps the info line, Esc closes. With HDR off
    /// the images are tone-mapped as --sdr-white and --sdr-peak say.
    #[arg(long, conflicts_with_all = [
        "info", "dry_run", "watch", "capture", "shortcuts", "recursive",
    ])]
    view: bool,

    /// With --view or --crop view, open full screen rather than in a
    /// window.
    #[arg(long)]
    full_screen: bool,

    /// Show what would be saved for each input, with each file's type and
    /// whether it already exists, and what happens to the original, without
    /// writing anything. Screenshots, --watch and --copy are skipped.
    #[arg(long)]
    dry_run: bool,

    /// File format of the HDR output: png (16-bit, lossless), avif (10-bit,
    /// about a twentieth of the size), ultrahdr (a JPEG that is SDR in
    /// every viewer and HDR in those that read gain maps) or jxl (JPEG XL,
    /// lossless, 16-bit, which BandiView needs to show it in HDR, and larger
    /// than the PNG; with --jxl-10bit smaller than the PNG for game
    /// screenshots and photos).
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

    /// Write HDR PNGs that Discord's Electron client shows correctly, by
    /// leaving out their cICP and mDCV chunks. The new Phoenix client (Rust)
    /// doesn't need this anymore. Windows Photos and most HDR viewers need
    /// cICP and show such PNGs in SDR.
    #[arg(long)]
    for_discord: bool,

    /// Keep all 16 bits of brightness steps in HDR PNG files instead of 10,
    /// the precision HDR screens show. The files get about twice as large.
    #[arg(long)]
    png_16bit: bool,

    /// Keep 10 bits of brightness steps in HDR JPEG XL files instead of 16,
    /// for files about half the size. BandiView shows such files washed
    /// out, in SDR.
    #[arg(long)]
    jxl_10bit: bool,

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
    /// default, hdrshot's screenshots use the SDR content brightness the
    /// screen had, and phone photos keep their own SDR white.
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
    #[arg(long, value_name = "PIXELS", conflicts_with = "crop")]
    max_height: Option<u32>,

    /// Keep only this part of each image: X,Y,WIDTH,HEIGHT in pixels from
    /// the top left corner, e.g. 100,50,1920,1080 (--info gives an image's
    /// size). An area reaching past an edge stops at it. The result stays
    /// HDR, as bright as the original, and is saved with _crop in its name,
    /// e.g. shot_crop_hdr.png, so the full image is never replaced; an
    /// earlier crop is kept and the new one numbered, unless --overwrite.
    /// SDR PNG and JPEG files can be cropped too: their crop is an SDR
    /// image with the same pixels, e.g. photo_crop_sdr.png. `--crop view`
    /// opens each image in the HDR viewer (Windows and macOS) instead, in
    /// true HDR on an HDR display, with a frame to drag: Enter or Save
    /// saves the part in it, Esc skips the image.
    #[arg(long, value_name = "X,Y,W,H|view", conflicts_with_all = [
        "watch", "capture", "shortcuts", "trash_originals", "view", "info",
    ])]
    crop: Option<CropArg>,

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
    /// which Discord's Electron client turns yellow. AVIF, Ultra HDR and
    /// JPEG XL results are copied as such a PNG, since Discord can't show
    /// them in HDR.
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
    /// on), all (every screen in one picture) or region (all screens freeze,
    /// unless --live-region: drag a box, or click a window; Escape cancels).
    #[arg(long, value_enum, default_value_t = CaptureArea::Window, help_heading = SCREENSHOTS)]
    area: CaptureArea,

    /// Wait this many seconds, also fractions such as 0.25, before
    /// --capture, e.g. to switch to the game, and with --shortcuts after
    /// each press, e.g. to open a menu first.
    #[arg(long, value_name = "SECONDS", default_value_t = 0.0, value_parser = seconds,
          help_heading = SCREENSHOTS)]
    delay: f64,

    /// Pick regions on the screen as it goes on, only dimmed, instead of on
    /// a frozen picture. The screenshot is taken right after the region is
    /// picked.
    #[arg(long, help_heading = SCREENSHOTS)]
    live_region: bool,

    /// With --capture --area region, only copy the region to the clipboard,
    /// as a PNG: nothing is saved in the screenshot folder. HDR regions are
    /// copied for Discord, as with --copy; --copy-small and --copy-file
    /// apply too, the latter keeping the HDR tag other apps need.
    #[arg(long, requires = "capture", help_heading = SCREENSHOTS)]
    clipboard_only: bool,

    /// Keep running and take an HDR screenshot whenever a shortcut is
    /// pressed, also in games, until Ctrl+C (Windows). Each is converted as
    /// it is saved.
    #[arg(long, help_heading = SCREENSHOTS)]
    shortcuts: bool,

    /// The shortcut that takes a screenshot with --shortcuts: one key with
    /// any of ctrl, alt, shift and win, joined with - or +, such as
    /// ctrl-shift-f9, or off. Keys are letters, digits, f1 to f24, prtscn,
    /// pause, insert, home, num0 to num9 and the like.
    #[arg(long, value_name = "KEYS", default_value = "ctrl-shift-prtscn", value_parser = shortcut,
          help_heading = SCREENSHOTS)]
    screenshot_shortcut: capture::Shortcut,

    /// The shortcut that takes a region screenshot with --shortcuts.
    #[arg(long, value_name = "KEYS", default_value = "ctrl-alt-prtscn", value_parser = shortcut,
          help_heading = SCREENSHOTS)]
    region_shortcut: capture::Shortcut,

    /// The shortcut that copies a region to the clipboard with --shortcuts,
    /// without saving it (see --clipboard-only). Off unless given.
    #[arg(long, value_name = "KEYS", default_value = "off", value_parser = shortcut,
          help_heading = SCREENSHOTS)]
    region_copy_shortcut: capture::Shortcut,

    /// The buttons on a game controller that take a screenshot with
    /// --shortcuts: two or three of A, B, X, Y, LB, RB, LT, RT, View, Menu,
    /// LS, RS, Up, Down, Left, Right joined with +, or off. PlayStation
    /// controllers go by the same names or their own (Cross, L1, Create,
    /// Options) and add PS, Touchpad and, on a DualSense Edge, FnLeft,
    /// FnRight, PaddleLeft and PaddleRight. The Xbox button is kept by
    /// Windows for Game Bar.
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

    /// Play this WAV file, up to 10 MB, when a screenshot is taken instead
    /// of the click.
    #[arg(long, value_name = "FILE", help_heading = SCREENSHOTS)]
    shutter_sound_file: Option<PathBuf>,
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
    const fn shot(self) -> capture::Area {
        match self {
            Self::Screen => capture::Area::Screen,
            Self::All => capture::Area::All,
            Self::Window | Self::Region => capture::Area::Window,
        }
    }
}

#[derive(clap::ValueEnum, Clone, Copy, Debug)]
enum OutputKind {
    Both,
    Hdr,
    Sdr,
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

/// A keyboard shortcut's value, such as `ctrl-shift-prtscn`.
fn shortcut(value: &str) -> Result<capture::Shortcut, String> {
    value.parse()
}

/// A controller shortcut's value, such as `view+rb`.
fn buttons(value: &str) -> Result<capture::controller::Buttons, String> {
    value.parse()
}

/// A delay's value: a number of seconds from 0 to an hour.
fn seconds(value: &str) -> Result<f64, String> {
    match value.parse::<f64>() {
        Ok(s) if s.is_finite() && (0.0..=3600.0).contains(&s) => Ok(s),
        _ => Err("expected a number of seconds from 0 to 3600".into()),
    }
}

/// Writes the completion script or man page `what` asks for to `out`.
fn generate(what: Generate, out: &mut dyn Write) -> std::io::Result<()> {
    use clap_complete::Shell;
    let mut command = Args::command();
    let shell = match what {
        Generate::Bash => Shell::Bash,
        Generate::Zsh => Shell::Zsh,
        Generate::Fish => Shell::Fish,
        Generate::Powershell => Shell::PowerShell,
        Generate::Elvish => Shell::Elvish,
        Generate::Man => return clap_mangen::Man::new(command).render(out),
    };
    clap_complete::generate(shell, &mut command, "hdrshot", out);
    Ok(())
}

/// How many files to convert at once: each 4K capture needs a few hundred
/// MB while it's converted.
const MAX_PARALLEL_FILES: usize = 8;

impl Args {
    /// Whether to print more than errors and results.
    const fn chatty(&self) -> bool {
        !self.quiet && !self.json
    }

    const fn kind(&self) -> OutputKind {
        match (self.both, self.hdr, self.sdr) {
            (true, ..) | (false, true, true) => OutputKind::Both,
            (false, false, true) => OutputKind::Sdr,
            (false, ..) => OutputKind::Hdr,
        }
    }

    const fn hdr_format(&self, format: Format) -> HdrFormat {
        match format {
            Format::Png => HdrFormat::Png(PngOptions {
                precision: if self.png_16bit {
                    Precision::Full
                } else {
                    Precision::TenBit
                },
                for_discord: self.for_discord,
            }),
            Format::Avif => HdrFormat::Avif(AvifOptions {
                quality: self.avif_quality,
                speed: self.avif_speed,
                full_color: !self.avif_420,
            }),
            Format::UltraHdr => HdrFormat::UltraHdr,
            Format::Jxl => HdrFormat::Jxl(if self.jxl_10bit {
                Precision::TenBit
            } else {
                Precision::Full
            }),
        }
    }

    const fn sdr_format(&self, format: SdrFileFormat) -> SdrFormat {
        match format {
            SdrFileFormat::Png => SdrFormat::Png,
            SdrFileFormat::Jpeg => SdrFormat::Jpeg {
                quality: self.jpeg_quality,
            },
        }
    }

    const fn output(&self, kind: OutputKind, hdr: Format, sdr: SdrFileFormat) -> Output {
        let (hdr, sdr) = (self.hdr_format(hdr), self.sdr_format(sdr));
        match kind {
            OutputKind::Hdr => Output::Hdr(hdr),
            OutputKind::Sdr => Output::Sdr(sdr),
            OutputKind::Both => Output::Both(hdr, sdr),
        }
    }

    /// The conversion options for images other than screenshots.
    fn convert_options(&self) -> ConvertOptions {
        ConvertOptions {
            output: self.output(self.kind(), self.format, self.sdr_format),
            input: InputOptions {
                white_nits: self.input_white,
            },
            output_dir: self.output.clone(),
            naming: Naming {
                pattern: self.name.clone(),
                subfolders: self.subfolders,
            },
            hdr_peak_nits: self.hdr_peak,
            sdr: SdrOptions {
                white_nits: self.sdr_white,
                peak_nits: self.sdr_peak,
            },
            max_height: self.max_height,
            crop: match self.crop {
                Some(CropArg::Area(area)) => Some(area),
                // Picked for each image in the viewer.
                Some(CropArg::View) | None => None,
            },
            existing: match (self.overwrite, self.keep_both || self.crop.is_some()) {
                (true, _) => Existing::Replace,
                // A crop's name doesn't say which part it holds, so a new
                // one never stands in for an earlier one.
                (false, true) => Existing::KeepBoth,
                (false, false) => Existing::Skip,
            },
            keep_date: !self.no_keep_date,
            originals_folder: false,
        }
    }

    /// Whether any copy to the clipboard is asked for.
    const fn copies(&self) -> bool {
        self.copy || self.copy_small || self.copy_file
    }
}

/// What `--crop` takes: an area, or `view` to pick it in the viewer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CropArg {
    Area(Crop),
    View,
}

impl std::str::FromStr for CropArg {
    type Err = hdrshot_core::crop::CropError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if s.trim().eq_ignore_ascii_case("view") {
            Ok(Self::View)
        } else {
            s.parse().map(Self::Area)
        }
    }
}

/// Runs `--hold-clipboard` and `--generate`, which take the place of all
/// other arguments.
fn internal_command(raw: &[std::ffi::OsString]) -> Option<ExitCode> {
    let [_, command, value] = raw else {
        return None;
    };
    if command == HOLD_CLIPBOARD {
        return Some(clipboard::hold(std::path::Path::new(value)));
    }
    if command != GENERATE {
        return None;
    }
    use clap::ValueEnum;
    let Some(what) = value
        .to_str()
        .and_then(|v| Generate::from_str(v, true).ok())
    else {
        eprintln!("{GENERATE}: unknown value {}", value.display());
        return Some(ExitCode::from(2));
    };
    Some(match generate(what, &mut std::io::stdout()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    })
}

fn exit_code(failed: bool) -> ExitCode {
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn main() -> ExitCode {
    // Windows shells pass wildcards through unexpanded; `wild` expands them.
    let raw: Vec<std::ffi::OsString> = wild::args_os().collect();
    if let Some(code) = internal_command(&raw) {
        return code;
    }
    let matches = Args::command().get_matches_from(raw);
    let args = Args::from_arg_matches(&matches).unwrap_or_else(|e| e.exit());
    let options = args.convert_options();
    if args.diagnostics {
        let settings = [
            ("Output", options.output.label()),
            ("Options given", report::given_options(&matches)),
        ];
        println!(
            "{}",
            hdrshot_platform::diagnostics::report("Command line", &settings)
        );
        return ExitCode::SUCCESS;
    }
    let shots = Shots::new(&args, &options);
    if let Err(e) = check(&args, &options, &shots) {
        eprintln!("{e}");
        return ExitCode::from(2);
    }
    if let Err(e) = capture::sound::set_file(args.shutter_sound_file.as_deref()) {
        eprintln!("--shutter-sound-file: {e}");
        return ExitCode::from(2);
    }
    capture::sound::set_shutter(args.shutter_sound || args.shutter_sound_file.is_some());
    if args.view {
        return view(&args, &options);
    }
    let (files, missing) = inputs(&args);
    if args.chatty() {
        let used = used_outputs(&args, &files, &options, &shots);
        for warning in report::unused_options(&matches, &used) {
            eprintln!("warning: {warning}");
        }
    }
    if args.info {
        return exit_code(report::info(&files, &args) || missing);
    }
    if args.dry_run {
        report::dry_run(&files, &options, &args, &shots);
        return exit_code(missing);
    }
    let run = Run::new(&args, &options, &shots);
    if args.crop == Some(CropArg::View) {
        return exit_code(crop_in_viewer(&run, &files) || missing);
    }
    let mut failed = missing;
    failed |= convert_given(&run, &files);
    if args.capture {
        failed |= !run.capture_now();
    }
    if args.watch.is_some() || args.shortcuts {
        return run.keep_running();
    }
    exit_code(failed)
}

/// `--view`: shows the inputs until the viewer closes.
fn view(args: &Args, options: &ConvertOptions) -> ExitCode {
    let mut missing = false;
    for input in args.inputs.iter().filter(|i| !i.exists()) {
        report::error(args, input, "file not found");
        missing = true;
    }
    let given: Vec<PathBuf> = args.inputs.iter().filter(|i| i.exists()).cloned().collect();
    let files = hdrshot_platform::view::files_to_show(&given);
    if files.is_empty() {
        eprintln!("No images to show");
        return ExitCode::from(1);
    }
    let view_options = hdrshot_platform::view::ViewOptions {
        input: options.input,
        sdr: options.sdr,
        full_screen: args.full_screen,
        crop: false,
    };
    match hdrshot_platform::view::show(files, 0, &view_options) {
        Ok(_) => exit_code(missing),
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(1)
        }
    }
}

/// Makes Ctrl+C stop at once, without leaving temporary files behind.
fn stop_on_ctrl_c(say_stopped: bool) {
    let _ = ctrlc::set_handler(move || {
        hdrshot_core::remove_unfinished_files();
        if say_stopped {
            eprintln!("\nStopped");
        }
        std::process::exit(130);
    });
}

/// `--crop view`: opens each file in the HDR viewer to pick the part to
/// keep, then saves that part. An image closed without saving is skipped.
/// Returns whether anything failed.
fn crop_in_viewer(run: &Run, files: &[PathBuf]) -> bool {
    // Crops are numbered rather than replacing each other, unless
    // --overwrite is given: then two inputs must not make the same file. A
    // crop's name doesn't depend on its area, so any area finds them.
    let any_area = Crop {
        x: 0,
        y: 0,
        width: 1,
        height: 1,
    };
    let with_area = |options: &ConvertOptions| ConvertOptions {
        crop: Some(any_area),
        ..options.clone()
    };
    let (given, shot) = (with_area(run.options), with_area(&run.shots.convert));
    let conflicts =
        if run.args.overwrite {
            hdrshot_core::output_conflicts_by(files, |f| {
                if run.shots.contains(f) { &shot } else { &given }
            })
        } else {
            vec![None; files.len()]
        };
    let report = Report::new(run.args, files.len()).without_progress();
    stop_on_ctrl_c(run.args.chatty());
    let mut full_screen = run.args.full_screen;
    for (input, conflict) in files.iter().zip(&conflicts) {
        if let Some((output, earlier)) = conflict {
            let why = format!(
                "not cropped, because {} also makes {}",
                files[*earlier].display(),
                output.display()
            );
            report.file(input, Err(why));
            continue;
        }
        let options = run.shots.options_for(input, run.options);
        let view_options = hdrshot_platform::view::ViewOptions {
            input: options.input,
            sdr: options.sdr,
            full_screen,
            crop: true,
        };
        match hdrshot_platform::view::show(vec![input.clone()], 0, &view_options) {
            Ok(viewed) => {
                // The next image opens the way this one was left.
                full_screen = viewed.full_screen;
                match viewed.cropped {
                    Some(cropped) => {
                        let options = ConvertOptions {
                            crop: Some(cropped.crop()),
                            ..options.clone()
                        };
                        let result =
                            hdrshot_core::convert_file(input, &options).map_err(|e| e.to_string());
                        report.file(input, result);
                    }
                    None => report.skipped(input, "closed without saving, so nothing was cropped"),
                }
            }
            Err(e) => report.file(input, Err(e)),
        }
    }
    report.finish() > 0
}

/// Why the options can't work together, if they can't.
fn check(args: &Args, options: &ConvertOptions, shots: &Shots) -> Result<(), String> {
    if args.full_screen && !args.view && args.crop != Some(CropArg::View) {
        return Err("--full-screen only works with --view or --crop view".to_owned());
    }
    if args.crop == Some(CropArg::View) {
        if !hdrshot_platform::view::AVAILABLE {
            return Err(format!(
                "--crop view: {}",
                hdrshot_platform::view::UNAVAILABLE
            ));
        }
        if args.dry_run || args.copies() || args.reveal {
            return Err(
                "--crop view saves each crop as it is picked, so it can't be used with \
                 --dry-run, --copy, --copy-small, --copy-file or --reveal"
                    .to_owned(),
            );
        }
    }
    options
        .naming
        .check(options.output)
        .map_err(|e| format!("--name: {e}"))?;
    (shots.convert.naming)
        .check(shots.convert.output)
        .map_err(|e| format!("--name: {e} (with --screenshot-output)"))?;
    shots.check(args)
}

/// The options files are converted with: screenshots, taken, watched or
/// given, get their own. `files` are the inputs found, so that a folder
/// of screenshots counts too.
fn used_outputs<'a>(
    args: &Args,
    files: &[PathBuf],
    options: &'a ConvertOptions,
    shots: &'a Shots,
) -> Vec<&'a ConvertOptions> {
    let watch = args.watch.is_some();
    let screenshots =
        args.capture || args.shortcuts || watch || files.iter().any(|file| shots.contains(file));
    let others = watch || files.iter().any(|file| !shots.contains(file));
    match (others, screenshots) {
        (true, true) => vec![options, &shots.convert],
        (false, true) => vec![&shots.convert],
        (_, false) => vec![options],
    }
}

/// The files to convert from the inputs given, each once, and whether any
/// input is missing.
fn inputs(args: &Args) -> (Vec<PathBuf>, bool) {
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
            report::error(args, input, "file not found");
            missing = true;
        }
    }
    // The same file given twice, e.g. by name and in its folder, is
    // converted once.
    let mut seen = HashSet::new();
    files.retain(|file| seen.insert(file.canonicalize().unwrap_or_else(|_| file.clone())));
    (files, missing)
}

/// Converts the files given, in parallel, then copies, shows and moves
/// them to the Recycle Bin as asked. Returns whether anything failed.
fn convert_given(run: &Run, files: &[PathBuf]) -> bool {
    let conflicts =
        hdrshot_core::output_conflicts_by(files, |f| run.shots.options_for(f, run.options));
    let report = Report::new(run.args, files.len());
    stop_on_ctrl_c(run.args.chatty());
    let threads = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(MAX_PARALLEL_FILES);
    let convert = || -> Vec<Option<Outputs>> {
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
                    None => {
                        hdrshot_core::convert_file(input, run.shots.options_for(input, run.options))
                            .map_err(|e| e.to_string())
                    }
                };
                let outputs = result.as_ref().ok().cloned();
                report.file(input, result);
                outputs
            })
            .collect()
    };
    let results = match rayon::ThreadPoolBuilder::new().num_threads(threads).build() {
        Ok(pool) => pool.install(convert),
        Err(_) => convert(),
    };
    let mut failed = report.finish() > 0;
    let converted: Vec<_> = files.iter().zip(&results).collect();
    if run.args.copies() && !files.is_empty() {
        failed |= !run.copy_last(&converted);
    }
    if run.args.reveal
        && let Some(output) = results.iter().rev().flatten().find_map(run::best_output)
    {
        run::show_in_folder(&output);
    }
    // After the copy, which may still read the last input.
    if run.args.trash_originals {
        for (input, outputs) in converted {
            if outputs.as_ref().is_some_and(Outputs::complete) && !run.shots.contains(input) {
                failed |= !run::trash_original(input);
            }
        }
    }
    failed
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn shortcuts_take_the_old_names_and_any_keys() {
        let args = Args::try_parse_from(["hdrshot", "--shortcuts"]).unwrap();
        assert_eq!(
            args.screenshot_shortcut,
            capture::Shortcut::CTRL_SHIFT_PRTSCN
        );
        assert_eq!(args.region_shortcut, capture::Shortcut::CTRL_ALT_PRTSCN);
        assert!(args.region_copy_shortcut.is_off());
        let parse = |keys: &str| {
            Args::try_parse_from(["hdrshot", "--shortcuts", "--region-copy-shortcut", keys])
                .map(|args| args.region_copy_shortcut.to_string())
        };
        assert_eq!(parse("shift-prtscn").unwrap(), "Shift+PrtScn");
        assert_eq!(parse("ctrl+alt+f9").unwrap(), "Ctrl+Alt+F9");
        assert!(parse("a").is_err());
        assert!(Args::try_parse_from(["hdrshot", "--clipboard-only", "a.jxr"]).is_err());
    }

    #[test]
    fn crop_takes_an_area_and_names_the_outputs() {
        let args = Args::try_parse_from(["hdrshot", "--crop", "10,20,300,200", "a.jxr"]).unwrap();
        let options = args.convert_options();
        let area = Crop {
            x: 10,
            y: 20,
            width: 300,
            height: 200,
        };
        assert_eq!(options.crop, Some(area));
        assert_eq!(args.crop, Some(CropArg::Area(area)));
        let outputs = hdrshot_core::output_paths(std::path::Path::new("a.jxr"), &options);
        assert_eq!(outputs.hdr, Some(PathBuf::from("a_crop_hdr.png")));
        let view = Args::try_parse_from(["hdrshot", "--crop", "view", "a.jxr"]).unwrap();
        assert_eq!(view.crop, Some(CropArg::View));
        let options = view.convert_options();
        // Picked in the viewer; a crop never replaces an earlier one.
        assert_eq!(options.crop, None);
        assert_eq!(options.existing, Existing::KeepBoth);
        for bad in ["10,20,300", "10,20,0,200", "x"] {
            assert!(
                Args::try_parse_from(["hdrshot", "--crop", bad, "a.jxr"]).is_err(),
                "{bad}"
            );
        }
        for other in ["--trash-originals", "--view", "--info", "--max-height=1080"] {
            let args = ["hdrshot", "--crop", "0,0,1,1", other, "a.jxr"];
            assert!(Args::try_parse_from(args).is_err(), "{other}");
        }
    }

    #[test]
    fn crop_view_and_full_screen_are_checked() {
        let checked = |given: &[&str]| {
            let args = Args::try_parse_from(given).unwrap();
            let options = args.convert_options();
            check(&args, &options, &Shots::new(&args, &options))
        };
        assert!(checked(&["hdrshot", "--full-screen", "a.jxr"]).is_err());
        assert!(checked(&["hdrshot", "--view", "--full-screen", "a.jxr"]).is_ok());
        let view = checked(&["hdrshot", "--crop", "view", "--full-screen", "a.jxr"]);
        assert_eq!(view.is_ok(), hdrshot_platform::view::AVAILABLE, "{view:?}");
        for other in ["--dry-run", "--copy", "--reveal"] {
            assert!(
                checked(&["hdrshot", "--crop", "view", other, "a.jxr"]).is_err(),
                "{other}"
            );
        }
    }

    #[test]
    fn nits_must_be_positive() {
        assert_eq!(nits("203"), Ok(203.0));
        for bad in ["0", "-5", "nan", "inf", "bright"] {
            assert!(nits(bad).is_err(), "{bad}");
        }
        assert!(Args::try_parse_from(["hdrshot", "--sdr-white", "0", "a.jxr"]).is_err());
    }
}
