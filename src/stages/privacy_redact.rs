use super::ports::{Region, Stage, StageContext, StageError};
use crate::model::{Document, ImageData, PrivacyRedactConfig, RedactionStyle, StageId, Status};
use image::{imageops, Rgb, RgbImage};

/// The `privacy-redact` stage: obfuscates faces and licence plates in the working image
/// using the configured style (`blur`, `pixelate`, or `blackout`; default: `blur`).
pub struct PrivacyRedact;

impl Stage for PrivacyRedact {
    fn id(&self) -> StageId {
        StageId::PrivacyRedact
    }

    fn run(&self, doc: &mut Document, _ctx: &StageContext) -> Result<(), StageError> {
        let cfg = doc.settings().privacy_redact.clone();
        if doc.settings().no_redact || !cfg.enabled {
            return Ok(());
        }
        if let Some(reason) = unavailable_reason(doc, &cfg) {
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
        if cfg.redact_faces {
            for region in doc.face_regions() {
                redact_region(&mut image, *region, &cfg);
            }
        }
        if cfg.redact_plates {
            for region in doc.plate_regions() {
                redact_region(&mut image, *region, &cfg);
            }
        }
        doc.set_redacted_image(image);
        Ok(())
    }
}

fn unavailable_reason(doc: &Document, cfg: &PrivacyRedactConfig) -> Option<String> {
    let mut reasons = Vec::new();
    if cfg.redact_faces && doc.faces_status() == Status::Undetermined {
        reasons.push("face detection was undetermined");
    }
    if cfg.redact_plates
        && (doc.text_status() == Status::Undetermined || doc.plate_status() == Status::Undetermined)
    {
        reasons.push("text recognition was undetermined");
    }
    if reasons.is_empty() {
        None
    } else {
        Some(reasons.join("; "))
    }
}

fn expanded_bounds(
    region: Region,
    image_width: u32,
    image_height: u32,
) -> Option<(u32, u32, u32, u32)> {
    if region.width == 0 || region.height == 0 {
        return None;
    }
    let shorter = region.width.min(region.height);
    let margin = ((u64::from(shorter) * 15).div_ceil(100)) as u32;

    let x0 = region.x.saturating_sub(margin).min(image_width);
    let y0 = region.y.saturating_sub(margin).min(image_height);
    let x1 = region.right().saturating_add(margin).min(image_width);
    let y1 = region.bottom().saturating_add(margin).min(image_height);
    if x1 <= x0 || y1 <= y0 {
        None
    } else {
        Some((x0, y0, x1, y1))
    }
}

fn redact_region(image: &mut ImageData, region: Region, cfg: &PrivacyRedactConfig) {
    let image_width = image.width();
    let image_height = image.height();
    let Some((x0, y0, x1, y1)) = expanded_bounds(region, image_width, image_height) else {
        return;
    };
    match cfg.style {
        RedactionStyle::Blur => blur_rect(image, x0, y0, x1, y1, cfg.blur_sigma()),
        RedactionStyle::Pixelate => pixelate_rect(image, x0, y0, x1, y1, cfg.block_size.max(1)),
        RedactionStyle::Blackout => blackout_rect(image, x0, y0, x1, y1),
    }
}

fn blur_rect(image: &mut ImageData, x0: u32, y0: u32, x1: u32, y1: u32, sigma: f32) {
    let width = x1 - x0;
    let height = y1 - y0;
    let stride = image.width() as usize;
    let rgb = image.as_rgb();
    let mut sub = RgbImage::new(width, height);
    for dy in 0..height {
        let row = (y0 + dy) as usize * stride;
        for dx in 0..width {
            let index = (row + (x0 + dx) as usize) * 3;
            sub.put_pixel(dx, dy, Rgb([rgb[index], rgb[index + 1], rgb[index + 2]]));
        }
    }
    let blurred = imageops::blur(&sub, sigma);
    let rgb_mut = image.as_rgb_mut();
    for dy in 0..height {
        let row = (y0 + dy) as usize * stride;
        for dx in 0..width {
            let pixel = blurred.get_pixel(dx, dy).0;
            let index = (row + (x0 + dx) as usize) * 3;
            rgb_mut[index] = pixel[0];
            rgb_mut[index + 1] = pixel[1];
            rgb_mut[index + 2] = pixel[2];
        }
    }
}

fn pixelate_rect(image: &mut ImageData, x0: u32, y0: u32, x1: u32, y1: u32, block: u32) {
    let stride = image.width() as usize;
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

fn blackout_rect(image: &mut ImageData, x0: u32, y0: u32, x1: u32, y1: u32) {
    let stride = image.width() as usize;
    let rgb = image.as_rgb_mut();
    let mut py = y0;
    while py < y1 {
        let row = py as usize * stride;
        let mut px = x0;
        while px < x1 {
            let index = (row + px as usize) * 3;
            rgb[index] = 0;
            rgb[index + 1] = 0;
            rgb[index + 2] = 0;
            px += 1;
        }
        py += 1;
    }
}
