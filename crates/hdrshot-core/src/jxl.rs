//! JPEG XL output: lossless, BT.2020 primaries with the PQ transfer function.
//!
//! The same HDR picture as the HDR PNG: pixels go through [`HdrTransform`]
//! and are stored as PQ code values with the same precision (10 bits, or
//! 16 with [`Precision::Full`]). Encoding uses `zune-jpegxl`,
//! a pure-Rust lossless (modular) encoder.
//!
//! `zune-jpegxl` writes 8- or 16-bit samples and, as long as the encoder
//! options set no intensity target (they don't here; the header check
//! below expects that), no tone-mapping metadata. This module replaces
//! that image header with its own,
//! which declares the real sample depth, so 10-bit samples aren't stored
//! as 16-bit ones, and PQ's 10,000-nit intensity target, as `libjxl` writes
//! for PQ images (so decoders don't rescale PQ linear light or treat
//! low-peak captures as SDR). The rest of the codestream (frame header and
//! pixel data) starts on a byte boundary after the image header and doesn't
//! depend on those fields, so it is kept as `zune-jpegxl` wrote it.
//!
//! The codestream goes in the JPEG XL container (ISO/IEC 18181-2) with a
//! `jxll` level-10 box whenever any channel exceeds 12 bits and an XMP box
//! that names hdrshot, so that folder scans and the watch folder can tell
//! hdrshot's own output from JPEG XL files to convert.

use std::io::Write;

use rayon::prelude::*;
use zune_core::bit_depth::BitDepth;
use zune_core::colorspace::{ColorCharacteristics, ColorPrimaries, ColorSpace, SingleColorPrimary};
use zune_core::options::EncoderOptions;
use zune_jpegxl::JxlSimpleEncoder;

use crate::color::{PQ_MAX_NITS, pq_encode};
use crate::decode::ScRgbImage;
use crate::encode::{BT2020_PRIMARIES_XY, HdrTransform};
use crate::{Error, Precision, Result};

/// Bits per sample of the alpha channel, when there is one.
const ALPHA_BITS: u32 = 16;

/// Highest sample depth permitted at JPEG XL codestream level 5.
const LEVEL_5_MAX_BITS: u32 = 12;

/// Codestream level 10, required when any channel has more than 12 bits.
const LEVEL_10: u8 = 10;

/// Writes `image` as a lossless HDR JPEG XL.
pub fn write_hdr_jxl<W: Write>(
    image: &ScRgbImage,
    peak_nits: Option<f32>,
    precision: Precision,
    mut out: W,
) -> Result<()> {
    if image.width < 2 || image.height < 2 {
        return Err(encode_error(
            "JPEG XL output needs an image at least 2 pixels wide and tall".into(),
        ));
    }
    let transform = HdrTransform::new(image, peak_nits);
    let bits = precision.bits();
    let data = samples(image, &transform, bits);

    let colorspace = if image.alpha.is_some() {
        ColorSpace::RGBA
    } else {
        ColorSpace::RGB
    };
    let options = EncoderOptions::new(
        image.width as usize,
        image.height as usize,
        colorspace,
        BitDepth::Sixteen,
    )
    .set_num_threads(encoder_threads());
    let mut encoder = JxlSimpleEncoder::new(&data, options);
    encoder
        .set_color_characteristics(ColorCharacteristics::PQ)
        .set_color_primaries(bt2020_primaries());
    let mut encoded = Vec::new();
    encoder
        .encode(&mut encoded)
        .map_err(|e| encode_error(format!("{e:?}")))?;
    drop(data);

    let alpha = image.alpha.is_some();
    // The header `zune-jpegxl` wrote, rebuilt bit for bit to find where
    // its frame starts.
    let theirs = Header {
        width: image.width,
        height: image.height,
        bits: 16,
        alpha,
        intensity_target: None,
    }
    .bytes();
    if !encoded.starts_with(&theirs) {
        return Err(encode_error(
            "unexpected image header from the JPEG XL encoder".into(),
        ));
    }
    let ours = Header {
        width: image.width,
        height: image.height,
        bits,
        alpha,
        intensity_target: Some(PQ_MAX_NITS),
    }
    .bytes();
    let frame = &encoded[theirs.len()..];

    out.write_all(CONTAINER_SIGNATURE)?;
    write_box(&mut out, *b"ftyp", &[b"jxl ".as_slice(), &[0; 4], b"jxl "])?;
    if bits > LEVEL_5_MAX_BITS || (alpha && ALPHA_BITS > LEVEL_5_MAX_BITS) {
        write_box(&mut out, *b"jxll", &[&[LEVEL_10]])?;
    }
    write_box(&mut out, *b"xml ", &[XMP.as_bytes()])?;
    write_box(&mut out, *b"jxlc", &[&ours, frame])?;
    Ok(())
}

