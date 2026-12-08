//! PNG image data made on every CPU core. The png crate filters and
//! compresses an image on one core, which for a 16-bit HDR screenshot
//! takes seconds. Here the rows are cut into strips that are filtered and
//! compressed at the same time, at the same compression level, and joined
//! into one zlib stream, as pigz does: each strip but the last ends on a
//! byte boundary (a sync flush), so the strips follow one another as one
//! deflate stream. Each strip starts without the previous one's history,
//! which costs a fraction of a percent of the file size.

use std::io::Write;

use flate2::{Compress, Compression, FlushCompress, Status};
use rayon::prelude::*;

use crate::Result;

/// About how many bytes of rows go in a strip: enough that starting each
/// without the previous one's history costs next to nothing.
const STRIP_BYTES: usize = 1 << 20;

/// The most bytes in one IDAT chunk, as libpng and most encoders write.
const IDAT_BYTES: usize = 1 << 20;

/// Writes `data`, `height` rows of `row_len` bytes with `bpp` bytes per
/// pixel, as the image data of the PNG `writer` has started. Filters each
/// row as the png crate's `Filter::Adaptive` does and compresses at
/// zlib's default level, as its `Compression::Balanced` does.
pub fn write_image_data<W: Write>(
    writer: &mut png::Writer<W>,
    data: &[u8],
    row_len: usize,
    bpp: usize,
) -> Result<()> {
    for chunk in zlib_stream(data, row_len, bpp)?.chunks(IDAT_BYTES) {
        writer.write_chunk(png::chunk::IDAT, chunk)?;
    }
    Ok(())
}

/// The filtered and compressed rows of `data` as one zlib stream.
fn zlib_stream(data: &[u8], row_len: usize, bpp: usize) -> Result<Vec<u8>> {
    assert!(
        row_len > 0 && data.len().is_multiple_of(row_len),
        "whole rows"
    );
    let rows = data.len() / row_len;
    let strip_rows = (STRIP_BYTES / row_len).max(1);
    let strips = rows.div_ceil(strip_rows).max(1);
    // Each strip's filtered rows are checksummed and let go of as soon as
    // they are compressed, so only the compressed strips are kept.
    let parts: Vec<(u32, usize, Vec<u8>)> = (0..strips)
        .into_par_iter()
        .map(|s| {
            let first = s * strip_rows;
            let last = (first + strip_rows).min(rows);
            let filtered = filter_rows(data, row_len, bpp, first..last);
            let packed = deflate(&filtered, s + 1 == strips)?;
            let mut adler = Adler32::default();
            adler.update(&filtered);
            Ok((adler.finish(), filtered.len(), packed))
        })
        .collect::<Result<_>>()?;
    let size: usize = parts.iter().map(|(_, _, p)| p.len()).sum();
    let mut out = Vec::with_capacity(size + 6);
    // zlib header: deflate with a 32 KiB window, default level, no
    // dictionary; the check bits make it a multiple of 31.
    out.extend_from_slice(&[0x78, 0x9c]);
    let mut adler = Adler32::default().finish();
    for (checksum, len, packed) in &parts {
        adler = Adler32::combine(adler, *checksum, *len);
        out.extend_from_slice(packed);
    }
    out.extend_from_slice(&adler.to_be_bytes());
    Ok(out)
}

/// The rows `range` of `data`, each led by its filter type and filtered
/// against the row above it (none above the first row of the image).
fn filter_rows(data: &[u8], row_len: usize, bpp: usize, range: std::ops::Range<usize>) -> Vec<u8> {
    let zeros = vec![0; row_len];
    let mut out = vec![0; range.len() * (row_len + 1)];
    let mut trial = vec![0; row_len];
    for (row, out) in range.zip(out.chunks_exact_mut(row_len + 1)) {
        let current = &data[row * row_len..][..row_len];
        let previous = match row {
            0 => &zeros[..],
            _ => &data[(row - 1) * row_len..][..row_len],
        };
        let (kind, filtered) = out.split_at_mut(1);
        kind[0] = adaptive(bpp, previous, current, filtered, &mut trial);
        // `adaptive` leaves the best in `filtered`.
    }
    out
}

/// PNG row filter types.
const UP: u8 = 2;
const SUB: u8 = 1;
const AVG: u8 = 3;
const PAETH: u8 = 4;

