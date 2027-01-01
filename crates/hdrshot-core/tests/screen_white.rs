#![allow(clippy::unwrap_used, clippy::expect_used, reason = "tests fail loudly")]
//! Screenshots of an HDR screen: their SDR pictures show the desktop's own
//! colors, whatever Windows' **SDR content brightness** slider is set to
//! (#113).
//!
//! The reference is how Windows composes SDR content on an HDR screen: its
//! sRGB color, linear, times the slider's nits over 80.

use hdrshot_core::{
    AvifOptions, ConvertOptions, HdrFormat, InputOptions, Output, PngOptions, Precision,
    ScRgbImage, SdrFormat, SdrOptions, convert_bytes, convert_image, input,
};

/// SDR white on an HDR screen at the slider's ends, and in between.
const SLIDER: [f32; 4] = [80.0, 200.0, 240.0, 480.0];

/// Desktop colors: white, grays, a dark theme's and saturated ones.
const DESKTOP: [[u8; 3]; 8] = [
    [255, 255, 255],
    [243, 243, 243],
    [128, 128, 128],
    [32, 32, 32],
    [0, 0, 0],
    [0, 120, 212],
    [232, 17, 35],
    [16, 124, 16],
];

/// Each desktop color is a square of this many pixels.
const SQUARE: u32 = 16;

fn linear(v: u8) -> f32 {
    let v = f32::from(v) / 255.0;
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// The desktop on an HDR screen with SDR white at `white` nits, as
/// captured.
fn screenshot(white: f32) -> ScRgbImage {
    let width = SQUARE * DESKTOP.len() as u32;
    let pixels = (0..width * SQUARE)
        .map(|i| DESKTOP[(i % width / SQUARE) as usize].map(|v| linear(v) * white / 80.0))
        .collect();
    let mut image = ScRgbImage::new(width, SQUARE, pixels);
    image.screen_white = Some(white);
    image
}

/// The color in the middle of each square of an SDR PNG.
fn squares(png: &[u8]) -> Vec<[u8; 3]> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(png))
        .read_info()
        .unwrap();
    let mut data = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut data).unwrap();
    let samples = info.color_type.samples();
    (0..DESKTOP.len())
        .map(|n| {
            let (x, y) = (n * SQUARE as usize + 8, 8);
            let at = y * info.line_size + x * samples;
            [data[at], data[at + 1], data[at + 2]]
        })
        .collect()
}

/// Every square has its color, up to `tolerance` in 8 bits. Rounding also
/// moves the dark channel of a saturated color, by more in 8 bits but not
/// in light, unless `tolerance` is 0.
fn assert_desktop(png: &[u8], tolerance: u8, what: &str) {
    for (got, want) in squares(png).into_iter().zip(DESKTOP) {
        assert!(
            got.iter()
                .zip(want)
                .all(|(&g, w)| g.abs_diff(w) <= tolerance
                    || tolerance > 0 && (linear(g) - linear(w)).abs() < 0.005),
            "{what}: {got:?} instead of {want:?}"
        );
    }
}

fn options(output: Output) -> ConvertOptions {
    ConvertOptions {
        output,
        ..Default::default()
    }
}

const SDR: Output = Output::Sdr(SdrFormat::Png);

#[test]
fn sdr_shows_the_desktop_as_it_is() {
    for white in SLIDER {
        let sdr = convert_image(screenshot(white), &options(SDR)).unwrap().sdr;
        assert_desktop(&sdr.unwrap(), 0, &format!("{white} nits"));
    }
    // A smaller picture, too.
    let small = ConvertOptions {
        max_height: Some(SQUARE / 2),
        ..options(SDR)
    };
    let sdr = convert_image(screenshot(480.0), &small)
        .unwrap()
        .sdr
        .unwrap();
    let image = input::decode_to_show(&sdr, &InputOptions::default()).unwrap();
    // The gray square: white would be white with any SDR white below 480.
    let gray = image.pixels[4 * image.width as usize + 2 * 8 + 4][0];
    assert!((gray - linear(128)).abs() < 0.01, "{gray}");
}

#[test]
fn another_white_can_still_be_asked_for() {
    let asked = ConvertOptions {
        sdr: SdrOptions {
            white_nits: 480.0,
            ..Default::default()
        },
        ..options(SDR)
    };
    let sdr = convert_image(screenshot(240.0), &asked)
        .unwrap()
        .sdr
        .unwrap();
    let white = squares(&sdr)[0][0];
    // Half of white, in linear light.
    assert_eq!(white, 188);
}

