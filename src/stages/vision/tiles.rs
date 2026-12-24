//! Sliding tiles of the working image.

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
