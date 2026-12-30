#![allow(dead_code)]

use anyhow::{anyhow, Context, Result};
use flagged_thumbs::model::{Document, ImageData, Settings};
use flagged_thumbs::pipeline::Services;
use flagged_thumbs::stages::image_convert::ImageConvert;
use flagged_thumbs::stages::ports::{
    FaceFinder, Region, Stage, StageContext, Tag, Tagger, TextReader, TextRegion, VisionError,
};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

pub const FIXTURES_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");

pub struct NoText;

pub static NO_TEXT: NoText = NoText;

impl TextReader for NoText {
    fn read(&self, _image: &ImageData) -> Result<Vec<TextRegion>, VisionError> {
        Ok(Vec::new())
    }
}

pub struct NoFaces;

pub static NO_FACES: NoFaces = NoFaces;

impl FaceFinder for NoFaces {
    fn find(&self, _image: &ImageData) -> Result<Vec<Region>, VisionError> {
        Ok(Vec::new())
    }
}

pub struct NoTags;

pub static NO_TAGS: NoTags = NoTags;

impl Tagger for NoTags {
    fn tags(&self, _image: &ImageData) -> Result<Vec<Tag>, VisionError> {
        Ok(Vec::new())
    }
}

pub fn services<'a>(text: &'a dyn TextReader, faces: &'a dyn FaceFinder) -> Services<'a> {
    Services {
        text,
        faces,
        tagger: &NO_TAGS,
        weather: None,
        timezone: None,
        description: None,
    }
}

pub fn image_data_from_bytes(bytes: Vec<u8>) -> Result<ImageData> {
    let settings = Settings {
        no_redact: true,
        ..Settings::default()
    };
    let mut doc = Document::new("photo".to_owned(), bytes, None, settings.clone());
    let context = StageContext {
        settings: &settings,
        places: None,
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: None,
        timezone: None,
    };
    ImageConvert.run(&mut doc, &context)?;
    Ok(doc.display_image()?.clone())
}

pub fn image_data_from_fixture(relative: &str) -> Result<ImageData> {
    image_data_from_bytes(fs::read(fixture_path(relative))?)
}

pub fn encode_png(image: &image::RgbImage) -> Result<Vec<u8>> {
    let mut cursor = std::io::Cursor::new(Vec::new());
    let image = image::DynamicImage::ImageRgb8(image.clone());
    image.write_to(&mut cursor, image::ImageFormat::Png)?;
    Ok(cursor.into_inner())
}

pub fn encode_jpeg(image: &image::RgbImage, quality: u8) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, quality);
    encoder.encode(
        image.as_raw(),
        image.width(),
        image.height(),
        image::ExtendedColorType::Rgb8,
    )?;
    Ok(bytes)
}

pub fn rotated_photo_bytes(relative: &str, turns: u32) -> Result<Vec<u8>> {
    let image = image::open(fixture_path(relative))?.to_rgb8();
    let rotated = match turns % 4 {
        0 => image,
        1 => image::imageops::rotate90(&image),
        2 => image::imageops::rotate180(&image),
        3 => image::imageops::rotate270(&image),
        _ => return Err(anyhow!("invalid quarter turns")),
    };
    encode_png(&rotated)
}

/// Fixture stored rotated by 90 degrees counter-clockwise with EXIF orientation 6.
pub fn exif_rotated_photo_bytes(relative: &str) -> Result<Vec<u8>> {
    let upright = image_data_from_fixture(relative)?;
    let (width, height) = (upright.width(), upright.height());
    let image = image::RgbImage::from_raw(width, height, upright.as_rgb().to_vec())
        .ok_or_else(|| anyhow!("invalid fixture image size"))?;
    let stored = image::imageops::rotate270(&image);
    let jpeg = encode_jpeg(&stored, 90)?;
    jpeg_with_metadata(
        &jpeg,
        &TestMetadata {
            orientation: Some(6),
            ..TestMetadata::default()
        },
    )
}

pub fn large_photo_bytes(relative: &str) -> Result<Vec<u8>> {
    let source = image::open(fixture_path(relative))?.to_rgb8();
    let target_width = 4000u32 / 3;
    let scale = f64::from(target_width) / f64::from(source.width());
    let target_height = ((f64::from(source.height()) * scale).round() as u32).max(1);
    let resized = image::imageops::resize(
        &source,
        target_width,
        target_height,
        image::imageops::FilterType::Lanczos3,
    );
    let mut canvas = image::RgbImage::from_pixel(4000, 3000, image::Rgb([128, 128, 128]));
    let x = i64::from((4000 - target_width) / 2);
    let y = i64::from((3000u32.saturating_sub(target_height)) / 2);
    image::imageops::overlay(&mut canvas, &resized, x, y);
    encode_jpeg(&canvas, 90)
}

