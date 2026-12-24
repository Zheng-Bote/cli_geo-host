use super::ports::{Stage, StageContext, StageError};
use crate::model::{
    DisplayImageError, Document, EncodedThumbnail, ImageData, StageId, Status, ThumbnailFormat,
};
use image::imageops::{self, FilterType};
use image::GenericImageView;

const JPEG_QUALITY: u8 = 75;

/// The `thumbnail` stage: encodes one display thumbnail per configured size.
pub struct Thumbnail;

impl Stage for Thumbnail {
    fn id(&self) -> StageId {
        StageId::Thumbnail
    }

    fn run(&self, doc: &mut Document, _ctx: &StageContext) -> Result<(), StageError> {
        let settings = doc.settings().clone();
        let image = match doc.display_image() {
            Ok(image) => image,
            Err(DisplayImageError::RedactionUnavailable) => {
                doc.set_thumbnails(Status::Undetermined, Vec::new());
                let has_warning = doc.warnings().iter().any(|warning| {
                    warning.stage == StageId::Thumbnail && warning.code == "redaction_unavailable"
                });
                if !has_warning {
                    doc.add_warning(
                        StageId::Thumbnail,
                        "redaction_unavailable",
                        "redaction is not available yet; no thumbnails were created",
                    );
                }
                return Ok(());
            }
            Err(DisplayImageError::NoImage) => {
                return Err(StageError::new(
                    StageId::Thumbnail,
                    "no display image is available",
                ));
            }
        };
        let mut thumbnails = Vec::with_capacity(settings.sizes.len());
        for &size in &settings.sizes {
            let (target_width, target_height) =
                target_dimensions(image.width(), image.height(), size);
            let (width, height, bytes) = encode_thumbnail(
                image,
                target_width,
                target_height,
                settings.thumbnail_format,
            )
            .map_err(|message| StageError::new(StageId::Thumbnail, message))?;
            thumbnails.push(EncodedThumbnail {
                label: thumbnail_label(size),
                size,
                width,
                height,
                format: settings.thumbnail_format,
                bytes,
                file_name: None,
            });
        }
        doc.set_thumbnails(Status::Found, thumbnails);
        Ok(())
    }
}

struct BorrowedImageView<'a> {
    image: &'a ImageData,
}

impl GenericImageView for BorrowedImageView<'_> {
    type Pixel = image::Rgb<u8>;

    fn dimensions(&self) -> (u32, u32) {
        (self.image.width(), self.image.height())
    }

    fn get_pixel(&self, x: u32, y: u32) -> Self::Pixel {
        match self.image.pixel(x, y) {
            Some([red, green, blue]) => image::Rgb([red, green, blue]),
            None => image::Rgb([0, 0, 0]),
        }
    }
}

fn target_dimensions(width: u32, height: u32, size: u32) -> (u32, u32) {
    let longest = width.max(height);
    if longest <= size {
        return (width, height);
    }
    let scaled = |other: u32| {
        let numerator = u64::from(other) * u64::from(size);
        let denominator = u64::from(longest);
        let rounded = (numerator + denominator / 2) / denominator;
        rounded.clamp(1, u64::from(other)) as u32
    };
    if width >= height {
        (size.max(1), scaled(height))
    } else {
        (scaled(width), size.max(1))
    }
}

fn thumbnail_label(size: u32) -> String {
    match size {
        128 => "small".to_owned(),
        512 => "medium".to_owned(),
        1024 => "large".to_owned(),
        other => other.to_string(),
    }
}

fn encode_thumbnail(
    image: &ImageData,
    target_width: u32,
    target_height: u32,
    format: ThumbnailFormat,
) -> Result<(u32, u32, Vec<u8>), String> {
    let resize_needed = target_width != image.width() || target_height != image.height();
    let resized = if resize_needed {
        let view = BorrowedImageView { image };
        Some(imageops::resize(
            &view,
            target_width,
            target_height,
            FilterType::Lanczos3,
        ))
    } else {
        None
    };
    let (width, height, rgb) = match &resized {
        Some(buffer) => {
            let (width, height) = buffer.dimensions();
            (width, height, buffer.as_raw().as_slice())
        }
        None => (image.width(), image.height(), image.as_rgb()),
    };
    let bytes = match format {
        ThumbnailFormat::Avif => encode_avif(rgb, width, height)?,
        ThumbnailFormat::Jpeg => encode_jpeg(rgb, width, height)?,
    };
    Ok((width, height, bytes))
}

fn encode_avif(rgb: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let pixels: Vec<ravif::RGB8> = rgb
        .as_chunks::<3>()
        .0
        .iter()
        .map(|&[r, g, b]| ravif::RGB8 { r, g, b })
        .collect();
    let result = ravif::Encoder::new()
        .with_quality(70.0)
        .with_speed(6)
        .with_num_threads(Some(1))
        .encode_rgb(ravif::Img::new(&pixels, width as usize, height as usize))
        .map_err(|error| format!("AVIF encoding failed: {error}"))?;
    Ok(result.avif_file)
}

fn encode_jpeg(rgb: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, JPEG_QUALITY);
    encoder
        .encode(rgb, width, height, image::ExtendedColorType::Rgb8)
        .map_err(|error| format!("JPEG encoding failed: {error}"))?;
    Ok(bytes)
}
