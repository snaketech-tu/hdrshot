//! Local SDR tiles for the Screenshots view. Only the loader threads do I/O.
//! Fixed slots cap disk use without a directory scan or a shared index.

use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Read;
use std::path::{Path, PathBuf};

use super::THUMB_BOX;

const SLOTS: u64 = 512;
const HEADER: usize = 8 + 4 + 4;
const MAX_SIZE: usize = HEADER + 4 * THUMB_BOX as usize * THUMB_BOX as usize + 8;

fn hash(value: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

pub(super) fn directory() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
    } else if cfg!(target_os = "macos") {
        std::env::home_dir()?.join("Library/Caches")
    } else {
        std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::home_dir().map(|p| p.join(".cache")))?
    };
    Some(base.join("hdrshot").join("thumbnails"))
}

fn slot(dir: &Path, path: &Path) -> PathBuf {
    dir.join(format!("{}.tile", hash(path) % SLOTS))
}

// Include the full path in the fingerprint so slot collisions only cost a miss.
// Bump the version if the preview rendering or tile format changes.
fn key(path: &Path) -> Option<u64> {
    let meta = fs::metadata(path).ok()?;
    Some(hash((
        1_u8,
        THUMB_BOX,
        path,
        meta.len(),
        meta.modified().ok()?,
        meta.created().ok(),
    )))
}

fn read(file: &Path, key: u64) -> Option<egui::ColorImage> {
    let mut bytes = Vec::new();
    fs::File::open(file)
        .ok()?
        .take(MAX_SIZE as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    let (data, checksum) = bytes.split_at_checked(bytes.len().checked_sub(8)?)?;
    if data.get(..8)? != key.to_le_bytes() || checksum != hash(data).to_le_bytes() {
        return None;
    }
    let width = u32::from_le_bytes(data.get(8..12)?.try_into().ok()?);
    let height = u32::from_le_bytes(data.get(12..HEADER)?.try_into().ok()?);
    if !(1..=THUMB_BOX).contains(&width)
        || !(1..=THUMB_BOX).contains(&height)
        || data.len() != HEADER + (width * height * 4) as usize
    {
        return None;
    }
    Some(egui::ColorImage::from_rgba_premultiplied(
        [width as usize, height as usize],
        &data[HEADER..],
    ))
}

fn save(file: &Path, key: u64, image: &egui::ColorImage) {
    let mut bytes = Vec::with_capacity(HEADER + image.pixels().len() * 4 + 8);
    bytes.extend(key.to_le_bytes());
    for side in image.resolution() {
        bytes.extend((side as u32).to_le_bytes());
    }
    for pixel in image.pixels() {
        bytes.extend(pixel.to_array());
    }
    bytes.extend(hash(bytes.as_slice()).to_le_bytes());
    let _ = crate::storage::write_atomic(file, &bytes);
}

pub(super) fn load(
    dir: Option<&Path>,
    path: &Path,
    decode: impl FnOnce() -> Option<egui::ColorImage>,
) -> Option<egui::ColorImage> {
    let Some((dir, stamp)) = dir.zip(key(path)) else {
        return decode();
    };
    let file = slot(dir, path);
    if let Some(image) = read(&file, stamp) {
        return Some(image);
    }
    let image = decode()?;
    if hdrshot_core::share::create_private_dir(dir).is_ok() && key(path) == Some(stamp) {
        save(&file, stamp, &image);
    }
    Some(image)
}

pub(super) fn forget(paths: &[PathBuf]) {
    if let Some(dir) = directory() {
        for path in paths {
            let _ = fs::remove_file(slot(&dir, path));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reuses_tiles_and_recovers_from_changes_and_corruption() {
        let dir = std::env::temp_dir().join(format!("hdrshot-tiles-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("shot");
        fs::write(&path, b"first").unwrap();
        let tile = egui::ColorImage::from_rgba_unmultiplied([1, 1], &[150, 100, 25, 128]);
        let load_tile = || load(Some(&dir), &path, || Some(tile.clone()));
        load_tile().unwrap();
        let hit = || load(Some(&dir), &path, || None);
        assert_eq!(hit().unwrap().pixels(), tile.pixels());
        fs::write(&path, b"replacement").unwrap();
        assert!(hit().is_none());
        load_tile().unwrap();
        let file = slot(&dir, &path);
        let mut bytes = fs::read(&file).unwrap();
        bytes[HEADER] ^= 1;
        fs::write(&file, bytes).unwrap();
        assert!(hit().is_none());
        load_tile().unwrap();
        assert!(hit().is_some());
        fs::remove_file(&path).unwrap();
        assert!(hit().is_none());
        fs::remove_file(file).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
