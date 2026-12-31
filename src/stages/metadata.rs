use super::ports::{Stage, StageContext, StageError};
use crate::model::cleanup::{
    holds_serial, name_is_dropped, sanitize_text, Cleanup, MIN_SERIAL_CHARS,
};
use crate::model::{
    CopyrightRecord, DescriptionRecord, Document, RawTimeData, Settings, StageId, Status,
};
use exif::{In, Reader as ExifReader, Tag, Value};
use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader as XmlReader, XmlVersion};
use std::collections::BTreeMap;
use std::io::Cursor;

/// Maximum number of metadata tags read per photo.
pub const MAX_TAGS: usize = 2000;
/// Maximum XMP size read per photo (4 MiB).
pub const MAX_XMP_BYTES: usize = 4 * 1024 * 1024;
/// Real XMP is nested about ten levels deep; the limit keeps hostile input cheap.
const MAX_XMP_DEPTH: usize = 64;

const XMP_HEADER: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
const PHOTOSHOP_HEADER: &[u8] = b"Photoshop 3.0\0";
const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
const PNG_XMP_KEYWORD: &[u8] = b"XML:com.adobe.xmp\0";

#[derive(Debug, Clone)]
enum RawValue {
    Text(String),
    Binary,
}

#[derive(Debug, Clone)]
struct RawEntry {
    key: String,
    value: RawValue,
}

#[derive(Debug, Default)]
struct JpegMetadata<'a> {
    xmp_packets: Vec<&'a [u8]>,
    photoshop_payloads: Vec<&'a [u8]>,
    warnings: Vec<(String, String)>,
}

