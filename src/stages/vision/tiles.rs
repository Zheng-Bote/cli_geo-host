//! Sliding tiles and borrowed crops of the working image.

use crate::model::ImageData;
use image::GenericImageView;

/// Overlapping tile divisor: a tile is 1 / 1.75 of the image in each direction.
const TILE_DIVISOR_NUMERATOR: u64 = 4;
const TILE_DIVISOR_DENOMINATOR: u64 = 7;

/// Rectangle in pixels of the upright working image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tile {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Returns the whole image plus four overlapping tiles when the longer side exceeds the
/// model input.
pub fn tiles(width: u32, height: u32, model_input: u32) -> Vec<Tile> {
    if width == 0 || height == 0 {
        return Vec::new();
    }
    let full = Tile {
        x: 0,
        y: 0,
        width,
        height,
    };
    if width.max(height) <= model_input {
        return vec![full];
    }
    let tile_width = tile_span(width);
    let tile_height = tile_span(height);
    let right = width - tile_width;
    let bottom = height - tile_height;
    vec![
        full,
        Tile {
            x: 0,
            y: 0,
            width: tile_width,
            height: tile_height,
        },
        Tile {
            x: right,
            y: 0,
            width: tile_width,
            height: tile_height,
        },
        Tile {
            x: 0,
            y: bottom,
            width: tile_width,
            height: tile_height,
        },
        Tile {
            x: right,
            y: bottom,
            width: tile_width,
            height: tile_height,
        },
    ]
}

fn tile_span(length: u32) -> u32 {
    let scaled = (u64::from(length) * TILE_DIVISOR_NUMERATOR).div_ceil(TILE_DIVISOR_DENOMINATOR);
    (scaled as u32).clamp(1, length)
}

/// Borrowed view of a crop of an [`ImageData`] without copying the pixels.
pub struct CropView<'a> {
    image: &'a ImageData,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

impl<'a> CropView<'a> {
    /// Creates a view of `rect` inside `image`.
    pub fn new(image: &'a ImageData, x: u32, y: u32, width: u32, height: u32) -> Option<Self> {
        if width == 0 || height == 0 {
            return None;
        }
        let right = x.checked_add(width)?;
        let bottom = y.checked_add(height)?;
        if right > image.width() || bottom > image.height() {
            return None;
        }
        Some(Self {
            image,
            x,
            y,
            width,
            height,
        })
    }

    /// Creates a view of a tile inside `image`.
    pub fn from_tile(image: &'a ImageData, tile: Tile) -> Option<Self> {
        Self::new(image, tile.x, tile.y, tile.width, tile.height)
    }
}

impl GenericImageView for CropView<'_> {
    type Pixel = image::Rgb<u8>;

    fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    fn get_pixel(&self, x: u32, y: u32) -> Self::Pixel {
        let px = self.x.saturating_add(x);
        let py = self.y.saturating_add(y);
        match self.image.pixel(px, py) {
            Some([red, green, blue]) => image::Rgb([red, green, blue]),
            None => image::Rgb([0, 0, 0]),
        }
    }
}
