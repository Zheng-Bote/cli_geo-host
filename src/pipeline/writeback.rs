//! Pure-Rust lossless opt-in metadata writeback into original files (ADR 0014).
//!
//! Supports JPEG (APP1 XMP + APP13 Photoshop IPTC), PNG (`iTXt` XMP chunk) and WebP (RIFF `XMP `
//! chunk). Compressed pixel data, EXIF blocks and ICC profiles remain byte-identical.

use crate::model::{Document, ImageFormat, Status, WritebackConfig};
use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader as XmlReader, Writer as XmlWriter, XmlVersion};
use std::collections::BTreeSet;
use std::fs;
use std::io::{Cursor, Write};
use std::path::Path;
use tempfile::Builder;
use thiserror::Error;

const XMP_HEADER: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
const PHOTOSHOP_HEADER: &[u8] = b"Photoshop 3.0\0";
const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
const PNG_XMP_KEYWORD: &[u8] = b"XML:com.adobe.xmp\0";
const MAX_JPEG_SEGMENT_DATA: usize = 65_533;
const TEMP_PREFIX: &str = ".flagged_thumbs-wb-";
const TEMP_SUFFIX: &str = ".tmp";
const IPTC_UTF8_ENV: &[u8] = b"\x1b%G";
const UNKNOWN_TIMEZONE: &str = "unknown";

/// Non-fatal failure during optional metadata writeback.
/// Messages never include file paths so they are safe to store in `web/*.json` warnings.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum WritebackError {
    #[error("original file is a symbolic link; metadata writeback skipped")]
    Symlink,
    #[error("original file is not a regular file; metadata writeback skipped")]
    NotRegularFile,
    #[error("metadata writeback is not supported for format {0}")]
    UnsupportedFormat(String),
    #[error("original container could not be updated: {0}")]
    MalformedContainer(String),
    #[error("metadata segment exceeds container size limit: {0}")]
    TooLarge(String),
    #[error("cannot write updated metadata to original file")]
    Io,
}

impl WritebackError {
    /// Stable warning code written into the photo JSON record.
    pub const fn warning_code(&self) -> &'static str {
        match self {
            Self::Symlink => "writeback_symlink",
            Self::NotRegularFile => "writeback_not_file",
            Self::UnsupportedFormat(_) => "writeback_unsupported_format",
            Self::MalformedContainer(_) => "writeback_malformed",
            Self::TooLarge(_) => "writeback_limit",
            Self::Io => "writeback_io",
        }
    }
}

/// Resolved metadata fields to inject into an original file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MetadataPatch {
    pub country_code: Option<String>,
    pub country: Option<String>,
    pub state: Option<String>,
    pub city: Option<String>,
    pub country_local: Option<String>,
    pub state_local: Option<String>,
    pub city_local: Option<String>,
    pub address_english: Option<String>,
    pub address_local: Option<String>,
    pub continent: Option<String>,
    pub flag_unicode: Option<String>,
    pub timezone: Option<String>,
    pub keywords: Vec<String>,
    /// Reserved for feature `photo-description` (dc:description / IPTC Caption-Abstract).
    pub description: Option<String>,
}

impl MetadataPatch {
    /// Builds a patch from a processed document according to `cfg`.
    pub fn from_document(doc: &Document, cfg: &WritebackConfig) -> Self {
        let mut patch = Self::default();
        let place = doc.place();
        let country = doc.country();

        if cfg.address && place.status == Status::Found {
            patch.country_code = place.country_code.clone().or_else(|| country.code.clone());
            patch.country = place.country.clone();
            patch.state = place.region.clone();
            patch.city = place.city.clone();
            patch.country_local = place.local_country.clone();
            patch.state_local = place.local_region.clone();
            patch.city_local = place.local_city.clone();
            patch.address_english = join_parts(&[
                place.city.as_deref(),
                place.region.as_deref(),
                place.country.as_deref(),
            ]);
            patch.address_local = join_parts(&[
                place.local_city.as_deref(),
                place.local_region.as_deref(),
                place.local_country.as_deref(),
            ]);
        }

        if cfg.country_flag && country.status == Status::Found {
            patch.continent = country.continent.clone();
            patch.flag_unicode = country.flag_emoji.clone();
            if patch.country_code.is_none() {
                patch.country_code = country.code.clone();
            }
            if patch.country.is_none() {
                patch.country = country.name.clone();
            }
        }

        if cfg.timezone {
            if let Some(tz) = doc.timeline().timezone.as_deref() {
                let trimmed = tz.trim();
                if !trimmed.is_empty() && trimmed != UNKNOWN_TIMEZONE {
                    patch.timezone = Some(trimmed.to_owned());
                }
            }
        }

        if cfg.keywords && doc.tags().status == Status::Found {
            for item in &doc.tags().items {
                let label = item.label.trim();
                if !label.is_empty()
                    && !patch
                        .keywords
                        .iter()
                        .any(|existing| existing.eq_ignore_ascii_case(label))
                {
                    patch.keywords.push(label.to_owned());
                }
            }
        }

        if cfg.description
            && doc.description().status == Status::Found
            && doc.description().source.as_deref() != Some("metadata")
        {
            if let Some(text) = doc
                .description()
                .text
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                patch.description = Some(text.to_owned());
            }
        }