struct Extracted {
    status: Status,
    camera_make: Option<String>,
    camera_model: Option<String>,
    copyright: CopyrightRecord,
    description: Option<String>,
    raw_exif: BTreeMap<String, serde_json::Value>,
    raw_iptc: BTreeMap<String, serde_json::Value>,
    raw_xmp: BTreeMap<String, serde_json::Value>,
    location_status: Status,
    latitude: Option<f64>,
    longitude: Option<f64>,
    altitude_m: Option<f64>,
    times: RawTimeData,
    serials: Vec<String>,
    warnings: Vec<(String, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GpsState {
    Absent,
    Valid,
    Invalid,
}

/// The `metadata` stage: reads EXIF, IPTC and XMP, applies privacy cleanup and
/// stores exact coordinates only in the document.
pub struct Metadata;

impl Stage for Metadata {
    fn id(&self) -> StageId {
        StageId::Metadata
    }

    fn run(&self, doc: &mut Document, _ctx: &StageContext) -> Result<(), StageError> {
        let extracted = extract(doc.original_bytes(), doc.settings());
        doc.set_metadata_status(extracted.status);
        doc.set_camera(extracted.camera_make, extracted.camera_model);
        doc.set_copyright(extracted.copyright);
        let description = match extracted.description {
            Some(text) => DescriptionRecord {
                status: Status::Found,
                text: Some(text),
                source: Some("metadata".to_owned()),
                model: None,
            },
            None => DescriptionRecord::empty(Status::None),
        };
        doc.set_description(description);
        doc.set_raw_metadata(extracted.raw_exif, extracted.raw_iptc, extracted.raw_xmp);
        doc.set_location(
            extracted.location_status,
            extracted.latitude,
            extracted.longitude,
            extracted.altitude_m,
        );
        doc.set_raw_times(extracted.times);
        doc.set_serials(extracted.serials);
        for (code, message) in extracted.warnings {
            doc.add_warning(StageId::Metadata, code, message);
        }
        Ok(())
    }
}

fn extract(bytes: &[u8], settings: &Settings) -> Extracted {
    let gps_decimals = settings.gps_decimals;
    let jpeg = scan_jpeg(bytes);
    let mut warnings = jpeg.warnings;
    let mut xmp_packets = jpeg.xmp_packets;
    let mut owned_heif_xmp: Option<Vec<u8>> = None;
    if xmp_packets.is_empty() {
        if let Some(png_xmp) = scan_png_xmp(bytes) {
            xmp_packets.push(png_xmp);
        } else if let Some(webp_xmp) = scan_webp_xmp(bytes) {
            xmp_packets.push(webp_xmp);
        } else if let Some(isobmff_xmp) = scan_isobmff_xmp(bytes) {
            owned_heif_xmp = Some(isobmff_xmp);
        }
    }
    if let Some(heif_xmp) = owned_heif_xmp.as_deref() {
        xmp_packets.push(heif_xmp);
    }
    let mut limit_hit = false;
    let mut times = RawTimeData::default();

    let mut exif_entries = Vec::new();
    let mut camera_make_raw = None;
    let mut camera_model_raw = None;
    let mut exif_copyright_raw = None;
    let mut exif_description_raw = None;
    let mut coords = None;
    let mut altitude = None;
    let mut gps_state = GpsState::Absent;
    let mut has_exif_fields = false;
    let mut cursor = Cursor::new(bytes);
    // One damaged field must not cost the others.
    let exif_result = ExifReader::new()
        .continue_on_error(true)
        .read_from_container(&mut cursor)
        .or_else(|error| {
            error.distill_partial_result(|_| {
                push_warning(
                    &mut warnings,
                    "exif_unreadable",
                    "EXIF is partly unreadable",
                );
            })
        });
    match exif_result {
        Ok(exif_data) => {
            let mut has_gps = false;
            for field in exif_data.fields() {
                if field.ifd_num != In::PRIMARY {
                    continue;
                }
                has_exif_fields = true;
                let name = field.tag.to_string();
                // Without location access, phones still write a GPS block with only a date.
                has_gps |= matches!(field.tag, Tag::GPSLatitude | Tag::GPSLongitude);
                let entry = RawEntry {
                    key: name,
                    value: exif_raw_value(field),
                };
                push_entry(&mut exif_entries, entry, &mut limit_hit);
            }
            camera_make_raw = exif_ascii_field(&exif_data, Tag::Make);
            camera_model_raw = exif_ascii_field(&exif_data, Tag::Model);
            exif_copyright_raw = exif_ascii_field(&exif_data, Tag::Copyright);
            exif_description_raw = exif_ascii_field(&exif_data, Tag::ImageDescription);
            times.exif_date_time_original = exif_ascii_field(&exif_data, Tag::DateTimeOriginal);
            times.exif_offset_time_original = exif_ascii_field(&exif_data, Tag::OffsetTimeOriginal);
            times.exif_date_time_digitized = exif_ascii_field(&exif_data, Tag::DateTimeDigitized);
            times.exif_offset_time_digitized =
                exif_ascii_field(&exif_data, Tag::OffsetTimeDigitized);
            times.exif_date_time = exif_ascii_field(&exif_data, Tag::DateTime);
            times.exif_offset_time = exif_ascii_field(&exif_data, Tag::OffsetTime);
            if has_gps {
                match extract_coordinates(&exif_data) {
                    Ok((latitude, longitude)) => {
                        coords = Some((latitude, longitude));
                        gps_state = GpsState::Valid;
                        match extract_altitude(&exif_data) {
                            Ok(value) => altitude = value,
                            Err(()) => {
                                push_warning(
                                    &mut warnings,
                                    "invalid_altitude",
                                    "GPS altitude is invalid",
                                );
                            }
                        }
                    }
                    Err(()) => {
                        gps_state = GpsState::Invalid;
                        push_warning(&mut warnings, "invalid_gps", "invalid GPS coordinates");
                    }
                }
            }
        }
        Err(exif::Error::NotFound(_) | exif::Error::InvalidFormat("Unknown image format")) => {}
        Err(_) => push_warning(&mut warnings, "exif_unreadable", "EXIF is unreadable"),
    }

    let mut iptc_entries = Vec::new();
    for payload in &jpeg.photoshop_payloads {
        if iptc_entries.len() >= MAX_TAGS {
            limit_hit = true;
            break;
        }
        match photoshop_iptc_blocks(payload) {
            Ok(blocks) => {
                if blocks.is_empty() && payload.is_empty() {
                    push_warning(&mut warnings, "iptc_unreadable", "IPTC data is invalid");
                }
                for block in blocks {
                    match parse_iptc(&block) {
                        Ok((mut entries, truncated)) => {
                            limit_hit |= truncated;
                            if iptc_entries.len() + entries.len() > MAX_TAGS {
                                limit_hit = true;
                                entries.truncate(MAX_TAGS - iptc_entries.len());
                            }
                            iptc_entries.append(&mut entries);
                        }
                        Err(()) => {
                            push_warning(&mut warnings, "iptc_unreadable", "IPTC data is invalid")
                        }
                    }
                }
            }
            Err(()) => push_warning(&mut warnings, "iptc_unreadable", "IPTC data is invalid"),
        }
    }

    let total_xmp: usize = xmp_packets.iter().map(|packet| packet.len()).sum();
    let mut xmp_entries = Vec::new();
    if total_xmp > MAX_XMP_BYTES {
        push_warning(&mut warnings, "xmp_limit", "XMP data exceeds 4 MiB");
    } else if !xmp_packets.is_empty() {
        times.xmp_create_date = parse_xmp_packets(
            &xmp_packets,
            &mut xmp_entries,
            &mut limit_hit,
            &mut warnings,
        );
    }

    let mut serials = Vec::new();
    for entries in [&exif_entries, &iptc_entries, &xmp_entries] {
        for entry in entries {
            if !holds_serial(&entry.key) {
                continue;
            }
            if let RawValue::Text(text) = &entry.value {
                let serial = text.trim();
                if serial.chars().count() >= MIN_SERIAL_CHARS {
                    serials.push(serial.to_lowercase());
                }
            }
        }
    }
    serials.sort();
    serials.dedup();

    let had_content = !exif_entries.is_empty()
        || has_exif_fields
        || !iptc_entries.is_empty()
        || !xmp_entries.is_empty()
        || camera_make_raw.is_some()
        || camera_model_raw.is_some()
        || coords.is_some()
        || gps_state != GpsState::Absent
        || times.exif_date_time_original.is_some()
        || times.exif_date_time_digitized.is_some()
        || times.exif_date_time.is_some()
        || times.xmp_create_date.is_some();

    let iptc_copyright_raw = iptc_entries
        .iter()
        .find(|entry| entry.key == "CopyrightNotice")
        .and_then(|entry| match &entry.value {
            RawValue::Text(text) if !text.trim().is_empty() => Some(text.clone()),
            _ => None,
        });
    let xmp_copyright_raw = xmp_entries
        .iter()
        .find(|entry| is_xmp_copyright_key(&entry.key))
        .and_then(|entry| match &entry.value {
            RawValue::Text(text) if !text.trim().is_empty() => Some(text.clone()),
            _ => None,
        });
    let iptc_description_raw = iptc_entries
        .iter()
        .find(|entry| entry.key == "Caption-Abstract")
        .and_then(|entry| match &entry.value {
            RawValue::Text(text) if !text.trim().is_empty() => Some(text.clone()),
            _ => None,
        });
    let xmp_description_raw = xmp_entries
        .iter()
        .find(|entry| is_xmp_description_key(&entry.key))
        .and_then(|entry| match &entry.value {
            RawValue::Text(text) if !text.trim().is_empty() => Some(text.clone()),
            _ => None,
        });

    let mut read_count = 0usize;
    let cleanup = Cleanup::new(&serials, coords, gps_decimals);
    let mut raw_exif = BTreeMap::new();
    insert_entries(
        exif_entries,
        &mut raw_exif,
        &cleanup,
        &mut read_count,
        &mut limit_hit,
    );
    let mut raw_iptc = BTreeMap::new();
    insert_entries(
        iptc_entries,
        &mut raw_iptc,
        &cleanup,
        &mut read_count,
        &mut limit_hit,
    );
    let mut raw_xmp = BTreeMap::new();
    insert_entries(
        xmp_entries,
        &mut raw_xmp,
        &cleanup,
        &mut read_count,
        &mut limit_hit,
    );
    if limit_hit {
        push_warning(&mut warnings, "metadata_limit", "too many metadata tags");
    }

    let camera_make = camera_cleanup(camera_make_raw, &cleanup);
    let camera_model = camera_cleanup(camera_model_raw, &cleanup);
    let metadata_copyright = camera_cleanup(exif_copyright_raw, &cleanup)
        .or_else(|| camera_cleanup(iptc_copyright_raw, &cleanup))
        .or_else(|| camera_cleanup(xmp_copyright_raw, &cleanup));
    let cli_copyright = camera_cleanup(settings.copyright_cli.clone(), &cleanup);
    let config_copyright = camera_cleanup(settings.copyright.notice.clone(), &cleanup);
    let copyright = if let Some(text) = cli_copyright {
        CopyrightRecord {
            status: Status::Found,
            text: Some(text),
            source: Some("cli".to_owned()),
        }
    } else if let Some(text) =
        config_copyright.filter(|_| settings.writeback.overwrite || metadata_copyright.is_none())
    {
        CopyrightRecord {
            status: Status::Found,
            text: Some(text),
            source: Some("config".to_owned()),
        }
    } else if let Some(text) = metadata_copyright {
        CopyrightRecord {
            status: Status::Found,
            text: Some(text),
            source: Some("metadata".to_owned()),
        }
    } else {
        CopyrightRecord::empty(Status::None)
    };
    let description = camera_cleanup(exif_description_raw, &cleanup)
        .or_else(|| camera_cleanup(iptc_description_raw, &cleanup))
        .or_else(|| camera_cleanup(xmp_description_raw, &cleanup));
    let status = if had_content {
        Status::Found
    } else if !warnings.is_empty() {
        Status::Undetermined
    } else {
        Status::None
    };
    let (location_status, latitude, longitude, altitude_m) = match (gps_state, coords) {
        (GpsState::Absent, _) => (Status::None, None, None, None),
        (GpsState::Valid, Some((latitude, longitude))) => {
            (Status::Found, Some(latitude), Some(longitude), altitude)
        }
        (GpsState::Valid, None) | (GpsState::Invalid, _) => {
            (Status::Undetermined, None, None, None)
        }
    };
    Extracted {
        status,
        camera_make,
        camera_model,
        copyright,
        description,
        raw_exif,
        raw_iptc,
        raw_xmp,
        location_status,
        latitude,
        longitude,
        altitude_m,
        times,
        serials,
        warnings,
    }
}

fn push_warning(warnings: &mut Vec<(String, String)>, code: &str, message: &str) {
    // A crafted file could repeat the same defect a million times.
    if !warnings.iter().any(|(c, m)| c == code && m == message) {
        warnings.push((code.to_owned(), message.to_owned()));
    }
}

fn camera_cleanup(value: Option<String>, cleanup: &Cleanup<'_>) -> Option<String> {
    let value = value?;
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    sanitize_text(trimmed, cleanup)
}

fn exif_ascii_field(exif_data: &exif::Exif, tag: Tag) -> Option<String> {
    let field = exif_data.get_field(tag, In::PRIMARY)?;
    match &field.value {
        Value::Ascii(values) => values.iter().find_map(|bytes| ascii_bytes_text(bytes)),
        _ => None,
    }
}

fn ascii_bytes_text(bytes: &[u8]) -> Option<String> {
    let end = bytes.iter().rposition(|&byte| byte != 0);
    let end = end.map(|index| index + 1)?;
    let slice = &bytes[..end];
    if slice.contains(&0) {
        return None;
    }
    Some(String::from_utf8_lossy(slice).into_owned())
}

fn exif_raw_value(field: &exif::Field) -> RawValue {
    match &field.value {
        Value::Ascii(values) => {
            let parts: Vec<String> = values
                .iter()
                .filter_map(|bytes| ascii_bytes_text(bytes))
                .collect();
            if parts.is_empty() {
                RawValue::Binary
            } else {
                RawValue::Text(parts.join(", "))
            }
        }
        Value::Undefined(..) | Value::Unknown(..) | Value::Byte(_) | Value::SByte(_) => {
            RawValue::Binary
        }
        _ => RawValue::Text(field.display_value().to_string()),
    }
}

fn gps_ref(exif_data: &exif::Exif, tag: Tag) -> Option<char> {
    let field = exif_data.get_field(tag, In::PRIMARY)?;
    match &field.value {
        Value::Ascii(values) => values.iter().find_map(|bytes| {
            let text = ascii_bytes_text(bytes)?;
            text.chars().next().map(|c| c.to_ascii_uppercase())
        }),
        _ => None,
    }
}

fn rational_triplet(exif_data: &exif::Exif, tag: Tag) -> Option<[f64; 3]> {
    let field = exif_data.get_field(tag, In::PRIMARY)?;
    let Value::Rational(values) = &field.value else {
        return None;
    };
    if values.len() != 3 {
        return None;
    }
    let mut result = [0.0f64; 3];
    for (slot, value) in result.iter_mut().zip(values.iter()) {
        if value.denom == 0 {
            return None;
        }
        *slot = f64::from(value.num) / f64::from(value.denom);
    }
    Some(result)
}

fn coordinate_from_parts(parts: [f64; 3], limit: f64) -> Option<f64> {
    if parts.iter().any(|value| !value.is_finite()) {
        return None;
    }
    if parts[0] < 0.0 || parts[1] < 0.0 || parts[1] >= 60.0 || parts[2] < 0.0 || parts[2] >= 60.0 {
        return None;
    }
    let value = parts[0] + parts[1] / 60.0 + parts[2] / 3600.0;
    if value > limit {
        None
    } else {
        Some(value)
    }
}

fn extract_coordinates(exif_data: &exif::Exif) -> Result<(f64, f64), ()> {
    let lat_ref = gps_ref(exif_data, Tag::GPSLatitudeRef).ok_or(())?;
    let lon_ref = gps_ref(exif_data, Tag::GPSLongitudeRef).ok_or(())?;
    if !matches!(lat_ref, 'N' | 'S') || !matches!(lon_ref, 'E' | 'W') {
        return Err(());
    }
    let lat_parts = rational_triplet(exif_data, Tag::GPSLatitude).ok_or(())?;
    let lon_parts = rational_triplet(exif_data, Tag::GPSLongitude).ok_or(())?;
    let lat = coordinate_from_parts(lat_parts, 90.0).ok_or(())?;
    let lon = coordinate_from_parts(lon_parts, 180.0).ok_or(())?;
    let latitude = if lat_ref == 'S' { -lat } else { lat };
    let longitude = if lon_ref == 'W' { -lon } else { lon };
    if !(-90.0..=90.0).contains(&latitude) || !(-180.0..=180.0).contains(&longitude) {
        return Err(());
    }
    Ok((latitude, longitude))
}

fn extract_altitude(exif_data: &exif::Exif) -> Result<Option<f64>, ()> {
    let Some(field) = exif_data.get_field(Tag::GPSAltitude, In::PRIMARY) else {
        return Ok(None);
    };
    let Value::Rational(values) = &field.value else {
        return Err(());
    };
    let value = values.first().ok_or(())?;
    if value.denom == 0 {
        return Err(());
    }
    let mut altitude = f64::from(value.num) / f64::from(value.denom);
    if let Some(reference) = exif_data.get_field(Tag::GPSAltitudeRef, In::PRIMARY) {
        let below = match &reference.value {
            Value::Byte(bytes) => match bytes.first().copied() {
                Some(0) => false,
                Some(1) => true,
                _ => return Err(()),
            },
            Value::Short(values) => match values.first().copied() {
                Some(0) => false,
                Some(1) => true,
                _ => return Err(()),
            },
            _ => return Err(()),
        };
        if below {
            altitude = -altitude;
        }
    }
    if !altitude.is_finite() {
        return Err(());
    }
    Ok(Some(altitude.round()))
}

fn mark_jpeg_malformed(result: &mut JpegMetadata<'_>) {
    push_warning(
        &mut result.warnings,
        "jpeg_metadata",
        "malformed JPEG metadata segment",
    );
}

fn scan_jpeg(bytes: &[u8]) -> JpegMetadata<'_> {
    let mut result = JpegMetadata::default();
    if bytes.len() < 2 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return result;
    }
    let mut pos = 2usize;
    while pos < bytes.len() {
        if bytes[pos] != 0xFF {
            mark_jpeg_malformed(&mut result);
            break;
        }
        while pos < bytes.len() && bytes[pos] == 0xFF {
            pos += 1;
        }
        if pos >= bytes.len() {
            mark_jpeg_malformed(&mut result);
            break;
        }
        let marker = bytes[pos];
        pos += 1;
        match marker {
            0xD8 => continue,
            0xD9 => break,
            0x01 | 0xD0..=0xD7 => continue,
            0xDA => break,
            _ => {
                let Some(header_end) = pos.checked_add(2) else {
                    mark_jpeg_malformed(&mut result);
                    break;
                };
                if header_end > bytes.len() {
                    mark_jpeg_malformed(&mut result);
                    break;
                }
                let length = usize::from(u16::from_be_bytes([bytes[pos], bytes[pos + 1]]));
                if length < 2 {
                    mark_jpeg_malformed(&mut result);
                    break;
                }
                let Some(segment_end) = pos.checked_add(length) else {
                    mark_jpeg_malformed(&mut result);
                    break;
                };
                if segment_end > bytes.len() {
                    mark_jpeg_malformed(&mut result);
                    break;
                }
                let data = &bytes[header_end..segment_end];
                match marker {
                    0xE1 => {
                        if let Some(packet) = data.strip_prefix(XMP_HEADER) {
                            result.xmp_packets.push(packet);
                        }
                    }
                    0xED => {
                        if let Some(payload) = data.strip_prefix(PHOTOSHOP_HEADER) {
                            result.photoshop_payloads.push(payload);
                        }
                    }
                    _ => {}
                }
                pos = segment_end;
            }
        }
    }
    result
}