/// The JPEG XL container's signature box.
pub(crate) const CONTAINER_SIGNATURE: &[u8] = b"\0\0\0\x0cJXL \r\n\x87\n";

/// XMP of hdrshot's JPEG XL files: no properties, only the toolkit name
/// that [`crate::input::is_scan_input`] looks for.
const XMP: &str = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="hdrshot">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""/>
 </rdf:RDF>
</x:xmpmeta>"#;

/// The image as 16-bit native-endian samples, PQ coded with `bits` of
/// precision.
fn samples(image: &ScRgbImage, transform: &HdrTransform, bits: u32) -> Vec<u8> {
    let max_code = ((1u32 << bits) - 1) as f32;
    let channels = if image.alpha.is_some() { 4 } else { 3 };
    let mut data = vec![0u8; image.pixels.len() * 2 * channels];
    data.par_chunks_mut(2 * channels)
        .zip(image.pixels.par_iter())
        .for_each(|(out, &p)| {
            let rgb = transform.nits(p);
            for (i, c) in rgb.into_iter().enumerate() {
                let code = (pq_encode(c) * max_code).round() as u16;
                out[i * 2..i * 2 + 2].copy_from_slice(&code.to_ne_bytes());
            }
        });
    if let Some(alpha) = &image.alpha {
        let max_alpha = ((1u32 << ALPHA_BITS) - 1) as f32;
        data.par_chunks_mut(8)
            .zip(alpha.par_iter())
            .for_each(|(out, &a)| {
                let a = (a.clamp(0.0, 1.0) * max_alpha).round() as u16;
                out[6..].copy_from_slice(&a.to_ne_bytes());
            });
    }
    data
}

/// Writes an ISO BMFF box of type `kind` holding `parts` one after another.
fn write_box(out: &mut impl Write, kind: [u8; 4], parts: &[&[u8]]) -> Result<()> {
    let len: u64 = parts.iter().map(|p| p.len() as u64).sum();
    if let Ok(size) = u32::try_from(len + 8) {
        out.write_all(&size.to_be_bytes())?;
        out.write_all(&kind)?;
    } else {
        // Too large for a 32-bit size: size 1 and a 64-bit size.
        out.write_all(&1u32.to_be_bytes())?;
        out.write_all(&kind)?;
        out.write_all(&(len + 16).to_be_bytes())?;
    }
    for part in parts {
        out.write_all(part)?;
    }
    Ok(())
}

/// Threads for the encoder, which splits large images into groups and
/// encodes them in parallel. The browser version has no threads.
fn encoder_threads() -> u8 {
    if cfg!(target_arch = "wasm32") {
        1
    } else {
        std::thread::available_parallelism()
            .map_or(4, std::num::NonZero::get)
            .clamp(1, usize::from(u8::MAX)) as u8
    }
}

fn bt2020_primaries() -> ColorPrimaries {
    let [rx, ry, gx, gy, bx, by, wx, wy] = BT2020_PRIMARIES_XY;
    let xy = |x, y| SingleColorPrimary { x, y, z: 0.0 };
    ColorPrimaries {
        red: xy(rx, ry),
        green: xy(gx, gy),
        blue: xy(bx, by),
        white_point: xy(wx, wy),
    }
}

