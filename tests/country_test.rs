mod common;

use anyhow::{anyhow, Result};
use common::*;
use flagged_thumbs::model::{Document, Settings, StageId, SCHEMA_VERSION};
use flagged_thumbs::pipeline::STAGE_ORDER;
use flagged_thumbs::stages::countryflag::{
    flag_emoji, lookup_country, CountryFlag, COUNTRIES_TSV, COUNTRIES_TSV_SHA256,
};
use flagged_thumbs::stages::ports::{
    PlaceError, PlaceService, QueryCoord, ServicePlace, Stage, StageContext,
};
use flagged_thumbs::stages::reversegeo::ReverseGeo;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs;
use tempfile::tempdir;

// core-pipeline AC-23: all 250 codes are complete, including DE, US and XK, with no placeholders
#[test]
fn all_codes_complete() -> Result<()> {
    let mut codes = BTreeSet::new();
    for line in COUNTRIES_TSV.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.trim_end_matches('\r');
        let fields: Vec<&str> = line.split('\t').collect();
        assert_eq!(fields.len(), 8, "bad row: {line}");
        let code = fields[0];
        assert!(codes.insert(code.to_owned()), "duplicate code {code}");
        let info = lookup_country(code).ok_or_else(|| anyhow!("missing code {code}"))?;
        assert_eq!(info.code, code);
        assert_eq!(info.name, fields[1]);
        assert_eq!(info.continent, fields[2]);
        assert_eq!(info.region, fields[3]);
        assert_eq!(info.cca3, fields[4]);
        assert_eq!(info.capital.unwrap_or(""), fields[5]);
        assert_eq!(info.currency_code.unwrap_or(""), fields[6]);
        assert_eq!(info.languages, fields[7]);
        assert!(!info.name.is_empty());
        assert!(!info.continent.is_empty());
        assert!(!info.region.is_empty());
        assert_eq!(info.cca3.len(), 3);
        assert!(info.cca3.bytes().all(|b| b.is_ascii_uppercase()));
        assert_ne!(info.name, "Global / Unknown");
        let flag = flag_emoji(code).ok_or_else(|| anyhow!("missing flag for {code}"))?;
        assert_eq!(flag.chars().count(), 2);
    }
    assert_eq!(codes.len(), 250);
    for code in ["DE", "US", "XK"] {
        assert!(codes.contains(code), "missing sample code {code}");
    }
    let de = lookup_country("DE").ok_or_else(|| anyhow!("missing DE"))?;
    assert_eq!(
        (de.name, de.continent, de.region),
        ("Germany", "Europe", "Western Europe")
    );
    assert_eq!(flag_emoji("DE").as_deref(), Some("🇩🇪"));
    let us = lookup_country("US").ok_or_else(|| anyhow!("missing US"))?;
    assert_eq!(
        (us.name, us.continent, us.region),
        ("United States", "Americas", "Northern America")
    );
    assert_eq!(flag_emoji("US").as_deref(), Some("🇺🇸"));
    let xk = lookup_country("XK").ok_or_else(|| anyhow!("missing XK"))?;
    assert_eq!(
        (xk.name, xk.continent, xk.region),
        ("Kosovo", "Europe", "Southern Europe")
    );
    assert_eq!(flag_emoji("XK").as_deref(), Some("🇽🇰"));
    assert!(lookup_country("ZZ").is_none());
    assert!(lookup_country("de").is_none());
    assert!(flag_emoji("ZZ").is_none());
    assert!(flag_emoji("").is_none());

    let dir = tempdir()?;
    let root = dir.path();
    copy_fixture("formats/apollo11.png", &root.join("plain.png"))?;
    let out = run_cli(&[
        "--offline".to_owned(),
        "--no-redact".to_owned(),
        "--sizes".to_owned(),
        "16".to_owned(),
        "--format".to_owned(),
        "jpeg".to_owned(),
        path_arg(root)?,
    ])?;
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr_text(&out));
    let value = read_json(&root.join("web/plain.png.json"))?;
    assert_eq!(value["country"]["status"], "none");
    for field in [
        "code",
        "name",
        "flag_emoji",
        "continent",
        "region",
        "cca3",
        "capital",
        "currency_code",
        "languages",
    ] {
        assert!(
            value["country"].get(field).is_none(),
            "placeholder {field} present: {value}"
        );
    }
    Ok(())
}

