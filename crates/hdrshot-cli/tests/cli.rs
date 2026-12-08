#![allow(clippy::unwrap_used, clippy::expect_used, reason = "tests fail loudly")]
//! The command-line tool as users run it: options, outputs, messages and
//! exit codes, on the small fixtures of hdrshot-core.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../hdrshot-core/tests/fixtures")
}

/// An empty folder of its own for each test.
fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join("hdrshot-cli")
        .join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// `dir` with the HDR screenshot fixture copied in as `name`.
fn with_shot(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::copy(fixtures().join("hdr64.jxr"), &path).unwrap();
    path
}

fn hdrshot(args: &[&std::ffi::OsStr]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_hdrshot"))
        .args(args)
        .output()
        .unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Names of the files in `dir`, sorted.
fn files(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

macro_rules! args {
    ($($a:expr),* $(,)?) => { &[$(std::ffi::OsStr::new($a)),*][..] };
}

#[test]
fn converts_to_hdr_and_sdr_png() {
    let dir = temp_dir("both");
    let shot = with_shot(&dir, "shot.jxr");
    let out = hdrshot(args!["--both", &shot]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(files(&dir), ["shot.jxr", "shot_hdr.png", "shot_sdr.png"]);
    let stdout = text(&out.stdout);
    assert!(
        stdout.contains("shot_hdr.png") && stdout.contains("shot_sdr.png"),
        "{stdout}"
    );
    // The outputs keep the screenshot's date.
    let modified = |p: &Path| std::fs::metadata(p).unwrap().modified().unwrap();
    assert_eq!(modified(&dir.join("shot_hdr.png")), modified(&shot));
}

#[test]
fn hdr_or_sdr_only_and_other_formats() {
    let dir = temp_dir("formats");
    let shot = with_shot(&dir, "shot.jxr");
    let out_dir = dir.join("out");
    let out_str = out_dir.to_str().unwrap();
    for (extra, made) in [
        (&[][..], "shot_hdr.png"),
        (&["--hdr"][..], "shot_hdr.png"),
        (&["--sdr"][..], "shot_sdr.png"),
        (&["--hdr", "--format", "avif"][..], "shot_hdr.avif"),
        (&["--hdr", "--format", "ultrahdr"][..], "shot_hdr.jpg"),
        (&["--sdr", "--sdr-format", "jpeg"][..], "shot_sdr.jpg"),
    ] {
        let _ = std::fs::remove_dir_all(&out_dir);
        let mut args: Vec<&std::ffi::OsStr> = vec!["-o".as_ref(), out_str.as_ref()];
        args.extend(extra.iter().map(|a| std::ffi::OsStr::new(*a)));
        args.push(shot.as_os_str());
        let out = hdrshot(&args);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{extra:?}: {}",
            text(&out.stderr)
        );
        assert_eq!(files(&out_dir), [made], "{extra:?}");
    }
}

#[test]
fn hdr_and_sdr_together_write_both() {
    let dir = temp_dir("hdr-and-sdr");
    let shot = with_shot(&dir, "shot.jxr");
    let out = hdrshot(args!["--hdr", "--sdr", &shot]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(files(&dir), ["shot.jxr", "shot_hdr.png", "shot_sdr.png"]);
}

#[test]
fn existing_files_are_skipped_unless_overwrite() {
    let dir = temp_dir("existing");
    let shot = with_shot(&dir, "shot.jxr");
    let hdr = dir.join("shot_hdr.png");
    std::fs::write(&hdr, b"keep me").unwrap();

    let out = hdrshot(args!["--both", &shot]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(
        text(&out.stdout).contains("skipped"),
        "{}",
        text(&out.stdout)
    );
    assert_eq!(std::fs::read(&hdr).unwrap(), b"keep me");
    assert!(dir.join("shot_sdr.png").exists());

    let out = hdrshot(args!["--overwrite", &shot]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(std::fs::read(&hdr).unwrap().starts_with(b"\x89PNG"));
}

#[test]
fn folders_are_searched_for_images() {
    let dir = temp_dir("folder");
    with_shot(&dir, "a.jxr");
    std::fs::create_dir(dir.join("sub")).unwrap();
    with_shot(&dir.join("sub"), "b.jxr");

    let out = hdrshot(args!["--sdr", &dir]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(dir.join("a_sdr.png").exists());
    assert!(!dir.join("sub/b_sdr.png").exists());

    // A second run finds the PNGs it wrote but leaves them alone, and
    // `-r` goes into subfolders.
    let out = hdrshot(args!["--sdr", "-r", &dir]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(dir.join("sub/b_sdr.png").exists());
    assert!(!dir.join("a_sdr_sdr.png").exists());
}

#[test]
fn json_lines_for_results_and_errors() {
    let dir = temp_dir("json");
    let shot = with_shot(&dir, "shot.jxr");
    let missing = dir.join("missing.jxr");
    let out = hdrshot(args!["--json", "--sdr", &shot, &missing]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out.stderr));
    let lines: Vec<serde_json::Value> = text(&out.stdout)
        .lines()
        .map(|l| serde_json::from_str(l).expect(l))
        .collect();
    assert_eq!(lines.len(), 2, "{lines:?}");
    let ok = lines.iter().find(|l| l.get("written").is_some()).unwrap();
    assert!(ok["input"].as_str().unwrap().ends_with("shot.jxr"));
    assert!(ok["written"][0].as_str().unwrap().ends_with("shot_sdr.png"));
    assert_eq!(ok["sdr_input"], false);
    let failed = lines.iter().find(|l| l.get("error").is_some()).unwrap();
    assert!(failed["input"].as_str().unwrap().ends_with("missing.jxr"));
}

#[test]
fn sdr_input_gets_only_sdr() {
    let dir = temp_dir("sdr-input");
    let shot = dir.join("sdr.jxr");
    std::fs::copy(fixtures().join("sdr32.jxr"), &shot).unwrap();
    let out = hdrshot(args!["--json", &shot]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let line: serde_json::Value = serde_json::from_str(text(&out.stdout).trim()).unwrap();
    assert_eq!(line["sdr_input"], true);
    assert_eq!(files(&dir), ["sdr.jxr", "sdr_sdr.png"]);
}

#[test]
fn exit_codes() {
    let dir = temp_dir("exit");
    let shot = with_shot(&dir, "shot.jxr");
    // Not found.
    let out = hdrshot(args![&dir.join("nope.jxr")]);
    assert_eq!(out.status.code(), Some(1));
    // Not an image.
    let junk = dir.join("junk.jxr");
    std::fs::write(&junk, b"not an image").unwrap();
    let out = hdrshot(args!["--sdr", &junk, &shot]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stderr).contains("1 of 2 files failed"),
        "{}",
        text(&out.stderr)
    );
    assert!(dir.join("shot_sdr.png").exists());
    assert!(!dir.join("junk_sdr.png").exists());
    // Invalid arguments.
    for bad in [
        args!["--name", "{type}", &shot],
        args!["--quiet", "--json", &shot],
        args!["--sdr-white", "0", &shot],
        args!["--avif-quality", "101", &shot],
        args!["--no-such-option", &shot],
        args![],
    ] {
        let out = hdrshot(bad);
        assert_eq!(out.status.code(), Some(2), "{bad:?}: {}", text(&out.stderr));
    }
}

#[test]
fn custom_names_and_subfolders() {
    let dir = temp_dir("names");
    let shot = with_shot(&dir, "shot.jxr");
    let out_dir = dir.join("out");
    let out = hdrshot(args![
        "--both",
        "--name",
        "{name}-{type}",
        "--subfolders",
        "-o",
        &out_dir,
        &shot
    ]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(out_dir.join("hdr/shot-hdr.png").exists());
    assert!(out_dir.join("sdr/shot-sdr.png").exists());
}

#[test]
fn watch_converts_new_images() {
    let dir = temp_dir("watch");
    with_shot(&dir, "old.jxr");
    let mut child = Command::new(env!("CARGO_BIN_EXE_hdrshot"))
        .args(["--sdr", "--watch"])
        .arg(&dir)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // It says when it is watching.
    let mut stderr = BufReader::new(child.stderr.take().unwrap());
    let mut line = String::new();
    stderr.read_line(&mut line).unwrap();
    assert!(line.starts_with("Watching"), "{line}");

    with_shot(&dir, "new.jxr");
    let made = dir.join("new_sdr.png");
    let start = Instant::now();
    while !made.exists() && start.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_millis(200));
    }
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(made.exists(), "the new screenshot wasn't converted");
    // Images that were there before are left alone.
    assert!(!dir.join("old_sdr.png").exists());
}

/// Waits up to a minute for `path` to be there.
fn wait_for(path: &Path) -> bool {
    let start = Instant::now();
    while !path.exists() && start.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_millis(200));
    }
    path.exists()
}

#[test]
fn watch_keeps_screenshots_it_did_not_take() {
    // A screenshot folder that is also watched: the JPEG XR files there
    // weren't taken by this run, so none of them is deleted.
    let dir = temp_dir("watch-shots");
    let mut child = Command::new(env!("CARGO_BIN_EXE_hdrshot"))
        .args(["--sdr", "--screenshot-dir"])
        .arg(&dir)
        .arg("--watch")
        .arg(&dir)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stderr = BufReader::new(child.stderr.take().unwrap());
    let mut line = String::new();
    stderr.read_line(&mut line).unwrap();
    assert!(line.starts_with("Watching"), "{line}");

    let shot = with_shot(&dir, "Game 2026-11-29 10-00-00.jxr");
    let made = wait_for(&dir.join("Game 2026-11-29 10-00-00_sdr.png"));
    // Time for it to delete the original, if it would.
    std::thread::sleep(Duration::from_secs(1));
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(made, "the new screenshot wasn't converted");
    assert!(shot.exists(), "the screenshot it didn't take was deleted");
}

/// A file name that isn't Unicode, as Windows and Linux allow.
fn not_unicode() -> std::ffi::OsString {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStringExt;
        // "s", a lone surrogate, ".jxr"
        std::ffi::OsString::from_wide(&[0x73, 0xD800, 0x2E, 0x6A, 0x78, 0x72])
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        std::ffi::OsString::from_vec(b"s\xFF.jxr".to_vec())
    }
}

#[test]
fn diagnostics_show_no_folders_and_take_any_name() {
    let dir = temp_dir("diagnostics");
    let out = hdrshot(args![
        "--diagnostics",
        "--output",
        &dir,
        &dir.join(not_unicode()),
        &format!("--screenshot-dir={}", dir.display()),
    ]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let report = text(&out.stdout);
    let given = report
        .lines()
        .find(|l| l.contains("Options given"))
        .unwrap();
    // Each path by its name alone, without the folders it is in.
    let name = dir.file_name().unwrap().to_str().unwrap();
    assert!(
        given.ends_with(&format!(
            "s\u{FFFD}.jxr --diagnostics --output {name} --screenshot-dir {name}"
        )),
        "{given}"
    );
    assert!(!report.contains("hdrshot-cli"), "{report}");
}

#[test]
fn watch_takes_the_screenshot_output_options() {
    // The watch folder may hold screenshots, which get their own output,
    // so its options aren't reported as having no effect.
    let dir = temp_dir("watch-options");
    let mut child = Command::new(env!("CARGO_BIN_EXE_hdrshot"))
        .args(["--screenshot-format", "avif", "--avif-quality", "50"])
        .arg("--screenshot-dir")
        .arg(&dir)
        .arg("--watch")
        .arg(&dir)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stderr = BufReader::new(child.stderr.take().unwrap());
    let mut line = String::new();
    stderr.read_line(&mut line).unwrap();
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(line.starts_with("Watching"), "{line}");
}

#[test]
fn keep_both_writes_a_numbered_file() {
    let dir = temp_dir("keep-both");
    let shot = with_shot(&dir, "shot.jxr");
    let first = hdrshot(args![&shot, "--hdr"]);
    assert_eq!(first.status.code(), Some(0), "{}", text(&first.stderr));
    let again = hdrshot(args![&shot, "--hdr", "--keep-both"]);
    assert_eq!(again.status.code(), Some(0), "{}", text(&again.stderr));
    assert_eq!(
        files(&dir),
        ["shot.jxr", "shot_hdr (2).png", "shot_hdr.png"]
    );
    let both = hdrshot(args![&shot, "--overwrite", "--keep-both"]);
    assert_eq!(both.status.code(), Some(2));
}

#[test]
fn screenshot_folder_gets_its_own_output_and_is_kept() {
    let dir = temp_dir("shot-output");
    let shots = dir.join("shots");
    std::fs::create_dir_all(shots.join("Some Game")).unwrap();
    let shot = with_shot(
        &shots.join("Some Game"),
        "Some Game 2026-11-29 10-00-00.jxr",
    );
    let other = with_shot(&dir, "other.jxr");
    let out = hdrshot(args![
        "--both",
        "--screenshot-dir",
        &shots,
        "--screenshot-output",
        "sdr",
        "--screenshot-sdr-format",
        "jpeg",
        "--trash-originals",
        &shot,
        &other,
    ]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    // The screenshot: SDR JPEG only, and kept.
    assert_eq!(
        files(&shots.join("Some Game")),
        [
            "Some Game 2026-11-29 10-00-00.jxr",
            "Some Game 2026-11-29 10-00-00_sdr.jpg"
        ]
    );
    // Other images: the usual output, and the original moved away.
    let left = files(&dir);
    assert!(left.contains(&"other_hdr.png".to_owned()), "{left:?}");
    assert!(left.contains(&"other_sdr.png".to_owned()), "{left:?}");
}

#[cfg(not(windows))]
#[test]
fn screenshots_need_windows() {
    for option in ["--capture", "--shortcuts"] {
        let out = hdrshot(args![option]);
        assert_eq!(out.status.code(), Some(2), "{option}");
        assert!(text(&out.stderr).contains("need Windows"), "{option}");
    }
}

#[cfg(windows)]
#[test]
fn shortcut_choices_are_checked() {
    let out = hdrshot(args!["--shortcuts", "--area", "region"]);
    assert_eq!(out.status.code(), Some(2));
    let out = hdrshot(args![
        "--shortcuts",
        "--region-shortcut",
        "ctrl-shift-prtscn"
    ]);
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stderr).contains("same as"));
    let out = hdrshot(args![
        "--shortcuts",
        "--screenshot-shortcut",
        "off",
        "--region-shortcut",
        "off",
        "--controller-shortcut",
        "off"
    ]);
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stderr).contains("all shortcuts are off"));
}