/// Filters `current` with each filter and keeps, in `out`, the one whose
/// bytes, read as signed, sum to the least, as the png crate's adaptive
/// filter does (the later on a tie; none tried when one sums to zero).
/// Returns its type.
fn adaptive(bpp: usize, previous: &[u8], current: &[u8], out: &mut [u8], trial: &mut [u8]) -> u8 {
    let mut best = (u64::MAX, UP);
    for kind in [UP, SUB, AVG, PAETH] {
        apply(kind, bpp, previous, current, trial);
        let cost: u64 = trial
            .iter()
            .map(|&b| u64::from((b as i8).unsigned_abs()))
            .sum();
        if cost <= best.0 {
            best = (cost, kind);
            out.copy_from_slice(trial);
            if cost == 0 {
                break;
            }
        }
    }
    best.1
}

/// Filters `current` (against `previous`, the row above) with filter
/// `kind` into `out`.
fn apply(kind: u8, bpp: usize, previous: &[u8], current: &[u8], out: &mut [u8]) {
    let n = current.len();
    match kind {
        SUB => {
            out[..bpp].copy_from_slice(&current[..bpp]);
            for i in bpp..n {
                out[i] = current[i].wrapping_sub(current[i - bpp]);
            }
        }
        UP => {
            for i in 0..n {
                out[i] = current[i].wrapping_sub(previous[i]);
            }
        }
        AVG => {
            for i in 0..bpp {
                out[i] = current[i].wrapping_sub(previous[i] / 2);
            }
            for i in bpp..n {
                let mean = u16::midpoint(u16::from(current[i - bpp]), u16::from(previous[i]));
                out[i] = current[i].wrapping_sub(mean as u8);
            }
        }
        _ => {
            for i in 0..bpp {
                out[i] = current[i].wrapping_sub(previous[i]);
            }
            for i in bpp..n {
                let predicted = paeth(current[i - bpp], previous[i], previous[i - bpp]);
                out[i] = current[i].wrapping_sub(predicted);
            }
        }
    }
}

/// The Paeth predictor: whichever of left, above and upper left is
/// closest to left + above - upper left.
fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let (ia, ib, ic) = (i16::from(a), i16::from(b), i16::from(c));
    let p = ia + ib - ic;
    let (pa, pb, pc) = ((p - ia).abs(), (p - ib).abs(), (p - ic).abs());
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

/// `input` compressed as raw deflate at zlib's default level. Unless
/// `last`, it ends with a sync flush, on a byte boundary, so that the next
/// strip's data can follow; the last one ends the stream.
fn deflate(input: &[u8], last: bool) -> Result<Vec<u8>> {
    let mut compress = Compress::new(Compression::default(), false);
    let flush = if last {
        FlushCompress::Finish
    } else {
        FlushCompress::Sync
    };
    let mut out = Vec::with_capacity(input.len() / 2 + 1024);
    loop {
        let consumed = usize::try_from(compress.total_in()).unwrap_or(usize::MAX);
        if out.capacity() - out.len() < 1024 {
            out.reserve(out.capacity().max(64 * 1024));
        }
        let status = compress
            .compress_vec(&input[consumed.min(input.len())..], &mut out, flush)
            .map_err(std::io::Error::other)?;
        let all_in = compress.total_in() as usize == input.len();
        let done = match status {
            Status::StreamEnd => true,
            // A sync flush is complete once all input is in and the output
            // didn't fill up.
            Status::Ok | Status::BufError => !last && all_in && out.len() < out.capacity(),
        };
        if done {
            return Ok(out);
        }
    }
}

/// zlib's checksum of the uncompressed data.
struct Adler32 {
    a: u32,
    b: u32,
}

impl Default for Adler32 {
    fn default() -> Self {
        Self { a: 1, b: 0 }
    }
}

impl Adler32 {
    const MOD: u32 = 65_521;
    /// The most bytes before the sums must be reduced not to overflow.
    const NMAX: usize = 5552;

    fn update(&mut self, bytes: &[u8]) {
        for block in bytes.chunks(Self::NMAX) {
            for &byte in block {
                self.a += u32::from(byte);
                self.b += self.a;
            }
            self.a %= Self::MOD;
            self.b %= Self::MOD;
        }
    }

    fn finish(&self) -> u32 {
        (self.b << 16) | self.a
    }

