//! Pure-Rust lossless opt-in metadata writeback into original files (ADR 0014, ADR 0017, ADR 0019, ADR 0020).
//!
//! Supports JPEG (APP1 EXIF `Copyright` + APP1 XMP + APP13 Photoshop IPTC), PNG (`eXIf` + `iTXt`
//! XMP chunk), WebP (RIFF `EXIF` + `XMP ` chunk) and HEIF/HEIC/AVIF (ISOBMFF `mime` XMP + `Exif`
//! item). Compressed pixel data and ICC profiles remain byte-identical; existing EXIF SubIFDs and
//! MakerNotes remain at their original TIFF offsets.

use crate::model::{
    join_address_parts, Document, ImageFormat, Status, WeatherStatus, WritebackConfig,
};
use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader as XmlReader, Writer as XmlWriter, XmlVersion};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Cursor, Write};
use std::path::Path;
use tempfile::Builder;
use thiserror::Error;

const EXIF_HEADER: &[u8] = b"Exif\0\0";
const XMP_HEADER: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
const PHOTOSHOP_HEADER: &[u8] = b"Photoshop 3.0\0";
const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
const PNG_XMP_KEYWORD: &[u8] = b"XML:com.adobe.xmp\0";
const MAX_JPEG_SEGMENT_DATA: usize = 65_533;
const TEMP_PREFIX: &str = ".flagged_thumbs-wb-";
const TEMP_SUFFIX: &str = ".tmp";
const IPTC_UTF8_ENV: &[u8] = b"\x1b%G";
const UNKNOWN_TIMEZONE: &str = "unknown";

const NS_RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const NS_DC: &str = "http://purl.org/dc/elements/1.1/";
const NS_PHOTOSHOP: &str = "http://ns.adobe.com/photoshop/1.0/";
const NS_PLUS: &str = "http://ns.useplus.org/ldf/xmp/1.0/";
const NS_WEATHER: &str = "https://flagged-thumbs.local/ns/weather/1.0/";