        patch
    }

    /// Returns `true` when there is nothing to write.
    pub fn is_empty(&self) -> bool {
        self.country_code.is_none()
            && self.country.is_none()
            && self.state.is_none()
            && self.city.is_none()
            && self.country_local.is_none()
            && self.state_local.is_none()
            && self.city_local.is_none()
            && self.address_english.is_none()
            && self.address_local.is_none()
            && self.continent.is_none()
            && self.flag_unicode.is_none()
            && self.timezone.is_none()
            && self.keywords.is_empty()
            && self.description.is_none()
    }

    fn xmp_scalars(&self) -> Vec<(&'static str, &'static str, &str)> {
        let fields = [
            ("photoshop", "Country", self.country.as_deref()),
            ("photoshop", "State", self.state.as_deref()),
            ("photoshop", "City", self.city.as_deref()),
            ("photoshop", "CountryLocal", self.country_local.as_deref()),
            ("photoshop", "StateLocal", self.state_local.as_deref()),
            ("photoshop", "CityLocal", self.city_local.as_deref()),
            ("photoshop", "Continent", self.continent.as_deref()),
            ("photoshop", "Cca2", self.country_code.as_deref()),
            ("photoshop", "FlagUnicode", self.flag_unicode.as_deref()),
            ("photoshop", "Timezone", self.timezone.as_deref()),
            ("dc", "AddressEnglish", self.address_english.as_deref()),
            ("dc", "AddressLocal", self.address_local.as_deref()),
            ("dc", "CountryCode", self.country_code.as_deref()),
        ];
        fields
            .into_iter()
            .filter_map(|(prefix, local, value)| {
                let text = value?.trim();
                (!text.is_empty()).then_some((prefix, local, text))
            })
            .collect()
    }
}

fn join_parts(parts: &[Option<&str>]) -> Option<String> {
    let mut non_empty = Vec::new();
    for part in parts.iter().flatten() {
        let trimmed = part.trim();
        if !trimmed.is_empty() {
            non_empty.push(trimmed);
        }
    }
    if non_empty.is_empty() {
        None
    } else {
        Some(non_empty.join(", "))
    }
}

/// Applies optional metadata writeback to `path` based on `doc` and `doc.settings().writeback`.
/// Returns `Ok(true)` if the file was updated, `Ok(false)` if disabled or nothing to write.
pub fn apply(path: &Path, doc: &Document) -> Result<bool, WritebackError> {
    let cfg = &doc.settings().writeback;
    if !cfg.enabled {
        return Ok(false);
    }
    let metadata = fs::symlink_metadata(path).map_err(|_| WritebackError::Io)?;
    if metadata.file_type().is_symlink() {
        return Err(WritebackError::Symlink);
    }
    if !metadata.is_file() {
        return Err(WritebackError::NotRegularFile);
    }
    let format = doc
        .format()
        .ok_or_else(|| WritebackError::MalformedContainer("unknown image format".to_owned()))?;
    let patch = MetadataPatch::from_document(doc, cfg);
    if patch.is_empty() {
        return Ok(false);
    }
    let width = doc.width().unwrap_or(0);
    let height = doc.height().unwrap_or(0);
    let updated = inject_bytes(
        format,
        doc.original_bytes(),
        width,
        height,
        &patch,
        cfg.overwrite,
    )?;
    if updated == doc.original_bytes() {
        return Ok(false);
    }
    write_atomic_preserving_permissions(path, &updated, metadata.permissions())?;
    Ok(true)
}

/// Losslessly injects `patch` into in-memory image bytes for JPEG, PNG or WebP.
pub fn inject_bytes(
    format: ImageFormat,
    original: &[u8],
    width: u32,
    height: u32,
    patch: &MetadataPatch,
    overwrite: bool,
) -> Result<Vec<u8>, WritebackError> {
    if patch.is_empty() {
        return Ok(original.to_vec());
    }
    match format {
        ImageFormat::Jpeg => inject_jpeg(original, patch, overwrite),
        ImageFormat::Png => inject_png(original, patch, overwrite),
        ImageFormat::Webp => inject_webp(original, width, height, patch, overwrite),
        other => Err(WritebackError::UnsupportedFormat(other.as_str().to_owned())),
    }
}

