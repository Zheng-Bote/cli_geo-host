use super::ports::{Stage, StageContext, StageError};
use crate::model::{Document, ImageFormat, StageId};
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageReader};
use moxcms::{ColorProfile, Layout, TransformOptions};
use std::io::Cursor;
use thiserror::Error;

/// Maximum number of pixels decoded per photo (100 MP).
pub const MAX_PIXELS: u64 = 100_000_000;

/// Image format and dimensions read from a header before decoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preflight {
    pub format: ImageFormat,
    pub width: u32,
    pub height: u32,
}

impl Preflight {
    /// Pixel count used for the pipeline memory budget.
    pub fn pixels(&self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }
}

/// Errors of content detection, preflight and image conversion.
#[derive(Debug, Error)]
pub enum ImageConvertError {
    #[error("unsupported image format")]
    UnsupportedFormat,
    #[error("file is too short to be an image")]
    TooShort,
    #[error("JPEG file has no end marker")]
    IncompleteJpeg,
    #[error("image has zero width or height")]
    ZeroDimensions,
    #[error("image has {pixels} pixels, more than the limit of {limit}")]
    TooManyPixels { pixels: u64, limit: u64 },
    #[error("cannot read image header: {0}")]
    Header(String),
    #[error("cannot decode image: {0}")]
    Decode(String),
}

/// Reads the format and pixel dimensions from the content header without decoding pixels.
pub fn preflight(bytes: &[u8]) -> Result<Preflight, ImageConvertError> {
    let format = detect_format(bytes)?;
    match format {
        ImageFormat::Jpeg
        | ImageFormat::Png
        | ImageFormat::Tiff
        | ImageFormat::Bmp
        | ImageFormat::Webp => {
            if format == ImageFormat::Jpeg && !has_jpeg_eoi(bytes) {
                return Err(ImageConvertError::IncompleteJpeg);
            }
            let reader = ImageReader::with_format(Cursor::new(bytes), image_format(format));
            let decoder = reader
                .into_decoder()
                .map_err(|e| ImageConvertError::Header(e.to_string()))?;
            let (width, height) = decoder.dimensions();
            check_dimensions(width, height)?;
            Ok(Preflight {
                format,
                width,
                height,
            })
        }
        ImageFormat::Heic => {
            let info =
                heic_rs::probe(bytes).map_err(|e| ImageConvertError::Header(e.to_string()))?;
            check_dimensions(info.coded_width, info.coded_height)?;
            check_dimensions(info.width, info.height)?;
            Ok(Preflight {
                format,
                width: info.width,
                height: info.height,
            })
        }
        ImageFormat::Avif => {
            let info =
                oxideav_avif::info(bytes).map_err(|e| ImageConvertError::Header(e.to_string()))?;
            check_dimensions(info.width, info.height)?;
            Ok(Preflight {
                format,
                width: info.width,
                height: info.height,
            })
        }
    }
}

/// Tells AVIF and HEIC by the brands of the `ftyp` box. Videos and some raw formats use the same
/// container with other brands and are no photos.
fn heif_format(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.get(4..8)? != b"ftyp" {
        return None;
    }
    let size = u32::from_be_bytes(*bytes.first_chunk::<4>()?);
    let end = usize::try_from(size).ok()?.min(bytes.len());
    let major = bytes.get(8..)?.first_chunk::<4>()?;
    // The version number between the major and the compatible brands is no brand.
    let (compatible, _) = bytes.get(16..end).unwrap_or_default().as_chunks::<4>();
    let mut brands = std::iter::once(major).chain(compatible);
    if brands
        .clone()
        .any(|brand| matches!(brand, b"avif" | b"avis" | b"avio"))
    {
        return Some(ImageFormat::Avif);
    }
    brands
        .any(|brand| {
            matches!(
                brand,
                b"heic" | b"heix" | b"heim" | b"heis" | b"hevc" | b"mif1" | b"msf1"
            )
        })
        .then_some(ImageFormat::Heic)
}

/// Detects an allowed format from magic bytes only.
pub fn detect_format(bytes: &[u8]) -> Result<ImageFormat, ImageConvertError> {
    if bytes.is_empty() {
        return Err(ImageConvertError::TooShort);
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Ok(ImageFormat::Jpeg);
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1A\n") {
        return Ok(ImageFormat::Png);
    }
    if bytes.starts_with(b"II*\0") || bytes.starts_with(b"MM\0*") {
        return Ok(ImageFormat::Tiff);
    }
    // "BM" alone would also match text; the size of the info header is one of a few values.
    if bytes.starts_with(b"BM")
        && matches!(
            bytes.get(14..18),
            Some(&[12 | 40 | 52 | 56 | 64 | 108 | 124, 0, 0, 0])
        )
    {
        return Ok(ImageFormat::Bmp);
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Ok(ImageFormat::Webp);
    }
    if let Some(format) = heif_format(bytes) {
        return Ok(format);
    }
    Err(ImageConvertError::UnsupportedFormat)
}