fn photoshop_iptc_blocks(data: &[u8]) -> Result<Vec<Vec<u8>>, ()> {
    let mut blocks = Vec::new();
    let mut pos = 0usize;
    while pos < data.len() {
        if data.len() - pos < 4 || &data[pos..pos + 4] != b"8BIM" {
            return Err(());
        }
        pos += 4;
        if data.len() - pos < 2 {
            return Err(());
        }
        let id = u16::from_be_bytes([data[pos], data[pos + 1]]);
        pos += 2;
        if pos >= data.len() {
            return Err(());
        }
        let name_len = usize::from(data[pos]);
        pos += 1;
        let name_total = name_len.checked_add(1).ok_or(())?;
        let name_end = pos.checked_add(name_len).ok_or(())?;
        if name_end > data.len() {
            return Err(());
        }
        pos = name_end;
        if name_total % 2 == 1 {
            if pos >= data.len() {
                return Err(());
            }
            pos += 1;
        }
        if data.len() - pos < 4 {
            return Err(());
        }
        let size = u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]);
        let size = usize::try_from(size).map_err(|_| ())?;
        pos += 4;
        let data_end = pos.checked_add(size).ok_or(())?;
        if data_end > data.len() {
            return Err(());
        }
        if id == 0x0404 {
            blocks.push(data[pos..data_end].to_vec());
        }
        pos = data_end;
        if size % 2 == 1 && pos < data.len() {
            pos += 1;
        }
    }
    Ok(blocks)
}