/// The JPEG XL image header (ISO/IEC 18181-1, section A) of an RGB image
/// in BT.2100 PQ with integer samples, as `zune-jpegxl` writes it, plus
/// optional tone-mapping metadata.
struct Header {
    width: u32,
    height: u32,
    /// Bits per color sample.
    bits: u32,
    /// Whether there is a [`ALPHA_BITS`]-bit alpha channel.
    alpha: bool,
    /// Tone-mapping intensity target, in nits. `None` leaves out the
    /// extra fields, as `zune-jpegxl` does.
    intensity_target: Option<f32>,
}

impl Header {
    fn bytes(&self) -> Vec<u8> {
        let mut w = BitWriter::default();
        w.put(16, 0x0AFF); // signature
        // SizeHeader: not div8, height, ratio 0, width.
        w.put(1, 0);
        w.put_size(self.height);
        w.put(3, 0);
        w.put_size(self.width);
        // ImageMetadata.
        w.put(1, 0); // not all_default
        w.put(1, u64::from(self.intensity_target.is_some())); // extra_fields
        if self.intensity_target.is_some() {
            w.put(3, 0); // orientation 1
            w.put(1, 0); // no intrinsic size
            w.put(1, 0); // no preview
            w.put(1, 0); // no animation
        }
        w.put_bit_depth(self.bits);
        // modular_16bit_buffers, as libjxl and zune-jpegxl set it: whether
        // every sample has at most 14 bits.
        let small = self.bits <= 14 && (!self.alpha || ALPHA_BITS <= 14);
        w.put(1, u64::from(small));
        if self.alpha {
            w.put(2, 1); // one extra channel
            w.put(1, 0); // not d_alpha
            w.put_enum(0); // type: alpha
            w.put_bit_depth(ALPHA_BITS);
            w.put(2, 0); // dim_shift 0
            w.put(2, 0); // no name
            w.put(1, 0); // not premultiplied
        } else {
            w.put(2, 0); // no extra channels
        }
        w.put(1, 0); // not XYB
        // ColourEncoding: BT.2100 PQ.
        w.put(1, 0); // not all_default
        w.put(1, 0); // no ICC profile
        w.put_enum(0); // RGB
        w.put_enum(1); // D65 white point
        w.put_enum(9); // BT.2100 primaries
        w.put(1, 0); // no gamma
        w.put_enum(16); // PQ transfer function
        w.put_enum(1); // relative rendering intent
        if let Some(target) = self.intensity_target {
            // ToneMapping.
            w.put(1, 0); // not all_default
            w.put(16, u64::from(half::f16::from_f32(target).to_bits())); // intensity_target
            w.put(16, 0); // min_nits 0
            w.put(1, 0); // not relative_to_max_display
            w.put(16, 0); // linear_below 0
        }
        w.put(2, 0); // no extensions
        w.put(1, 1); // default transform data
        w.finish()
    }
}

/// Writes bits least significant first, as JPEG XL stores them.
#[derive(Default)]
struct BitWriter {
    bytes: Vec<u8>,
    filled: u32,
}

impl BitWriter {
    fn put(&mut self, count: u32, value: u64) {
        for i in 0..count {
            let bit = ((value >> i) & 1) as u8;
            match self.bytes.last_mut() {
                Some(last) if self.filled > 0 => *last |= bit << self.filled,
                _ => self.bytes.push(bit),
            }
            self.filled = (self.filled + 1) % 8;
        }
    }

    /// A dimension: `U32(1 + u(9), 1 + u(13), 1 + u(18), 1 + u(30))`.
    fn put_size(&mut self, size: u32) {
        let v = u64::from(size - 1);
        let (selector, count) = match v {
            0..512 => (0, 9),
            512..8192 => (1, 13),
            8192..262_144 => (2, 18),
            _ => (3, 30),
        };
        self.put(2, selector);
        self.put(count, v);
    }