fn write_atomic_preserving_permissions(
    path: &Path,
    bytes: &[u8],
    permissions: fs::Permissions,
) -> Result<(), WritebackError> {
    let parent = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let parent_meta = fs::symlink_metadata(parent).map_err(|_| WritebackError::Io)?;
    if parent_meta.file_type().is_symlink() || !parent_meta.is_dir() {
        return Err(WritebackError::Symlink);
    }
    // Re-check original is still a regular file, not replaced by a symlink.
    let target_meta = fs::symlink_metadata(path).map_err(|_| WritebackError::Io)?;
    if target_meta.file_type().is_symlink() {
        return Err(WritebackError::Symlink);
    }
    if !target_meta.is_file() {
        return Err(WritebackError::NotRegularFile);
    }
    let mut temp = Builder::new()
        .prefix(TEMP_PREFIX)
        .suffix(TEMP_SUFFIX)
        .tempfile_in(parent)
        .map_err(|_| WritebackError::Io)?;
    temp.write_all(bytes).map_err(|_| WritebackError::Io)?;
    temp.as_file().sync_all().map_err(|_| WritebackError::Io)?;
    fs::set_permissions(temp.path(), permissions).map_err(|_| WritebackError::Io)?;
    temp.persist(path).map_err(|_| WritebackError::Io)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// XMP merge
// ---------------------------------------------------------------------------

struct ExistingXmpInfo {
    non_empty_locals: BTreeSet<String>,
    keywords: Vec<String>,
    has_description: bool,
}

fn inspect_xmp(xml: &str) -> Result<ExistingXmpInfo, WritebackError> {
    let mut reader = XmlReader::from_str(xml);
    let mut info = ExistingXmpInfo {
        non_empty_locals: BTreeSet::new(),
        keywords: Vec::new(),
        has_description: false,
    };
    let mut stack: Vec<String> = Vec::new();
    let mut text = String::new();
    let mut in_subject = false;
    let mut in_description = false;

    loop {
        match reader
            .read_event()
            .map_err(|_| WritebackError::MalformedContainer("invalid XMP XML".to_owned()))?
        {
            Event::Start(start) => {
                text.clear();
                let name = start.name().as_ref().to_owned();
                let local = local_name(&name).to_owned();
                record_attrs(&start, &mut info)?;
                if local == "subject" {
                    in_subject = true;
                } else if local == "description" {
                    in_description = true;
                }
                stack.push(local);
            }
            Event::Empty(empty) => {
                record_attrs(&empty, &mut info)?;
            }
            Event::Text(part) => text.push_str(&part.xml10_content()),
            Event::CData(part) => text.push_str(&part.xml10_content()),
            Event::End(_) => {
                let trimmed = text.trim();
                if let Some(local) = stack.pop() {
                    if !trimmed.is_empty() {
                        if in_subject && local == "li" {
                            if !info
                                .keywords
                                .iter()
                                .any(|k| k.eq_ignore_ascii_case(trimmed))
                            {
                                info.keywords.push(trimmed.to_owned());
                            }
                        } else if in_description && local == "li" {
                            info.has_description = true;
                            info.non_empty_locals.insert("description".to_owned());
                        } else {
                            if local == "description" {
                                info.has_description = true;
                            }
                            info.non_empty_locals.insert(local.clone());
                        }
                    }
                    if local == "subject" {
                        in_subject = false;
                    } else if local == "description" {
                        in_description = false;
                    }
                }
                text.clear();
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(info)
}

fn record_attrs(start: &BytesStart<'_>, info: &mut ExistingXmpInfo) -> Result<(), WritebackError> {
    for attr in start.attributes() {
        let attr = attr
            .map_err(|_| WritebackError::MalformedContainer("invalid XMP attribute".to_owned()))?;
        let key = attr.key.as_ref();
        if key.starts_with("xmlns") {
            continue;
        }
        let value = attr
            .normalized_value(XmlVersion::default())
            .map_err(|_| WritebackError::MalformedContainer("invalid XMP entity".to_owned()))?;
        if !value.trim().is_empty() {
            let local = local_name(key).to_owned();
            if local == "description" {
                info.has_description = true;
            }
            info.non_empty_locals.insert(local);
        }
    }
    Ok(())
}

fn local_name(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

fn merge_xmp(
    existing: Option<&[u8]>,
    patch: &MetadataPatch,
    overwrite: bool,
) -> Result<Vec<u8>, WritebackError> {
    let existing_str = existing
        .and_then(|bytes| std::str::from_utf8(bytes).ok())
        .map(|text| {
            text.trim_start_matches('\u{feff}')
                .trim_end_matches('\0')
                .trim()
        })
        .filter(|text| !text.is_empty());

    let info = match existing_str {
        Some(xml) => inspect_xmp(xml).ok(),
        None => None,
    };
    let existing_valid = existing_str.filter(|_| info.is_some());
    let empty_info = ExistingXmpInfo {
        non_empty_locals: BTreeSet::new(),
        keywords: Vec::new(),
        has_description: false,
    };
    let info = info.as_ref().unwrap_or(&empty_info);

    let mut scalars_to_write: Vec<(&'static str, &'static str, &str)> = Vec::new();
    let mut locals_to_strip: BTreeSet<String> = BTreeSet::new();

    for (prefix, local, value) in patch.xmp_scalars() {
        if overwrite || !info.non_empty_locals.contains(local) {
            scalars_to_write.push((prefix, local, value));
            if overwrite && info.non_empty_locals.contains(local) {
                locals_to_strip.insert(local.to_owned());
            }
        }
    }

    let description_to_write = patch
        .description
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .filter(|_| overwrite || !info.has_description);
    if description_to_write.is_some() && info.has_description {
        locals_to_strip.insert("description".to_owned());
    }

    let keywords_to_write: Option<Vec<String>> = if patch.keywords.is_empty() {
        None
    } else if overwrite {
        if !info.keywords.is_empty() {
            locals_to_strip.insert("subject".to_owned());
        }
        Some(patch.keywords.clone())
    } else {
        let mut merged = info.keywords.clone();
        let mut added = false;
        for kw in &patch.keywords {
            if !merged
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(kw))
            {
                merged.push(kw.clone());
                added = true;
            }
        }
        if added {
            if !info.keywords.is_empty() {
                locals_to_strip.insert("subject".to_owned());
            }
            Some(merged)
        } else {
            None
        }
    };

    if scalars_to_write.is_empty() && keywords_to_write.is_none() && description_to_write.is_none()
    {
        if let Some(xml) = existing_valid {
            return Ok(xml.as_bytes().to_vec());
        }
    }

    let fragment = build_description_fragment(
        &scalars_to_write,
        keywords_to_write.as_deref(),
        description_to_write,
    );

    if let Some(xml) = existing_valid {
        if let Some(merged_xml) = splice_into_existing_xmp(xml, &locals_to_strip, &fragment)? {
            return Ok(merged_xml);
        }
    }

    let full = format!(
        "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">{fragment}</rdf:RDF></x:xmpmeta>"
    );
    Ok(full.into_bytes())
}

fn build_description_fragment(
    scalars: &[(&'static str, &'static str, &str)],
    keywords: Option<&[String]>,
    description: Option<&str>,
) -> String {
    let mut xml = String::from(
        "<rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:photoshop=\"http://ns.adobe.com/photoshop/1.0/\">",
    );
    for (prefix, local, value) in scalars {
        xml.push('<');
        xml.push_str(prefix);
        xml.push(':');
        xml.push_str(local);
        xml.push('>');
        push_xml_escaped(&mut xml, value);
        xml.push_str("</");
        xml.push_str(prefix);
        xml.push(':');
        xml.push_str(local);
        xml.push('>');
    }
    if let Some(desc) = description {
        xml.push_str("<dc:description><rdf:Alt><rdf:li xml:lang=\"x-default\">");
        push_xml_escaped(&mut xml, desc);
        xml.push_str("</rdf:li></rdf:Alt></dc:description>");
    }
    if let Some(keywords) = keywords {
        if !keywords.is_empty() {
            xml.push_str("<dc:subject><rdf:Bag>");
            for kw in keywords {
                xml.push_str("<rdf:li>");
                push_xml_escaped(&mut xml, kw);
                xml.push_str("</rdf:li>");
            }
            xml.push_str("</rdf:Bag></dc:subject>");
        }
    }
    xml.push_str("</rdf:Description>");
    xml
}

fn push_xml_escaped(out: &mut String, text: &str) {
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\0' => {}
            other => out.push(other),
        }
    }
}

fn splice_into_existing_xmp(
    xml: &str,
    locals_to_strip: &BTreeSet<String>,
    fragment: &str,
) -> Result<Option<Vec<u8>>, WritebackError> {
    let mut reader = XmlReader::from_str(xml);
    let mut writer = XmlWriter::new(Cursor::new(Vec::with_capacity(xml.len() + fragment.len())));
    let mut skip_depth: usize = 0;
    let mut inserted = false;

    loop {
        match reader
            .read_event()
            .map_err(|_| WritebackError::MalformedContainer("invalid XMP XML".to_owned()))?
        {
            Event::Start(start) => {
                if skip_depth > 0 {
                    skip_depth += 1;
                    continue;
                }
                let name = start.name();
                let local = local_name(name.as_ref());
                if locals_to_strip.contains(local) {
                    skip_depth = 1;
                    continue;
                }
                let filtered = filter_start_attributes(&start, locals_to_strip)?;
                writer.write_event(Event::Start(filtered)).map_err(|_| {
                    WritebackError::MalformedContainer("XMP write failed".to_owned())
                })?;
            }
            Event::Empty(empty) => {
                if skip_depth > 0 {
                    continue;
                }
                let name = empty.name();
                let local = local_name(name.as_ref());
                if locals_to_strip.contains(local) {
                    continue;
                }
                let filtered = filter_start_attributes(&empty, locals_to_strip)?;
                writer.write_event(Event::Empty(filtered)).map_err(|_| {
                    WritebackError::MalformedContainer("XMP write failed".to_owned())
                })?;
            }
            Event::End(end) => {
                if skip_depth > 0 {
                    skip_depth -= 1;
                    continue;
                }
                if local_name(end.name().as_ref()) == "RDF" && !inserted {
                    writer
                        .get_mut()
                        .write_all(fragment.as_bytes())
                        .map_err(|_| {
                            WritebackError::MalformedContainer("XMP write failed".to_owned())
                        })?;
                    inserted = true;
                }
                writer
                    .write_event(Event::End(end.into_owned()))
                    .map_err(|_| {
                        WritebackError::MalformedContainer("XMP write failed".to_owned())
                    })?;
            }
            Event::Eof => break,
            other => {
                if skip_depth == 0 {
                    writer.write_event(other.into_owned()).map_err(|_| {
                        WritebackError::MalformedContainer("XMP write failed".to_owned())
                    })?;
                }
            }
        }
    }

    if inserted {
        Ok(Some(writer.into_inner().into_inner()))
    } else {
        Ok(None)
    }
}

fn filter_start_attributes<'a>(
    start: &BytesStart<'a>,
    locals_to_strip: &BTreeSet<String>,
) -> Result<BytesStart<'static>, WritebackError> {
    let mut rebuilt = BytesStart::new(start.name().as_ref().to_owned());
    for attr in start.attributes() {
        let attr = attr
            .map_err(|_| WritebackError::MalformedContainer("invalid XMP attribute".to_owned()))?;
        let key = attr.key.as_ref();
        if !key.starts_with("xmlns") && locals_to_strip.contains(local_name(key)) {
            continue;
        }
        let val = attr
            .normalized_value(XmlVersion::default())
            .map_err(|_| WritebackError::MalformedContainer("invalid XMP entity".to_owned()))?;
        rebuilt.push_attribute((key, val.as_ref()));
    }
    Ok(rebuilt)
}