fn image_format(format: ImageFormat) -> image::ImageFormat {
    match format {
        ImageFormat::Jpeg => image::ImageFormat::Jpeg,
        ImageFormat::Png => image::ImageFormat::Png,
        ImageFormat::Tiff => image::ImageFormat::Tiff,
        ImageFormat::Bmp => image::ImageFormat::Bmp,
        ImageFormat::Webp => image::ImageFormat::WebP,
        ImageFormat::Heic | ImageFormat::Avif => image::ImageFormat::Avif,
    }
}

/// Whether the main image of a JPEG has an end marker. Data after it is allowed, because phones
/// append previews and videos. Segments are skipped by length, so that the markers of an embedded
/// EXIF thumbnail do not count.
fn has_jpeg_eoi(bytes: &[u8]) -> bool {
    let mut pos = 2;
    while let Some(&[0xFF, marker]) = bytes.get(pos..pos + 2) {
        match marker {
            // Fill byte before a marker.
            0xFF => pos += 1,
            // Start of scan: entropy-coded data escapes 0xFF, so FF D9 is a real marker.
            0xDA => {
                return bytes
                    .get(pos + 2..)
                    .is_some_and(|scan| scan.windows(2).any(|pair| pair == [0xFF, 0xD9]));
            }
            0x01 | 0xD0..=0xD8 => pos += 2,
            0xD9 => return false,
            _ => match bytes.get(pos + 2..pos + 4) {
                Some(&[high, low]) => {
                    pos += 2 + usize::from(u16::from_be_bytes([high, low])).max(2);
                }
                _ => return false,
            },
        }
    }
    false
}

fn check_dimensions(width: u32, height: u32) -> Result<(), ImageConvertError> {
    if width == 0 || height == 0 {
        return Err(ImageConvertError::ZeroDimensions);
    }
    let pixels = u64::from(width) * u64::from(height);
    if pixels > MAX_PIXELS {
        return Err(ImageConvertError::TooManyPixels {
            pixels,
            limit: MAX_PIXELS,
        });
    }
    Ok(())
}

struct DecodedImage {
    width: u32,
    height: u32,
    rgb: Vec<u8>,
    icc: Option<Vec<u8>>,
    icc_warning: Option<String>,
    orientation_warning: Option<String>,
}

/// The `image-convert` stage: builds the upright RGB working image on white.
pub struct ImageConvert;

impl Stage for ImageConvert {
    fn id(&self) -> StageId {
        StageId::ImageConvert
    }

    fn run(&self, doc: &mut Document, _ctx: &StageContext) -> Result<(), StageError> {
        let bytes = doc.original_bytes();
        let format = detect_format(bytes)
            .map_err(|e| StageError::new(StageId::ImageConvert, e.to_string()))?;
        let decoded = decode_image(bytes, format)
            .map_err(|e| StageError::new(StageId::ImageConvert, e.to_string()))?;
        if let Some(message) = decoded.icc_warning {
            doc.add_warning(StageId::ImageConvert, "icc_unreadable", message);
        }
        if let Some(message) = decoded.orientation_warning {
            doc.add_warning(StageId::ImageConvert, "orientation_unreadable", message);
        }
        let mut rgb = decoded.rgb;
        if let Some(icc) = decoded.icc.filter(|p| !p.is_empty()) {
            if let Err(message) = convert_icc_to_srgb(&mut rgb, &icc) {
                doc.add_warning(StageId::ImageConvert, "icc_unreadable", message);
            }
        }
        doc.set_format(format);
        doc.set_working_image(decoded.width, decoded.height, rgb)
            .map_err(|e| StageError::new(StageId::ImageConvert, e.to_string()))?;
        Ok(())
    }
}

fn decode_image(bytes: &[u8], format: ImageFormat) -> Result<DecodedImage, ImageConvertError> {
    match format {
        ImageFormat::Jpeg
        | ImageFormat::Png
        | ImageFormat::Tiff
        | ImageFormat::Bmp
        | ImageFormat::Webp => decode_with_image_crate(bytes, format),
        ImageFormat::Heic => decode_heic(bytes),
        ImageFormat::Avif => decode_avif(bytes),
    }
}