    /// The checksum of two pieces of data one after the other, given the
    /// checksum of each and the length of the second, as zlib's
    /// `adler32_combine` works it out.
    fn combine(first: u32, second: u32, second_len: usize) -> u32 {
        let m = u64::from(Self::MOD);
        let rem = second_len as u64 % m;
        let (a1, b1) = (u64::from(first & 0xffff), u64::from(first >> 16));
        let (a2, b2) = (u64::from(second & 0xffff), u64::from(second >> 16));
        // The second's sums started from a = 1 and b = 0 instead of from
        // the first's: each of its bytes adds a1 - 1 more to a, and b gains
        // that for every byte.
        let a = (a1 + a2 + m - 1) % m;
        let b = (b1 + b2 + rem * a1 + m - rem) % m;
        ((b << 16) | a) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 16-bit RGB image `width` by `height` that compresses somewhat, as
    /// a picture does: smooth with some noise.
    fn picture(width: usize, height: usize) -> Vec<u8> {
        let mut seed = 1u32;
        let mut data = Vec::with_capacity(width * height * 6);
        for y in 0..height {
            for x in 0..width {
                for c in 0..3 {
                    seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                    let v = (x * 40 + y * 25 + c * 9000) as u32 + (seed >> 24);
                    data.extend_from_slice(&(v as u16).to_be_bytes());
                }
            }
        }
        data
    }

    fn encode(width: u32, height: u32, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut info = png::Info::with_size(width, height);
        info.color_type = png::ColorType::Rgb;
        info.bit_depth = png::BitDepth::Sixteen;
        let encoder = png::Encoder::with_info(&mut out, info).unwrap();
        let mut writer = encoder.write_header().unwrap();
        write_image_data(&mut writer, data, width as usize * 6, 6).unwrap();
        writer.finish().unwrap();
        out
    }

    fn decode(png: &[u8]) -> Vec<u8> {
        let mut reader = png::Decoder::new(std::io::Cursor::new(png))
            .read_info()
            .unwrap();
        let mut buf = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buf).unwrap();
        buf.truncate(info.buffer_size());
        buf
    }

    #[test]
    fn decodes_to_the_same_pixels() {
        // Many strips, a strip of one row, and a single strip.
        for (width, height) in [(700, 300), (100_000, 3), (5, 4), (1, 1)] {
            let data = picture(width, height);
            let png = encode(width as u32, height as u32, &data);
            assert_eq!(decode(&png), data, "{width}x{height}");
        }
    }

    #[test]
    fn about_as_small_as_the_png_crate_makes_it() {
        let (width, height) = (1000, 600);
        let data = picture(width, height);
        let ours = encode(width as u32, height as u32, &data).len();
        let mut theirs = Vec::new();
        let mut info = png::Info::with_size(width as u32, height as u32);
        info.color_type = png::ColorType::Rgb;
        info.bit_depth = png::BitDepth::Sixteen;
        let mut encoder = png::Encoder::with_info(&mut theirs, info).unwrap();
        encoder.set_compression(png::Compression::Balanced);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&data).unwrap();
        writer.finish().unwrap();
        assert!(
            ours * 1000 <= theirs.len() * 1005,
            "{ours} vs {}",
            theirs.len()
        );
    }

    #[test]
    fn checksum_matches_zlib() {
        // From RFC 1950's example and zlib.
        let mut adler = Adler32::default();
        adler.update(b"Wikipedia");
        assert_eq!(adler.finish(), 0x11E6_0398);
        let mut long = Adler32::default();
        long.update(&vec![0xff; 100_000]);
        let mut parts = Adler32::default();
        parts.update(&vec![0xff; 40_000]);
        parts.update(&vec![0xff; 60_000]);
        assert_eq!(long.finish(), parts.finish());
    }

    #[test]
    fn checksums_combine_as_one() {
        let data: Vec<u8> = (0..200_000u32).map(|i| (i * 7 + i / 13) as u8).collect();
        let mut whole = Adler32::default();
        whole.update(&data);
        for split in [0, 1, 5552, 65_521, 100_000, 200_000] {
            let (head, tail) = data.split_at(split);
            let (mut a, mut b) = (Adler32::default(), Adler32::default());
            a.update(head);
            b.update(tail);
            let combined = Adler32::combine(a.finish(), b.finish(), tail.len());
            assert_eq!(combined, whole.finish(), "split at {split}");
        }
    }
}