fn parse_iptc(data: &[u8]) -> Result<(Vec<RawEntry>, bool), ()> {
    let mut entries = Vec::new();
    let mut truncated = false;
    let mut pos = 0usize;
    while pos < data.len() {
        if data[pos] == 0 && data[pos..].iter().all(|&byte| byte == 0) {
            break;
        }
        if data.len() - pos < 5 || data[pos] != 0x1C {
            return Err(());
        }
        let record = data[pos + 1];
        let dataset = data[pos + 2];
        let length_field = u16::from_be_bytes([data[pos + 3], data[pos + 4]]);
        pos += 5;
        let length = if length_field & 0x8000 != 0 {
            let count = usize::from(length_field & 0x7FFF);
            if count == 0 || count > 4 || data.len() - pos < count {
                return Err(());
            }
            let mut length = 0usize;
            for &byte in &data[pos..pos + count] {
                length = length
                    .checked_mul(256)
                    .and_then(|value| value.checked_add(usize::from(byte)))
                    .ok_or(())?;
            }
            pos += count;
            length
        } else {
            usize::from(length_field)
        };
        let end = pos.checked_add(length).ok_or(())?;
        if end > data.len() {
            return Err(());
        }
        let value = &data[pos..end];
        pos = end;
        if value.is_empty() {
            continue;
        }
        let key = match iptc_dataset_name(record, dataset) {
            Some(name) => name.to_owned(),
            None => format!("{record}:{dataset}"),
        };
        let raw = if value.contains(&0) {
            RawValue::Binary
        } else {
            match std::str::from_utf8(value) {
                Ok(text) => RawValue::Text(text.to_owned()),
                Err(_) => RawValue::Binary,
            }
        };
        if entries.len() >= MAX_TAGS {
            truncated = true;
        } else {
            entries.push(RawEntry { key, value: raw });
        }
    }
    Ok((entries, truncated))
}

