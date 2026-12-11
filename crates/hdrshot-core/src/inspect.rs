//! What an image file says about itself: its format, whether it is HDR and
//! how, and how bright it gets. The app's large preview and the command
//! line's `--info` show this, so users can tell a viewer that doesn't show
//! HDR from a file that isn't HDR.

use std::path::Path;

use rayon::prelude::*;

use crate::encode::HdrTransform;
use crate::input::{InputFormat, InputOptions, decode, header_dimensions};
use crate::{Error, Result};

/// What [`inspect`] found.
#[derive(Debug, Clone, PartialEq)]
pub struct FileInfo {
    /// The format's name, such as "PNG" or "JPEG XL".
    pub format: &'static str,
    pub width: u32,
    pub height: u32,
    /// Whether the file holds an HDR picture that HDR viewers can show.
    pub hdr: bool,
    /// How the HDR picture is stored, such as "PQ (BT.2100), 16-bit" or
    /// "gain map"; for SDR files, e.g. "8-bit sRGB".
    pub encoding: String,
    /// The brightest the picture gets, in nits, ignoring a few stray
    /// pixels (MaxCLL); HDR files only.
    pub peak_nits: Option<f32>,
    /// The light level the file says it has (its cLLi chunk), when it has
    /// one.
    pub stated_peak_nits: Option<f32>,
    /// Things that keep some viewers from showing it in HDR.
    pub warnings: Vec<String>,
}

impl FileInfo {
    /// One line, such as "HDR · PNG · PQ (BT.2100), 16-bit · peak 913 nits".
    pub fn summary(&self) -> String {
        let mut parts = vec![
            if self.hdr { "HDR" } else { "SDR" }.to_owned(),
            self.format.to_owned(),
            self.encoding.clone(),
        ];
        if let Some(peak) = self.peak_nits {
            parts.push(format!("peak {} nits", peak.round()));
        }
        parts.join(" · ")
    }
}

/// Reads `path` and says what it is. Files hdrshot can't read in any form
/// give an error.
pub fn inspect(path: &Path) -> Result<FileInfo> {
    inspect_bytes(&std::fs::read(path)?)
}

/// [`inspect`] for a file already read.
pub fn inspect_bytes(bytes: &[u8]) -> Result<FileInfo> {
    let format = InputFormat::sniff(bytes).ok_or(Error::UnknownFormat)?;
    let png = (format == InputFormat::Png).then(|| png_chunks(bytes));
    let decoded = decode(bytes, &InputOptions::default());
    let image = match decoded {
        Ok(image) => Some(image),
        // An SDR file, as hdrshot's SDR outputs and many photos are.
        Err(Error::NotHdr(_)) => None,
        Err(e) => return Err(e),
    };
    let (width, height) = match &image {
        Some(image) => (image.width, image.height),
        None => header_dimensions(bytes).unwrap_or((0, 0)),
    };
    let hdr = image.as_ref().is_some_and(|i| i.hdr);
    let mut warnings = Vec::new();
    let name = match format {
        InputFormat::Jpeg if hdr => "Ultra HDR JPEG",
        other @ (InputFormat::Jxr
        | InputFormat::Exr
        | InputFormat::Radiance
        | InputFormat::Png
        | InputFormat::Jxl
        | InputFormat::Jpeg
        | InputFormat::Heif
        | InputFormat::Avif) => other.container(),
    };
    let encoding = match (format, &png) {
        (InputFormat::Png, Some(chunks)) => {
            let depth = chunks.bit_depth;
            match chunks.cicp_transfer {
                Some(16) => format!("PQ (BT.2100), {depth}-bit"),
                Some(18) => format!("HLG (BT.2100), {depth}-bit"),
                _ if hdr => {
                    warnings.push(
                        "No cICP chunk, only the ICC profile marks it as HDR: Windows Photos \
                         and most viewers show it in SDR, Discord in HDR. The setting PNG \
                         for Discord's Electron client saves this."
                            .to_owned(),
                    );
                    format!("PQ (BT.2100, ICC profile only), {depth}-bit")
                }
                _ => format!("{depth}-bit sRGB"),
            }
        }
        (InputFormat::Jpeg, _) if hdr => "SDR JPEG with a gain map".to_owned(),
        (InputFormat::Jpeg, _) => "8-bit sRGB".to_owned(),
        (InputFormat::Jxr | InputFormat::Exr | InputFormat::Radiance, _) if hdr => {
            "linear float".to_owned()
        }
        (InputFormat::Jxr, _) => "8-bit".to_owned(),
        (InputFormat::Avif | InputFormat::Heif, _) if hdr => {
            if crate::input::has_brand(bytes, b"tmap") {
                "gain map".to_owned()
            } else {
                "PQ or HLG (BT.2100)".to_owned()
            }
        }
        (InputFormat::Jxl, _) if hdr => "PQ, HLG or linear (BT.2100)".to_owned(),
        _ if hdr => "HDR".to_owned(),
        _ => "SDR".to_owned(),
    };
    let peak_nits = image.as_ref().filter(|i| i.hdr).map(|image| {
        let transform = HdrTransform::new(image, None);
        let brightest = image
            .pixels
            .par_iter()
            .map(|&p| transform.nits(p).into_iter().fold(0.0, f32::max))
            .collect();
        transform.stats(brightest).max_cll
    });
    Ok(FileInfo {
        format: name,
        width,
        height,
        hdr,
        encoding,
        peak_nits,
        stated_peak_nits: png.and_then(|c| c.max_cll),
        warnings,
    })
}

