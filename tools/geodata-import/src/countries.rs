//! `countries.tsv` from Unicode CLDR 49.1 + GeoNames `countryInfo.txt` (ADR 0002, ADR 0018):
//! code, English name, continent, world region, ISO alpha-3 (`cca3`), capital, currency code,
//! and languages.

use std::collections::BTreeMap;
use std::path::Path;

/// Regular CLDR regions that are no assigned ISO 3166-1 codes. `XK` stays, GeoNames uses it.
const NOT_ISO: [&str; 7] = ["AC", "CP", "CQ", "DG", "EA", "IC", "TA"];
/// UN M49 codes of the continents.
const CONTINENTS: [&str; 5] = ["002", "009", "019", "142", "150"];

struct GeoCountry {
    cca3: String,
    capital: String,
    currency_code: String,
    languages: String,
}

/// Value of the attribute `name` in an XML start tag.
fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let start = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    let rest = &tag[start..];
    rest.get(..rest.find('"')?)
}

/// Expands the CLDR range syntax: `AL~M` is `AL AM`.
fn expand(token: &str) -> Vec<String> {
    let Some((first, last)) = token.split_once('~') else {
        return vec![token.to_string()];
    };
    let (Some(from), Some(to)) = (first.chars().last(), last.chars().last()) else {
        return Vec::new();
    };
    let prefix = &first[..first.len() - from.len_utf8()];
    (from..=to).map(|c| format!("{prefix}{c}")).collect()
}

/// Assigned codes from `common/validity/region.xml`.
fn codes(region_xml: &str) -> Result<Vec<String>, String> {
    let start = region_xml
        .find("idStatus='regular'>")
        .ok_or("region.xml: no regular regions")?;
    let body = &region_xml[start..];
    let end = body.find("</id>").ok_or("region.xml: unterminated list")?;
    Ok(body[..end]
        .lines()
        .skip(1)
        .flat_map(str::split_whitespace)
        .flat_map(expand)
        .filter(|c| !NOT_ISO.contains(&c.as_str()))
        .collect())
}

fn parse_country_info(text: &str) -> Result<BTreeMap<String, GeoCountry>, String> {
    let mut map = BTreeMap::new();
    for (idx, line) in text.lines().enumerate() {
        let line_no = idx + 1;
        let line = line.trim_end_matches('\r');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 16 {
            return Err(format!(
                "countryInfo.txt:{line_no}: expected at least 16 columns, found {}",
                cols.len()
            ));
        }
        let code = cols[0].trim();
        if code.len() != 2 || !code.bytes().all(|b| b.is_ascii_uppercase()) {
            return Err(format!(
                "countryInfo.txt:{line_no}: invalid ISO alpha-2 code '{code}'"
            ));
        }
        let cca3 = cols[1].trim();
        if cca3.len() != 3 || !cca3.bytes().all(|b| b.is_ascii_uppercase()) {
            return Err(format!(
                "countryInfo.txt:{line_no}: invalid ISO alpha-3 code '{cca3}' for {code}"
            ));
        }
        let capital = cols[5].trim();
        let currency_code = cols[10].trim();
        if !currency_code.is_empty()
            && (currency_code.len() != 3 || !currency_code.bytes().all(|b| b.is_ascii_uppercase()))
        {
            return Err(format!(
                "countryInfo.txt:{line_no}: invalid currency code '{currency_code}' for {code}"
            ));
        }
        let mut languages = Vec::new();
        for item in cols[15].split(',') {
            let trimmed = item.trim();
            if !trimmed.is_empty() && !languages.iter().any(|existing| existing == trimmed) {
                languages.push(trimmed.to_owned());
            }
        }
        map.insert(
            code.to_owned(),
            GeoCountry {
                cca3: cca3.to_owned(),
                capital: capital.to_owned(),
                currency_code: currency_code.to_owned(),
                languages: languages.join(","),
            },
        );
    }
    Ok(map)
}

/// Builds the table from the three CLDR files and GeoNames `countryInfo.txt`; an incomplete entry
/// is an error.
pub fn build(
    supplemental: &str,
    en: &str,
    region_xml: &str,
    country_info: &str,
) -> Result<String, String> {
    let mut names = BTreeMap::new();
    for line in en.lines().filter(|l| l.contains("<territory type=")) {
        if attr(line, "alt").is_some() {
            continue;
        }
        let text = line.split_once('>').and_then(|(_, r)| r.split_once("</"));
        if let (Some(code), Some((name, _))) = (attr(line, "type"), text) {
            names.insert(code, name.replace("&amp;", "&"));
        }
    }
    let mut parents = BTreeMap::new();
    for line in supplemental.lines().filter(|l| l.contains("<group type=")) {
        // Groupings such as the European Union and deprecated entries are no geography.
        if attr(line, "status").is_some() || attr(line, "grouping").is_some() {
            continue;
        }
        if let (Some(group), Some(members)) = (attr(line, "type"), attr(line, "contains")) {
            for member in members.split_whitespace() {
                parents.insert(member, group);
            }
        }
    }
    let geo_countries = parse_country_info(country_info)?;
    let name = |code: &str| {
        names
            .get(code)
            .ok_or_else(|| format!("no English name for {code}"))
    };
    let mut out = String::from(
        "# code\tname\tcontinent\tregion\tcca3\tcapital\tcurrency_code\tlanguages (Unicode CLDR 49.1 en + GeoNames countryInfo.txt CC BY 4.0)\n",
    );
    for code in codes(region_xml)? {
        let region = parents
            .get(code.as_str())
            .ok_or_else(|| format!("no region for {code}"))?;
        let continent = parents
            .get(region)
            .filter(|c| CONTINENTS.contains(c))
            .ok_or_else(|| format!("no continent for {code}"))?;
        let geo = geo_countries
            .get(code.as_str())
            .ok_or_else(|| format!("no GeoNames countryInfo.txt entry for {code}"))?;
        out.push_str(&format!(
            "{code}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            name(&code)?,
            name(continent)?,
            name(region)?,
            geo.cca3,
            geo.capital,
            geo.currency_code,
            geo.languages,
        ));
    }
    Ok(out)
}

/// Reads the CLDR files and GeoNames `countryInfo.txt` from `dir` and writes the table atomically;
/// returns the number of countries.
pub fn write(dir: &Path, output: &Path) -> Result<usize, String> {
    let read = |name: &str| {
        std::fs::read_to_string(dir.join(name)).map_err(|e| format!("cannot read {name}: {e}"))
    };
    let table = build(
        &read("supplementalData.xml")?,
        &read("en.xml")?,
        &read("region.xml")?,
        &read("countryInfo.txt")?,
    )?;
    let tmp = output.with_extension("tsv.tmp");
    std::fs::write(&tmp, &table).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, output)
        .map_err(|e| format!("cannot rename to {}: {e}", output.display()))?;
    Ok(table.lines().count() - 1)
}