fn iptc_dataset_name(record: u8, dataset: u8) -> Option<&'static str> {
    match (record, dataset) {
        (1, 90) => Some("CodedCharacterSet"),
        (1, 100) => Some("UniqueObjectName"),
        (2, 5) => Some("ObjectName"),
        (2, 10) => Some("EditStatus"),
        (2, 15) => Some("Category"),
        (2, 25) => Some("Keywords"),
        (2, 40) => Some("SpecialInstructions"),
        (2, 80) => Some("By-line"),
        (2, 85) => Some("By-lineTitle"),
        (2, 90) => Some("City"),
        (2, 92) => Some("Sub-location"),
        (2, 95) => Some("Province-State"),
        (2, 100) => Some("Country-PrimaryLocationCode"),
        (2, 101) => Some("Country-PrimaryLocationName"),
        (2, 103) => Some("OriginalTransmissionReference"),
        (2, 105) => Some("Headline"),
        (2, 110) => Some("Credit"),
        (2, 115) => Some("Source"),
        (2, 116) => Some("CopyrightNotice"),
        (2, 120) => Some("Caption-Abstract"),
        (2, 122) => Some("Writer-Editor"),
        (2, 130) => Some("ImageTitle"),
        (2, 150) => Some("LanguageIdentifier"),
        _ => None,
    }
}

struct XmpParsed {
    entries: Vec<RawEntry>,
    create_date: Option<String>,
    truncated: bool,
}

struct XmpError {
    code: &'static str,
    message: &'static str,
}

impl XmpError {
    fn new(code: &'static str, message: &'static str) -> Self {
        Self { code, message }
    }
}

fn parse_xmp_packets(
    packets: &[&[u8]],
    entries: &mut Vec<RawEntry>,
    limit_hit: &mut bool,
    warnings: &mut Vec<(String, String)>,
) -> Option<String> {
    let mut create_date = None;
    for packet in packets {
        let Ok(xml) = std::str::from_utf8(packet) else {
            push_warning(warnings, "xmp_unreadable", "XMP data is not UTF-8");
            continue;
        };
        let xml = xml.trim_start_matches('\u{feff}').trim_end_matches('\0');
        match parse_xmp(xml) {
            Ok(parsed) => {
                *limit_hit |= parsed.truncated;
                if create_date.is_none() {
                    create_date = parsed.create_date;
                }
                for entry in parsed.entries {
                    push_entry(entries, entry, limit_hit);
                }
            }
            Err(error) => push_warning(warnings, error.code, error.message),
        }
    }
    create_date
}

fn parse_xmp(xml: &str) -> Result<XmpParsed, XmpError> {
    let invalid = || XmpError::new("xmp_unreadable", "XMP data is invalid");
    let mut reader = XmlReader::from_str(xml);
    let mut path: Vec<String> = Vec::new();
    let mut text = String::new();
    let mut entries = Vec::new();
    let mut truncated = false;
    let mut saw_element = false;
    loop {
        match reader.read_event().map_err(|_| invalid())? {
            Event::Start(start) => {
                saw_element = true;
                finalize_text(&mut entries, &path, &mut text, &mut truncated);
                if path.len() >= MAX_XMP_DEPTH {
                    return Err(invalid());
                }
                path.push(start.name().as_ref().to_owned());
                push_attributes(&start, &path, &mut entries, &mut truncated)?;
            }
            Event::Empty(empty) => {
                saw_element = true;
                finalize_text(&mut entries, &path, &mut text, &mut truncated);
                path.push(empty.name().as_ref().to_owned());
                push_attributes(&empty, &path, &mut entries, &mut truncated)?;
                path.pop();
            }
            Event::End(_) => {
                finalize_text(&mut entries, &path, &mut text, &mut truncated);
                path.pop().ok_or_else(invalid)?;
            }
            Event::Text(part) => text.push_str(&part.xml10_content()),
            Event::CData(part) => text.push_str(&part.xml10_content()),
            Event::DocType(_) => {
                return Err(XmpError::new("xmp_doctype", "XMP doctype not allowed"));
            }
            // Only character references and the five predefined entities; nothing is expanded.
            Event::GeneralRef(reference) => match reference.resolve_char_ref() {
                Ok(Some(character)) => text.push(character),
                Ok(None) => match resolve_predefined_entity(&reference) {
                    Some(value) => text.push_str(value),
                    None => return Err(XmpError::new("xmp_entity", "XMP entity unsupported")),
                },
                Err(_) => return Err(invalid()),
            },
            Event::Eof => break,
            _ => {}
        }
    }
    if !path.is_empty() || !saw_element {
        return Err(invalid());
    }
    let create_date = entries
        .iter()
        .find(|entry: &&RawEntry| local_xmp_name(&entry.key) == "CreateDate")
        .and_then(|entry| match &entry.value {
            RawValue::Text(text) if !text.is_empty() => Some(text.clone()),
            _ => None,
        });
    Ok(XmpParsed {
        entries,
        create_date,
        truncated,
    })
}

