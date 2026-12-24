use super::ports::{Stage, StageContext, StageError};
use crate::model::{CropView, Document, DuplicatesRecord, Fingerprint, ImageData, StageId, Status};
use image::imageops::FilterType;
use sha2::{Digest, Sha256};

const DHASH_WIDTH: u32 = 9;
const DHASH_HEIGHT: u32 = 8;
const MIN_RANGE: u32 = 8 * 10_000;

/// The `duplicate` stage: computes the in-memory fingerprint and marks duplicates undetermined.
pub struct Duplicate;

impl Stage for Duplicate {
    fn id(&self) -> StageId {
        StageId::Duplicate
    }

    fn run(&self, doc: &mut Document, _ctx: &StageContext) -> Result<(), StageError> {
        let Some(image) = doc.working_image() else {
            return Err(StageError::new(
                StageId::Duplicate,
                "no working image is available",
            ));
        };
        let digest = Sha256::digest(doc.original_bytes());
        let mut sha256 = [0u8; 32];
        sha256.copy_from_slice(&digest);
        doc.set_fingerprint(Fingerprint {
            sha256,
            dhash: difference_hash(image),
            width: image.width(),
            height: image.height(),
        });
        doc.set_duplicates(DuplicatesRecord::empty(Status::Undetermined));
        doc.add_warning(
            StageId::Duplicate,
            "duplicates_not_compared",
            "not compared with other photos",
        );
        Ok(())
    }
}

fn difference_hash(image: &ImageData) -> Option<u64> {
    let view = CropView::new(image, 0, 0, image.width(), image.height())?;
    let resized = image::imageops::resize(&view, DHASH_WIDTH, DHASH_HEIGHT, FilterType::Triangle);
    let mut values = [0u32; (DHASH_WIDTH * DHASH_HEIGHT) as usize];
    let mut minimum = u32::MAX;
    let mut maximum = 0u32;
    for y in 0..DHASH_HEIGHT {
        for x in 0..DHASH_WIDTH {
            let pixel = resized.get_pixel(x, y);
            let value =
                2126 * u32::from(pixel[0]) + 7152 * u32::from(pixel[1]) + 722 * u32::from(pixel[2]);
            values[(y * DHASH_WIDTH + x) as usize] = value;
            minimum = minimum.min(value);
            maximum = maximum.max(value);
        }
    }
    if maximum - minimum < MIN_RANGE {
        return None;
    }
    let mut hash = 0u64;
    for y in 0..DHASH_HEIGHT {
        for x in 0..DHASH_WIDTH - 1 {
            let left = values[(y * DHASH_WIDTH + x) as usize];
            let right = values[(y * DHASH_WIDTH + x + 1) as usize];
            if left > right {
                hash |= 1u64 << (y * 8 + x);
            }
        }
    }
    Some(hash)
}