// ---------------------------------------------------------------------------
// JPEG lossless APP1 XMP + APP13 Photoshop IPTC injection
// ---------------------------------------------------------------------------

fn inject_jpeg(
    original: &[u8],
    patch: &MetadataPatch,
    overwrite: bool,
) -> Result<Vec<u8>, WritebackError> {
    if original.len() < 2 || original[0] != 0xFF || original[1] != 0xD8 {
        return Err(WritebackError::MalformedContainer(
            "not a valid JPEG file".to_owned(),
        ));
    }

    let mut existing_xmp: Option<&[u8]> = None;
    let mut existing_photoshop: Option<&[u8]> = None;
    let mut kept_segments: Vec<(u8, &[u8])> = Vec::new();
    let mut tail_start = original.len();

    let mut pos = 2usize;
    while pos < original.len() {
        if original[pos] != 0xFF {
            return Err(WritebackError::MalformedContainer(
                "unexpected byte in JPEG header".to_owned(),
            ));
        }
        let marker_start = pos;
        while pos < original.len() && original[pos] == 0xFF {
            pos += 1;
        }
        if pos >= original.len() {
            return Err(WritebackError::MalformedContainer(
                "truncated JPEG marker".to_owned(),
            ));
        }
        let marker = original[pos];
        pos += 1;
        match marker {
            0xDA | 0xD9 => {
                tail_start = marker_start;
                break;
            }
            0x01 | 0xD0..=0xD7 | 0xD8 => {
                kept_segments.push((marker, &[]));
            }
            _ => {
                let header_end = pos
                    .checked_add(2)
                    .filter(|&end| end <= original.len())
                    .ok_or_else(|| {
                        WritebackError::MalformedContainer("truncated JPEG segment".to_owned())
                    })?;
                let len = usize::from(u16::from_be_bytes([original[pos], original[pos + 1]]));
                if len < 2 {
                    return Err(WritebackError::MalformedContainer(
                        "invalid JPEG segment length".to_owned(),
                    ));
                }
                let seg_end = pos
                    .checked_add(len)
                    .filter(|&end| end <= original.len())
                    .ok_or_else(|| {
                        WritebackError::MalformedContainer("truncated JPEG payload".to_owned())
                    })?;
                let data = &original[header_end..seg_end];
                if marker == 0xE1 && data.starts_with(XMP_HEADER) && existing_xmp.is_none() {
                    existing_xmp = Some(&data[XMP_HEADER.len()..]);
                } else if marker == 0xED
                    && data.starts_with(PHOTOSHOP_HEADER)
                    && existing_photoshop.is_none()
                {
                    existing_photoshop = Some(&data[PHOTOSHOP_HEADER.len()..]);
                } else {
                    kept_segments.push((marker, data));
                }
                pos = seg_end;
            }
        }
    }

    let xmp_existing = existing_xmp
        .and_then(|bytes| std::str::from_utf8(bytes).ok())
        .map(|text| {
            text.trim_start_matches('\u{feff}')
                .trim_end_matches('\0')
                .trim()
        })
        .filter(|text| !text.is_empty())
        .and_then(|xml| inspect_xmp(xml).ok());

    let xmp_bytes = merge_xmp(existing_xmp, patch, overwrite)?;
    let xmp_payload_len = XMP_HEADER.len() + xmp_bytes.len();
    if xmp_payload_len > MAX_JPEG_SEGMENT_DATA {
        return Err(WritebackError::TooLarge(
            "XMP packet exceeds JPEG APP1 limit".to_owned(),
        ));
    }

    let empty_locals = BTreeSet::new();
    let xmp_locals = xmp_existing
        .as_ref()
        .map_or(&empty_locals, |info| &info.non_empty_locals);
    let iptc_segment =
        build_photoshop_iptc_segment(existing_photoshop, patch, overwrite, xmp_locals)?;

    let mut out = Vec::with_capacity(original.len() + xmp_payload_len + 256);
    out.extend_from_slice(&[0xFF, 0xD8]);

    let mut inserted_meta = false;
    for (marker, data) in kept_segments {
        if matches!(marker, 0x01 | 0xD0..=0xD7 | 0xD8) {
            out.push(0xFF);
            out.push(marker);
            continue;
        }
        write_jpeg_segment(&mut out, marker, data)?;
        // Place XMP and IPTC right after the first APP0/APP1 (EXIF/JFIF) segment when present.
        if !inserted_meta && (marker == 0xE0 || marker == 0xE1) {
            write_xmp_and_iptc(&mut out, &xmp_bytes, iptc_segment.as_deref())?;
            inserted_meta = true;
        }
    }
    if !inserted_meta {
        write_xmp_and_iptc(&mut out, &xmp_bytes, iptc_segment.as_deref())?;
    }
    out.extend_from_slice(&original[tail_start..]);
    Ok(out)
}