fn push_attributes(
    element: &BytesStart<'_>,
    path: &[String],
    entries: &mut Vec<RawEntry>,
    truncated: &mut bool,
) -> Result<(), XmpError> {
    let parent = path.join("/");
    for attribute in element.attributes() {
        let attribute =
            attribute.map_err(|_| XmpError::new("xmp_unreadable", "XMP attributes are invalid"))?;
        let value = attribute
            .normalized_value(XmlVersion::default())
            .map_err(|_| XmpError::new("xmp_entity", "XMP entity unsupported"))?;
        let entry = RawEntry {
            key: format!("{parent}/@{}", attribute.key.as_ref()),
            value: RawValue::Text(value.into_owned()),
        };
        push_entry(entries, entry, truncated);
    }
    Ok(())
}

fn local_xmp_name(key: &str) -> &str {
    let last = key.rsplit('/').next().unwrap_or(key);
    let last = last.strip_prefix('@').unwrap_or(last);
    last.rsplit(':').next().unwrap_or(last)
}

fn scan_png_xmp(bytes: &[u8]) -> Option<&[u8]> {
    if bytes.len() < 8 || &bytes[..8] != PNG_SIGNATURE {
        return None;
    }
    let mut pos = 8usize;
    while pos + 12 <= bytes.len() {
        let len = usize::try_from(u32::from_be_bytes([
            bytes[pos],
            bytes[pos + 1],
            bytes[pos + 2],
            bytes[pos + 3],
        ]))
        .ok()?;
        let kind = &bytes[pos + 4..pos + 8];
        let data_start = pos + 8;
        let data_end = data_start.checked_add(len)?;
        let chunk_end = data_end.checked_add(4)?;
        if chunk_end > bytes.len() {
            return None;
        }
        if kind == b"iTXt" {
            let payload = &bytes[data_start..data_end];
            if let Some(rest) = payload.strip_prefix(PNG_XMP_KEYWORD) {
                if rest.len() >= 4 && rest[0] == 0 {
                    let after_flags = &rest[2..];
                    if let Some(lang_nul) = after_flags.iter().position(|&b| b == 0) {
                        let after_lang = &after_flags[lang_nul + 1..];
                        if let Some(trans_nul) = after_lang.iter().position(|&b| b == 0) {
                            return Some(&after_lang[trans_nul + 1..]);
                        }
                    }
                }
            }
        }
        pos = chunk_end;
    }
    None
}

fn scan_webp_xmp(bytes: &[u8]) -> Option<&[u8]> {
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return None;
    }
    let mut pos = 12usize;
    while pos + 8 <= bytes.len() {
        let fourcc = &bytes[pos..pos + 4];
        let len = usize::try_from(u32::from_le_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ]))
        .ok()?;
        let data_start = pos + 8;
        let data_end = data_start.checked_add(len)?;
        if data_end > bytes.len() {
            return None;
        }
        if fourcc == b"XMP " {
            return Some(&bytes[data_start..data_end]);
        }
        pos = data_end.checked_add(len % 2)?;
    }
    None
}

fn read_be_u16(bytes: &[u8], off: usize) -> Option<u16> {
    let s = bytes.get(off..off + 2)?;
    Some(u16::from_be_bytes([s[0], s[1]]))
}

