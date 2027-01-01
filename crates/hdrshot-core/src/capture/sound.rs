//! The sound of a screenshot: a short, soft double click made in code, so no
//! sound file has to ship with the app, or a WAV file the user chose.
//! Windows only.

// Only screenshots, which need Windows, play it.
#![cfg_attr(not(windows), allow(dead_code, reason = "only used on Windows"))]

use std::path::Path;
#[cfg(windows)]
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// Whether the shutter sounds, as the setting says; read by the thread
/// that takes the screenshot.
static SHUTTER: AtomicBool = AtomicBool::new(false);

/// The user's own sound, kept in memory so that it plays at once; `None`
/// for the built-in one.
static OWN: Mutex<Option<Arc<[u16]>>> = Mutex::new(None);

/// The largest sound file taken: about a minute in CD quality, as the whole
/// file stays in memory.
const MAX_SIZE: u64 = 10_000_000;

/// Samples per second of the sound.
const RATE: u32 = 22_050;

/// Turns the shutter sound on or off.
pub fn set_shutter(on: bool) {
    SHUTTER.store(on, Ordering::Relaxed);
}

/// Plays the WAV file `path` instead of the built-in sound from now on, or
/// the built-in one again with `None`. The file is read now: call this
/// again when it changed. When it can't be used, says why and goes back to
/// the built-in sound.
pub fn set_file(path: Option<&Path>) -> Result<(), String> {
    let sound = path.map(read_wav).transpose();
    let mut own = OWN.lock().unwrap_or_else(PoisonError::into_inner);
    match sound {
        Ok(sound) => {
            *own = sound;
            Ok(())
        }
        Err(e) => {
            *own = None;
            Err(e)
        }
    }
}

/// The WAV file `path`, if Windows can play it.
fn read_wav(path: &Path) -> Result<Arc<[u16]>, String> {
    let name = || path.file_name().unwrap_or_default().to_string_lossy();
    let unreadable = |e: std::io::Error| format!("Can't read {}: {e}", path.display());
    let size = std::fs::metadata(path).map_err(unreadable)?.len();
    if size > MAX_SIZE {
        return Err(format!("{} is too long; choose one under 10 MB", name()));
    }
    let bytes = std::fs::read(path).map_err(unreadable)?;
    let Some((format, sound)) = parts(&bytes) else {
        return Err(format!("{} isn't a WAV file with sound in it", name()));
    };
    if !consistent(&format) || !playable(&format) {
        return Err(format!(
            "Windows can't play the sound in {}; save it as a PCM WAV file",
            name()
        ));
    }
    Ok(aligned(&file(&format, sound)))
}

/// The format and the sound in `bytes`, if they are a WAV file with both.
///
/// Windows trusts the sizes in a WAV file, even past its end, and loses its
/// way after a part of odd length. So it never gets the file itself, but a
/// new one of these two (see [`file`]), whose sizes are right.
fn parts(bytes: &[u8]) -> Option<(Vec<u8>, &[u8])> {
    if !bytes.starts_with(b"RIFF") || bytes.get(8..12)? != b"WAVE" {
        return None;
    }
    let mut format = None;
    let mut rest = &bytes[12..];
    loop {
        let (name, after) = rest.split_first_chunk::<4>()?;
        let (size, content) = after.split_first_chunk()?;
        let size = u32::from_le_bytes(*size) as usize;
        match name {
            b"fmt " if format.is_none() => format = Some(checked_format(content.get(..size)?)?),
            b"data" => {
                // Some tools count wrong, or never fill the size in.
                let sound = content.get(..size).filter(|s| !s.is_empty());
                let sound = sound.unwrap_or(content);
                return format.filter(|_| !sound.is_empty()).map(|f| (f, sound));
            }
            _ => {}
        }
        // Parts start at even places.
        rest = content.get(size.checked_add(size % 2)?..)?;
    }
}

/// Formats of plain samples, by the number a WAV file's format starts with.
const PCM: u16 = 1;
const FLOAT: u16 = 3;
/// PCM or float, with more about the channels and bits.
const EXTENSIBLE: u16 = 0xfffe;

/// The 16-bit number at `at`, in a format long enough.
fn number(format: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([format[at], format[at + 1]])
}