fn write_xmp_and_iptc(
    out: &mut Vec<u8>,
    xmp_bytes: &[u8],
    iptc_payload: Option<&[u8]>,
) -> Result<(), WritebackError> {
    let mut xmp_seg = Vec::with_capacity(XMP_HEADER.len() + xmp_bytes.len());
    xmp_seg.extend_from_slice(XMP_HEADER);
    xmp_seg.extend_from_slice(xmp_bytes);
    write_jpeg_segment(out, 0xE1, &xmp_seg)?;
    if let Some(iptc) = iptc_payload {
        write_jpeg_segment(out, 0xED, iptc)?;
    }
    Ok(())
}

fn write_jpeg_segment(out: &mut Vec<u8>, marker: u8, data: &[u8]) -> Result<(), WritebackError> {
    if data.len() > MAX_JPEG_SEGMENT_DATA {
        return Err(WritebackError::TooLarge(
            "JPEG segment exceeds 64 KiB".to_owned(),
        ));
    }
    let length = (data.len() + 2) as u16;
    out.push(0xFF);
    out.push(marker);
    out.extend_from_slice(&length.to_be_bytes());
    out.extend_from_slice(data);
    Ok(())
}

struct BimResource {
    id: u16,
    name: Vec<u8>,
    data: Vec<u8>,
}