/// The PNG chunks that say how it is encoded.
struct PngChunks {
    width: u32,
    height: u32,
    bit_depth: u8,
    cicp_transfer: Option<u8>,
    max_cll: Option<f32>,
}

fn png_chunks(bytes: &[u8]) -> PngChunks {
    let mut chunks = PngChunks {
        width: 0,
        height: 0,
        bit_depth: 8,
        cicp_transfer: None,
        max_cll: None,
    };
    let mut at = 8;
    while let Some(header) = bytes.get(at..at + 8) {
        let len = u32::from_be_bytes([header[0], header[1], header[2], header[3]]) as usize;
        let kind = &header[4..8];
        let Some(data) = bytes.get(at + 8..at + 8 + len) else {
            break;
        };
        match kind {
            b"IHDR" if len >= 9 => {
                chunks.width = u32::from_be_bytes([data[0], data[1], data[2], data[3]]);
                chunks.height = u32::from_be_bytes([data[4], data[5], data[6], data[7]]);
                chunks.bit_depth = data[8];
            }
            b"cICP" if len >= 2 => chunks.cicp_transfer = Some(data[1]),
            b"cLLI" | b"cLLi" if len >= 4 => {
                let units = u32::from_be_bytes([data[0], data[1], data[2], data[3]]);
                chunks.max_cll = Some(units as f32 / 10_000.0);
            }
            b"IDAT" | b"IEND" => break,
            _ => {}
        }
        at += 12 + len;
    }
    chunks
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ConvertOptions, HdrFormat, Output, convert_bytes};

    const FIXTURE: &[u8] = include_bytes!("../tests/fixtures/hdr64.jxr");

    fn converted(options: ConvertOptions) -> crate::Converted {
        convert_bytes(FIXTURE, &options).unwrap()
    }

    #[test]
    fn hdr_png_is_pq_with_its_peak() {
        let png = converted(ConvertOptions::default()).hdr.unwrap();
        let info = inspect_bytes(&png).unwrap();
        assert!(info.hdr);
        assert_eq!(info.format, "PNG");
        assert_eq!((info.width, info.height), (64, 64));
        assert!(
            info.encoding.starts_with("PQ (BT.2100)"),
            "{}",
            info.encoding
        );
        assert!(info.peak_nits.unwrap() > 100.0);
        assert!(info.stated_peak_nits.is_some());
        assert_eq!(info.warnings, [] as [String; 0]);
        assert!(
            info.summary().starts_with("HDR · PNG · PQ"),
            "{}",
            info.summary()
        );
    }

    #[test]
    fn discord_png_warns_about_viewers() {
        let options = ConvertOptions {
            output: Output::Hdr(HdrFormat::Png(crate::PngOptions {
                for_discord: true,
                ..Default::default()
            })),
            ..Default::default()
        };
        let info = inspect_bytes(&converted(options).hdr.unwrap()).unwrap();
        assert!(info.hdr);
        assert_eq!(info.warnings.len(), 1);
    }

    #[test]
    fn every_hdr_format_reads_as_hdr() {
        for format in HdrFormat::ALL {
            let options = ConvertOptions {
                output: Output::Hdr(format),
                ..Default::default()
            };
            let info = inspect_bytes(&converted(options).hdr.unwrap()).unwrap();
            assert!(info.hdr, "{format:?}: {info:?}");
            assert!(info.peak_nits.is_some(), "{format:?}");
        }
    }

    /// `bytes` with the first `from` replaced by `to`, as long.
    fn patched(bytes: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
        assert_eq!(from.len(), to.len());
        let at = bytes
            .windows(from.len())
            .position(|w| w == from)
            .expect("in the fixture");
        let mut bytes = bytes.to_vec();
        bytes[at..at + to.len()].copy_from_slice(to);
        bytes
    }

    #[test]
    fn sdr_avif_heic_and_jpeg_xl_read_as_sdr() {
        // A PQ AVIF marked sRGB instead: an SDR AVIF.
        let pq = include_bytes!("../tests/fixtures/pq_p3.avif");
        let at = pq.windows(8).position(|w| w == b"colrnclx").unwrap() + 8;
        let mut avif = pq.to_vec();
        avif[at + 2..at + 4].copy_from_slice(&13u16.to_be_bytes());
        // An iPhone photo whose gain map isn't named one: an SDR HEIC.
        let heic = patched(
            include_bytes!("../tests/fixtures/iphone_gainmap.heic"),
            b"hdrgainmap",
            b"xxxxxxxxxx",
        );
        let jxl = include_bytes!("../tests/fixtures/sdr8.jxl").to_vec();
        for (bytes, format) in [(avif, "AVIF"), (heic, "HEIF"), (jxl, "JPEG XL")] {
            let info = inspect_bytes(&bytes).unwrap_or_else(|e| panic!("{format}: {e}"));
            assert!(!info.hdr, "{format}");
            assert!(info.width > 0 && info.height > 0, "{format}: {info:?}");
            assert_eq!(info.peak_nits, None, "{format}");
            assert!(info.summary().starts_with("SDR"), "{}", info.summary());
        }
    }

    #[test]
    fn sdr_outputs_read_as_sdr() {
        for sdr_format in [
            crate::SdrFormat::Png,
            crate::SdrFormat::Jpeg { quality: 90 },
        ] {
            let options = ConvertOptions {
                output: Output::Sdr(sdr_format),
                ..Default::default()
            };
            let info = inspect_bytes(&converted(options).sdr.unwrap()).unwrap();
            assert!(!info.hdr, "{info:?}");
            assert_eq!((info.width, info.height), (64, 64), "{info:?}");
            assert_eq!(info.peak_nits, None);
        }
    }
}
