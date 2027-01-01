//! Cutting a part out of an image, as it is: the pixels kept are not
//! changed, so a cropped HDR image keeps its brightness.

use std::fmt;
use std::str::FromStr;

use crate::decode::ScRgbImage;

/// The part of an image to keep, in its pixels: `width`×`height` from
/// `x`, `y` (the top left corner is 0, 0).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Crop {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Why a [`Crop`] can't be used.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CropError {
    #[error("give the area to keep as X,Y,WIDTH,HEIGHT in pixels, e.g. 100,50,1920,1080")]
    Syntax,
    #[error("the area to keep needs a width and a height of at least 1 pixel")]
    Empty,
    #[error("the area to keep lies outside the {0}x{1} image")]
    Outside(u32, u32),
}

impl Crop {
    /// The part of this area that lies inside an image `width`×`height`,
    /// so an area reaching past an edge stops at it.
    ///
    /// # Errors
    /// [`CropError::Empty`] for an area without width or height, and
    /// [`CropError::Outside`] when none of it is inside the image.
    pub fn within(self, width: u32, height: u32) -> Result<Self, CropError> {
        if self.width == 0 || self.height == 0 {
            return Err(CropError::Empty);
        }
        let right = self.x.saturating_add(self.width).min(width);
        let bottom = self.y.saturating_add(self.height).min(height);
        if self.x >= right || self.y >= bottom {
            return Err(CropError::Outside(width, height));
        }
        Ok(Self {
            width: right - self.x,
            height: bottom - self.y,
            ..self
        })
    }
}

impl FromStr for Crop {
    type Err = CropError;

    /// Reads `X,Y,WIDTH,HEIGHT`, such as `100,50,1920,1080`.
    fn from_str(s: &str) -> Result<Self, CropError> {
        let numbers: Vec<u32> = s
            .split(',')
            .map(|n| n.trim().parse().map_err(|_| CropError::Syntax))
            .collect::<Result<_, _>>()?;
        let [x, y, width, height] = numbers[..] else {
            return Err(CropError::Syntax);
        };
        if width == 0 || height == 0 {
            return Err(CropError::Empty);
        }
        Ok(Self {
            x,
            y,
            width,
            height,
        })
    }
}

impl fmt::Display for Crop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{},{},{},{}", self.x, self.y, self.width, self.height)
    }
}

/// The part `area` of `image`, which must lie inside it (see
/// [`Crop::within`]). Pixels, alpha and what the image is (HDR, its SDR
/// white) are kept as they are.
pub fn crop(image: &ScRgbImage, area: Crop) -> ScRgbImage {
    let (x, y) = (area.x as usize, area.y as usize);
    let (width, height) = (area.width as usize, area.height as usize);
    let stride = image.width as usize;
    let rows = |pixels_per_row: usize| (y..y + height).map(move |row| row * pixels_per_row + x);
    let pixels = rows(stride)
        .flat_map(|start| image.pixels[start..start + width].iter().copied())
        .collect();
    let alpha = image.alpha.as_ref().map(|alpha| {
        rows(stride)
            .flat_map(|start| alpha[start..start + width].iter().copied())
            .collect()
    });
    ScRgbImage {
        width: area.width,
        height: area.height,
        pixels,
        alpha,
        hdr: image.hdr,
        sdr_white: image.sdr_white,
        screen_white: image.screen_white,
    }
}

/// The file name, without extension, that the outputs of a cropped image
/// are named from: the input's `stem` with `_crop`, and without an `_hdr`
/// or `_sdr` it had as an image made by hdrshot, so cropping `shot_hdr.png`
/// saves `shot_crop_hdr.png` rather than `shot_hdr_crop_hdr.png`.
pub fn cropped_stem(stem: &str) -> String {
    // Without the number of a second file made by hdrshot, as in
    // `shot_hdr (2)`; the number of a second screenshot, as in `shot (2)`,
    // stays, so it doesn't get the crop name of the first.
    let stem = stem
        .strip_suffix(')')
        .and_then(|s| s.rsplit_once(" ("))
        .filter(|(base, n)| {
            !n.is_empty()
                && n.bytes().all(|b| b.is_ascii_digit())
                && ["_hdr", "_sdr", CROP_ENDING]
                    .iter()
                    .any(|e| base.ends_with(e))
        })
        .map_or(stem, |(base, _)| base);
    let base = stem
        .strip_suffix("_hdr")
        .or_else(|| stem.strip_suffix("_sdr"))
        .filter(|base| !base.is_empty())
        .unwrap_or(stem);
    format!("{base}{CROP_ENDING}")
}

