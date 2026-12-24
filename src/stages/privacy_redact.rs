use super::ports::{Region, Stage, StageContext, StageError};
use crate::model::{Document, ImageData, StageId, Status};

/// The `privacy-redact` stage: pixelates faces and plates in the working image.
pub struct PrivacyRedact;

impl Stage for PrivacyRedact {
    fn id(&self) -> StageId {
        StageId::PrivacyRedact
    }

    fn run(&self, doc: &mut Document, _ctx: &StageContext) -> Result<(), StageError> {
        if doc.settings().no_redact {
            return Ok(());
        }
        if let Some(reason) = unavailable_reason(doc) {
            doc.add_warning(
                StageId::PrivacyRedact,
                "redaction_failed",
                format!("redaction failed: {reason}"),
            );
            return Ok(());
        }
        let Some(mut image) = doc.take_working_image() else {
            return Err(StageError::new(
                StageId::PrivacyRedact,
                "no working image is available",
            ));
        };
        {
            for region in doc.face_regions() {
                pixelate_region(&mut image, *region, 6);
            }
            for region in doc.plate_regions() {
                pixelate_region(&mut image, *region, 2);
            }
        }
        doc.set_redacted_image(image);
        Ok(())
    }
}

fn unavailable_reason(doc: &Document) -> Option<String> {
    let mut reasons = Vec::new();
    if doc.faces_status() == Status::Undetermined {
        reasons.push("face detection was undetermined");
    }
    if doc.text_status() == Status::Undetermined || doc.plate_status() == Status::Undetermined {
        reasons.push("text recognition was undetermined");
    }
    if reasons.is_empty() {
        None
    } else {
        Some(reasons.join("; "))
    }
}

fn pixelate_region(image: &mut ImageData, region: Region, parts: u32) {
    if region.width == 0 || region.height == 0 {
        return;
    }
    let image_width = image.width();
    let image_height = image.height();
    let shorter = region.width.min(region.height);
    let margin = ((u64::from(shorter) * 15).div_ceil(100)) as u32;

    let x0 = region.x.saturating_sub(margin).min(image_width);
    let y0 = region.y.saturating_sub(margin).min(image_height);
    let x1 = region.right().saturating_add(margin).min(image_width);
    let y1 = region.bottom().saturating_add(margin).min(image_height);
    if x1 <= x0 || y1 <= y0 {
        return;
    }

    let width = x1 - x0;
    let height = y1 - y0;
    let block = width.min(height).div_ceil(parts).max(1);
    let stride = image_width as usize;
    let rgb = image.as_rgb_mut();

    let mut y = y0;
    while y < y1 {
        let y_end = y.saturating_add(block).min(y1);
        let mut x = x0;
        while x < x1 {
            let x_end = x.saturating_add(block).min(x1);
            let mut sums = [0u64; 3];
            let mut count = 0u64;
            let mut py = y;
            while py < y_end {
                let row = py as usize * stride;
                let mut px = x;
                while px < x_end {
                    let index = (row + px as usize) * 3;
                    sums[0] += u64::from(rgb[index]);
                    sums[1] += u64::from(rgb[index + 1]);
                    sums[2] += u64::from(rgb[index + 2]);
                    count += 1;
                    px += 1;
                }
                py += 1;
            }
            if count > 0 {
                let mean = |sum: u64| (sum / count) as u8;
                let color = [mean(sums[0]), mean(sums[1]), mean(sums[2])];
                let mut py = y;
                while py < y_end {
                    let row = py as usize * stride;
                    let mut px = x;
                    while px < x_end {
                        let index = (row + px as usize) * 3;
                        rgb[index] = color[0];
                        rgb[index + 1] = color[1];
                        rgb[index + 2] = color[2];
                        px += 1;
                    }
                    py += 1;
                }
            }
            x = x_end;
        }
        y = y_end;
    }
}
