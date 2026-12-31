//! Pure-Rust lossless opt-in metadata writeback into original files (ADR 0014, ADR 0017).
//!
//! Supports JPEG (APP1 EXIF `Copyright` + APP1 XMP + APP13 Photoshop IPTC), PNG (`eXIf` + `iTXt`
//! XMP chunk) and WebP (RIFF `EXIF` + `XMP ` chunk). Compressed pixel data and ICC profiles remain
//! byte-identical; existing EXIF SubIFDs and MakerNotes remain at their original TIFF offsets.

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