fn decode_with_image_crate(
    bytes: &[u8],
    format: ImageFormat,
) -> Result<DecodedImage, ImageConvertError> {
    if format == ImageFormat::Jpeg && !has_jpeg_eoi(bytes) {
        return Err(ImageConvertError::IncompleteJpeg);
    }
    let reader = ImageReader::with_format(Cursor::new(bytes), image_format(format));
    let mut decoder = reader
        .into_decoder()
        .map_err(|e| ImageConvertError::Decode(e.to_string()))?;
    let (width, height) = decoder.dimensions();
    check_dimensions(width, height)?;
    let (orientation, orientation_warning) = match decoder.orientation() {
        Ok(orientation) => (orientation, None),
        Err(e) => (
            Orientation::NoTransforms,
            Some(format!("could not read orientation: {e}")),
        ),
    };
    let (icc, icc_warning) = match decoder.icc_profile() {
        Ok(profile) => (profile, None),
        Err(e) => (None, Some(format!("could not read ICC profile: {e}"))),
    };
    let mut image = DynamicImage::from_decoder(decoder)
        .map_err(|e| ImageConvertError::Decode(e.to_string()))?;
    // Apply EXIF orientation exactly once for JPEG, PNG, TIFF and WebP.
    image.apply_orientation(orientation);
    let rgba = image.to_rgba8();
    let (width, height) = (rgba.width(), rgba.height());
    check_dimensions(width, height)?;
    let rgb = flatten_rgba_on_white(rgba.as_raw());
    Ok(DecodedImage {
        width,
        height,
        rgb,
        icc,
        icc_warning,
        orientation_warning,
    })
}

fn decode_heic(bytes: &[u8]) -> Result<DecodedImage, ImageConvertError> {
    let info = heic_rs::probe(bytes).map_err(|e| ImageConvertError::Decode(e.to_string()))?;
    check_dimensions(info.coded_width, info.coded_height)?;
    check_dimensions(info.width, info.height)?;
    let options = heic_rs::DecodeOptions::default()
        .with_layout(heic_rs::PixelLayout::Rgba8)
        .with_max_pixels(Some(MAX_PIXELS))
        .with_transforms(true)
        .with_alpha(true)
        .with_threads(Some(1));
    let image =
        heic_rs::decode(bytes, &options).map_err(|e| ImageConvertError::Decode(e.to_string()))?;
    let width = image.width;
    let height = image.height;
    check_dimensions(width, height)?;
    let rgb = match image.layout {
        heic_rs::PixelLayout::Rgba8 => flatten_rgba_on_white(&image.data),
        heic_rs::PixelLayout::Rgb8 => image.data,
        other => {
            return Err(ImageConvertError::Decode(format!(
                "unexpected HEIC pixel layout: {other:?}"
            )));
        }
    };
    let (icc, icc_warning) = match heic_rs::context::Context::open(bytes) {
        Ok(context) => match context.declared_icc(info.primary_item) {
            Ok(profile) => (profile.map(<[u8]>::to_vec), None),
            Err(e) => (None, Some(format!("could not read ICC profile: {e}"))),
        },
        Err(e) => (None, Some(format!("could not inspect ICC profile: {e}"))),
    };
    Ok(DecodedImage {
        width,
        height,
        rgb,
        icc,
        icc_warning,
        orientation_warning: None,
    })
}

fn decode_avif(bytes: &[u8]) -> Result<DecodedImage, ImageConvertError> {
    let info = oxideav_avif::info(bytes).map_err(|e| ImageConvertError::Decode(e.to_string()))?;
    check_dimensions(info.width, info.height)?;
    let options = oxideav_avif::DecodeOptions::default()
        .with_max_width(None)
        .with_max_height(None)
        .with_max_pixels(Some(MAX_PIXELS))
        .with_max_bytes(Some(512 * 1024 * 1024))
        .with_threads(Some(1));
    let image = oxideav_avif::decode_with(bytes, &options)
        .map_err(|e| ImageConvertError::Decode(e.to_string()))?;
    let width = image.width();
    let height = image.height();
    check_dimensions(width, height)?;
    let icc = image.metadata.icc.clone();
    let rgba = image
        .try_to_rgba8()
        .map_err(|e| ImageConvertError::Decode(e.to_string()))?;
    let rgb = flatten_rgba_on_white(&rgba);
    Ok(DecodedImage {
        width,
        height,
        rgb,
        icc,
        icc_warning: None,
        orientation_warning: None,
    })
}

fn flatten_rgba_on_white(rgba: &[u8]) -> Vec<u8> {
    let mut rgb = Vec::with_capacity((rgba.len() / 4) * 3);
    for pixel in rgba.as_chunks::<4>().0 {
        let alpha = u32::from(pixel[3]);
        let inverse = 255 - alpha;
        for channel in &pixel[..3] {
            let value = (u32::from(*channel) * alpha + 255 * inverse + 127) / 255;
            rgb.push(value as u8);
        }
    }
    rgb
}

fn convert_icc_to_srgb(rgb: &mut [u8], icc: &[u8]) -> Result<(), String> {
    let source =
        ColorProfile::new_from_slice(icc).map_err(|e| format!("ICC profile is invalid: {e}"))?;
    let target = ColorProfile::new_srgb();
    let transform = source
        .create_transform_8bit(
            Layout::Rgb,
            &target,
            Layout::Rgb,
            TransformOptions::default(),
        )
        .map_err(|e| format!("ICC transform cannot be created: {e}"))?;
    let mut converted = vec![0u8; rgb.len()];
    transform
        .transform(rgb, &mut converted)
        .map_err(|e| format!("ICC transform failed: {e}"))?;
    rgb.copy_from_slice(&converted);
    Ok(())
}