pub fn fixture_path(relative: &str) -> PathBuf {
    Path::new(FIXTURES_DIR).join(relative)
}

pub fn copy_fixture(relative: &str, dest: &Path) -> Result<()> {
    let source = fixture_path(relative);
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(&source, dest)
        .with_context(|| format!("copy {} to {}", source.display(), dest.display()))?;
    Ok(())
}

pub fn flagged_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_flagged_thumbs"))
}

pub fn path_arg(path: &Path) -> Result<String> {
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| anyhow!("path is not valid UTF-8: {}", path.display()))
}

pub fn run_cli(args: &[String]) -> Result<Output> {
    Command::new(flagged_bin())
        .args(args)
        .output()
        .context("failed to start flagged_thumbs")
}

pub fn stdout_text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

pub fn stderr_text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

pub fn read_json(path: &Path) -> Result<Value> {
    let bytes = fs::read(path).with_context(|| format!("read {}", path.display()))?;
    serde_json::from_slice(&bytes).with_context(|| format!("parse JSON {}", path.display()))
}

pub fn list_names(dir: &Path) -> Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        names.push(entry.file_name().to_string_lossy().into_owned());
    }
    names.sort();
    Ok(names)
}

pub fn write_bmp_header_file(path: &Path, width: i32, height: i32) -> Result<()> {
    let mut bytes = Vec::with_capacity(54);
    bytes.extend_from_slice(b"BM");
    bytes.extend_from_slice(&54u32.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&54u32.to_le_bytes());
    bytes.extend_from_slice(&40u32.to_le_bytes());
    bytes.extend_from_slice(&width.to_le_bytes());
    bytes.extend_from_slice(&height.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&24u16.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&0i32.to_le_bytes());
    bytes.extend_from_slice(&0i32.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    fs::write(path, bytes)?;
    Ok(())
}

#[derive(Debug, Clone, Default)]
pub struct TestMetadata {
    pub make: Option<String>,
    pub model: Option<String>,
    pub description: Option<String>,
    pub software: Option<String>,
    pub artist: Option<String>,
    pub serial_number: Option<String>,
    pub maker_note: Option<Vec<u8>>,
    pub date_time_original: Option<String>,
    pub offset_time_original: Option<String>,
    pub date_time_digitized: Option<String>,
    pub offset_time_digitized: Option<String>,
    pub date_time: Option<String>,
    pub offset_time: Option<String>,
    pub orientation: Option<u16>,
    pub gps: Option<(f64, f64)>,
    pub gps_date: Option<String>,
    pub altitude_m: Option<f64>,
    pub xmp: Option<String>,
    pub iptc: Vec<(u8, u8, Vec<u8>)>,
}

impl TestMetadata {
    pub fn with_gps(mut self, latitude: f64, longitude: f64) -> Self {
        self.gps = Some((latitude, longitude));
        self
    }
}

struct TiffEntry {
    tag: u16,
    typ: u16,
    count: u32,
    data: Vec<u8>,
}

fn ascii_entry(tag: u16, text: &str) -> TiffEntry {
    let mut data = text.as_bytes().to_vec();
    data.push(0);
    TiffEntry {
        tag,
        typ: 2,
        count: data.len() as u32,
        data,
    }
}

fn undefined_entry(tag: u16, bytes: &[u8]) -> TiffEntry {
    TiffEntry {
        tag,
        typ: 7,
        count: bytes.len() as u32,
        data: bytes.to_vec(),
    }
}

fn byte_entry(tag: u16, bytes: &[u8]) -> TiffEntry {
    TiffEntry {
        tag,
        typ: 1,
        count: bytes.len() as u32,
        data: bytes.to_vec(),
    }
}

fn rational_entry(tag: u16, values: &[(u32, u32)]) -> TiffEntry {
    let mut data = Vec::with_capacity(values.len() * 8);
    for (num, denom) in values {
        data.extend_from_slice(&num.to_le_bytes());
        data.extend_from_slice(&denom.to_le_bytes());
    }
    TiffEntry {
        tag,
        typ: 5,
        count: values.len() as u32,
        data,
    }
}

fn long_entry(tag: u16, value: u32) -> TiffEntry {
    TiffEntry {
        tag,
        typ: 4,
        count: 1,
        data: value.to_le_bytes().to_vec(),
    }
}

fn short_entry(tag: u16, value: u16) -> TiffEntry {
    TiffEntry {
        tag,
        typ: 3,
        count: 1,
        data: value.to_le_bytes().to_vec(),
    }
}

fn dms(value: f64) -> [(u32, u32); 3] {
    let absolute = value.abs();
    let degrees = absolute.floor();
    let minutes_float = (absolute - degrees) * 60.0;
    let minutes = minutes_float.floor();
    let seconds = (minutes_float - minutes) * 60.0;
    let seconds_scaled = (seconds * 10_000.0).round() as u32;
    [
        (degrees as u32, 1),
        (minutes as u32, 1),
        (seconds_scaled, 10_000),
    ]
}

fn ifd_extra_len(entries: &[TiffEntry]) -> usize {
    let mut total = 0usize;
    for entry in entries {
        let len = entry.data.len();
        if len > 4 {
            total += len + len % 2;
        }
    }
    total
}

fn ifd_size(entries: &[TiffEntry]) -> usize {
    2 + entries.len() * 12 + 4 + ifd_extra_len(entries)
}

fn encode_ifd(entries: &[TiffEntry], ifd_offset: usize) -> Vec<u8> {
    let directory_len = 2 + entries.len() * 12 + 4;
    let mut directory = Vec::with_capacity(directory_len);
    directory.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    let mut extra = Vec::new();
    let mut next_offset = ifd_offset + directory_len;
    for entry in entries {
        directory.extend_from_slice(&entry.tag.to_le_bytes());
        directory.extend_from_slice(&entry.typ.to_le_bytes());
        directory.extend_from_slice(&entry.count.to_le_bytes());
        if entry.data.len() <= 4 {
            let mut inline = [0u8; 4];
            inline[..entry.data.len()].copy_from_slice(&entry.data);
            directory.extend_from_slice(&inline);
        } else {
            directory.extend_from_slice(&(next_offset as u32).to_le_bytes());
            extra.extend_from_slice(&entry.data);
            if entry.data.len() % 2 == 1 {
                extra.push(0);
            }
            next_offset += entry.data.len() + (entry.data.len() % 2);
        }
    }
    directory.extend_from_slice(&0u32.to_le_bytes());
    directory.extend_from_slice(&extra);
    directory
}

fn build_exif(metadata: &TestMetadata) -> Option<Vec<u8>> {
    let mut ifd0 = Vec::new();
    if let Some(value) = metadata.orientation {
        ifd0.push(short_entry(0x0112, value));
    }
    if let Some(value) = &metadata.description {
        ifd0.push(ascii_entry(0x010E, value));
    }
    if let Some(value) = &metadata.make {
        ifd0.push(ascii_entry(0x010F, value));
    }
    if let Some(value) = &metadata.model {
        ifd0.push(ascii_entry(0x0110, value));
    }
    if let Some(value) = &metadata.software {
        ifd0.push(ascii_entry(0x0131, value));
    }
    if let Some(value) = &metadata.date_time {
        ifd0.push(ascii_entry(0x0132, value));
    }
    if let Some(value) = &metadata.artist {
        ifd0.push(ascii_entry(0x013B, value));
    }
    let mut exif_entries = Vec::new();
    if let Some(value) = &metadata.date_time_original {
        exif_entries.push(ascii_entry(0x9003, value));
    }
    if let Some(value) = &metadata.date_time_digitized {
        exif_entries.push(ascii_entry(0x9004, value));
    }
    if let Some(value) = &metadata.offset_time {
        exif_entries.push(ascii_entry(0x9010, value));
    }
    if let Some(value) = &metadata.offset_time_original {
        exif_entries.push(ascii_entry(0x9011, value));
    }
    if let Some(value) = &metadata.offset_time_digitized {
        exif_entries.push(ascii_entry(0x9012, value));
    }
    if let Some(value) = &metadata.serial_number {
        exif_entries.push(ascii_entry(0xA431, value));
    }
    if let Some(value) = &metadata.maker_note {
        exif_entries.push(undefined_entry(0x927C, value));
    }
    let mut gps_entries = Vec::new();
    if let Some((latitude, longitude)) = metadata.gps {
        let lat_ref = if latitude < 0.0 { "S" } else { "N" };
        let lon_ref = if longitude < 0.0 { "W" } else { "E" };
        gps_entries.push(ascii_entry(0x0001, lat_ref));
        gps_entries.push(rational_entry(0x0002, &dms(latitude)));
        gps_entries.push(ascii_entry(0x0003, lon_ref));
        gps_entries.push(rational_entry(0x0004, &dms(longitude)));
        if let Some(altitude) = metadata.altitude_m {
            let reference = if altitude < 0.0 { 1u8 } else { 0u8 };
            let scaled = (altitude.abs() * 100.0).round() as u32;
            gps_entries.push(byte_entry(0x0005, &[reference]));
            gps_entries.push(rational_entry(0x0006, &[(scaled, 100)]));
        }
    }
    if let Some(value) = &metadata.gps_date {
        gps_entries.push(ascii_entry(0x001D, value));
    }
    if ifd0.is_empty() && exif_entries.is_empty() && gps_entries.is_empty() {
        return None;
    }
    if !exif_entries.is_empty() {
        ifd0.push(long_entry(0x8769, 0));
    }
    if !gps_entries.is_empty() {
        ifd0.push(long_entry(0x8825, 0));
    }
    ifd0.sort_by_key(|entry| entry.tag);
    exif_entries.sort_by_key(|entry| entry.tag);
    gps_entries.sort_by_key(|entry| entry.tag);
    let ifd0_size = ifd_size(&ifd0);
    let exif_offset = 8 + ifd0_size;
    let exif_size = if exif_entries.is_empty() {
        0
    } else {
        ifd_size(&exif_entries)
    };
    let gps_offset = exif_offset + exif_size;
    for entry in &mut ifd0 {
        if entry.tag == 0x8769 {
            entry.data = (exif_offset as u32).to_le_bytes().to_vec();
        }
        if entry.tag == 0x8825 {
            entry.data = (gps_offset as u32).to_le_bytes().to_vec();
        }
    }
    let mut out = Vec::new();
    out.extend_from_slice(b"II");
    out.extend_from_slice(&42u16.to_le_bytes());
    out.extend_from_slice(&8u32.to_le_bytes());
    out.extend_from_slice(&encode_ifd(&ifd0, 8));
    if !exif_entries.is_empty() {
        out.extend_from_slice(&encode_ifd(&exif_entries, exif_offset));
    }
    if !gps_entries.is_empty() {
        out.extend_from_slice(&encode_ifd(&gps_entries, gps_offset));
    }
    Some(out)
}

fn build_iptc(metadata: &TestMetadata) -> Vec<u8> {
    let mut out = Vec::new();
    for (record, dataset, value) in &metadata.iptc {
        out.push(0x1C);
        out.push(*record);
        out.push(*dataset);
        out.extend_from_slice(&(value.len() as u16).to_be_bytes());
        out.extend_from_slice(value);
    }
    out
}

fn build_photoshop_block(iptc: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"8BIM");
    out.extend_from_slice(&0x0404u16.to_be_bytes());
    out.extend_from_slice(&[0u8, 0u8]);
    out.extend_from_slice(&(iptc.len() as u32).to_be_bytes());
    out.extend_from_slice(iptc);
    if iptc.len() % 2 == 1 {
        out.push(0);
    }
    out
}