/// Whether `path` is named like an image hdrshot made: ending in `_hdr`
/// or `_sdr`, maybe with the number of a second file, as in `shot_hdr (2)`.
pub fn made_by_hdrshot(path: &std::path::Path) -> bool {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    let base = stem
        .strip_suffix(')')
        .and_then(|s| s.rsplit_once(" ("))
        .map_or(stem, |(base, _)| base);
    base.ends_with("_hdr") || base.ends_with("_sdr")
}

/// What [`cropped_stem`] puts at the end of a name.
pub const CROP_ENDING: &str = "_crop";

#[cfg(test)]
mod tests {
    use super::*;

    const fn area(x: u32, y: u32, width: u32, height: u32) -> Crop {
        Crop {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn reads_and_writes_x_y_width_height() {
        assert_eq!("100,50,1920,1080".parse(), Ok(area(100, 50, 1920, 1080)));
        assert_eq!(" 0, 0 ,8,9".parse(), Ok(area(0, 0, 8, 9)));
        assert_eq!(area(1, 2, 3, 4).to_string(), "1,2,3,4");
        assert_eq!("1,2,3".parse::<Crop>(), Err(CropError::Syntax));
        assert_eq!("1,2,3,4,5".parse::<Crop>(), Err(CropError::Syntax));
        assert_eq!("-1,2,3,4".parse::<Crop>(), Err(CropError::Syntax));
        assert_eq!("a,b,c,d".parse::<Crop>(), Err(CropError::Syntax));
        assert_eq!("1,2,0,4".parse::<Crop>(), Err(CropError::Empty));
    }

    #[test]
    fn areas_stop_at_the_edges() {
        assert_eq!(area(2, 3, 4, 5).within(10, 10), Ok(area(2, 3, 4, 5)));
        assert_eq!(area(8, 8, 100, 100).within(10, 10), Ok(area(8, 8, 2, 2)));
        assert_eq!(
            area(0, 0, u32::MAX, u32::MAX).within(10, 7),
            Ok(area(0, 0, 10, 7))
        );
        assert_eq!(
            area(10, 0, 5, 5).within(10, 10),
            Err(CropError::Outside(10, 10))
        );
        assert_eq!(area(0, 0, 0, 5).within(10, 10), Err(CropError::Empty));
    }

    #[test]
    fn keeps_the_pixels_as_they_are() {
        // 4×3, each pixel numbered by its place; alpha the same.
        let pixels: Vec<[f32; 3]> = (0..12).map(|i| [i as f32 * 10.0, 0.5, 0.0]).collect();
        let image = ScRgbImage {
            alpha: Some((0..12).map(|i| i as f32 / 12.0).collect()),
            hdr: true,
            sdr_white: Some(203.0),
            screen_white: Some(240.0),
            ..ScRgbImage::new(4, 3, pixels)
        };
        let part = crop(&image, area(1, 1, 2, 2));
        assert_eq!((part.width, part.height), (2, 2));
        let numbers: Vec<f32> = part.pixels.iter().map(|p| p[0] / 10.0).collect();
        assert_eq!(numbers, [5.0, 6.0, 9.0, 10.0]);
        assert_eq!(
            part.alpha,
            Some(vec![5.0 / 12.0, 6.0 / 12.0, 9.0 / 12.0, 10.0 / 12.0])
        );
        assert!(part.hdr);
        assert_eq!(part.sdr_white, Some(203.0));
        assert_eq!(part.screen_white, Some(240.0));
        assert_eq!(crop(&image, area(0, 0, 4, 3)).pixels, image.pixels);
    }

    #[test]
    fn cropped_files_are_named_after_the_image() {
        assert_eq!(cropped_stem("shot"), "shot_crop");
        assert_eq!(cropped_stem("shot_hdr"), "shot_crop");
        assert_eq!(cropped_stem("shot_sdr"), "shot_crop");
        assert_eq!(cropped_stem("_hdr"), "_hdr_crop");
        // Never the name of the crop itself, which would be replaced.
        assert_eq!(cropped_stem("shot_crop_hdr"), "shot_crop_crop");
        assert_eq!(cropped_stem("shot_crop_hdr (2)"), "shot_crop_crop");
        assert_eq!(cropped_stem("shot_hdr (12)"), "shot_crop");
        assert_eq!(cropped_stem("Game (2)"), "Game (2)_crop");
        assert_eq!(cropped_stem("Game (x)"), "Game (x)_crop");
    }
}