const TIFF_TAG_COPYRIGHT: u16 = 0x8298;
const TIFF_TYPE_ASCII: u16 = 2;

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
    pub cca3: Option<String>,
    pub capital: Option<String>,
    pub flag_unicode: Option<String>,
    pub timezone: Option<String>,
    pub keywords: Vec<String>,
    /// Photo description written to XMP `dc:description` and JPEG IPTC `Caption-Abstract`.
    pub description: Option<String>,
    /// Copyright notice written to EXIF `Copyright`, JPEG IPTC `CopyrightNotice` and XMP
    /// `dc:rights` / `plus:CopyrightOwner`.
    pub copyright: Option<String>,
    /// Force overwriting existing copyright tags (e.g. when supplied explicitly via `--copyright`).
    pub copyright_overwrite: bool,
    /// Weather fields written under `xmlns:weather="https://flagged-thumbs.local/ns/weather/1.0/"`.
    pub weather_hour: Option<String>,
    pub weather_temperature_c: Option<String>,
    pub weather_condition: Option<String>,
    pub weather_wmo_code: Option<String>,
    pub weather_emoji: Option<String>,
    pub weather_humidity_percent: Option<String>,
    pub weather_precipitation_mm: Option<String>,
    pub weather_source: Option<String>,
    pub weather_attribution: Option<String>,
    pub weather_license: Option<String>,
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
            patch.address_english = place.address_english.clone().or_else(|| {
                join_address_parts(&[
                    place.city.as_deref(),
                    place.region.as_deref(),
                    place.country.as_deref(),
                ])
            });
            patch.address_local = place.address_local.clone().or_else(|| {
                join_address_parts(&[
                    place.local_city.as_deref(),
                    place.local_region.as_deref(),
                    place.local_country.as_deref(),
                ])
            });
        }

        if cfg.country_flag && country.status == Status::Found {
            patch.continent = country.continent.clone();
            patch.cca3 = country.cca3.clone();
            patch.capital = country.capital.clone();
            patch.flag_unicode = country.flag_emoji.clone();
            if patch.country_code.is_none() {
                patch.country_code = country.code.clone();
            }
            if patch.country.is_none() {
                patch.country = country.name.clone();
                if cfg.address && patch.address_english.is_none() {
                    patch.address_english = join_address_parts(&[
                        patch.city.as_deref(),
                        patch.state.as_deref(),
                        patch.country.as_deref(),
                    ]);
                }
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

        if cfg.description && doc.description().status == Status::Found {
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

        if cfg.copyright && doc.copyright().status == Status::Found {
            if let Some(text) = doc
                .copyright()
                .text
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                patch.copyright = Some(text.to_owned());
                patch.copyright_overwrite =
                    cfg.overwrite || doc.copyright().source.as_deref() == Some("cli");
            }
        }

        if cfg.weather && doc.weather().status == WeatherStatus::Found {
            let weather = doc.weather();
            patch.weather_hour = weather.hour.clone();
            patch.weather_temperature_c = weather.temperature_c.map(|v| format!("{v:.1}"));
            patch.weather_condition = weather.condition.clone();
            patch.weather_wmo_code = weather.wmo_code.map(|v| v.to_string());
            patch.weather_emoji = weather.emoji.clone();
            patch.weather_humidity_percent = weather.humidity_percent.map(|v| v.to_string());
            patch.weather_precipitation_mm = weather.precipitation_mm.map(|v| format!("{v:.1}"));
            patch.weather_source = weather.source.clone();
            patch.weather_attribution = weather.attribution.clone();
            patch.weather_license = weather.license.clone();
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
            && self.cca3.is_none()
            && self.capital.is_none()
            && self.flag_unicode.is_none()
            && self.timezone.is_none()
            && self.keywords.is_empty()
            && self.description.is_none()
            && self.copyright.is_none()
            && !self.has_weather()
    }

    fn has_weather(&self) -> bool {
        self.weather_hour.is_some()
            || self.weather_temperature_c.is_some()
            || self.weather_condition.is_some()
            || self.weather_wmo_code.is_some()
            || self.weather_emoji.is_some()
            || self.weather_humidity_percent.is_some()
            || self.weather_precipitation_mm.is_some()
            || self.weather_source.is_some()
            || self.weather_attribution.is_some()
            || self.weather_license.is_some()
    }

    fn xmp_scalars(&self) -> Vec<(&'static str, &'static str, &'static str, &str)> {
        let fields = [
            (
                NS_PHOTOSHOP,
                "photoshop",
                "Country",
                self.country.as_deref(),
            ),
            (NS_PHOTOSHOP, "photoshop", "State", self.state.as_deref()),
            (NS_PHOTOSHOP, "photoshop", "City", self.city.as_deref()),
            (
                NS_PHOTOSHOP,
                "photoshop",
                "CountryLocal",
                self.country_local.as_deref(),
            ),
            (
                NS_PHOTOSHOP,
                "photoshop",
                "StateLocal",
                self.state_local.as_deref(),
            ),
            (
                NS_PHOTOSHOP,
                "photoshop",
                "CityLocal",
                self.city_local.as_deref(),
            ),
            (
                NS_PHOTOSHOP,
                "photoshop",
                "Continent",
                self.continent.as_deref(),
            ),
            (
                NS_PHOTOSHOP,
                "photoshop",
                "Cca2",
                self.country_code.as_deref(),
            ),
            (NS_PHOTOSHOP, "photoshop", "Cca3", self.cca3.as_deref()),
            (
                NS_PHOTOSHOP,
                "photoshop",
                "Capital",
                self.capital.as_deref(),
            ),
            (
                NS_PHOTOSHOP,
                "photoshop",
                "FlagUnicode",
                self.flag_unicode.as_deref(),
            ),
            (
                NS_PHOTOSHOP,
                "photoshop",
                "Timezone",
                self.timezone.as_deref(),
            ),
            (
                NS_DC,
                "dc",
                "AddressEnglish",
                self.address_english.as_deref(),
            ),
            (NS_DC, "dc", "AddressLocal", self.address_local.as_deref()),
            (NS_DC, "dc", "CountryCode", self.country_code.as_deref()),
            (NS_WEATHER, "weather", "Hour", self.weather_hour.as_deref()),
            (
                NS_WEATHER,
                "weather",
                "TemperatureC",
                self.weather_temperature_c.as_deref(),
            ),
            (
                NS_WEATHER,
                "weather",
                "Condition",
                self.weather_condition.as_deref(),
            ),
            (
                NS_WEATHER,
                "weather",
                "WmoCode",
                self.weather_wmo_code.as_deref(),
            ),
            (
                NS_WEATHER,
                "weather",
                "Emoji",
                self.weather_emoji.as_deref(),
            ),
            (
                NS_WEATHER,
                "weather",
                "HumidityPercent",
                self.weather_humidity_percent.as_deref(),
            ),
            (
                NS_WEATHER,
                "weather",
                "PrecipitationMm",
                self.weather_precipitation_mm.as_deref(),
            ),
            (
                NS_WEATHER,
                "weather",
                "Source",
                self.weather_source.as_deref(),
            ),
            (
                NS_WEATHER,
                "weather",
                "Attribution",
                self.weather_attribution.as_deref(),
            ),
            (
                NS_WEATHER,
                "weather",
                "License",
                self.weather_license.as_deref(),
            ),
        ];
        fields
            .into_iter()
            .filter_map(|(ns, prefix, local, value)| {
                let text = value?.trim();
                (!text.is_empty()).then_some((ns, prefix, local, text))
            })
            .collect()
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

/// Returns whether writeback is enabled, the photo's format supports lossless writeback, and the
/// resolved metadata patch is non-empty (read-only helper for `--dry-run`).
pub fn would_apply(doc: &Document) -> bool {
    let cfg = &doc.settings().writeback;
    if !cfg.enabled {
        return false;
    }
    let Some(format) = doc.format() else {
        return false;
    };
    if !matches!(
        format,
        ImageFormat::Jpeg
            | ImageFormat::Png
            | ImageFormat::Webp
            | ImageFormat::Heic
            | ImageFormat::Avif
    ) {
        return false;
    }
    !MetadataPatch::from_document(doc, cfg).is_empty()
}

/// Losslessly injects `patch` into in-memory image bytes for JPEG, PNG, WebP, HEIF/HEIC or AVIF.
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
        ImageFormat::Heic | ImageFormat::Avif => inject_isobmff(original, patch, overwrite),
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
// Namespace-aware XMP merge
// ---------------------------------------------------------------------------

#[derive(Default)]
struct NsStack {
    scopes: Vec<BTreeMap<String, String>>,
}

impl NsStack {
    fn push_from(&mut self, start: &BytesStart<'_>) -> Result<(), WritebackError> {
        let mut scope = BTreeMap::new();
        for attr in start.attributes() {
            let attr = attr.map_err(|_| {
                WritebackError::MalformedContainer("invalid XMP attribute".to_owned())
            })?;
            let key = attr.key.as_ref();
            if let Some(prefix) = key.strip_prefix("xmlns:") {
                let value = attr.normalized_value(XmlVersion::default()).map_err(|_| {
                    WritebackError::MalformedContainer("invalid XMP entity".to_owned())
                })?;
                scope.insert(prefix.to_owned(), value.into_owned());
            }
        }
        self.scopes.push(scope);
        Ok(())
    }

    fn pop(&mut self) {
        self.scopes.pop();
    }

    fn resolve(&self, qname: &str) -> (String, String) {
        let Some((prefix, local)) = qname.split_once(':') else {
            return (String::new(), qname.to_owned());
        };
        for scope in self.scopes.iter().rev() {
            if let Some(uri) = scope.get(prefix) {
                return (uri.clone(), local.to_owned());
            }
        }
        let fallback = match prefix {
            "dc" => NS_DC,
            "photoshop" => NS_PHOTOSHOP,
            "plus" => NS_PLUS,
            "weather" => NS_WEATHER,
            "rdf" => NS_RDF,
            other => other,
        };
        (fallback.to_owned(), local.to_owned())
    }
}

#[derive(Default)]
struct ExistingXmpInfo {
    /// Qualified `(namespace_uri, local_name)` pairs that already have a non-empty value.
    non_empty_props: BTreeSet<(String, String)>,
    keywords: Vec<String>,
    has_description: bool,
    has_rights: bool,
    has_copyright_owner: bool,
}

fn inspect_xmp(xml: &str) -> Result<ExistingXmpInfo, WritebackError> {
    let mut reader = XmlReader::from_str(xml);
    let mut info = ExistingXmpInfo::default();
    let mut ns = NsStack::default();
    let mut stack: Vec<(String, String)> = Vec::new();
    let mut text = String::new();
    let mut in_subject = false;
    let mut in_description = false;
    let mut in_rights = false;
    let mut in_copyright_owner = false;

    loop {
        match reader
            .read_event()
            .map_err(|_| WritebackError::MalformedContainer("invalid XMP XML".to_owned()))?
        {
            Event::Start(start) => {
                text.clear();
                ns.push_from(&start)?;
                let name = start.name().as_ref().to_owned();
                let prop = ns.resolve(&name);
                record_attrs(&start, &ns, &mut info)?;
                if prop.0 == NS_DC && prop.1 == "subject" {
                    in_subject = true;
                } else if prop.0 == NS_DC && prop.1 == "description" {
                    in_description = true;
                } else if prop.0 == NS_DC && prop.1 == "rights" {
                    in_rights = true;
                } else if prop.0 == NS_PLUS && prop.1 == "CopyrightOwner" {
                    in_copyright_owner = true;
                }
                stack.push(prop);
            }
            Event::Empty(empty) => {
                ns.push_from(&empty)?;
                record_attrs(&empty, &ns, &mut info)?;
                ns.pop();
            }
            Event::Text(part) => text.push_str(&part.xml10_content()),
            Event::CData(part) => text.push_str(&part.xml10_content()),
            Event::End(_) => {
                let trimmed = text.trim();
                if let Some(prop) = stack.pop() {
                    if !trimmed.is_empty() {
                        if in_subject && prop.0 == NS_RDF && prop.1 == "li" {
                            if !info
                                .keywords
                                .iter()
                                .any(|k| k.eq_ignore_ascii_case(trimmed))
                            {
                                info.keywords.push(trimmed.to_owned());
                            }
                        } else if in_description && prop.0 == NS_RDF && prop.1 == "li" {
                            info.has_description = true;
                            info.non_empty_props
                                .insert((NS_DC.to_owned(), "description".to_owned()));
                        } else if in_rights && prop.0 == NS_RDF && prop.1 == "li" {
                            info.has_rights = true;
                            info.non_empty_props
                                .insert((NS_DC.to_owned(), "rights".to_owned()));
                        } else if in_copyright_owner
                            && ((prop.0 == NS_PLUS && prop.1 == "CopyrightOwnerName")
                                || (prop.0 == NS_RDF && prop.1 == "li"))
                        {
                            info.has_copyright_owner = true;
                            info.non_empty_props
                                .insert((NS_PLUS.to_owned(), "CopyrightOwner".to_owned()));
                        } else {
                            if prop.0 == NS_DC && prop.1 == "description" {
                                info.has_description = true;
                            } else if prop.0 == NS_DC && prop.1 == "rights" {
                                info.has_rights = true;
                            } else if prop.0 == NS_PLUS
                                && (prop.1 == "CopyrightOwner" || prop.1 == "CopyrightOwnerName")
                            {
                                info.has_copyright_owner = true;
                            }
                            info.non_empty_props.insert(prop.clone());
                        }
                    }
                    if prop.0 == NS_DC && prop.1 == "subject" {
                        in_subject = false;
                    } else if prop.0 == NS_DC && prop.1 == "description" {
                        in_description = false;
                    } else if prop.0 == NS_DC && prop.1 == "rights" {
                        in_rights = false;
                    } else if prop.0 == NS_PLUS && prop.1 == "CopyrightOwner" {
                        in_copyright_owner = false;
                    }
                }
                ns.pop();
                text.clear();
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(info)
}

fn record_attrs(
    start: &BytesStart<'_>,
    ns: &NsStack,
    info: &mut ExistingXmpInfo,
) -> Result<(), WritebackError> {
    for attr in start.attributes() {
        let attr = attr
            .map_err(|_| WritebackError::MalformedContainer("invalid XMP attribute".to_owned()))?;
        let key = attr.key.as_ref();
        if key == "xmlns" || key.starts_with("xmlns:") || key.starts_with("xml:") {
            continue;
        }
        let value = attr
            .normalized_value(XmlVersion::default())
            .map_err(|_| WritebackError::MalformedContainer("invalid XMP entity".to_owned()))?;
        if !value.trim().is_empty() {
            let prop = ns.resolve(key);
            if prop.0 == NS_RDF {
                continue;
            }
            if prop.0 == NS_DC && prop.1 == "description" {
                info.has_description = true;
            } else if prop.0 == NS_DC && prop.1 == "rights" {
                info.has_rights = true;
            } else if prop.0 == NS_PLUS
                && (prop.1 == "CopyrightOwner" || prop.1 == "CopyrightOwnerName")
            {
                info.has_copyright_owner = true;
            }
            info.non_empty_props.insert(prop);
        }
    }
    Ok(())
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
    let empty_info = ExistingXmpInfo::default();
    let info = info.as_ref().unwrap_or(&empty_info);

    let mut scalars_to_write: Vec<(&'static str, &'static str, &'static str, &str)> = Vec::new();
    let mut props_to_strip: BTreeSet<(String, String)> = BTreeSet::new();

    for (ns_uri, prefix, local, value) in patch.xmp_scalars() {
        let key = (ns_uri.to_owned(), local.to_owned());
        if overwrite || !info.non_empty_props.contains(&key) {
            scalars_to_write.push((ns_uri, prefix, local, value));
            if overwrite && info.non_empty_props.contains(&key) {
                props_to_strip.insert(key);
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
        props_to_strip.insert((NS_DC.to_owned(), "description".to_owned()));
    }

    let copy_overwrite = overwrite || patch.copyright_overwrite;
    let rights_to_write = patch
        .copyright
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .filter(|_| copy_overwrite || !info.has_rights);
    if rights_to_write.is_some() && info.has_rights {
        props_to_strip.insert((NS_DC.to_owned(), "rights".to_owned()));
    }
    let owner_to_write = patch
        .copyright
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .filter(|_| copy_overwrite || !info.has_copyright_owner);
    if owner_to_write.is_some() && info.has_copyright_owner {
        props_to_strip.insert((NS_PLUS.to_owned(), "CopyrightOwner".to_owned()));
        props_to_strip.insert((NS_PLUS.to_owned(), "CopyrightOwnerName".to_owned()));
    }

    let keywords_to_write: Option<Vec<String>> = if patch.keywords.is_empty() {
        None
    } else if overwrite {
        if !info.keywords.is_empty() {
            props_to_strip.insert((NS_DC.to_owned(), "subject".to_owned()));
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
                props_to_strip.insert((NS_DC.to_owned(), "subject".to_owned()));
            }
            Some(merged)
        } else {
            None
        }
    };

    if scalars_to_write.is_empty()
        && keywords_to_write.is_none()
        && description_to_write.is_none()
        && rights_to_write.is_none()
        && owner_to_write.is_none()
    {
        if let Some(xml) = existing_valid {
            return Ok(xml.as_bytes().to_vec());
        }
    }

    let fragment = build_description_fragment(
        &scalars_to_write,
        keywords_to_write.as_deref(),
        description_to_write,
        rights_to_write,
        owner_to_write,
    );

    if let Some(xml) = existing_valid {
        if let Some(merged_xml) = splice_into_existing_xmp(xml, &props_to_strip, &fragment)? {
            return Ok(merged_xml);
        }
    }

    let full = format!(
        "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"{NS_RDF}\">{fragment}</rdf:RDF></x:xmpmeta>"
    );
    Ok(full.into_bytes())
}

fn build_description_fragment(
    scalars: &[(&'static str, &'static str, &'static str, &str)],
    keywords: Option<&[String]>,
    description: Option<&str>,
    rights: Option<&str>,
    copyright_owner: Option<&str>,
) -> String {
    let has_weather = scalars.iter().any(|(ns, _, _, _)| *ns == NS_WEATHER);
    let mut xml = format!(
        "<rdf:Description rdf:about=\"\" xmlns:dc=\"{NS_DC}\" xmlns:photoshop=\"{NS_PHOTOSHOP}\""
    );
    if copyright_owner.is_some() {
        xml.push_str(" xmlns:plus=\"");
        xml.push_str(NS_PLUS);
        xml.push('"');
    }
    if has_weather {
        xml.push_str(" xmlns:weather=\"");
        xml.push_str(NS_WEATHER);
        xml.push('"');
    }
    xml.push('>');

    for (_ns, prefix, local, value) in scalars {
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
    if let Some(notice) = rights {
        xml.push_str("<dc:rights><rdf:Alt><rdf:li xml:lang=\"x-default\">");
        push_xml_escaped(&mut xml, notice);
        xml.push_str("</rdf:li></rdf:Alt></dc:rights>");
    }
    if let Some(owner) = copyright_owner {
        xml.push_str(
            "<plus:CopyrightOwner><rdf:Seq><rdf:li rdf:parseType=\"Resource\"><plus:CopyrightOwnerName>",
        );
        push_xml_escaped(&mut xml, owner);
        xml.push_str("</plus:CopyrightOwnerName></rdf:li></rdf:Seq></plus:CopyrightOwner>");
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
    props_to_strip: &BTreeSet<(String, String)>,
    fragment: &str,
) -> Result<Option<Vec<u8>>, WritebackError> {
    let mut reader = XmlReader::from_str(xml);
    let mut writer = XmlWriter::new(Cursor::new(Vec::with_capacity(xml.len() + fragment.len())));
    let mut ns = NsStack::default();
    let mut skip_depth: usize = 0;
    let mut inserted = false;

    loop {
        match reader
            .read_event()
            .map_err(|_| WritebackError::MalformedContainer("invalid XMP XML".to_owned()))?
        {
            Event::Start(start) => {
                ns.push_from(&start)?;
                if skip_depth > 0 {
                    skip_depth += 1;
                    continue;
                }
                let prop = ns.resolve(start.name().as_ref());
                if props_to_strip.contains(&prop) {
                    skip_depth = 1;
                    continue;
                }
                let filtered = filter_start_attributes(&start, &ns, props_to_strip)?;
                writer.write_event(Event::Start(filtered)).map_err(|_| {
                    WritebackError::MalformedContainer("XMP write failed".to_owned())
                })?;
            }
            Event::Empty(empty) => {
                ns.push_from(&empty)?;
                if skip_depth > 0 {
                    ns.pop();
                    continue;
                }
                let prop = ns.resolve(empty.name().as_ref());
                if props_to_strip.contains(&prop) {
                    ns.pop();
                    continue;
                }
                let filtered = filter_start_attributes(&empty, &ns, props_to_strip)?;
                ns.pop();
                writer.write_event(Event::Empty(filtered)).map_err(|_| {
                    WritebackError::MalformedContainer("XMP write failed".to_owned())
                })?;
            }
            Event::End(end) => {
                let end_prop = ns.resolve(end.name().as_ref());
                ns.pop();
                if skip_depth > 0 {
                    skip_depth -= 1;
                    continue;
                }
                if end_prop.0 == NS_RDF && end_prop.1 == "RDF" && !inserted {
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
    ns: &NsStack,
    props_to_strip: &BTreeSet<(String, String)>,
) -> Result<BytesStart<'static>, WritebackError> {
    let mut rebuilt = BytesStart::new(start.name().as_ref().to_owned());
    for attr in start.attributes() {
        let attr = attr
            .map_err(|_| WritebackError::MalformedContainer("invalid XMP attribute".to_owned()))?;
        let key = attr.key.as_ref();
        if key != "xmlns" && !key.starts_with("xmlns:") && !key.starts_with("xml:") {
            let prop = ns.resolve(key);
            if props_to_strip.contains(&prop) {
                continue;
            }
        }
        let val = attr
            .normalized_value(XmlVersion::default())
            .map_err(|_| WritebackError::MalformedContainer("invalid XMP entity".to_owned()))?;
        rebuilt.push_attribute((key, val.as_ref()));
    }
    Ok(rebuilt)
}

// ---------------------------------------------------------------------------
// Pure-Rust append-only EXIF TIFF IFD0 Copyright (0x8298) updater (ADR 0017)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TiffOrder {
    Little,
    Big,
}

impl TiffOrder {
    fn read_u16(self, bytes: &[u8], off: usize) -> Option<u16> {
        let slice = bytes.get(off..off + 2)?;
        Some(match self {
            Self::Little => u16::from_le_bytes([slice[0], slice[1]]),
            Self::Big => u16::from_be_bytes([slice[0], slice[1]]),
        })
    }

    fn read_u32(self, bytes: &[u8], off: usize) -> Option<u32> {
        let slice = bytes.get(off..off + 4)?;
        Some(match self {
            Self::Little => u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]),
            Self::Big => u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]),
        })
    }

    fn write_u16(self, value: u16) -> [u8; 2] {
        match self {
            Self::Little => value.to_le_bytes(),
            Self::Big => value.to_be_bytes(),
        }
    }

    fn write_u32(self, value: u32) -> [u8; 4] {
        match self {
            Self::Little => value.to_le_bytes(),
            Self::Big => value.to_be_bytes(),
        }
    }
}

/// Losslessly injects or updates TIFF IFD0 tag `0x8298` (`Copyright`) without shifting any
/// existing TIFF byte offsets (so ExifIFD, GPSIFD, MakerNote and IFD1 remain intact).
/// Returns `Ok(None)` when `existing` already has a non-empty copyright and `overwrite` is `false`.
fn update_tiff_copyright(
    existing: Option<&[u8]>,
    notice: &str,
    overwrite: bool,
) -> Result<Option<Vec<u8>>, WritebackError> {
    let trimmed = notice.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let mut value_bytes = trimmed.as_bytes().to_vec();
    value_bytes.push(0);
    let value_count = u32::try_from(value_bytes.len())
        .map_err(|_| WritebackError::TooLarge("EXIF copyright exceeds u32".to_owned()))?;

    let Some(orig) = existing else {
        let mut out = Vec::with_capacity(26 + value_bytes.len() + 2);
        // Little-Endian TIFF header: "II", magic 42, IFD0 at offset 8.
        out.extend_from_slice(b"II");
        out.extend_from_slice(&42u16.to_le_bytes());
        out.extend_from_slice(&8u32.to_le_bytes());
        // IFD0: 1 entry.
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&TIFF_TAG_COPYRIGHT.to_le_bytes());
        out.extend_from_slice(&TIFF_TYPE_ASCII.to_le_bytes());
        out.extend_from_slice(&value_count.to_le_bytes());
        if value_bytes.len() <= 4 {
            let mut inline = [0u8; 4];
            inline[..value_bytes.len()].copy_from_slice(&value_bytes);
            out.extend_from_slice(&inline);
            out.extend_from_slice(&0u32.to_le_bytes());
        } else {
            let val_offset = 26u32;
            out.extend_from_slice(&val_offset.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&value_bytes);
            if value_bytes.len() % 2 == 1 {
                out.push(0);
            }
        }
        return Ok(Some(out));
    };

    if orig.len() < 8 {
        return Err(WritebackError::MalformedContainer(
            "EXIF TIFF header is too short".to_owned(),
        ));
    }
    let order = match &orig[0..2] {
        b"II" => TiffOrder::Little,
        b"MM" => TiffOrder::Big,
        _ => {
            return Err(WritebackError::MalformedContainer(
                "EXIF TIFF byte order is invalid".to_owned(),
            ));
        }
    };
    if order.read_u16(orig, 2) != Some(42) {
        return Err(WritebackError::MalformedContainer(
            "EXIF TIFF magic is invalid".to_owned(),
        ));
    }
    let ifd0_offset = order
        .read_u32(orig, 4)
        .and_then(|v| usize::try_from(v).ok())
        .ok_or_else(|| WritebackError::MalformedContainer("invalid IFD0 offset".to_owned()))?;
    let entry_count = usize::from(
        order
            .read_u16(orig, ifd0_offset)
            .ok_or_else(|| WritebackError::MalformedContainer("truncated EXIF IFD0".to_owned()))?,
    );
    let entries_start = ifd0_offset
        .checked_add(2)
        .ok_or_else(|| WritebackError::MalformedContainer("IFD0 overflow".to_owned()))?;
    let entries_bytes = entry_count
        .checked_mul(12)
        .ok_or_else(|| WritebackError::MalformedContainer("IFD0 overflow".to_owned()))?;
    let next_ifd_pos = entries_start
        .checked_add(entries_bytes)
        .ok_or_else(|| WritebackError::MalformedContainer("IFD0 overflow".to_owned()))?;
    let ifd0_end = next_ifd_pos
        .checked_add(4)
        .filter(|&end| end <= orig.len())
        .ok_or_else(|| WritebackError::MalformedContainer("truncated EXIF IFD0".to_owned()))?;
    let next_ifd_raw = &orig[next_ifd_pos..ifd0_end];

    let mut existing_idx: Option<usize> = None;
    let mut entries: Vec<(u16, [u8; 12])> = Vec::with_capacity(entry_count + 1);
    for i in 0..entry_count {
        let pos = entries_start + i * 12;
        let tag = order.read_u16(orig, pos).ok_or_else(|| {
            WritebackError::MalformedContainer("truncated EXIF IFD0 entry".to_owned())
        })?;
        let mut raw = [0u8; 12];
        raw.copy_from_slice(&orig[pos..pos + 12]);
        if tag == TIFF_TAG_COPYRIGHT && existing_idx.is_none() {
            existing_idx = Some(i);
        }
        entries.push((tag, raw));
    }

    if let Some(idx) = existing_idx {
        let entry_pos = entries_start + idx * 12;
        if !overwrite && tiff_entry_non_empty(orig, order, entry_pos) {
            return Ok(None);
        }
        let mut out = orig.to_vec();
        out[entry_pos + 2..entry_pos + 4].copy_from_slice(&order.write_u16(TIFF_TYPE_ASCII));
        out[entry_pos + 4..entry_pos + 8].copy_from_slice(&order.write_u32(value_count));
        if value_bytes.len() <= 4 {
            let mut inline = [0u8; 4];
            inline[..value_bytes.len()].copy_from_slice(&value_bytes);
            out[entry_pos + 8..entry_pos + 12].copy_from_slice(&inline);
        } else {
            if out.len() % 2 == 1 {
                out.push(0);
            }
            let val_offset = u32::try_from(out.len())
                .map_err(|_| WritebackError::TooLarge("EXIF TIFF exceeds 4 GiB".to_owned()))?;
            out[entry_pos + 8..entry_pos + 12].copy_from_slice(&order.write_u32(val_offset));
            out.extend_from_slice(&value_bytes);
            if out.len() % 2 == 1 {
                out.push(0);
            }
        }
        return Ok(Some(out));
    }

    // Tag 0x8298 is absent: append a new IFD0 + value at the end of TIFF so all existing offsets stay intact.
    let new_count = u16::try_from(entry_count + 1)
        .map_err(|_| WritebackError::TooLarge("too many EXIF IFD0 entries".to_owned()))?;
    let mut out = orig.to_vec();
    if out.len() % 2 == 1 {
        out.push(0);
    }
    let new_ifd0_offset = u32::try_from(out.len())
        .map_err(|_| WritebackError::TooLarge("EXIF TIFF exceeds 4 GiB".to_owned()))?;
    let new_ifd0_size = 2 + usize::from(new_count) * 12 + 4;
    let val_offset = u32::try_from(
        out.len()
            .checked_add(new_ifd0_size)
            .ok_or_else(|| WritebackError::TooLarge("EXIF TIFF overflow".to_owned()))?,
    )
    .map_err(|_| WritebackError::TooLarge("EXIF TIFF exceeds 4 GiB".to_owned()))?;

    let mut new_entry = [0u8; 12];
    new_entry[0..2].copy_from_slice(&order.write_u16(TIFF_TAG_COPYRIGHT));
    new_entry[2..4].copy_from_slice(&order.write_u16(TIFF_TYPE_ASCII));
    new_entry[4..8].copy_from_slice(&order.write_u32(value_count));
    if value_bytes.len() <= 4 {
        new_entry[8..8 + value_bytes.len()].copy_from_slice(&value_bytes);
    } else {
        new_entry[8..12].copy_from_slice(&order.write_u32(val_offset));
    }
    entries.push((TIFF_TAG_COPYRIGHT, new_entry));
    entries.sort_by_key(|(tag, _)| *tag);

    out.extend_from_slice(&order.write_u16(new_count));
    for (_, raw) in &entries {
        out.extend_from_slice(raw);
    }
    out.extend_from_slice(next_ifd_raw);
    if value_bytes.len() > 4 {
        out.extend_from_slice(&value_bytes);
        if out.len() % 2 == 1 {
            out.push(0);
        }
    }
    out[4..8].copy_from_slice(&order.write_u32(new_ifd0_offset));
    Ok(Some(out))
}

fn tiff_entry_non_empty(tiff: &[u8], order: TiffOrder, entry_pos: usize) -> bool {
    let Some(count) = order
        .read_u32(tiff, entry_pos + 4)
        .and_then(|v| usize::try_from(v).ok())
    else {
        return false;
    };
    if count == 0 {
        return false;
    }
    let slice = if count <= 4 {
        tiff.get(entry_pos + 8..entry_pos + 8 + count)
    } else {
        order
            .read_u32(tiff, entry_pos + 8)
            .and_then(|off| usize::try_from(off).ok())
            .and_then(|off| tiff.get(off..off.checked_add(count)?))
    };
    let Some(bytes) = slice else {
        return false;
    };
    bytes.iter().any(|&b| b != 0 && !b.is_ascii_whitespace())
}

// ---------------------------------------------------------------------------
// JPEG lossless APP1 EXIF + APP1 XMP + APP13 Photoshop IPTC injection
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

    let update_exif = patch.copyright.is_some();
    let mut existing_exif: Option<&[u8]> = None;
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
                if update_exif
                    && marker == 0xE1
                    && data.starts_with(EXIF_HEADER)
                    && existing_exif.is_none()
                {
                    existing_exif = Some(&data[EXIF_HEADER.len()..]);
                } else if marker == 0xE1 && data.starts_with(XMP_HEADER) && existing_xmp.is_none() {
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

    let exif_segment: Option<Vec<u8>> = if let Some(notice) = patch.copyright.as_deref() {
        let copy_overwrite = overwrite || patch.copyright_overwrite;
        let tiff = match update_tiff_copyright(existing_exif, notice, copy_overwrite)? {
            Some(updated) => Some(updated),
            None => existing_exif.map(<[u8]>::to_vec),
        };
        if let Some(tiff_bytes) = tiff {
            let mut seg = Vec::with_capacity(EXIF_HEADER.len() + tiff_bytes.len());
            seg.extend_from_slice(EXIF_HEADER);
            seg.extend_from_slice(&tiff_bytes);
            if seg.len() > MAX_JPEG_SEGMENT_DATA {
                return Err(WritebackError::TooLarge(
                    "EXIF block exceeds JPEG APP1 limit".to_owned(),
                ));
            }
            Some(seg)
        } else {
            None
        }
    } else {
        None
    };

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

    let empty_props = BTreeSet::new();
    let xmp_props = xmp_existing
        .as_ref()
        .map_or(&empty_props, |info| &info.non_empty_props);
    let iptc_segment =
        build_photoshop_iptc_segment(existing_photoshop, patch, overwrite, xmp_props)?;

    let mut out = Vec::with_capacity(original.len() + xmp_payload_len + 512);
    out.extend_from_slice(&[0xFF, 0xD8]);

    let mut inserted_meta = false;
    for (marker, data) in kept_segments {
        if matches!(marker, 0x01 | 0xD0..=0xD7 | 0xD8) {
            out.push(0xFF);
            out.push(marker);
            continue;
        }
        write_jpeg_segment(&mut out, marker, data)?;
        // Place updated EXIF, XMP and IPTC right after the first APP0/APP1 segment when present.
        if !inserted_meta && (marker == 0xE0 || marker == 0xE1) {
            write_exif_xmp_and_iptc(
                &mut out,
                exif_segment.as_deref(),
                &xmp_bytes,
                iptc_segment.as_deref(),
            )?;
            inserted_meta = true;
        }
    }
    if !inserted_meta {
        write_exif_xmp_and_iptc(
            &mut out,
            exif_segment.as_deref(),
            &xmp_bytes,
            iptc_segment.as_deref(),
        )?;
    }
    out.extend_from_slice(&original[tail_start..]);
    Ok(out)
}

fn write_exif_xmp_and_iptc(
    out: &mut Vec<u8>,
    exif_payload: Option<&[u8]>,
    xmp_bytes: &[u8],
    iptc_payload: Option<&[u8]>,
) -> Result<(), WritebackError> {
    if let Some(exif) = exif_payload {
        write_jpeg_segment(out, 0xE1, exif)?;
    }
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
    xmp_existing_props: &BTreeSet<(String, String)>,
) -> Result<Option<Vec<u8>>, WritebackError> {
    let has_iptc_fields = patch.city.is_some()
        || patch.state.is_some()
        || patch.country_code.is_some()
        || patch.country.is_some()
        || !patch.keywords.is_empty()
        || patch.description.is_some()
        || patch.copyright.is_some();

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

    let merged_datasets =
        merge_iptc_datasets(existing_iptc_datasets, patch, overwrite, xmp_existing_props);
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
    xmp_existing_props: &BTreeSet<(String, String)>,
) -> Vec<(u8, u8, Vec<u8>)> {
    let copy_overwrite = overwrite || patch.copyright_overwrite;
    let managed_scalars: &[(u8, &str, &str, Option<&str>, bool)] = &[
        (90, NS_PHOTOSHOP, "City", patch.city.as_deref(), overwrite),
        (95, NS_PHOTOSHOP, "State", patch.state.as_deref(), overwrite),
        (
            100,
            NS_DC,
            "CountryCode",
            patch.country_code.as_deref(),
            overwrite,
        ),
        (
            101,
            NS_PHOTOSHOP,
            "Country",
            patch.country.as_deref(),
            overwrite,
        ),
        (
            116,
            NS_DC,
            "rights",
            patch.copyright.as_deref(),
            copy_overwrite,
        ),
        (
            120,
            NS_DC,
            "description",
            patch.description.as_deref(),
            overwrite,
        ),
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
            if let Some((_, _, _, Some(_), field_overwrite)) = managed_scalars
                .iter()
                .find(|(id, _, _, _, _)| *id == dataset)
            {
                if *field_overwrite {
                    continue;
                }
                existing_scalar_ids.insert(dataset);
            }
        }
        result.push((record, dataset, val));
    }

    for &(dataset, xmp_ns, xmp_name, value, field_overwrite) in managed_scalars {
        if let Some(text) = value.map(str::trim).filter(|s| !s.is_empty()) {
            let blocked_by_existing = !field_overwrite
                && (existing_scalar_ids.contains(&dataset)
                    || xmp_existing_props.contains(&(xmp_ns.to_owned(), xmp_name.to_owned())));
            if !blocked_by_existing {
                result.push((2, dataset, text.as_bytes().to_vec()));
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
// PNG lossless eXIf + iTXt XMP chunk injection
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

    let update_exif = patch.copyright.is_some();
    let mut chunks: Vec<([u8; 4], &[u8], &[u8])> = Vec::new();
    let mut existing_xmp: Option<&[u8]> = None;
    let mut existing_exif: Option<&[u8]> = None;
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
        } else if update_exif && &kind == b"eXIf" && existing_exif.is_none() {
            existing_exif = Some(payload);
        } else {
            chunks.push((kind, payload, full_chunk));
        }
        pos = data_end;
    }

    let exif_payload: Option<Vec<u8>> = if let Some(notice) = patch.copyright.as_deref() {
        let copy_overwrite = overwrite || patch.copyright_overwrite;
        match update_tiff_copyright(existing_exif, notice, copy_overwrite)? {
            Some(updated) => Some(updated),
            None => existing_exif.map(<[u8]>::to_vec),
        }
    } else {
        None
    };

    let xmp_bytes = merge_xmp(existing_xmp, patch, overwrite)?;
    let mut itxt_payload = Vec::with_capacity(PNG_XMP_KEYWORD.len() + 4 + xmp_bytes.len());
    itxt_payload.extend_from_slice(PNG_XMP_KEYWORD);
    // compression_flag = 0, compression_method = 0, language_tag = "" + NUL, translated = "" + NUL
    itxt_payload.extend_from_slice(&[0, 0, 0, 0]);
    itxt_payload.extend_from_slice(&xmp_bytes);

    let mut out = Vec::with_capacity(original.len() + itxt_payload.len() + 128);
    out.extend_from_slice(PNG_SIGNATURE);

    let mut inserted = false;
    for (kind, _payload, full_chunk) in chunks {
        if !inserted && &kind == b"IDAT" {
            if let Some(exif) = exif_payload.as_deref() {
                write_png_chunk(&mut out, *b"eXIf", exif)?;
            }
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
// WebP lossless RIFF EXIF + XMP chunk injection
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
    let update_exif = patch.copyright.is_some();
    let mut chunks: Vec<([u8; 4], Vec<u8>)> = Vec::new();
    let mut existing_xmp: Option<Vec<u8>> = None;
    let mut existing_exif: Option<Vec<u8>> = None;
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
        } else if update_exif && &fourcc == b"EXIF" && existing_exif.is_none() {
            existing_exif = Some(data);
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

    let exif_bytes: Option<Vec<u8>> = if let Some(notice) = patch.copyright.as_deref() {
        let copy_overwrite = overwrite || patch.copyright_overwrite;
        match update_tiff_copyright(existing_exif.as_deref(), notice, copy_overwrite)? {
            Some(updated) => Some(updated),
            None => existing_exif,
        }
    } else {
        None
    };

    let xmp_bytes = merge_xmp(existing_xmp.as_deref(), patch, overwrite)?;

    if has_vp8x {
        if let Some((_, vp8x_data)) = chunks.iter_mut().find(|(id, _)| id == b"VP8X") {
            if vp8x_data.len() < 10 {
                return Err(WritebackError::MalformedContainer(
                    "VP8X chunk is too short".to_owned(),
                ));
            }
            // Bit 2 (0x04) marks presence of an XMP chunk; bit 3 (0x08) marks EXIF.
            vp8x_data[0] |= 0x04;
            if exif_bytes.is_some() {
                vp8x_data[0] |= 0x08;
            }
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
        if exif_bytes.is_some() {
            flags |= 0x08; // EXIF flag
        }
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

    if let Some(exif) = exif_bytes {
        chunks.push((*b"EXIF", exif));
    }
    chunks.push((*b"XMP ", xmp_bytes));

    let mut body = Vec::with_capacity(original.len() + 384);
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

// ---------------------------------------------------------------------------
// HEIF/HEIC lossless ISOBMFF XMP (mime application/rdf+xml) + EXIF injection (ADR 0019)
// ---------------------------------------------------------------------------

struct IsoBox {
    start: usize,
    data_start: usize,
    end: usize,
    size_was_zero: bool,
    kind: [u8; 4],
}

#[derive(Clone)]
struct IlocExtent {
    index: u64,
    offset: u64,
    length: u64,
}

#[derive(Clone)]
struct IlocItem {
    item_id: u32,
    construction_method: u8,
    data_ref_index: u16,
    extents: Vec<IlocExtent>,
}

struct IrefEntry {
    kind: [u8; 4],
    from_id: u32,
    to_ids: Vec<u32>,
}

fn iso_u16(bytes: &[u8], off: usize) -> Result<u16, WritebackError> {
    let s = bytes
        .get(off..off + 2)
        .ok_or_else(|| WritebackError::MalformedContainer("truncated ISOBMFF u16".to_owned()))?;
    Ok(u16::from_be_bytes([s[0], s[1]]))
}

fn iso_u32(bytes: &[u8], off: usize) -> Result<u32, WritebackError> {
    let s = bytes
        .get(off..off + 4)
        .ok_or_else(|| WritebackError::MalformedContainer("truncated ISOBMFF u32".to_owned()))?;
    Ok(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

fn iso_u64(bytes: &[u8], off: usize) -> Result<u64, WritebackError> {
    let s = bytes
        .get(off..off + 8)
        .ok_or_else(|| WritebackError::MalformedContainer("truncated ISOBMFF u64".to_owned()))?;
    Ok(u64::from_be_bytes([
        s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
    ]))
}

fn iso_var(bytes: &[u8], off: &mut usize, size: u8) -> Result<u64, WritebackError> {
    match size {
        0 => Ok(0),
        4 => {
            let v = u64::from(iso_u32(bytes, *off)?);
            *off += 4;
            Ok(v)
        }
        8 => {
            let v = iso_u64(bytes, *off)?;
            *off += 8;
            Ok(v)
        }
        _ => Err(WritebackError::MalformedContainer(
            "unsupported ISOBMFF iloc field size".to_owned(),
        )),
    }
}

fn push_iso_var(out: &mut Vec<u8>, value: u64, size: u8) -> Result<(), WritebackError> {
    match size {
        0 => Ok(()),
        4 => {
            let v = u32::try_from(value)
                .map_err(|_| WritebackError::TooLarge("HEIC offset exceeds 4 GiB".to_owned()))?;
            out.extend_from_slice(&v.to_be_bytes());
            Ok(())
        }
        8 => {
            out.extend_from_slice(&value.to_be_bytes());
            Ok(())
        }
        _ => Err(WritebackError::MalformedContainer(
            "invalid iloc size".to_owned(),
        )),
    }
}

fn parse_iso_boxes(bytes: &[u8], start: usize, end: usize) -> Result<Vec<IsoBox>, WritebackError> {
    let mut boxes = Vec::new();
    let mut pos = start;
    while pos < end {
        if end - pos < 8 {
            return Err(WritebackError::MalformedContainer(
                "truncated ISOBMFF box header".to_owned(),
            ));
        }
        let size32 = iso_u32(bytes, pos)?;
        let kind: [u8; 4] = [
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ];
        let (hdr_len, total_size, size_was_zero) = if size32 == 1 {
            let s64 = usize::try_from(iso_u64(bytes, pos + 8)?).map_err(|_| {
                WritebackError::TooLarge("ISOBMFF box exceeds address space".to_owned())
            })?;
            (16usize, s64, false)
        } else if size32 == 0 {
            (8usize, end - pos, true)
        } else {
            (8usize, usize::try_from(size32).unwrap_or(0), false)
        };
        if total_size < hdr_len {
            return Err(WritebackError::MalformedContainer(
                "invalid ISOBMFF box size".to_owned(),
            ));
        }
        let box_end = pos
            .checked_add(total_size)
            .filter(|&e| e <= end)
            .ok_or_else(|| {
                WritebackError::MalformedContainer("truncated ISOBMFF box payload".to_owned())
            })?;
        boxes.push(IsoBox {
            start: pos,
            data_start: pos + hdr_len,
            end: box_end,
            size_was_zero,
            kind,
        });
        pos = box_end;
    }
    Ok(boxes)
}

fn read_iso_cstr(bytes: &[u8], off: &mut usize) -> Option<String> {
    let slice = bytes.get(*off..)?;
    let nul = slice.iter().position(|&b| b == 0)?;
    let text = std::str::from_utf8(&slice[..nul]).ok()?.to_owned();
    *off = off.checked_add(nul + 1)?;
    Some(text)
}

fn wrap_iso_box(kind: [u8; 4], payload: &[u8]) -> Result<Vec<u8>, WritebackError> {
    let total = payload
        .len()
        .checked_add(8)
        .and_then(|v| u32::try_from(v).ok())
        .ok_or_else(|| WritebackError::TooLarge("ISOBMFF box exceeds 4 GiB".to_owned()))?;
    let mut out = Vec::with_capacity(8 + payload.len());
    out.extend_from_slice(&total.to_be_bytes());
    out.extend_from_slice(&kind);
    out.extend_from_slice(payload);
    Ok(out)
}

fn build_infe_box(
    item_id: u32,
    item_type: [u8; 4],
    mime_content_type: Option<&str>,
) -> Result<Vec<u8>, WritebackError> {
    let mut payload = Vec::with_capacity(40);
    if let Ok(id16) = u16::try_from(item_id) {
        // Version 2, flags = 1 (hidden metadata item per ISO/IEC 23008-12).
        payload.extend_from_slice(&[2, 0, 0, 1]);
        payload.extend_from_slice(&id16.to_be_bytes());
    } else {
        // Version 3, flags = 1.
        payload.extend_from_slice(&[3, 0, 0, 1]);
        payload.extend_from_slice(&item_id.to_be_bytes());
    }
    payload.extend_from_slice(&0u16.to_be_bytes()); // item_protection_index
    payload.extend_from_slice(&item_type);
    payload.push(0); // item_name ""
    if let Some(ct) = mime_content_type {
        payload.extend_from_slice(ct.as_bytes());
        payload.push(0);
    }
    wrap_iso_box(*b"infe", &payload)
}

fn encode_iref_box(entries: &[IrefEntry], prefer_v1: bool) -> Result<Vec<u8>, WritebackError> {
    let needs_v1 = prefer_v1
        || entries.iter().any(|e| {
            u16::try_from(e.from_id).is_err() || e.to_ids.iter().any(|&t| u16::try_from(t).is_err())
        });
    let ver = u8::from(needs_v1);
    let mut payload = vec![ver, 0, 0, 0];
    for entry in entries {
        let count = u16::try_from(entry.to_ids.len())
            .map_err(|_| WritebackError::TooLarge("iref target count exceeds u16".to_owned()))?;
        let mut rpayload = Vec::new();
        if needs_v1 {
            rpayload.extend_from_slice(&entry.from_id.to_be_bytes());
            rpayload.extend_from_slice(&count.to_be_bytes());
            for &t in &entry.to_ids {
                rpayload.extend_from_slice(&t.to_be_bytes());
            }
        } else {
            rpayload.extend_from_slice(&(entry.from_id as u16).to_be_bytes());
            rpayload.extend_from_slice(&count.to_be_bytes());
            for &t in &entry.to_ids {
                rpayload.extend_from_slice(&(t as u16).to_be_bytes());
            }
        }
        payload.extend_from_slice(&wrap_iso_box(entry.kind, &rpayload)?);
    }
    wrap_iso_box(*b"iref", &payload)
}

fn encode_iloc_box(
    items: &[IlocItem],
    index_size: u8,
    offset_size: u8,
    length_size: u8,
) -> Result<Vec<u8>, WritebackError> {
    let needs_v2 = u16::try_from(items.len()).is_err()
        || items
            .iter()
            .any(|item| u16::try_from(item.item_id).is_err());
    let needs_v1 = index_size > 0 || items.iter().any(|item| item.construction_method != 0);
    let version = if needs_v2 {
        2u8
    } else if needs_v1 {
        1u8
    } else {
        0u8
    };
    let eff_index_size = if version >= 1 { index_size } else { 0 };

    let mut payload = Vec::with_capacity(12 + items.len() * 18);
    payload.extend_from_slice(&[version, 0, 0, 0]);
    payload.push((offset_size << 4) | (length_size & 0x0F));
    payload.push(eff_index_size & 0x0F); // base_offset_size = 0 (all offsets flattened)
    if version < 2 {
        payload.extend_from_slice(&(items.len() as u16).to_be_bytes());
    } else {
        let cnt = u32::try_from(items.len())
            .map_err(|_| WritebackError::TooLarge("iloc item count exceeds u32".to_owned()))?;
        payload.extend_from_slice(&cnt.to_be_bytes());
    }

    for item in items {
        if version < 2 {
            payload.extend_from_slice(&(item.item_id as u16).to_be_bytes());
        } else {
            payload.extend_from_slice(&item.item_id.to_be_bytes());
        }
        if version >= 1 {
            payload.extend_from_slice(&u16::from(item.construction_method & 0x0F).to_be_bytes());
        }
        payload.extend_from_slice(&item.data_ref_index.to_be_bytes());
        let ext_cnt = u16::try_from(item.extents.len())
            .map_err(|_| WritebackError::TooLarge("iloc extent count exceeds u16".to_owned()))?;
        payload.extend_from_slice(&ext_cnt.to_be_bytes());
        for ext in &item.extents {
            if version >= 1 && eff_index_size > 0 {
                push_iso_var(&mut payload, ext.index, eff_index_size)?;
            }
            push_iso_var(&mut payload, ext.offset, offset_size)?;
            push_iso_var(&mut payload, ext.length, length_size)?;
        }
    }
    wrap_iso_box(*b"iloc", &payload)
}

fn read_heic_item_bytes(
    original: &[u8],
    idat: Option<&[u8]>,
    items: &[IlocItem],
    target_id: u32,
) -> Result<Option<Vec<u8>>, WritebackError> {
    let Some(item) = items.iter().find(|it| it.item_id == target_id) else {
        return Ok(None);
    };
    if item.data_ref_index != 0 || item.construction_method > 1 {
        return Err(WritebackError::MalformedContainer(
            "unsupported HEIC item storage method".to_owned(),
        ));
    }
    let mut out = Vec::new();
    for ext in &item.extents {
        let off = usize::try_from(ext.offset)
            .map_err(|_| WritebackError::MalformedContainer("HEIC offset overflow".to_owned()))?;
        let len = usize::try_from(ext.length)
            .map_err(|_| WritebackError::MalformedContainer("HEIC length overflow".to_owned()))?;
        let end = off
            .checked_add(len)
            .ok_or_else(|| WritebackError::MalformedContainer("HEIC extent overflow".to_owned()))?;
        let slice = if item.construction_method == 0 {
            original.get(off..end)
        } else {
            idat.and_then(|buf| buf.get(off..end))
        }
        .ok_or_else(|| {
            WritebackError::MalformedContainer("HEIC item extent out of bounds".to_owned())
        })?;
        out.extend_from_slice(slice);
    }
    Ok((!out.is_empty()).then_some(out))
}

fn inject_isobmff(
    original: &[u8],
    patch: &MetadataPatch,
    overwrite: bool,
) -> Result<Vec<u8>, WritebackError> {
    if original.len() < 12 || original.get(4..8) != Some(b"ftyp") {
        return Err(WritebackError::MalformedContainer(
            "not a valid ISOBMFF (HEIF/HEIC/AVIF) file".to_owned(),
        ));
    }

    let top_boxes = parse_iso_boxes(original, 0, original.len())?;
    let meta_idx = top_boxes
        .iter()
        .position(|b| &b.kind == b"meta")
        .ok_or_else(|| WritebackError::MalformedContainer("ISOBMFF has no meta box".to_owned()))?;
    let meta_box = &top_boxes[meta_idx];
    let meta_children_start = meta_box
        .data_start
        .checked_add(4)
        .filter(|&s| s <= meta_box.end)
        .ok_or_else(|| {
            WritebackError::MalformedContainer("truncated ISOBMFF meta box".to_owned())
        })?;
    let meta_full_hdr = &original[meta_box.data_start..meta_children_start];
    let child_boxes = parse_iso_boxes(original, meta_children_start, meta_box.end)?;

    let mut primary_id: Option<u32> = None;
    let mut idat_slice: Option<&[u8]> = None;
    let mut iinf_ver: u8 = 0;
    let mut raw_infes: Vec<Vec<u8>> = Vec::new();
    let mut xmp_ids: Vec<u32> = Vec::new();
    let mut exif_ids: Vec<u32> = Vec::new();
    let mut max_item_id: u32 = 0;
    let mut iref_ver: u8 = 0;
    let mut iref_entries: Vec<IrefEntry> = Vec::new();
    let mut iloc_index_size: u8 = 0;
    let mut iloc_items: Option<Vec<IlocItem>> = None;

    for child in &child_boxes {
        let payload = &original[child.data_start..child.end];
        match &child.kind {
            b"pitm" => {
                let ver = *payload.first().ok_or_else(|| {
                    WritebackError::MalformedContainer("truncated pitm box".to_owned())
                })?;
                let id = if ver == 0 {
                    u32::from(iso_u16(payload, 4)?)
                } else {
                    iso_u32(payload, 4)?
                };
                primary_id = Some(id);
                max_item_id = max_item_id.max(id);
            }
            b"idat" => {
                idat_slice = Some(payload);
            }
            b"iinf" => {
                iinf_ver = *payload.first().ok_or_else(|| {
                    WritebackError::MalformedContainer("truncated iinf box".to_owned())
                })?;
                let (count, pos) = if iinf_ver == 0 {
                    (usize::from(iso_u16(payload, 4)?), 6usize)
                } else {
                    (
                        usize::try_from(iso_u32(payload, 4)?).map_err(|_| {
                            WritebackError::TooLarge("iinf count overflow".to_owned())
                        })?,
                        8usize,
                    )
                };
                let infe_boxes = parse_iso_boxes(payload, pos, payload.len())?;
                if infe_boxes.len() < count {
                    return Err(WritebackError::MalformedContainer(
                        "truncated iinf entries".to_owned(),
                    ));
                }
                for ib in infe_boxes.into_iter().take(count) {
                    raw_infes.push(payload[ib.start..ib.end].to_vec());
                    if &ib.kind != b"infe" {
                        continue;
                    }
                    let ep = &payload[ib.data_start..ib.end];
                    let Some(&ever) = ep.first() else {
                        continue;
                    };
                    let (id, mut cur) = if ever == 2 {
                        (u32::from(iso_u16(ep, 4)?), 8usize)
                    } else if ever == 3 {
                        (iso_u32(ep, 4)?, 10usize)
                    } else {
                        continue;
                    };
                    max_item_id = max_item_id.max(id);
                    let Some(item_type) = ep.get(cur..cur + 4) else {
                        continue;
                    };
                    cur += 4;
                    if item_type == b"Exif" {
                        exif_ids.push(id);
                    } else if item_type == b"mime" {
                        if let Some(_name) = read_iso_cstr(ep, &mut cur) {
                            if let Some(ct) = read_iso_cstr(ep, &mut cur) {
                                let ce = if cur < ep.len() {
                                    read_iso_cstr(ep, &mut cur).unwrap_or_default()
                                } else {
                                    String::new()
                                };
                                if ct.eq_ignore_ascii_case("application/rdf+xml") && ce.is_empty() {
                                    xmp_ids.push(id);
                                }
                            }
                        }
                    }
                }
            }
            b"iref" => {
                iref_ver = *payload.first().ok_or_else(|| {
                    WritebackError::MalformedContainer("truncated iref box".to_owned())
                })?;
                let rboxes = parse_iso_boxes(payload, 4, payload.len())?;
                for rb in rboxes {
                    let rp = &payload[rb.data_start..rb.end];
                    let (from_id, mut cur) = if iref_ver == 0 {
                        (u32::from(iso_u16(rp, 0)?), 2usize)
                    } else {
                        (iso_u32(rp, 0)?, 4usize)
                    };
                    let ref_count = usize::from(iso_u16(rp, cur)?);
                    cur += 2;
                    let mut to_ids = Vec::with_capacity(ref_count);
                    for _ in 0..ref_count {
                        let to_id = if iref_ver == 0 {
                            let id = u32::from(iso_u16(rp, cur)?);
                            cur += 2;
                            id
                        } else {
                            let id = iso_u32(rp, cur)?;
                            cur += 4;
                            id
                        };
                        to_ids.push(to_id);
                    }
                    iref_entries.push(IrefEntry {
                        kind: rb.kind,
                        from_id,
                        to_ids,
                    });
                }
            }
            b"iloc" => {
                let ver = *payload.first().ok_or_else(|| {
                    WritebackError::MalformedContainer("truncated iloc box".to_owned())
                })?;
                if ver > 2 {
                    return Err(WritebackError::MalformedContainer(
                        "unsupported iloc version".to_owned(),
                    ));
                }
                let b4 = *payload.get(4).ok_or_else(|| {
                    WritebackError::MalformedContainer("truncated iloc header".to_owned())
                })?;
                let b5 = *payload.get(5).ok_or_else(|| {
                    WritebackError::MalformedContainer("truncated iloc header".to_owned())
                })?;
                let off_sz = b4 >> 4;
                let len_sz = b4 & 0x0F;
                let base_sz = b5 >> 4;
                let idx_sz = if ver >= 1 { b5 & 0x0F } else { 0 };
                iloc_index_size = idx_sz;
                let (count, mut cur) = if ver < 2 {
                    (usize::from(iso_u16(payload, 6)?), 8usize)
                } else {
                    (
                        usize::try_from(iso_u32(payload, 6)?).map_err(|_| {
                            WritebackError::TooLarge("iloc count overflow".to_owned())
                        })?,
                        10usize,
                    )
                };
                let mut items = Vec::with_capacity(count);
                for _ in 0..count {
                    let item_id = if ver < 2 {
                        let id = u32::from(iso_u16(payload, cur)?);
                        cur += 2;
                        id
                    } else {
                        let id = iso_u32(payload, cur)?;
                        cur += 4;
                        id
                    };
                    max_item_id = max_item_id.max(item_id);
                    let cm = if ver >= 1 {
                        let v = (iso_u16(payload, cur)? & 0x000F) as u8;
                        cur += 2;
                        v
                    } else {
                        0u8
                    };
                    let dri = iso_u16(payload, cur)?;
                    cur += 2;
                    let base_off = iso_var(payload, &mut cur, base_sz)?;
                    let ext_cnt = usize::from(iso_u16(payload, cur)?);
                    cur += 2;
                    let mut extents = Vec::with_capacity(ext_cnt);
                    for _ in 0..ext_cnt {
                        let idx = if ver >= 1 && idx_sz > 0 {
                            iso_var(payload, &mut cur, idx_sz)?
                        } else {
                            0
                        };
                        let ext_off = iso_var(payload, &mut cur, off_sz)?;
                        let ext_len = iso_var(payload, &mut cur, len_sz)?;
                        let flat_off = base_off.checked_add(ext_off).ok_or_else(|| {
                            WritebackError::MalformedContainer("iloc offset overflow".to_owned())
                        })?;
                        extents.push(IlocExtent {
                            index: idx,
                            offset: flat_off,
                            length: ext_len,
                        });
                    }
                    items.push(IlocItem {
                        item_id,
                        construction_method: cm,
                        data_ref_index: dri,
                        extents,
                    });
                }
                iloc_items = Some(items);
            }
            _ => {}
        }
    }

    let primary_id = primary_id
        .ok_or_else(|| WritebackError::MalformedContainer("HEIC meta has no pitm".to_owned()))?;
    let mut items = iloc_items
        .ok_or_else(|| WritebackError::MalformedContainer("HEIC meta has no iloc".to_owned()))?;

    let pick_for_primary = |ids: &[u32]| -> Option<u32> {
        ids.iter()
            .copied()
            .find(|&id| {
                iref_entries.iter().any(|e| {
                    &e.kind == b"cdsc" && e.from_id == id && e.to_ids.contains(&primary_id)
                })
            })
            .or_else(|| ids.first().copied())
    };
    let existing_xmp_id = pick_for_primary(&xmp_ids);
    let existing_exif_id = pick_for_primary(&exif_ids);

    let existing_xmp_bytes = match existing_xmp_id {
        Some(id) => read_heic_item_bytes(original, idat_slice, &items, id)?,
        None => None,
    };
    let new_xmp_bytes = merge_xmp(existing_xmp_bytes.as_deref(), patch, overwrite)?;
    let xmp_changed = existing_xmp_bytes.as_deref() != Some(new_xmp_bytes.as_slice());

    let new_exif_item: Option<Vec<u8>> = if let Some(notice) = patch.copyright.as_deref() {
        let existing_exif_raw = match existing_exif_id {
            Some(id) => read_heic_item_bytes(original, idat_slice, &items, id)?,
            None => None,
        };
        let existing_tiff: Option<&[u8]> = if let Some(raw) = existing_exif_raw.as_deref() {
            let tiff_off = usize::try_from(iso_u32(raw, 0)?).map_err(|_| {
                WritebackError::MalformedContainer("HEIC Exif prefix overflow".to_owned())
            })?;
            let start = 4usize
                .checked_add(tiff_off)
                .filter(|&s| s <= raw.len())
                .ok_or_else(|| {
                    WritebackError::MalformedContainer(
                        "HEIC Exif TIFF header offset out of bounds".to_owned(),
                    )
                })?;
            Some(&raw[start..])
        } else {
            None
        };
        let copy_overwrite = overwrite || patch.copyright_overwrite;
        if let Some(updated_tiff) = update_tiff_copyright(existing_tiff, notice, copy_overwrite)? {
            let mut buf = Vec::with_capacity(4 + EXIF_HEADER.len() + updated_tiff.len());
            buf.extend_from_slice(&(EXIF_HEADER.len() as u32).to_be_bytes());
            buf.extend_from_slice(EXIF_HEADER);
            buf.extend_from_slice(&updated_tiff);
            Some(buf)
        } else {
            None
        }
    } else {
        None
    };

    if !xmp_changed && new_exif_item.is_none() {
        return Ok(original.to_vec());
    }

    let mut next_id = max_item_id
        .checked_add(1)
        .ok_or_else(|| WritebackError::TooLarge("HEIC item_id overflow".to_owned()))?;
    let mut new_mdat_payload = Vec::new();

    let xmp_write_spec: Option<(u32, usize, usize)> = if xmp_changed {
        let id = if let Some(id) = existing_xmp_id {
            id
        } else {
            let id = next_id;
            next_id = next_id
                .checked_add(1)
                .ok_or_else(|| WritebackError::TooLarge("HEIC item_id overflow".to_owned()))?;
            raw_infes.push(build_infe_box(id, *b"mime", Some("application/rdf+xml"))?);
            id
        };
        let has_cdsc = iref_entries
            .iter()
            .any(|e| &e.kind == b"cdsc" && e.from_id == id && e.to_ids.contains(&primary_id));
        if !has_cdsc {
            iref_entries.push(IrefEntry {
                kind: *b"cdsc",
                from_id: id,
                to_ids: vec![primary_id],
            });
        }
        let rel = new_mdat_payload.len();
        new_mdat_payload.extend_from_slice(&new_xmp_bytes);
        Some((id, rel, new_xmp_bytes.len()))
    } else {
        None
    };

    let exif_write_spec: Option<(u32, usize, usize)> = if let Some(exif_bytes) = new_exif_item {
        let id = if let Some(id) = existing_exif_id {
            id
        } else {
            let id = next_id;
            raw_infes.push(build_infe_box(id, *b"Exif", None)?);
            id
        };
        let has_cdsc = iref_entries
            .iter()
            .any(|e| &e.kind == b"cdsc" && e.from_id == id && e.to_ids.contains(&primary_id));
        if !has_cdsc {
            iref_entries.push(IrefEntry {
                kind: *b"cdsc",
                from_id: id,
                to_ids: vec![primary_id],
            });
        }
        let rel = new_mdat_payload.len();
        new_mdat_payload.extend_from_slice(&exif_bytes);
        Some((id, rel, exif_bytes.len()))
    } else {
        None
    };

    // Build updated iinf and iref boxes.
    let new_iinf_ver = if iinf_ver == 0 && u16::try_from(raw_infes.len()).is_ok() {
        0u8
    } else {
        1u8
    };
    let mut iinf_payload = vec![new_iinf_ver, 0, 0, 0];
    if new_iinf_ver == 0 {
        iinf_payload.extend_from_slice(&(raw_infes.len() as u16).to_be_bytes());
    } else {
        let cnt = u32::try_from(raw_infes.len())
            .map_err(|_| WritebackError::TooLarge("iinf count exceeds u32".to_owned()))?;
        iinf_payload.extend_from_slice(&cnt.to_be_bytes());
    }
    for infe in &raw_infes {
        iinf_payload.extend_from_slice(infe);
    }
    let new_iinf = wrap_iso_box(*b"iinf", &iinf_payload)?;
    let new_iref = encode_iref_box(&iref_entries, iref_ver > 0)?;

    // Ensure iloc contains slots for the updated/added items before measuring exact iloc size.
    for &(id, _rel, len) in [xmp_write_spec, exif_write_spec].iter().flatten() {
        let updated_item = IlocItem {
            item_id: id,
            construction_method: 0,
            data_ref_index: 0,
            extents: vec![IlocExtent {
                index: 0,
                offset: 0,
                length: len as u64,
            }],
        };
        if let Some(slot) = items.iter_mut().find(|it| it.item_id == id) {
            *slot = updated_item;
        } else {
            items.push(updated_item);
        }
    }

    let est_max_file = original
        .len()
        .saturating_add(new_mdat_payload.len())
        .saturating_add(65_536);
    let offset_size: u8 = if u32::try_from(est_max_file).is_ok() {
        4
    } else {
        8
    };
    let length_size: u8 = if items
        .iter()
        .flat_map(|it| it.extents.iter())
        .all(|e| u32::try_from(e.length).is_ok())
    {
        4
    } else {
        8
    };

    let placeholder_iloc = encode_iloc_box(&items, iloc_index_size, offset_size, length_size)?;
    let had_iref = child_boxes.iter().any(|c| &c.kind == b"iref");
    let mut other_children_len = 0usize;
    for child in &child_boxes {
        if !matches!(&child.kind, b"iinf" | b"iref" | b"iloc") {
            other_children_len += child.end - child.start;
        }
    }
    let new_meta_len =
        12 + other_children_len + new_iinf.len() + new_iref.len() + placeholder_iloc.len();
    let old_meta_len = meta_box.end - meta_box.start;

    let has_moov = top_boxes.iter().any(|b| &b.kind == b"moov");
    let first_mdat_idx = top_boxes.iter().position(|b| &b.kind == b"mdat");
    let meta_in_place = !has_moov && first_mdat_idx.is_none_or(|m| meta_idx < m);
    let meta_is_last = meta_idx + 1 == top_boxes.len();

    let new_mdat_payload_start: u64 = if meta_in_place {
        let delta: i64 = (new_meta_len as i64) - (old_meta_len as i64);
        let xmp_id = xmp_write_spec.map(|(id, _, _)| id);
        let exif_id = exif_write_spec.map(|(id, _, _)| id);
        for item in &mut items {
            if Some(item.item_id) == xmp_id || Some(item.item_id) == exif_id {
                continue;
            }
            if item.construction_method == 0 && item.data_ref_index == 0 {
                for ext in &mut item.extents {
                    if ext.offset >= meta_box.end as u64 {
                        let shifted = (ext.offset as i64).checked_add(delta).ok_or_else(|| {
                            WritebackError::MalformedContainer(
                                "HEIC offset shift overflow".to_owned(),
                            )
                        })?;
                        ext.offset = u64::try_from(shifted).map_err(|_| {
                            WritebackError::MalformedContainer("negative HEIC offset".to_owned())
                        })?;
                    }
                }
            }
        }
        let mdat_box_start = (original.len() as i64)
            .checked_add(delta)
            .and_then(|v| u64::try_from(v).ok())
            .ok_or_else(|| WritebackError::TooLarge("HEIC size overflow".to_owned()))?;
        mdat_box_start + 8
    } else if meta_is_last {
        let mdat_box_start = (meta_box.start + new_meta_len) as u64;
        mdat_box_start + 8
    } else {
        let mdat_box_start = (original.len() + new_meta_len) as u64;
        mdat_box_start + 8
    };

    for &(id, rel, len) in [xmp_write_spec, exif_write_spec].iter().flatten() {
        if let Some(item) = items.iter_mut().find(|it| it.item_id == id) {
            item.extents = vec![IlocExtent {
                index: 0,
                offset: new_mdat_payload_start + rel as u64,
                length: len as u64,
            }];
        }
    }

    let final_iloc = encode_iloc_box(&items, iloc_index_size, offset_size, length_size)?;
    let mut new_meta_payload = Vec::with_capacity(new_meta_len.saturating_sub(8));
    new_meta_payload.extend_from_slice(meta_full_hdr);
    for child in &child_boxes {
        match &child.kind {
            b"iinf" => new_meta_payload.extend_from_slice(&new_iinf),
            b"iref" => new_meta_payload.extend_from_slice(&new_iref),
            b"iloc" => new_meta_payload.extend_from_slice(&final_iloc),
            _ => new_meta_payload.extend_from_slice(&original[child.start..child.end]),
        }
    }
    if !had_iref {
        new_meta_payload.extend_from_slice(&new_iref);
    }
    let new_meta = wrap_iso_box(*b"meta", &new_meta_payload)?;
    let new_mdat = wrap_iso_box(*b"mdat", &new_mdat_payload)?;

    let mut out = Vec::with_capacity(original.len() + new_meta.len() + new_mdat.len());
    if meta_in_place {
        out.extend_from_slice(&original[..meta_box.start]);
        out.extend_from_slice(&new_meta);
        let tail_out_start = out.len();
        out.extend_from_slice(&original[meta_box.end..]);
        if let Some(last) = top_boxes.last() {
            if last.size_was_zero && last.start >= meta_box.end {
                let last_len = u32::try_from(last.end - last.start).map_err(|_| {
                    WritebackError::TooLarge("HEIC trailing box exceeds 4 GiB".to_owned())
                })?;
                let patch_pos = tail_out_start + (last.start - meta_box.end);
                out[patch_pos..patch_pos + 4].copy_from_slice(&last_len.to_be_bytes());
            }
        }
        out.extend_from_slice(&new_mdat);
    } else if meta_is_last {
        out.extend_from_slice(&original[..meta_box.start]);
        out.extend_from_slice(&new_meta);
        out.extend_from_slice(&new_mdat);
    } else {
        out.extend_from_slice(original);
        if let Some(last) = top_boxes.last() {
            if last.size_was_zero {
                let last_len = u32::try_from(last.end - last.start).map_err(|_| {
                    WritebackError::TooLarge("HEIC trailing box exceeds 4 GiB".to_owned())
                })?;
                out[last.start..last.start + 4].copy_from_slice(&last_len.to_be_bytes());
            }
        }
        // Neutralize old meta box with a `free` box of identical size so zero offsets shift.
        let free_len = u32::try_from(old_meta_len)
            .map_err(|_| WritebackError::TooLarge("HEIC meta box exceeds 4 GiB".to_owned()))?;
        out[meta_box.start..meta_box.start + 4].copy_from_slice(&free_len.to_be_bytes());
        out[meta_box.start + 4..meta_box.start + 8].copy_from_slice(b"free");
        for byte in &mut out[meta_box.start + 8..meta_box.end] {
            *byte = 0;
        }
        out.extend_from_slice(&new_meta);
        out.extend_from_slice(&new_mdat);
    }
    Ok(out)
}