pub fn jpeg_segment(marker: u8, payload: &[u8]) -> Result<Vec<u8>> {
    let length = payload.len() + 2;
    if length > usize::from(u16::MAX) {
        return Err(anyhow!("JPEG segment is too long"));
    }
    let mut out = Vec::with_capacity(payload.len() + 4);
    out.push(0xFF);
    out.push(marker);
    out.extend_from_slice(&(length as u16).to_be_bytes());
    out.extend_from_slice(payload);
    Ok(out)
}

pub fn insert_jpeg_segments(base_jpeg: &[u8], segments: &[Vec<u8>]) -> Result<Vec<u8>> {
    if !base_jpeg.starts_with(&[0xFF, 0xD8]) {
        return Err(anyhow!("base JPEG does not start with SOI"));
    }
    let extra: usize = segments.iter().map(Vec::len).sum();
    let mut out = Vec::with_capacity(base_jpeg.len() + extra);
    out.extend_from_slice(&base_jpeg[..2]);
    for segment in segments {
        out.extend_from_slice(segment);
    }
    out.extend_from_slice(&base_jpeg[2..]);
    Ok(out)
}

pub fn strip_jpeg_metadata(jpeg: &[u8]) -> Result<Vec<u8>> {
    if !jpeg.starts_with(&[0xFF, 0xD8]) {
        return Err(anyhow!("base JPEG does not start with SOI"));
    }
    let mut out = Vec::with_capacity(jpeg.len());
    out.extend_from_slice(&jpeg[..2]);
    let mut pos = 2usize;
    while pos < jpeg.len() {
        if jpeg[pos] != 0xFF {
            return Err(anyhow!("malformed base JPEG"));
        }
        let marker_start = pos;
        while pos < jpeg.len() && jpeg[pos] == 0xFF {
            pos += 1;
        }
        if pos >= jpeg.len() {
            return Err(anyhow!("malformed base JPEG"));
        }
        let marker = jpeg[pos];
        pos += 1;
        match marker {
            0xD8 => out.extend_from_slice(&jpeg[marker_start..pos]),
            0xD9 => {
                out.extend_from_slice(&jpeg[marker_start..pos]);
                break;
            }
            0x01 | 0xD0..=0xD7 => out.extend_from_slice(&jpeg[marker_start..pos]),
            0xDA => {
                out.extend_from_slice(&jpeg[marker_start..]);
                break;
            }
            _ => {
                if pos + 2 > jpeg.len() {
                    return Err(anyhow!("malformed base JPEG"));
                }
                let length = usize::from(u16::from_be_bytes([jpeg[pos], jpeg[pos + 1]]));
                if length < 2 {
                    return Err(anyhow!("malformed base JPEG"));
                }
                let Some(segment_end) = pos.checked_add(length) else {
                    return Err(anyhow!("malformed base JPEG"));
                };
                if segment_end > jpeg.len() {
                    return Err(anyhow!("malformed base JPEG"));
                }
                if !(0xE1..=0xEF).contains(&marker) {
                    out.extend_from_slice(&jpeg[marker_start..segment_end]);
                }
                pos = segment_end;
            }
        }
    }
    Ok(out)
}