    /// An integer `BitDepth`: `U32(8, 10, 12, 1 + u(6))`.
    fn put_bit_depth(&mut self, bits: u32) {
        self.put(1, 0); // integer samples
        match bits {
            8 => self.put(2, 0),
            10 => self.put(2, 1),
            12 => self.put(2, 2),
            _ => {
                self.put(2, 3);
                self.put(6, u64::from(bits - 1));
            }
        }
    }

    /// An enum value: `U32(0, 1, 2 + u(4), 18 + u(6))`.
    fn put_enum(&mut self, value: u32) {
        match value {
            0 => self.put(2, 0),
            1 => self.put(2, 1),
            2..18 => {
                self.put(2, 2);
                self.put(4, u64::from(value - 2));
            }
            _ => {
                self.put(2, 3);
                self.put(6, u64::from(value - 18));
            }
        }
    }

    /// The bytes, with the last one padded with zero bits.
    fn finish(self) -> Vec<u8> {
        self.bytes
    }
}

fn encode_error(message: String) -> Error {
    Error::EncodeJxl(message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::{SCRGB_WHITE_NITS, bt709_to_bt2020, pq_decode};
    use crate::input::{InputOptions, decode};

    /// A gradient from black to 2000 nits, with a 4000-nit corner.
    fn gradient(width: u32, height: u32, alpha: bool) -> ScRgbImage {
        let mut pixels = Vec::new();
        for y in 0..height {
            for x in 0..width {
                let t = (x + y * width) as f32 / (width * height) as f32;
                let v = t * 2000.0 / SCRGB_WHITE_NITS;
                pixels.push([v, v * 0.5, v * 0.25]);
            }
        }
        pixels[0] = [4000.0 / SCRGB_WHITE_NITS; 3];
        let alpha = alpha.then(|| (0..width * height).map(|i| (i % 7) as f32 / 6.0).collect());
        let mut image = ScRgbImage::new(width, height, pixels);
        image.alpha = alpha;
        image
    }

    fn encode(image: &ScRgbImage, precision: Precision) -> Vec<u8> {
        let mut out = Vec::new();
        write_hdr_jxl(image, None, precision, &mut out).unwrap();
        out
    }

    #[test]
    fn round_trips_through_the_decoder() {
        for (alpha, full_precision, size) in [
            (false, false, (37, 5)),
            (true, false, (300, 290)),
            (false, true, (513, 9)),
            (true, true, (4, 3)),
        ] {
            let image = gradient(size.0, size.1, alpha);
            let precision = if full_precision {
                Precision::Full
            } else {
                Precision::TenBit
            };
            let bytes = encode(&image, precision);
            let decoded = decode(&bytes, &InputOptions::default()).unwrap();
            assert!(decoded.hdr);
            assert_eq!((decoded.width, decoded.height), size);
            let transform = HdrTransform::new(&image, None);
            let bits = if full_precision { 16 } else { 10 };
            let max_code = ((1u32 << bits) - 1) as f32;
            for (i, (a, b)) in image.pixels.iter().zip(&decoded.pixels).enumerate() {
                // Expected: the PQ code the encoder stored, read back as
                // nits, then as scRGB through BT.2020 to BT.709.
                let expected = transform
                    .nits(*a)
                    .map(|c| pq_decode((pq_encode(c) * max_code).round() / max_code));
                let got = bt709_to_bt2020(*b).map(|c| c * SCRGB_WHITE_NITS);
                for c in 0..3 {
                    let tolerance = 1e-3 * expected[c].abs().max(1.0);
                    assert!(
                        (got[c] - expected[c]).abs() <= tolerance,
                        "{size:?} pixel {i} channel {c}: {} vs {}",
                        got[c],
                        expected[c]
                    );
                }
            }
            match (&image.alpha, &decoded.alpha) {
                (Some(a), Some(b)) => {
                    for (a, b) in a.iter().zip(b) {
                        assert!((a - b).abs() < 1e-4, "{a} vs {b}");
                    }
                }
                (None, None) => {}
                other => panic!("alpha mismatch: {other:?}"),
            }
        }
    }

    #[test]
    fn header_declares_depth_and_pq_peak() {
        let image = gradient(64, 32, false);
        let jxl = jxl_oxide::JxlImage::builder()
            .read(std::io::Cursor::new(encode(&image, Precision::TenBit)))
            .unwrap();
        let metadata = &jxl.image_header().metadata;
        assert_eq!(metadata.bit_depth.bits_per_sample(), 10);
        assert_eq!(metadata.tone_mapping.intensity_target, PQ_MAX_NITS);
        assert!(jxl.hdr_type().is_some());

        // Low-peak (SDR-brightness) captures still declare PQ's 10,000-nit
        // intensity target so libjxl decoders don't rescale them or treat
        // them as SDR.
        let sdr_level = ScRgbImage::new(4, 4, vec![[200.0 / SCRGB_WHITE_NITS; 3]; 16]);
        let jxl = jxl_oxide::JxlImage::builder()
            .read(std::io::Cursor::new(encode(&sdr_level, Precision::TenBit)))
            .unwrap();
        assert_eq!(
            jxl.image_header().metadata.tone_mapping.intensity_target,
            PQ_MAX_NITS
        );
        assert!(jxl.hdr_type().is_some());

        let jxl = jxl_oxide::JxlImage::builder()
            .read(std::io::Cursor::new(encode(&image, Precision::Full)))
            .unwrap();
        assert_eq!(jxl.image_header().metadata.bit_depth.bits_per_sample(), 16);
        assert_eq!(
            jxl.image_header().metadata.tone_mapping.intensity_target,
            PQ_MAX_NITS
        );
    }

    #[test]
    fn container_names_hdrshot_and_holds_the_codestream() {
        let check = |bytes: &[u8], expected_kinds: &[&[u8; 4]]| {
            assert!(bytes.starts_with(CONTAINER_SIGNATURE));
            let mut rest = &bytes[CONTAINER_SIGNATURE.len()..];
            let mut kinds = Vec::new();
            while rest.len() >= 8 {
                let size = u32::from_be_bytes(rest[..4].try_into().unwrap()) as usize;
                kinds.push(rest[4..8].to_vec());
                if &rest[4..8] == b"jxll" {
                    assert_eq!(&rest[8..size], &[LEVEL_10]);
                }
                if &rest[4..8] == b"xml " {
                    let xmp = std::str::from_utf8(&rest[8..size]).unwrap();
                    assert!(xmp.contains(r#"x:xmptk="hdrshot""#));
                }
                if &rest[4..8] == b"jxlc" {
                    assert!(rest[8..].starts_with(&[0xff, 0x0a]));
                }
                rest = &rest[size..];
            }
            assert_eq!(rest, []);
            assert_eq!(
                kinds,
                expected_kinds
                    .iter()
                    .map(|k| k.to_vec())
                    .collect::<Vec<_>>()
            );
        };

        // 10-bit opaque fits in codestream level 5: no jxll box needed.
        check(
            &encode(&gradient(16, 8, false), Precision::TenBit),
            &[b"ftyp", b"xml ", b"jxlc"],
        );
        // 16-bit precision and 16-bit alpha both exceed 12 bits: level 10.
        check(
            &encode(&gradient(16, 8, false), Precision::Full),
            &[b"ftyp", b"jxll", b"xml ", b"jxlc"],
        );
        check(
            &encode(&gradient(16, 8, true), Precision::TenBit),
            &[b"ftyp", b"jxll", b"xml ", b"jxlc"],
        );
    }

    #[test]
    fn tiny_image_is_an_error() {
        let image = gradient(1, 5, false);
        let mut out = Vec::new();
        assert!(matches!(
            write_hdr_jxl(&image, None, Precision::TenBit, &mut out),
            Err(Error::EncodeJxl(_))
        ));
    }
}