fn build_photoshop_iptc_segment(
    existing_ps: Option<&[u8]>,
    patch: &MetadataPatch,
    overwrite: bool,
    xmp_existing_locals: &BTreeSet<String>,
) -> Result<Option<Vec<u8>>, WritebackError> {
    let has_iptc_fields = patch.city.is_some()
        || patch.state.is_some()
        || patch.country_code.is_some()
        || patch.country.is_some()
        || !patch.keywords.is_empty()
        || patch.description.is_some();

    if !has_iptc_fields {
        return Ok(existing_ps.map(|raw| {
            let mut seg = Vec::with_capacity(PHOTOSHOP_HEADER.len() + raw.len());
            seg.extend_from_slice(PHOTOSHOP_HEADER);
            seg.extend_from_slice(raw);
            seg
        }));
    }

    let mut other_resources = Vec::new();
    let mut existing_iptc_datasets: Vec<(u8, u8, Vec<u8>)> = Vec::new();

    if let Some(raw_ps) = existing_ps {
        if let Some(blocks) = parse_8bim_blocks(raw_ps) {
            for block in blocks {
                if block.id == 0x0404 {
                    if let Some(datasets) = parse_iptc_datasets(&block.data) {
                        existing_iptc_datasets.extend(datasets);
                    }
                } else {
                    other_resources.push(block);
                }
            }
        }
    }

    let merged_datasets = merge_iptc_datasets(
        existing_iptc_datasets,
        patch,
        overwrite,
        xmp_existing_locals,
    );
    let iptc_bytes = encode_iptc_datasets(&merged_datasets);

    let mut payload = Vec::with_capacity(PHOTOSHOP_HEADER.len() + iptc_bytes.len() + 64);
    payload.extend_from_slice(PHOTOSHOP_HEADER);
    for res in &other_resources {
        write_8bim_resource(&mut payload, res.id, &res.name, &res.data);
    }
    write_8bim_resource(&mut payload, 0x0404, &[], &iptc_bytes);

    if payload.len() > MAX_JPEG_SEGMENT_DATA {
        return Err(WritebackError::TooLarge(
            "IPTC block exceeds JPEG APP13 limit".to_owned(),
        ));
    }
    Ok(Some(payload))
}

fn parse_8bim_blocks(data: &[u8]) -> Option<Vec<BimResource>> {
    let mut blocks = Vec::new();
    let mut pos = 0usize;
    while pos < data.len() {
        if data.len() - pos < 4 || &data[pos..pos + 4] != b"8BIM" {
            return None;
        }
        pos += 4;
        if data.len() - pos < 3 {
            return None;
        }
        let id = u16::from_be_bytes([data[pos], data[pos + 1]]);
        pos += 2;
        let name_len = usize::from(data[pos]);
        pos += 1;
        let name_end = pos.checked_add(name_len)?;
        if name_end > data.len() {
            return None;
        }
        let name = data[pos..name_end].to_vec();
        pos = name_end;
        if (name_len + 1) % 2 == 1 {
            if pos >= data.len() {
                return None;
            }
            pos += 1;
        }
        if data.len() - pos < 4 {
            return None;
        }
        let size = usize::try_from(u32::from_be_bytes([
            data[pos],
            data[pos + 1],
            data[pos + 2],
            data[pos + 3],
        ]))
        .ok()?;
        pos += 4;
        let data_end = pos.checked_add(size)?;
        if data_end > data.len() {
            return None;
        }
        blocks.push(BimResource {
            id,
            name,
            data: data[pos..data_end].to_vec(),
        });
        pos = data_end;
        if size % 2 == 1 && pos < data.len() {
            pos += 1;
        }
    }
    Some(blocks)
}

fn write_8bim_resource(out: &mut Vec<u8>, id: u16, name: &[u8], data: &[u8]) {
    out.extend_from_slice(b"8BIM");
    out.extend_from_slice(&id.to_be_bytes());
    let name_len = name.len().min(255) as u8;
    out.push(name_len);
    out.extend_from_slice(&name[..usize::from(name_len)]);
    if (usize::from(name_len) + 1) % 2 == 1 {
        out.push(0);
    }
    let size = data.len() as u32;
    out.extend_from_slice(&size.to_be_bytes());
    out.extend_from_slice(data);
    if data.len() % 2 == 1 {
        out.push(0);
    }
}

fn parse_iptc_datasets(data: &[u8]) -> Option<Vec<(u8, u8, Vec<u8>)>> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < data.len() {
        if data[pos] == 0 && data[pos..].iter().all(|&b| b == 0) {
            break;
        }
        if data.len() - pos < 5 || data[pos] != 0x1C {
            return None;
        }
        let record = data[pos + 1];
        let dataset = data[pos + 2];
        let len_field = u16::from_be_bytes([data[pos + 3], data[pos + 4]]);
        pos += 5;
        let len = if len_field & 0x8000 != 0 {
            let count = usize::from(len_field & 0x7FFF);
            if count == 0 || count > 4 || data.len() - pos < count {
                return None;
            }
            let mut value = 0usize;
            for &b in &data[pos..pos + count] {
                value = value.checked_mul(256)?.checked_add(usize::from(b))?;
            }
            pos += count;
            value
        } else {
            usize::from(len_field)
        };
        let end = pos.checked_add(len)?;
        if end > data.len() {
            return None;
        }
        out.push((record, dataset, data[pos..end].to_vec()));
        pos = end;
    }
    Some(out)
}