#[test]
fn controller_shortcut_is_checked() {
    let out = hdrshot(args!["--controller-shortcut", "a", "x.jxr"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stderr).contains("2 to 3"));
    let out = hdrshot(args!["--controller-shortcut", "view+home", "x.jxr"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stderr).contains("unknown button"));
}

#[test]
fn warns_about_format_options_no_output_uses() {
    let dir = temp_dir("unused-options");
    let shot = with_shot(&dir, "shot.jxr");
    let out = hdrshot(args!["--jpeg-quality", "80", "--avif-speed", "3", &shot]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let stderr = text(&out.stderr);
    assert!(stderr.contains("--jpeg-quality has no effect"), "{stderr}");
    assert!(stderr.contains("--avif-speed has no effect"), "{stderr}");
    assert!(stderr.contains("the output is HDR PNG"), "{stderr}");

    // Used: no warning.
    let out = hdrshot(args![
        "--both",
        "--sdr-format",
        "jpeg",
        "--jpeg-quality",
        "80",
        "--overwrite",
        &shot
    ]);
    assert!(
        !text(&out.stderr).contains("warning"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn warns_about_black_images() {
    let dir = temp_dir("black");
    let black = dir.join("black.hdr");
    // A 2×1 Radiance HDR image whose pixels are all zero.
    let mut bytes = b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 1 +X 2\n".to_vec();
    bytes.extend_from_slice(&[0; 8]);
    std::fs::write(&black, bytes).unwrap();
    let out = hdrshot(args!["--json", &black]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(
        text(&out.stdout).contains("\"black\":true"),
        "{}",
        text(&out.stdout)
    );
    let out = hdrshot(args!["--overwrite", &black]);
    assert!(
        text(&out.stderr).contains("only black"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn dry_run_lists_the_files_without_writing() {
    let dir = temp_dir("dry-run");
    let shot = with_shot(&dir, "shot.jxr");
    let out = hdrshot(args!["--dry-run", "--both", "--sdr-format", "jpeg", &shot]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    assert!(stdout.contains("shot_hdr.png (HDR PNG)"), "{stdout}");
    assert!(stdout.contains("shot_sdr.jpg (SDR JPEG)"), "{stdout}");
    assert!(stdout.contains("the original is kept"), "{stdout}");
    assert_eq!(files(&dir), ["shot.jxr"]);
    // Ultra HDR says HDR in its name already.
    let out = hdrshot(args!["--dry-run", "--hdr", "--format", "ultrahdr", &shot]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    assert!(stdout.contains("shot_hdr.jpg (Ultra HDR JPEG)"), "{stdout}");
    assert!(!stdout.contains("HDR Ultra"), "{stdout}");
}

#[test]
fn jpeg_xl_is_16_bit_unless_asked_for_10() {
    let dir = temp_dir("jxl-bits");
    let shot = with_shot(&dir, "shot.jxr");
    let made = dir.join("shot_hdr.jxl");
    for (extra, sixteen) in [(&[][..], true), (&["--jxl-10bit"][..], false)] {
        let mut args = vec![
            std::ffi::OsStr::new("--format"),
            "jxl".as_ref(),
            "--overwrite".as_ref(),
        ];
        args.extend(extra.iter().map(|a| std::ffi::OsStr::new(*a)));
        args.push(shot.as_os_str());
        let out = hdrshot(&args);
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        // More than 12 bits per sample need the `jxll` level box.
        let bytes = std::fs::read(&made).unwrap();
        let level_box = bytes.windows(4).any(|w| w == b"jxll");
        assert_eq!(level_box, sixteen, "{extra:?}");
    }
    // Each flag only applies to its own format.
    let out = hdrshot(args!["--format", "jxl", "--png-16bit", "--dry-run", &shot]);
    let stderr = text(&out.stderr);
    assert!(stderr.contains("--png-16bit has no effect"), "{stderr}");
    let out = hdrshot(args!["--jxl-10bit", "--dry-run", &shot]);
    let stderr = text(&out.stderr);
    assert!(stderr.contains("--jxl-10bit has no effect"), "{stderr}");
}

#[test]
fn info_says_whether_a_file_is_hdr() {
    let dir = temp_dir("info");
    let shot = with_shot(&dir, "shot.jxr");
    let out = hdrshot(args!["--both", &shot]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let (hdr, sdr) = (dir.join("shot_hdr.png"), dir.join("shot_sdr.png"));
    let out = hdrshot(args!["--info", &hdr, &sdr]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    assert!(
        stdout.contains("shot_hdr.png: HDR · PNG · PQ (BT.2100)"),
        "{stdout}"
    );
    assert!(
        stdout.contains("Shown in HDR by Windows Photos"),
        "{stdout}"
    );
    assert!(stdout.contains("shot_sdr.png: SDR · PNG"), "{stdout}");
    // Nothing new was written.
    assert_eq!(files(&dir), ["shot.jxr", "shot_hdr.png", "shot_sdr.png"]);
}

#[test]
fn screenshot_folder_given_uses_the_screenshot_options() {
    // A folder of screenshots, not the files in it, is given: its format
    // options apply, so they aren't reported as having no effect.
    let dir = temp_dir("shot-folder-options");
    with_shot(&dir, "Game 2026-11-29 10-00-00.jxr");
    let out = hdrshot(args![
        "--screenshot-dir",
        &dir,
        "--screenshot-output",
        "sdr",
        "--screenshot-sdr-format",
        "jpeg",
        "--jpeg-quality",
        "80",
        &dir,
    ]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let stderr = text(&out.stderr);
    assert!(!stderr.contains("has no effect"), "{stderr}");
    assert!(
        files(&dir).contains(&"Game 2026-11-29 10-00-00_sdr.jpg".to_owned()),
        "{:?}",
        files(&dir)
    );
    // Only screenshots: an option of the other images' output does nothing.
    let out = hdrshot(args![
        "--screenshot-dir",
        &dir,
        "--format",
        "avif",
        "--avif-quality",
        "50",
        "--screenshot-format",
        "jxl",
        "--dry-run",
        &dir,
    ]);
    let stderr = text(&out.stderr);
    assert!(stderr.contains("--avif-quality has no effect"), "{stderr}");
}

#[test]
fn screenshot_outputs_are_checked_for_clashes_with_their_own_options() {
    // A kept original in "originals" and a copy above it both make the
    // same file with the screenshot options: only the first is converted.
    let dir = temp_dir("shot-clash");
    let game = dir.join("Game");
    std::fs::create_dir_all(game.join("originals")).unwrap();
    let kept = with_shot(&game.join("originals"), "X.jxr");
    let above = with_shot(&game, "X.jxr");
    for dry_run in [true, false] {
        let mut given = vec![
            std::ffi::OsString::from("--screenshot-dir"),
            dir.clone().into(),
            kept.clone().into(),
            above.clone().into(),
        ];
        if dry_run {
            given.push("--dry-run".into());
        }
        let given: Vec<&std::ffi::OsStr> =
            given.iter().map(std::ffi::OsString::as_os_str).collect();
        let out = hdrshot(&given);
        let all = format!("{}{}", text(&out.stdout), text(&out.stderr));
        assert!(all.contains("not converted"), "dry run {dry_run}: {all}");
    }
    assert_eq!(files(&game), ["X.jxr", "X_hdr.png", "originals"]);

    // Other way round: a screenshot made as JPEG XL doesn't clash with
    // another image's PNG of the same name.
    let elsewhere = temp_dir("shot-clash-other");
    let out_dir = elsewhere.join("out");
    let plain = with_shot(&elsewhere, "X.jxr");
    let out = hdrshot(args![
        "--screenshot-dir",
        &dir,
        "--screenshot-format",
        "jxl",
        "--output",
        &out_dir,
        "--dry-run",
        &kept,
        &plain,
    ]);
    let all = format!("{}{}", text(&out.stdout), text(&out.stderr));
    assert!(!all.contains("not converted"), "{all}");
}
