#![allow(clippy::unwrap_used, clippy::expect_used, reason = "tests fail loudly")]
//! Converts real `.jxr` files when `HDRSHOT_SAMPLES` points at a folder of them.
//! Sample captures are large, so they aren't kept in the repository.

use hdrshot_core::decode::{decode, dimensions};
use hdrshot_core::{ConvertOptions, convert_file};

#[test]
fn convert_sample_folder() {
    let Some(dir) = std::env::var_os("HDRSHOT_SAMPLES") else {
        eprintln!("HDRSHOT_SAMPLES not set; skipping");
        return;
    };
    let out = std::env::temp_dir().join("hdrshot-samples");
    let options = ConvertOptions {
        output_dir: Some(out),
        ..Default::default()
    };
    let mut converted = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("jxr"))
        {
            let outputs = convert_file(&path, &options).unwrap();
            assert!(outputs.hdr.unwrap().exists());
            assert!(outputs.sdr.unwrap().exists());
            converted += 1;
        }
    }
    assert!(converted > 0, "no .jxr files found");
}

#[test]
fn sample_dimensions_match_decoder() {
    let Some(dir) = std::env::var_os("HDRSHOT_SAMPLES") else {
        eprintln!("HDRSHOT_SAMPLES not set; skipping");
        return;
    };
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("jxr"))
        {
            let image = decode(&std::fs::read(&path).unwrap()).unwrap();
            assert_eq!(
                dimensions(&path).unwrap(),
                (image.width, image.height),
                "{}",
                path.display()
            );
        }
    }
}