fn merge_iptc_datasets(
    existing: Vec<(u8, u8, Vec<u8>)>,
    patch: &MetadataPatch,
    overwrite: bool,
    xmp_existing_locals: &BTreeSet<String>,
) -> Vec<(u8, u8, Vec<u8>)> {
    let managed_scalars: &[(u8, &str, Option<&str>)] = &[
        (90, "City", patch.city.as_deref()),
        (95, "State", patch.state.as_deref()),
        (100, "CountryCode", patch.country_code.as_deref()),
        (101, "Country", patch.country.as_deref()),
        (120, "description", patch.description.as_deref()),
    ];

    let mut result: Vec<(u8, u8, Vec<u8>)> = vec![(1, 90, IPTC_UTF8_ENV.to_vec())];
    let mut existing_scalar_ids: BTreeSet<u8> = BTreeSet::new();
    let mut existing_keywords: Vec<String> = Vec::new();

    for (record, dataset, val) in existing {
        if record == 1 && dataset == 90 {
            continue;
        }
        if record == 2 && dataset == 25 {
            if let Ok(text) = std::str::from_utf8(&val) {
                let trimmed = text.trim();
                if !trimmed.is_empty()
                    && !existing_keywords
                        .iter()
                        .any(|k| k.eq_ignore_ascii_case(trimmed))
                {
                    existing_keywords.push(trimmed.to_owned());
                }
            }
            if !overwrite {
                result.push((record, dataset, val));
            }
            continue;
        }
        if record == 2 {
            let is_managed = managed_scalars
                .iter()
                .any(|(id, _, maybe_val)| *id == dataset && maybe_val.is_some());
            if is_managed {
                if overwrite {
                    continue;
                }
                existing_scalar_ids.insert(dataset);
            }
        }
        result.push((record, dataset, val));
    }

    for (dataset, xmp_name, value) in managed_scalars {
        if let Some(text) = value.map(str::trim).filter(|s| !s.is_empty()) {
            let blocked_by_existing = !overwrite
                && (existing_scalar_ids.contains(dataset)
                    || xmp_existing_locals.contains(*xmp_name));
            if !blocked_by_existing {
                result.push((2, *dataset, text.as_bytes().to_vec()));
            }
        }
    }

    if !patch.keywords.is_empty() {
        if overwrite {
            for kw in &patch.keywords {
                result.push((2, 25, kw.as_bytes().to_vec()));
            }
        } else {
            for kw in &patch.keywords {
                if !existing_keywords
                    .iter()
                    .any(|existing| existing.eq_ignore_ascii_case(kw))
                {
                    result.push((2, 25, kw.as_bytes().to_vec()));
                }
            }
        }
    }

    result
}

