//! Local SDR tiles for the Screenshots view, one file for each screenshot.
//! Only the loader threads do I/O. Past [`LIMIT`] the tiles used longest ago
//! are deleted, checked every [`TRIM_EVERY`] new tiles.

use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

use super::THUMB_BOX;

/// How many tiles are kept: about 170 MB of 16:9 ones, 300 MB of square ones.
const LIMIT: usize = 512;
const TRIM_EVERY: usize = 32;
/// After this long, a tile still being written was left by a copy of
/// hdrshot that quit meanwhile.
const ABANDONED: Duration = Duration::from_hours(1);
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

fn tile_file(dir: &Path, path: &Path) -> PathBuf {
    dir.join(format!("{:016x}.tile", hash(path)))
}

/// Notes that the tile `file` was used now, for [`trim`].
fn touch(file: &Path) {
    if let Ok(file) = fs::OpenOptions::new().write(true).open(file) {
        let _ = file.set_modified(SystemTime::now());
    }
}

/// Deletes the tiles used longest ago beyond `limit`, and files left
/// half-written.
fn trim(dir: &Path, limit: usize) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut tiles = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(used) = entry.metadata().and_then(|m| m.modified()) else {
            continue;
        };
        match path.extension().and_then(|e| e.to_str()) {
            Some("tile") => tiles.push((used, path)),
            Some("tmp") if used.elapsed().is_ok_and(|age| age > ABANDONED) => {
                let _ = fs::remove_file(path);
            }
            _ => {}
        }
    }
    tiles.sort_unstable();
    for (_, path) in &tiles[..tiles.len().saturating_sub(limit)] {
        let _ = fs::remove_file(path);
    }
}

// Include the full path in the fingerprint, so two paths with the same file
// name only cost a miss.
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

/// The tiles on disk, shared by the loader's threads.
pub(super) struct Cache {
    dir: Option<PathBuf>,
    limit: usize,
    /// How many tiles were saved since it was opened.
    saved: AtomicUsize,
}

impl Cache {
    pub(super) fn open() -> Self {
        Self::at(directory(), LIMIT)
    }

    const fn at(dir: Option<PathBuf>, limit: usize) -> Self {
        Self {
            dir,
            limit,
            saved: AtomicUsize::new(0),
        }
    }

    /// The tile of the image `path`, from `decode` if it isn't on disk.
    pub(super) fn load(
        &self,
        path: &Path,
        decode: impl FnOnce() -> Option<egui::ColorImage>,
    ) -> Option<egui::ColorImage> {
        let Some((dir, stamp)) = self.dir.as_deref().zip(key(path)) else {
            return decode();
        };
        let file = tile_file(dir, path);
        if let Some(image) = read(&file, stamp) {
            touch(&file);
            return Some(image);
        }
        let image = decode()?;
        if hdrshot_core::share::create_private_dir(dir).is_ok() && key(path) == Some(stamp) {
            save(&file, stamp, &image);
            let saved = self.saved.fetch_add(1, Ordering::Relaxed);
            if saved.is_multiple_of(TRIM_EVERY) {
                trim(dir, self.limit);
            }
        }
        Some(image)
    }
}

/// Deletes the tiles of `paths`, which were deleted.
pub(super) fn forget(dir: &Path, paths: &[PathBuf]) {
    for path in paths {
        let _ = fs::remove_file(tile_file(dir, path));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reuses_tiles_and_recovers_from_changes_and_corruption() {
        let dir = std::env::temp_dir().join(format!("hdrshot-tiles-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let cache = Cache::at(Some(dir.clone()), LIMIT);
        let path = dir.join("shot");
        fs::write(&path, b"first").unwrap();
        let tile = egui::ColorImage::from_rgba_unmultiplied([1, 1], &[150, 100, 25, 128]);
        let load_tile = || cache.load(&path, || Some(tile.clone()));
        load_tile().unwrap();
        let hit = || cache.load(&path, || None);
        assert_eq!(hit().unwrap().pixels(), tile.pixels());
        fs::write(&path, b"replacement").unwrap();
        assert!(hit().is_none());
        load_tile().unwrap();
        let file = tile_file(&dir, &path);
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

    #[test]
    fn stays_bounded_and_forgets_deleted_files() {
        let dir = std::env::temp_dir().join(format!("hdrshot-bound-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let cache = Cache::at(Some(dir.clone()), 10);
        let tile = egui::ColorImage::from_rgba_unmultiplied([1, 1], &[150, 100, 25, 255]);
        let paths: Vec<_> = (0..100).map(|i| dir.join(format!("shot {i}"))).collect();
        for path in &paths {
            fs::write(path, b"shot").unwrap();
            cache.load(path, || Some(tile.clone())).unwrap();
        }
        let tiles = || paths.iter().filter(|p| tile_file(&dir, p).exists()).count();
        assert!(
            (10..10 + TRIM_EVERY).contains(&tiles()),
            "{} tiles",
            tiles()
        );
        let last = &paths[99];
        assert!(cache.load(last, || None).is_some());
        forget(&dir, std::slice::from_ref(last));
        assert!(cache.load(last, || None).is_none());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn keeps_the_tiles_used_last() {
        let dir = std::env::temp_dir().join(format!("hdrshot-trim-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let cache = Cache::at(Some(dir.clone()), LIMIT);
        let tile = egui::ColorImage::from_rgba_unmultiplied([1, 1], &[150, 100, 25, 255]);
        let paths: Vec<_> = (0..40).map(|i| dir.join(format!("shot {i}"))).collect();
        let hit = |path: &PathBuf| cache.load(path, || None).is_some();
        let hour = Duration::from_hours(1);
        let start = SystemTime::now() - 100 * hour;
        for (path, i) in paths.iter().zip(0..) {
            fs::write(path, b"shot").unwrap();
            cache.load(path, || Some(tile.clone())).unwrap();
            let file = fs::File::options().write(true).open(tile_file(&dir, path));
            file.unwrap().set_modified(start + i * hour).unwrap();
        }
        // Each has its own tile; using the oldest one keeps it.
        assert!(hit(&paths[0]));
        let half_written = [dir.join(".old.tmp"), dir.join(".new.tmp")];
        for file in &half_written {
            fs::write(file, b"").unwrap();
        }
        let old = fs::File::options().write(true).open(&half_written[0]);
        old.unwrap().set_modified(start).unwrap();
        trim(&dir, 10);
        let kept: Vec<_> = (0..40).filter(|&i| hit(&paths[i])).collect();
        assert_eq!(kept, [vec![0], (31..40).collect()].concat());
        assert_eq!(half_written.map(|f| f.exists()), [false, true]);
        assert!(paths.iter().all(|p| p.exists()));
        fs::remove_dir_all(dir).unwrap();
    }
}