pub fn jpeg_with_metadata(base_jpeg: &[u8], metadata: &TestMetadata) -> Result<Vec<u8>> {
    let mut segments = Vec::new();
    if let Some(tiff) = build_exif(metadata) {
        let mut payload = b"Exif\0\0".to_vec();
        payload.extend_from_slice(&tiff);
        segments.push(jpeg_segment(0xE1, &payload)?);
    }
    if !metadata.iptc.is_empty() {
        let iptc = build_iptc(metadata);
        let mut payload = b"Photoshop 3.0\0".to_vec();
        payload.extend_from_slice(&build_photoshop_block(&iptc));
        segments.push(jpeg_segment(0xED, &payload)?);
    }
    if let Some(xmp) = &metadata.xmp {
        let mut payload = b"http://ns.adobe.com/xap/1.0/\0".to_vec();
        payload.extend_from_slice(xmp.as_bytes());
        segments.push(jpeg_segment(0xE1, &payload)?);
    }
    let base = strip_jpeg_metadata(base_jpeg)?;
    insert_jpeg_segments(&base, &segments)
}

pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut state: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut message = Vec::with_capacity(data.len() + 72);
    message.extend_from_slice(data);
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in message.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (index, word) in w.iter_mut().take(16).enumerate() {
            let offset = index * 4;
            *word = u32::from_be_bytes([
                chunk[offset],
                chunk[offset + 1],
                chunk[offset + 2],
                chunk[offset + 3],
            ]);
        }
        for index in 16..64 {
            let s0 = w[index - 15].rotate_right(7)
                ^ w[index - 15].rotate_right(18)
                ^ (w[index - 15] >> 3);
            let s1 = w[index - 2].rotate_right(17)
                ^ w[index - 2].rotate_right(19)
                ^ (w[index - 2] >> 10);
            w[index] = w[index - 16]
                .wrapping_add(s0)
                .wrapping_add(w[index - 7])
                .wrapping_add(s1);
        }
        let mut a = state[0];
        let mut b = state[1];
        let mut c = state[2];
        let mut d = state[3];
        let mut e = state[4];
        let mut f = state[5];
        let mut g = state[6];
        let mut h = state[7];
        for index in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[index])
                .wrapping_add(w[index]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
        state[5] = state[5].wrapping_add(f);
        state[6] = state[6].wrapping_add(g);
        state[7] = state[7].wrapping_add(h);
    }
    let mut hex = String::with_capacity(64);
    for word in state {
        for byte in word.to_be_bytes() {
            const DIGITS: &[u8; 16] = b"0123456789abcdef";
            hex.push(char::from(DIGITS[usize::from(byte >> 4)]));
            hex.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
        }
    }
    hex
}