fn read_be_u32(bytes: &[u8], off: usize) -> Option<u32> {
    let s = bytes.get(off..off + 4)?;
    Some(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

fn read_be_u64(bytes: &[u8], off: usize) -> Option<u64> {
    let s = bytes.get(off..off + 8)?;
    Some(u64::from_be_bytes([
        s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
    ]))
}

fn read_be_var(bytes: &[u8], off: &mut usize, size: u8) -> Option<u64> {
    match size {
        0 => Some(0),
        4 => {
            let v = u64::from(read_be_u32(bytes, *off)?);
            *off = off.checked_add(4)?;
            Some(v)
        }
        8 => {
            let v = read_be_u64(bytes, *off)?;
            *off = off.checked_add(8)?;
            Some(v)
        }
        _ => None,
    }
}

fn next_isobmff_box(bytes: &[u8], pos: usize, limit: usize) -> Option<(usize, usize, [u8; 4])> {
    if pos + 8 > limit || limit > bytes.len() {
        return None;
    }
    let size32 = read_be_u32(bytes, pos)?;
    let kind: [u8; 4] = bytes.get(pos + 4..pos + 8)?.try_into().ok()?;
    let (hdr_len, total_size) = if size32 == 1 {
        let size64 = usize::try_from(read_be_u64(bytes, pos + 8)?).ok()?;
        (16usize, size64)
    } else if size32 == 0 {
        (8usize, limit.checked_sub(pos)?)
    } else {
        (8usize, usize::try_from(size32).ok()?)
    };
    if total_size < hdr_len {
        return None;
    }
    let end = pos.checked_add(total_size)?;
    if end > limit {
        return None;
    }
    Some((pos + hdr_len, end, kind))
}

fn read_cstr(bytes: &[u8], off: &mut usize) -> Option<String> {
    let slice = bytes.get(*off..)?;
    let nul = slice.iter().position(|&b| b == 0)?;
    let text = std::str::from_utf8(&slice[..nul]).ok()?.to_owned();
    *off = off.checked_add(nul + 1)?;
    Some(text)
}

/// Extracts uncompressed XMP (`mime` / `application/rdf+xml`) from a HEIF/HEIC or AVIF ISOBMFF container.
fn scan_isobmff_xmp(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.get(4..8) != Some(b"ftyp") {
        return None;
    }
    let mut meta_range: Option<(usize, usize)> = None;
    let mut pos = 0usize;
    while pos + 8 <= bytes.len() {
        let (data_start, end, kind) = next_isobmff_box(bytes, pos, bytes.len())?;
        if &kind == b"meta" {
            let children_start = data_start.checked_add(4)?;
            if children_start <= end {
                meta_range = Some((children_start, end));
            }
            break;
        }
        pos = end;
    }
    let (meta_start, meta_end) = meta_range?;

    let mut primary_id: Option<u32> = None;
    let mut xmp_ids: Vec<u32> = Vec::new();
    let mut cdsc_refs: Vec<(u32, Vec<u32>)> = Vec::new();
    let mut idat_range: Option<(usize, usize)> = None;
    let mut iloc_slice: Option<&[u8]> = None;

    let mut mpos = meta_start;
    while mpos + 8 <= meta_end {
        let (cstart, cend, ckind) = next_isobmff_box(bytes, mpos, meta_end)?;
        let payload = bytes.get(cstart..cend)?;
        match &ckind {
            b"pitm" => {
                let ver = *payload.first()?;
                primary_id = if ver == 0 {
                    read_be_u16(payload, 4).map(u32::from)
                } else {
                    read_be_u32(payload, 4)
                };
            }
            b"idat" => {
                idat_range = Some((cstart, cend));
            }
            b"iloc" => {
                iloc_slice = Some(payload);
            }
            b"iinf" => {
                let ver = *payload.first()?;
                let (count, mut ipos) = if ver == 0 {
                    (usize::from(read_be_u16(payload, 4)?), 6usize)
                } else {
                    (usize::try_from(read_be_u32(payload, 4)?).ok()?, 8usize)
                };
                for _ in 0..count {
                    let (estart, eend, ekind) = next_isobmff_box(payload, ipos, payload.len())?;
                    ipos = eend;
                    if &ekind != b"infe" {
                        continue;
                    }
                    let ep = payload.get(estart..eend)?;
                    let ever = *ep.first()?;
                    let (item_id, mut cur) = if ever == 2 {
                        (u32::from(read_be_u16(ep, 4)?), 8usize)
                    } else if ever == 3 {
                        (read_be_u32(ep, 4)?, 10usize)
                    } else {
                        continue;
                    };
                    let item_type = ep.get(cur..cur + 4)?;
                    cur += 4;
                    if item_type != b"mime" {
                        continue;
                    }
                    let _item_name = read_cstr(ep, &mut cur)?;
                    let content_type = read_cstr(ep, &mut cur)?;
                    let content_encoding = if cur < ep.len() {
                        read_cstr(ep, &mut cur).unwrap_or_default()
                    } else {
                        String::new()
                    };
                    if content_type.eq_ignore_ascii_case("application/rdf+xml")
                        && content_encoding.is_empty()
                    {
                        xmp_ids.push(item_id);
                    }
                }
            }
            b"iref" => {
                let ver = *payload.first()?;
                let mut rpos = 4usize;
                while rpos + 8 <= payload.len() {
                    let (rstart, rend, rkind) = next_isobmff_box(payload, rpos, payload.len())?;
                    rpos = rend;
                    if &rkind != b"cdsc" {
                        continue;
                    }
                    let rp = payload.get(rstart..rend)?;
                    let (from_id, mut cur) = if ver == 0 {
                        (u32::from(read_be_u16(rp, 0)?), 2usize)
                    } else {
                        (read_be_u32(rp, 0)?, 4usize)
                    };
                    let ref_count = usize::from(read_be_u16(rp, cur)?);
                    cur += 2;
                    let mut targets = Vec::with_capacity(ref_count.min(64));
                    for _ in 0..ref_count {
                        let to_id = if ver == 0 {
                            let id = u32::from(read_be_u16(rp, cur)?);
                            cur += 2;
                            id
                        } else {
                            let id = read_be_u32(rp, cur)?;
                            cur += 4;
                            id
                        };
                        targets.push(to_id);
                    }
                    cdsc_refs.push((from_id, targets));
                }
            }
            _ => {}
        }
        mpos = cend;
    }

    if xmp_ids.is_empty() {
        return None;
    }
    let target_id = primary_id
        .and_then(|pid| {
            xmp_ids.iter().copied().find(|&xid| {
                cdsc_refs
                    .iter()
                    .any(|(from, tos)| *from == xid && tos.contains(&pid))
            })
        })
        .unwrap_or(xmp_ids[0]);

    let iloc = iloc_slice?;
    let ver = *iloc.first()?;
    if ver > 2 {
        return None;
    }
    let b4 = *iloc.get(4)?;
    let b5 = *iloc.get(5)?;
    let offset_size = b4 >> 4;
    let length_size = b4 & 0x0F;
    let base_offset_size = b5 >> 4;
    let index_size = if ver == 1 || ver == 2 { b5 & 0x0F } else { 0 };
    if ![0, 4, 8].contains(&offset_size)
        || ![0, 4, 8].contains(&length_size)
        || ![0, 4, 8].contains(&base_offset_size)
        || ![0, 4, 8].contains(&index_size)
    {
        return None;
    }
    let (item_count, mut cur) = if ver < 2 {
        (usize::from(read_be_u16(iloc, 6)?), 8usize)
    } else {
        (usize::try_from(read_be_u32(iloc, 6)?).ok()?, 10usize)
    };
    for _ in 0..item_count {
        let item_id = if ver < 2 {
            let id = u32::from(read_be_u16(iloc, cur)?);
            cur += 2;
            id
        } else {
            let id = read_be_u32(iloc, cur)?;
            cur += 4;
            id
        };
        let construction_method = if ver == 1 || ver == 2 {
            let cm = read_be_u16(iloc, cur)? & 0x000F;
            cur += 2;
            cm as u8
        } else {
            0u8
        };
        let data_ref_index = read_be_u16(iloc, cur)?;
        cur += 2;
        let base_offset = read_be_var(iloc, &mut cur, base_offset_size)?;
        let extent_count = usize::from(read_be_u16(iloc, cur)?);
        cur += 2;

        let mut extents = Vec::new();
        for _ in 0..extent_count {
            if (ver == 1 || ver == 2) && index_size > 0 {
                let _ = read_be_var(iloc, &mut cur, index_size)?;
            }
            let ext_offset = read_be_var(iloc, &mut cur, offset_size)?;
            let ext_length = read_be_var(iloc, &mut cur, length_size)?;
            if item_id == target_id {
                extents.push((ext_offset, ext_length));
            }
        }
        if item_id == target_id {
            if data_ref_index != 0 || construction_method > 1 {
                return None;
            }
            let mut out = Vec::new();
            for (ext_offset, ext_length) in extents {
                let len = usize::try_from(ext_length).ok()?;
                if out.len().saturating_add(len) > MAX_XMP_BYTES + 1 {
                    // Signal oversized XMP so extract() emits the standard xmp_limit warning.
                    return Some(vec![b' '; MAX_XMP_BYTES + 1]);
                }
                let rel = usize::try_from(base_offset.checked_add(ext_offset)?).ok()?;
                let slice = if construction_method == 0 {
                    bytes.get(rel..rel.checked_add(len)?)?
                } else {
                    let (idat_start, idat_end) = idat_range?;
                    let idat = bytes.get(idat_start..idat_end)?;
                    idat.get(rel..rel.checked_add(len)?)?
                };
                out.extend_from_slice(slice);
            }
            return (!out.is_empty()).then_some(out);
        }
    }
    None
}

fn is_xmp_description_key(key: &str) -> bool {
    is_xmp_property_key(key, "dc", "description")
}

fn is_xmp_copyright_key(key: &str) -> bool {
    is_xmp_property_key(key, "dc", "rights")
        || is_xmp_property_key(key, "plus", "CopyrightOwnerName")
}

fn is_xmp_property_key(key: &str, expected_prefix: &str, expected_local: &str) -> bool {
    let last = key.rsplit('/').next().unwrap_or(key);
    if let Some(attr) = last.strip_prefix('@') {
        return matches_xmp_qname(attr, expected_prefix, expected_local);
    }
    key.split('/').any(|segment| {
        !segment.starts_with('@') && matches_xmp_qname(segment, expected_prefix, expected_local)
    })
}

fn matches_xmp_qname(qname: &str, expected_prefix: &str, expected_local: &str) -> bool {
    match qname.split_once(':') {
        Some((prefix, local)) => prefix == expected_prefix && local == expected_local,
        None => false,
    }
}

fn push_entry(entries: &mut Vec<RawEntry>, entry: RawEntry, truncated: &mut bool) {
    // Serial numbers are still needed to clean the other values; they are never published.
    if entries.len() >= MAX_TAGS && !holds_serial(&entry.key) {
        *truncated = true;
    } else {
        entries.push(entry);
    }
}

fn finalize_text(
    entries: &mut Vec<RawEntry>,
    path: &[String],
    text: &mut String,
    truncated: &mut bool,
) {
    let value = std::mem::take(text);
    if value.trim().is_empty() || path.is_empty() {
        return;
    }
    let entry = RawEntry {
        key: path.join("/"),
        value: RawValue::Text(value),
    };
    push_entry(entries, entry, truncated);
}

fn insert_entries(
    entries: Vec<RawEntry>,
    map: &mut BTreeMap<String, serde_json::Value>,
    cleanup: &Cleanup<'_>,
    read_count: &mut usize,
    limit_hit: &mut bool,
) {
    for entry in entries {
        if *read_count >= MAX_TAGS {
            *limit_hit = true;
            continue;
        }
        *read_count += 1;
        if name_is_dropped(&entry.key) {
            continue;
        }
        let RawValue::Text(text) = entry.value else {
            continue;
        };
        let Some(text) = sanitize_text(&text, cleanup) else {
            continue;
        };
        let key = unique_key(map, entry.key);
        map.insert(key, serde_json::Value::String(text));
    }
}

fn unique_key(map: &BTreeMap<String, serde_json::Value>, key: String) -> String {
    if !map.contains_key(&key) {
        return key;
    }
    let base = key;
    let mut index = 2usize;
    loop {
        let candidate = format!("{base} #{index}");
        if !map.contains_key(&candidate) {
            return candidate;
        }
        index += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn xmp_texts(xml: &str) -> Option<Vec<(String, String)>> {
        let parsed = parse_xmp(xml).ok()?;
        let pairs = parsed
            .entries
            .into_iter()
            .filter_map(|entry| match entry.value {
                RawValue::Text(text) => Some((entry.key, text)),
                RawValue::Binary => None,
            });
        Some(pairs.collect())
    }

    #[test]
    fn xmp_references_are_resolved_but_not_expanded() {
        let pair = |key: &str, value: &str| (key.to_owned(), value.to_owned());
        assert_eq!(
            xmp_texts("<a b=\"x &amp; y\">1 &lt; &#50;\u{e000}<c><![CDATA[&d;]]></c></a>"),
            Some(vec![
                pair("a/@b", "x & y"),
                pair("a", "1 < 2\u{e000}"),
                pair("a/c", "&d;"),
            ])
        );
        assert_eq!(xmp_texts("<a>&other;</a>"), None);
        assert_eq!(xmp_texts("<a b=\"&other;\"/>"), None);
        assert_eq!(xmp_texts("<a><b></a>"), None);
        let deep = "<a>".repeat(100_000);
        assert_eq!(xmp_texts(&deep), None);
    }

    #[test]
    fn repeated_defects_give_one_warning_and_serials_survive_the_limit() {
        let mut jpeg = vec![0xFF, 0xD8];
        for _ in 0..1000 {
            jpeg.extend_from_slice(&[0xFF, 0xED, 0, 16]);
            jpeg.extend_from_slice(PHOTOSHOP_HEADER);
        }
        jpeg.extend_from_slice(&[0xFF, 0xD9]);
        assert_eq!(extract(&jpeg, &Settings::default()).warnings.len(), 1);

        let mut entries = Vec::new();
        let mut truncated = false;
        for key in std::iter::repeat_n("Title", MAX_TAGS + 1).chain(["BodySerialNumber"]) {
            let entry = RawEntry {
                key: key.to_owned(),
                value: RawValue::Binary,
            };
            push_entry(&mut entries, entry, &mut truncated);
        }
        assert!(truncated);
        assert_eq!(entries.len(), MAX_TAGS + 1);
    }
}