// country-details-offline AC-1: countries.tsv matches pinned SHA-256 and carries valid cca3, capital, currency_code and languages for all 250 codes
#[test]
fn countries_tsv_sha256_and_extended_fields_complete() -> Result<()> {
    let actual_hex: String = Sha256::digest(COUNTRIES_TSV.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(actual_hex, COUNTRIES_TSV_SHA256);

    let de = lookup_country("DE").ok_or_else(|| anyhow!("missing DE"))?;
    assert_eq!(de.cca3, "DEU");
    assert_eq!(de.capital, Some("Berlin"));
    assert_eq!(de.currency_code, Some("EUR"));
    assert_eq!(de.language_list(), vec!["de"]);

    let ch = lookup_country("CH").ok_or_else(|| anyhow!("missing CH"))?;
    assert_eq!(ch.cca3, "CHE");
    assert_eq!(ch.capital, Some("Bern"));
    assert_eq!(ch.currency_code, Some("CHF"));
    assert_eq!(ch.language_list(), vec!["de-CH", "fr-CH", "it-CH", "rm"]);

    let xk = lookup_country("XK").ok_or_else(|| anyhow!("missing XK"))?;
    assert_eq!(xk.cca3, "XKX");
    assert_eq!(xk.capital, Some("Pristina"));
    assert_eq!(xk.currency_code, Some("EUR"));
    assert_eq!(xk.language_list(), vec!["sq", "sr"]);

    // Antarctica has no capital, currency or languages — nothing is invented.
    let aq = lookup_country("AQ").ok_or_else(|| anyhow!("missing AQ"))?;
    assert_eq!(aq.cca3, "ATA");
    assert_eq!(aq.capital, None);
    assert_eq!(aq.currency_code, None);
    assert!(aq.language_list().is_empty());
    Ok(())
}

struct FixedCountryPlace(&'static str);

impl PlaceService for FixedCountryPlace {
    fn reverse(&self, _at: QueryCoord) -> Result<Option<ServicePlace>, PlaceError> {
        Ok(Some(ServicePlace {
            country_code: Some(self.0.to_owned()),
            country: Some("Test".to_owned()),
            ..ServicePlace::default()
        }))
    }
}

// country-details-offline AC-2: JSON CountryRecord includes cca3, capital, currency_code, languages and omits absent fields for territories like AQ
#[test]
fn country_record_includes_details_and_omits_absent_fields() -> Result<()> {
    // End-to-end Munich JPEG -> DE fields in JSON.
    let dir = tempdir()?;
    let root = dir.path();
    let base = fs::read(fixture_path("photos/apollo11.jpg"))?;
    let jpeg = jpeg_with_metadata(
        &base,
        &TestMetadata {
            gps: Some((48.137_43, 11.575_49)),
            ..TestMetadata::default()
        },
    )?;
    fs::write(root.join("munich.jpg"), jpeg)?;
    let out = run_cli(&[
        "--offline".to_owned(),
        "--no-redact".to_owned(),
        "--sizes".to_owned(),
        "16".to_owned(),
        "--format".to_owned(),
        "jpeg".to_owned(),
        path_arg(root)?,
    ])?;
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr_text(&out));
    let json = read_json(&root.join("web/munich.jpg.json"))?;
    assert_eq!(json["country"]["code"], "DE");
    assert_eq!(json["country"]["cca3"], "DEU");
    assert_eq!(json["country"]["capital"], "Berlin");
    assert_eq!(json["country"]["currency_code"], "EUR");
    assert_eq!(json["country"]["languages"], serde_json::json!(["de"]));

    // Stage test for AQ (no capital, currency_code or languages -> omitted in JSON).
    let settings = Settings {
        no_redact: true,
        ..Settings::default()
    };
    let aq_jpeg = jpeg_with_metadata(
        &base,
        &TestMetadata {
            gps: Some((-82.0, 0.0)),
            ..TestMetadata::default()
        },
    )?;
    let mut doc = Document::new("aq.jpg".to_owned(), aq_jpeg, None, settings.clone());
    let service = FixedCountryPlace("AQ");
    let ctx = StageContext {
        settings: &settings,
        places: Some(&service),
        timezone: None,
        text: &NO_TEXT,
        faces: &NO_FACES,
        tagger: &NO_TAGS,
        weather: None,
    };
    flagged_thumbs::stages::metadata::Metadata.run(&mut doc, &ctx)?;
    flagged_thumbs::stages::image_convert::ImageConvert.run(&mut doc, &ctx)?;
    ReverseGeo.run(&mut doc, &ctx)?;
    CountryFlag.run(&mut doc, &ctx)?;
    let record = doc.photo_record(jiff::Timestamp::now())?;
    let aq_json = serde_json::to_value(&record)?;
    assert_eq!(aq_json["country"]["code"], "AQ");
    assert_eq!(aq_json["country"]["cca3"], "ATA");
    assert!(aq_json["country"].get("capital").is_none());
    assert!(aq_json["country"].get("currency_code").is_none());
    assert!(aq_json["country"].get("languages").is_none());
    Ok(())
}

// country-details-offline AC-4: schema_version remains 1, STAGE_ORDER unchanged, and NOTICE documents GeoNames countryInfo.txt for countries.tsv
#[test]
fn country_details_keep_schema_v1_stage_order_and_notice() -> Result<()> {
    assert_eq!(SCHEMA_VERSION, 1);
    assert_eq!(
        STAGE_ORDER,
        [
            StageId::Metadata,
            StageId::ImageConvert,
            StageId::ReverseGeo,
            StageId::CountryFlag,
            StageId::AiTagging,
            StageId::Duplicate,
            StageId::Timeline,
            StageId::WeatherEnrich,
            StageId::OcrText,
            StageId::FaceDetection,
            StageId::PrivacyRedact,
            StageId::Thumbnail,
        ]
    );
    let notice = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/NOTICE"))?;
    assert!(notice.contains("countries.tsv"));
    assert!(notice.contains("countryInfo"));
    Ok(())
}