/// The format in a WAV file's `fmt ` part, as Windows plays it, if all that
/// it says it has is there.
fn checked_format(part: &[u8]) -> Option<Vec<u8>> {
    /// Before the count of the bytes that follow for some formats.
    const PLAIN: usize = 16;
    let mut format = part.get(..PLAIN)?.to_vec();
    let kind = number(&format, 0);
    if [PCM, FLOAT, EXTENSIBLE].contains(&kind) {
        // Bytes per second, which follow from the samples per second and
        // the bytes per sample, but are wrong in some files.
        let rate = u32::from_le_bytes(*format[4..].first_chunk()?);
        let bytes = rate.checked_mul(number(&format, 12).into())?;
        format[8..12].copy_from_slice(&bytes.to_le_bytes());
    }
    if kind == PCM {
        return Some(format);
    }
    // Nothing follows for float either, and Windows plays none with more.
    let more = match part.get(PLAIN..PLAIN + 2) {
        Some(more) if kind != FLOAT => number(more, 0),
        _ => 0,
    };
    let more = part
        .get(PLAIN + 2..)
        .unwrap_or_default()
        .get(..more.into())?;
    // Windows finds no sound after an odd number of them.
    let even = u16::try_from(more.len().next_multiple_of(2)).ok()?;
    format.extend_from_slice(&even.to_le_bytes());
    format.extend_from_slice(more);
    format.resize(PLAIN + 2 + usize::from(even), 0);
    if kind == EXTENSIBLE && even >= 2 {
        // How many of the bits are used, such as 20 of 24: Windows plays
        // only some of these, and all of them when told that all are.
        format.copy_within(14..16, PLAIN + 2);
    }
    Some(format)
}

/// Whether a `format` adds up. Windows says it can play some that don't, but
/// stays silent: those with no bytes per second, as ffmpeg writes for MP3
/// when not given any, and plain samples of more than 32 bits, float ones
/// of fewer too, or of another size than their channels and bits make.
fn consistent(format: &[u8]) -> bool {
    let [channels, size, bits] = [2, 12, 14].map(|at| u32::from(number(format, at)));
    let kind = number(format, 0);
    // An extensible one names its real kind further on.
    let float = kind == FLOAT || (kind == EXTENSIBLE && format.get(24..26) == Some(&[3, 0]));
    let plain = [PCM, FLOAT, EXTENSIBLE].contains(&kind);
    format[8..12] != [0; 4]
        && (!plain || (bits <= 32 && channels * bits == size * 8))
        && (!float || bits == 32)
}

/// A WAV file of `sound` in `format`.
fn file(format: &[u8], sound: &[u8]) -> Vec<u8> {
    let padded = |part: &[u8]| part.len() + part.len() % 2;
    let size = 4 + 8 + padded(format) + 8 + padded(sound);
    let mut out = Vec::with_capacity(8 + size);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(size as u32).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    for (name, part) in [(b"fmt ", format), (b"data", sound)] {
        out.extend_from_slice(name);
        out.extend_from_slice(&(part.len() as u32).to_le_bytes());
        out.extend_from_slice(part);
        out.resize(out.len() + part.len() % 2, 0);
    }
    out
}

/// Whether Windows can play sound of this `format`, as a WAV file holds it.
fn playable(format: &[u8]) -> bool {
    #[cfg(windows)]
    return imp::playable(format);
    #[cfg(not(windows))]
    {
        let _ = format;
        true
    }
}

/// `bytes` in 16-bit units, aligned as Windows wants a sound.
fn aligned(bytes: &[u8]) -> Arc<[u16]> {
    bytes
        .chunks(2)
        .map(|pair| u16::from_ne_bytes([pair[0], pair.get(1).copied().unwrap_or(0)]))
        .collect()
}

/// Plays the shutter sound, if on, without waiting for it to end.
pub fn shutter() {
    if SHUTTER.load(Ordering::Relaxed) {
        play();
    }
}

/// Plays the sound whether on or not, so that the user can hear the one
/// chosen, without waiting for it to end. Cuts short one still playing.
pub fn play() {
    #[cfg(windows)]
    {
        static BUILT_IN: LazyLock<Arc<[u16]>> = LazyLock::new(|| aligned(&shutter_wav()));
        let own = OWN.lock().unwrap_or_else(PoisonError::into_inner).clone();
        imp::play(own.unwrap_or_else(|| BUILT_IN.clone()));
    }
}