/// An HDR file made from a screenshot, whose JPEG XR file may be gone by
/// then, still gives the desktop's colors.
#[test]
fn hdr_files_keep_the_screens_white() {
    let full = PngOptions {
        precision: Precision::Full,
        ..Default::default()
    };
    let formats = [
        (HdrFormat::Png(full), 0),
        (HdrFormat::Png(PngOptions::default()), 1),
        (HdrFormat::Jxl(Precision::Full), 1),
        (HdrFormat::Avif(AvifOptions::default()), 2),
        (HdrFormat::UltraHdr, 3),
    ];
    for (format, tolerance) in formats {
        for white in SLIDER {
            let what = format!("{format:?} at {white} nits");
            let source = screenshot(white);
            let hdr = convert_image(source.clone(), &options(Output::Hdr(format)))
                .unwrap()
                .hdr
                .unwrap();
            let back = input::decode(&hdr, &InputOptions::default()).unwrap();
            assert_eq!(back.screen_white.or(back.sdr_white), Some(white), "{what}");
            // As bright in HDR as the screen was.
            let (got, want) = (back.pixels[0][1], source.pixels[0][1]);
            assert!((got / want - 1.0).abs() < 0.03, "{what}: {got}, not {want}");
            let sdr = convert_bytes(&hdr, &options(SDR)).unwrap().sdr.unwrap();
            assert_desktop(&sdr, tolerance, &what);
        }
    }
}

/// Also through two of them, such as an Ultra HDR JPEG and a PNG.
#[test]
fn hdr_files_of_hdr_files_keep_it() {
    let hdr = |bytes: &[u8], format| {
        convert_bytes(bytes, &options(Output::Hdr(format)))
            .unwrap()
            .hdr
            .unwrap()
    };
    let first = convert_image(
        screenshot(240.0),
        &options(Output::Hdr(HdrFormat::UltraHdr)),
    )
    .unwrap()
    .hdr
    .unwrap();
    for format in [
        HdrFormat::Png(PngOptions::default()),
        HdrFormat::Jxl(Precision::Full),
        HdrFormat::Avif(AvifOptions::default()),
        HdrFormat::UltraHdr,
    ] {
        let sdr = convert_bytes(&hdr(&first, format), &options(SDR))
            .unwrap()
            .sdr;
        assert_desktop(&sdr.unwrap(), 4, &format!("{format:?}"));
    }
}

/// An HDR file limited to less than the desktop's white says how bright
/// white is in it, or its SDR picture would be gray.
#[test]
fn a_limited_desktop_says_its_own_white() {
    for format in [
        HdrFormat::Png(PngOptions::default()),
        HdrFormat::Jxl(Precision::Full),
        HdrFormat::Avif(AvifOptions::default()),
        HdrFormat::UltraHdr,
    ] {
        let limited = ConvertOptions {
            hdr_peak_nits: Some(200.0),
            ..options(Output::Hdr(format))
        };
        let hdr = convert_image(screenshot(480.0), &limited)
            .unwrap()
            .hdr
            .unwrap();
        let back = input::decode(&hdr, &InputOptions::default()).unwrap();
        let (says, is) = (back.screen_white.unwrap(), back.pixels[0][1] * 80.0);
        assert!(
            says < 201.0 && (is / says - 1.0).abs() < 0.02,
            "{format:?}: {says} {is}"
        );
        let sdr = convert_bytes(&hdr, &options(SDR)).unwrap().sdr.unwrap();
        let white = squares(&sdr)[0][0];
        // Not quite 255: the limited red square is a bit brighter than white.
        assert!(white > 235, "{format:?}: {white}");
    }
}

/// So does its color profile, which viewers without HDR use: it is the one
/// of a desktop that was no brighter to begin with.
#[test]
fn a_limited_desktops_profile_has_its_white() {
    let profile = |white: f32, peak| {
        let mut image = ScRgbImage::new(8, 8, vec![[white / 80.0; 3]; 64]);
        image.screen_white = Some(white);
        let limited = ConvertOptions {
            hdr_peak_nits: peak,
            ..options(Output::Hdr(HdrFormat::Png(PngOptions::default())))
        };
        let png = convert_image(image, &limited).unwrap().hdr.unwrap();
        let reader = png::Decoder::new(std::io::Cursor::new(png))
            .read_info()
            .unwrap();
        reader.info().icc_profile.clone().unwrap()
    };
    assert!(profile(480.0, Some(200.0)) == profile(200.0, None));
    assert!(profile(480.0, None) != profile(200.0, None));
}

/// Files that don't say, such as Game Bar's, are read as before: white at
/// 80 nits.
#[test]
fn files_without_it_are_as_before() {
    let mut image = screenshot(80.0);
    image.screen_white = None;
    for format in [
        HdrFormat::Png(PngOptions::default()),
        HdrFormat::Jxl(Precision::Full),
        HdrFormat::Avif(AvifOptions::default()),
    ] {
        let hdr = convert_image(image.clone(), &options(Output::Hdr(format)))
            .unwrap()
            .hdr
            .unwrap();
        assert!(!hdr.windows(8).any(|w| w == b"SdrWhite"), "{format:?}");
        let back = input::decode(&hdr, &InputOptions::default()).unwrap();
        assert_eq!(back.screen_white, None, "{format:?}");
    }
    let sdr = convert_image(image, &options(SDR)).unwrap().sdr.unwrap();
    assert_desktop(&sdr, 0, "no white");
}
