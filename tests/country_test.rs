mod common;

use anyhow::{anyhow, Result};
use common::*;
use flagged_thumbs::stages::countryflag::{flag_emoji, lookup_country, COUNTRIES_TSV};
use std::collections::BTreeSet;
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
        assert_eq!(fields.len(), 4, "bad row: {line}");
        let code = fields[0];
        assert!(codes.insert(code.to_owned()), "duplicate code {code}");
        let info = lookup_country(code).ok_or_else(|| anyhow!("missing code {code}"))?;
        assert_eq!(info.code, code);
        assert_eq!(info.name, fields[1]);
        assert_eq!(info.continent, fields[2]);
        assert_eq!(info.region, fields[3]);
        assert!(!info.name.is_empty());
        assert!(!info.continent.is_empty());
        assert!(!info.region.is_empty());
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
    for field in ["code", "name", "flag_emoji", "continent", "region"] {
        assert!(
            value["country"].get(field).is_none(),
            "placeholder {field} present: {value}"
        );
    }
    Ok(())
}