fn encode_iptc_datasets(datasets: &[(u8, u8, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    for (record, dataset, data) in datasets {
        out.push(0x1C);
        out.push(*record);
        out.push(*dataset);
        if data.len() <= 0x7FFF {
            out.extend_from_slice(&(data.len() as u16).to_be_bytes());
        } else {
            out.extend_from_slice(&0x8004u16.to_be_bytes());
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        }
        out.extend_from_slice(data);
    }
    out
}

// ---------------------------------------------------------------------------
// PNG lossless iTXt XMP chunk injection
// ---------------------------------------------------------------------------

fn inject_png(
    original: &[u8],
    patch: &MetadataPatch,
    overwrite: bool,
) -> Result<Vec<u8>, WritebackError> {
    if original.len() < 8 || &original[..8] != PNG_SIGNATURE {
        return Err(WritebackError::MalformedContainer(
            "not a valid PNG file".to_owned(),
        ));
    }

    let mut chunks: Vec<([u8; 4], &[u8], &[u8])> = Vec::new();
    let mut existing_xmp: Option<&[u8]> = None;
    let mut pos = 8usize;

    while pos < original.len() {
        if original.len() - pos < 12 {
            return Err(WritebackError::MalformedContainer(
                "truncated PNG chunk header".to_owned(),
            ));
        }
        let len = usize::try_from(u32::from_be_bytes([
            original[pos],
            original[pos + 1],
            original[pos + 2],
            original[pos + 3],
        ]))
        .map_err(|_| WritebackError::MalformedContainer("invalid PNG chunk length".to_owned()))?;
        let kind: [u8; 4] = [
            original[pos + 4],
            original[pos + 5],
            original[pos + 6],
            original[pos + 7],
        ];
        let data_start = pos + 8;
        let data_end = data_start
            .checked_add(len)
            .and_then(|end| end.checked_add(4))
            .filter(|&end| end <= original.len())
            .ok_or_else(|| {
                WritebackError::MalformedContainer("truncated PNG chunk data".to_owned())
            })?;
        let payload = &original[data_start..data_start + len];
        let full_chunk = &original[pos..data_end];
        if &kind == b"iTXt" && payload.starts_with(PNG_XMP_KEYWORD) {
            if let Some(xmp) = extract_png_itxt_xmp(payload) {
                existing_xmp = Some(xmp);
            }
        } else {
            chunks.push((kind, payload, full_chunk));
        }
        pos = data_end;
    }

    let xmp_bytes = merge_xmp(existing_xmp, patch, overwrite)?;
    let mut itxt_payload = Vec::with_capacity(PNG_XMP_KEYWORD.len() + 4 + xmp_bytes.len());
    itxt_payload.extend_from_slice(PNG_XMP_KEYWORD);
    // compression_flag = 0, compression_method = 0, language_tag = "" + NUL, translated = "" + NUL
    itxt_payload.extend_from_slice(&[0, 0, 0, 0]);
    itxt_payload.extend_from_slice(&xmp_bytes);

    let mut out = Vec::with_capacity(original.len() + itxt_payload.len() + 16);
    out.extend_from_slice(PNG_SIGNATURE);

    let mut inserted = false;
    for (kind, _payload, full_chunk) in chunks {
        if !inserted && &kind == b"IDAT" {
            write_png_chunk(&mut out, *b"iTXt", &itxt_payload)?;
            inserted = true;
        }
        out.extend_from_slice(full_chunk);
    }
    if !inserted {
        return Err(WritebackError::MalformedContainer(
            "PNG has no IDAT chunk".to_owned(),
        ));
    }
    Ok(out)
}

fn extract_png_itxt_xmp(payload: &[u8]) -> Option<&[u8]> {
    let rest = payload.strip_prefix(PNG_XMP_KEYWORD)?;
    if rest.len() < 4 || rest[0] != 0 {
        return None;
    }
    // Skip compression_flag (1), compression_method (1), language_tag (NUL-terminated), translated (NUL-terminated).
    let after_flags = &rest[2..];
    let lang_nul = after_flags.iter().position(|&b| b == 0)?;
    let after_lang = &after_flags[lang_nul + 1..];
    let trans_nul = after_lang.iter().position(|&b| b == 0)?;
    Some(&after_lang[trans_nul + 1..])
}

fn write_png_chunk(out: &mut Vec<u8>, kind: [u8; 4], data: &[u8]) -> Result<(), WritebackError> {
    let len = u32::try_from(data.len())
        .map_err(|_| WritebackError::TooLarge("PNG chunk exceeds 4 GiB".to_owned()))?;
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(&kind);
    out.extend_from_slice(data);
    let crc = crc32_ieee(&kind, data);
    out.extend_from_slice(&crc.to_be_bytes());
    Ok(())
}

fn crc32_ieee(prefix: &[u8], data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in prefix.iter().chain(data.iter()) {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

// ---------------------------------------------------------------------------
// WebP lossless RIFF XMP chunk injection
// ---------------------------------------------------------------------------

fn inject_webp(
    original: &[u8],
    width: u32,
    height: u32,
    patch: &MetadataPatch,
    overwrite: bool,
) -> Result<Vec<u8>, WritebackError> {
    if original.len() < 12 || &original[..4] != b"RIFF" || &original[8..12] != b"WEBP" {
        return Err(WritebackError::MalformedContainer(
            "not a valid WebP file".to_owned(),
        ));
    }
    let mut chunks: Vec<([u8; 4], Vec<u8>)> = Vec::new();
    let mut existing_xmp: Option<Vec<u8>> = None;
    let mut has_vp8x = false;
    let mut vp8l_alpha = false;

    let mut pos = 12usize;
    while pos < original.len() {
        if original.len() - pos < 8 {
            return Err(WritebackError::MalformedContainer(
                "truncated WebP chunk header".to_owned(),
            ));
        }
        let fourcc: [u8; 4] = [
            original[pos],
            original[pos + 1],
            original[pos + 2],
            original[pos + 3],
        ];
        let len = usize::try_from(u32::from_le_bytes([
            original[pos + 4],
            original[pos + 5],
            original[pos + 6],
            original[pos + 7],
        ]))
        .map_err(|_| WritebackError::MalformedContainer("invalid WebP chunk length".to_owned()))?;
        let data_start = pos + 8;
        let data_end = data_start
            .checked_add(len)
            .filter(|&end| end <= original.len())
            .ok_or_else(|| {
                WritebackError::MalformedContainer("truncated WebP chunk data".to_owned())
            })?;
        let data = original[data_start..data_end].to_vec();
        if &fourcc == b"XMP " {
            existing_xmp = Some(data);
        } else {
            if &fourcc == b"VP8X" {
                has_vp8x = true;
            }
            if &fourcc == b"VP8L" && data.len() >= 5 && data[0] == 0x2F && (data[4] & 0x10) != 0 {
                vp8l_alpha = true;
            }
            chunks.push((fourcc, data));
        }
        pos = data_end + (len % 2);
    }

    let xmp_bytes = merge_xmp(existing_xmp.as_deref(), patch, overwrite)?;

    if has_vp8x {
        if let Some((_, vp8x_data)) = chunks.iter_mut().find(|(id, _)| id == b"VP8X") {
            if vp8x_data.len() < 10 {
                return Err(WritebackError::MalformedContainer(
                    "VP8X chunk is too short".to_owned(),
                ));
            }
            // Bit 2 (0x04) marks presence of an XMP chunk.
            vp8x_data[0] |= 0x04;
        }
    } else {
        if width == 0 || height == 0 || width > (1 << 24) || height > (1 << 24) {
            return Err(WritebackError::MalformedContainer(
                "WebP dimensions unavailable for VP8X header".to_owned(),
            ));
        }
        let w = width - 1;
        let h = height - 1;
        let mut flags = 0x04u8; // XMP flag
        if vp8l_alpha {
            flags |= 0x10; // Alpha flag
        }
        let vp8x = vec![
            flags,
            0,
            0,
            0,
            (w & 0xFF) as u8,
            ((w >> 8) & 0xFF) as u8,
            ((w >> 16) & 0xFF) as u8,
            (h & 0xFF) as u8,
            ((h >> 8) & 0xFF) as u8,
            ((h >> 16) & 0xFF) as u8,
        ];
        chunks.insert(0, (*b"VP8X", vp8x));
    }

    chunks.push((*b"XMP ", xmp_bytes));

    let mut body = Vec::with_capacity(original.len() + 256);
    body.extend_from_slice(b"WEBP");
    for (fourcc, data) in chunks {
        let len = u32::try_from(data.len())
            .map_err(|_| WritebackError::TooLarge("WebP chunk exceeds 4 GiB".to_owned()))?;
        body.extend_from_slice(&fourcc);
        body.extend_from_slice(&len.to_le_bytes());
        body.extend_from_slice(&data);
        if data.len() % 2 == 1 {
            body.push(0);
        }
    }
    let riff_size = u32::try_from(body.len())
        .map_err(|_| WritebackError::TooLarge("WebP file exceeds 4 GiB".to_owned()))?;
    let mut out = Vec::with_capacity(8 + body.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(&body);
    Ok(out)
}