/// The shutter sound as a WAV file: 16-bit mono PCM, two quiet clicks,
/// like a camera's mirror and shutter, about a tenth of a second long.
pub fn shutter_wav() -> Vec<u8> {
    let length = RATE as usize / 10;
    // A fixed seed, so the sound is the same every time.
    let mut seed = 0x2545_f491_u32;
    let mut noise = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32 * 2.0 - 1.0
    };
    let click = |t: f32, noise: f32| {
        if t < 0.0 {
            return 0.0;
        }
        // Mostly noise, for a click rather than a beep, over a low knock,
        // both dying away within a few milliseconds.
        let knock = (t * 1_400.0 * std::f32::consts::TAU).sin() * (-t / 0.006).exp();
        0.7 * noise * (-t / 0.002).exp() + 0.3 * knock
    };
    let samples = (0..length).map(|i| {
        let t = i as f32 / RATE as f32;
        let n = noise();
        let value = click(t, n) + 0.6 * click(t - 0.045, n);
        // Soft: well below full scale.
        (value * 0.3 * f32::from(i16::MAX)) as i16
    });
    wav(RATE, samples)
}

/// A WAV file of 16-bit mono `samples` at `rate` samples per second.
fn wav(rate: u32, samples: impl Iterator<Item = i16>) -> Vec<u8> {
    let mut format = Vec::with_capacity(16);
    // PCM, one channel.
    format.extend_from_slice(&1u16.to_le_bytes());
    format.extend_from_slice(&1u16.to_le_bytes());
    format.extend_from_slice(&rate.to_le_bytes());
    // Bytes per second, bytes per sample and bits per sample.
    format.extend_from_slice(&(rate * 2).to_le_bytes());
    format.extend_from_slice(&2u16.to_le_bytes());
    format.extend_from_slice(&16u16.to_le_bytes());
    let sound: Vec<u8> = samples.flat_map(i16::to_le_bytes).collect();
    file(&format, &sound)
}

#[cfg(windows)]
mod imp {
    use std::sync::{Arc, Mutex, PoisonError};

    use windows::Win32::Media::Audio::{
        PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT, WAVE_FORMAT_QUERY, WAVE_MAPPER,
        WAVEFORMATEX, waveOutOpen,
    };
    use windows::core::PCWSTR;

    /// What `waveOutOpen` says to a format no codec takes, and to one that
    /// makes no sense, such as with no channels.
    const BAD_FORMAT: [u32; 2] = [32, 11];

    /// Only `false` when Windows says so, not when there is nothing to play
    /// sound on right now.
    pub fn playable(format: &[u8]) -> bool {
        // Aligned for the struct, and with room after the format: plain ones
        // leave out its last field, and a codec may read all that its
        // format should have, such as the 32 bytes of ADPCM.
        let mut buffer = vec![0u64; (format.len() + 64).div_ceil(8)];
        // SAFETY: copies into the larger buffer, which lives for the call.
        // That only asks whether the format could be played.
        let answer = unsafe {
            std::ptr::copy_nonoverlapping(
                format.as_ptr(),
                buffer.as_mut_ptr().cast(),
                format.len(),
            );
            waveOutOpen(
                None,
                WAVE_MAPPER,
                buffer.as_ptr().cast::<WAVEFORMATEX>(),
                None,
                None,
                WAVE_FORMAT_QUERY,
            )
        };
        !BAD_FORMAT.contains(&answer)
    }

    /// The sound playing and the one before, which Windows may still be
    /// letting go of.
    static PLAYING: Mutex<[Option<Arc<[u16]>>; 2]> = Mutex::new([None, None]);

    /// Starts `wav`, in place of a sound still playing.
    pub fn play(wav: Arc<[u16]>) {
        let mut playing = PLAYING.lock().unwrap_or_else(PoisonError::into_inner);
        // SAFETY: with SND_MEMORY the pointer is to a whole WAV file in
        // memory. It plays from there after the call returns, so it is kept
        // until two other sounds took its place.
        unsafe {
            let _ = PlaySoundW(
                PCWSTR(wav.as_ptr()),
                None,
                SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
            );
        }
        if !(playing[0].as_ref()).is_some_and(|last| Arc::ptr_eq(last, &wav)) {
            playing[1] = playing[0].replace(wav);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shutter_is_a_short_wav() {
        let wav = shutter_wav();
        let u16_at = |i: usize| u16::from_le_bytes([wav[i], wav[i + 1]]);
        let u32_at = |i: usize| u32::from_le_bytes([wav[i], wav[i + 1], wav[i + 2], wav[i + 3]]);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(u32_at(4) as usize, wav.len() - 8);
        assert_eq!(&wav[8..16], b"WAVEfmt ");
        assert_eq!(u32_at(16), 16);
        assert_eq!((u16_at(20), u16_at(22)), (1, 1));
        assert_eq!(u32_at(24), RATE);
        assert_eq!(u32_at(28), RATE * 2);
        assert_eq!((u16_at(32), u16_at(34)), (2, 16));
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(u32_at(40) as usize, wav.len() - 44);
        // A tenth of a second.
        assert_eq!(wav.len() - 44, RATE as usize / 10 * 2);
        assert_eq!(wav.len() % 2, 0);
    }

    /// What Windows would get for `bytes`.
    fn rebuilt(bytes: &[u8]) -> Option<Vec<u8>> {
        parts(bytes).map(|(format, sound)| file(&format, sound))
    }

    #[test]
    fn takes_only_wav_files_with_sound() {
        let wav = shutter_wav();
        assert_eq!(rebuilt(&wav).as_ref(), Some(&wav));
        assert_eq!(rebuilt(b""), None);
        assert_eq!(rebuilt(b"RIFF"), None);
        assert_eq!(rebuilt(b"ID3 an MP3 file renamed to WAV"), None);
        assert_eq!(rebuilt(&wav[..44]), None);
        assert_eq!(rebuilt(&wav[..30]), None);
        let mut endless = wav;
        endless[16..20].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(rebuilt(&endless), None);
    }

    #[test]
    fn windows_gets_only_the_format_and_the_sound() {
        let wav = shutter_wav();
        // Windows doesn't skip the byte after a part of odd length, so it
        // would find no sound after this one.
        let odd = b"LIST\x03\0\0\0abc\0";
        let first = [&wav[..12], odd, &wav[12..]].concat();
        let between = [&wav[..36], odd, &wav[36..]].concat();
        let after = [&wav[..], odd].concat();
        // Of two formats, the first counts.
        let twice = [&wav[..36], b"fmt \x10\0\0\0", &[7; 16], &wav[36..]].concat();
        for bytes in [first, between, after, twice] {
            assert_eq!(rebuilt(&bytes).as_ref(), Some(&wav));
        }
    }

    #[test]
    fn sizes_are_set_to_what_is_there() {
        let wav = shutter_wav();
        // Cut short, never filled in, and counting the whole file.
        let short = wav[..wav.len() - 101].to_vec();
        let mut streamed = wav.clone();
        streamed[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        streamed[40..44].copy_from_slice(&0u32.to_le_bytes());
        let mut whole = wav.clone();
        whole[4..8].copy_from_slice(&(wav.len() as u32).to_le_bytes());
        for bytes in [short, streamed, whole] {
            let made = rebuilt(&bytes).unwrap();
            let number = |at: usize| u32::from_le_bytes(*made[at..].first_chunk().unwrap());
            assert_eq!(number(4) as usize, made.len() - 8);
            assert_eq!(number(40) as usize, bytes.len() - 44);
            assert_eq!(made[44..bytes.len()], bytes[44..]);
            assert_eq!(made.len() % 2, 0);
        }
    }

    #[test]
    fn a_format_has_all_it_says() {
        let plain = &shutter_wav()[20..36];
        assert_eq!(checked_format(&plain[..15]), None);
        // Nothing more for PCM, and for float only that it is nothing.
        let float = [&[3, 0], &plain[2..]].concat();
        let none = [&float[..], &[0, 0]].concat();
        for more in [&[][..], &[0], &[0, 0], &[1, 0, 5], &[0xff, 0xff]] {
            let part = |plain: &[u8]| checked_format(&[plain, more].concat());
            assert_eq!(part(plain).as_deref(), Some(plain));
            assert_eq!(part(&float).as_ref(), Some(&none));
        }
        let adpcm = [&[2, 0], &plain[2..]].concat();
        let with = |more: &[u8]| [&adpcm[..], more].concat();
        assert_eq!(checked_format(&adpcm), Some(with(&[0, 0])));
        let some = with(&[2, 0, 5, 6]);
        assert_eq!(checked_format(&some).as_ref(), Some(&some));
        assert_eq!(checked_format(&with(&[2, 0, 5, 6, 7, 8])), Some(some));
        assert_eq!(checked_format(&with(&[0xff, 0xff, 5, 6])), None);
        assert_eq!(checked_format(&with(&vec![0xff; 0x1_0001])), None);
        // Filled up to an even number.
        let odd = checked_format(&with(&[3, 0, 5, 6, 7]));
        assert_eq!(odd, Some(with(&[4, 0, 5, 6, 7, 0])));
    }

    #[test]
    fn all_bits_count_as_used() {
        let mut format = shutter_wav()[20..36].to_vec();
        format[..2].copy_from_slice(&EXTENSIBLE.to_le_bytes());
        // 12 of the 16 bits.
        let with = |used: u8| [&format[..], &[4, 0, used, 0, 4, 0]].concat();
        assert_eq!(checked_format(&with(12)), Some(with(16)));
        // Too short to say.
        let short = [&format[..], &[0, 0]].concat();
        assert_eq!(checked_format(&short).as_ref(), Some(&short));
    }

    #[test]
    fn formats_add_up() {
        let plain = shutter_wav()[20..36].to_vec();
        let changed = |at: usize, to: u8| {
            let mut format = plain.clone();
            format[at] = to;
            format
        };
        // The bytes per second are worked out again.
        assert_eq!(checked_format(&changed(8, 1)).as_ref(), Some(&plain));
        assert!(consistent(&plain));
        // Samples of 4 bytes, and of 12 bits in 2 bytes.
        assert!(!consistent(&changed(12, 4)));
        assert!(!consistent(&changed(14, 12)));
        // Not known for the others, such as ADPCM.
        assert!(consistent(&[&[2, 0], &changed(12, 4)[2..]].concat()));
        // MP3 without its bytes per second.
        let mp3 = |rate: &[u8]| [&[0x55, 0], &plain[2..8], rate, &[1, 0, 0, 0]].concat();
        assert!(consistent(&mp3(&[0x80, 0x3e, 0, 0])));
        assert!(!consistent(&mp3(&[0; 4])));
        let float = |bytes: u8, bits: u8| {
            let mut format = changed(12, bytes);
            (format[0], format[14]) = (3, bits);
            format
        };
        assert!(consistent(&float(4, 32)));
        assert!(!consistent(&float(8, 64)));
        assert!(!consistent(&float(2, 16)));
        let extensible = |kind: u8| {
            let more = [22, 0, 16, 0, 4, 0, 0, 0, kind, 0];
            [&[0xfe, 0xff], &plain[2..], &more].concat()
        };
        assert!(consistent(&extensible(1)));
        assert!(!consistent(&extensible(3)));
    }

    #[cfg(windows)]
    #[test]
    fn plays_pcm() {
        let wav = shutter_wav();
        assert!(playable(&wav[20..36]));
    }

    #[test]
    fn a_sound_that_cant_be_read_leaves_the_built_in_one() {
        let dir = std::env::temp_dir().join(format!("hdrshot-sound-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (good, bad) = (dir.join("a.wav"), dir.join("b.wav"));
        std::fs::write(&good, shutter_wav()).unwrap();
        std::fs::write(&bad, "text").unwrap();
        let own = || OWN.lock().unwrap().is_some();
        assert_eq!(set_file(Some(&good)), Ok(()));
        assert!(own());
        assert!(set_file(Some(&bad)).unwrap_err().contains("b.wav"));
        assert!(!own());
        assert!(set_file(Some(&dir.join("c.wav"))).is_err());
        assert_eq!(set_file(None), Ok(()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn shutter_is_soft_and_dies_away() {
        let wav = shutter_wav();
        let samples: Vec<i16> = wav[44..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| i16::from_le_bytes(*pair))
            .collect();
        let peak = samples.iter().map(|s| s.unsigned_abs()).max().unwrap();
        assert!(peak > 1000, "audible, peak {peak}");
        assert!(peak < i16::MAX as u16 / 2, "soft, peak {peak}");
        // Silent by the end, so it doesn't stop with a click of its own.
        let tail = samples[samples.len() - 100..]
            .iter()
            .map(|s| s.unsigned_abs());
        assert!(tail.max().unwrap() < 50);
        assert_eq!(shutter_wav(), wav);
    }
}
