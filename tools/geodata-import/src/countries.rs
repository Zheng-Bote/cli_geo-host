//! `countries.tsv` from Unicode CLDR: code, English name, continent and world region.

use std::collections::BTreeMap;
use std::path::Path;

/// Regular CLDR regions that are no assigned ISO 3166-1 codes. `XK` stays, GeoNames uses it.
const NOT_ISO: [&str; 7] = ["AC", "CP", "CQ", "DG", "EA", "IC", "TA"];
/// UN M49 codes of the continents.
const CONTINENTS: [&str; 5] = ["002", "009", "019", "142", "150"];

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

/// Builds the table from the three CLDR files; an incomplete entry is an error.
pub fn build(supplemental: &str, en: &str, region_xml: &str) -> Result<String, String> {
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
    let name = |code: &str| {
        names
            .get(code)
            .ok_or_else(|| format!("no English name for {code}"))
    };
    let mut out = String::from("# code\tname\tcontinent\tregion (Unicode CLDR 49.1, en)\n");
    for code in codes(region_xml)? {
        let region = parents
            .get(code.as_str())
            .ok_or_else(|| format!("no region for {code}"))?;
        let continent = parents
            .get(region)
            .filter(|c| CONTINENTS.contains(c))
            .ok_or_else(|| format!("no continent for {code}"))?;
        out.push_str(&format!(
            "{code}\t{}\t{}\t{}\n",
            name(&code)?,
            name(continent)?,
            name(region)?
        ));
    }
    Ok(out)
}

/// Reads the CLDR files from `dir` and writes the table; returns the number of countries.
pub fn write(dir: &Path, output: &Path) -> Result<usize, String> {
    let read = |name: &str| {
        std::fs::read_to_string(dir.join(name)).map_err(|e| format!("cannot read {name}: {e}"))
    };
    let table = build(
        &read("supplementalData.xml")?,
        &read("en.xml")?,
        &read("region.xml")?,
    )?;
    std::fs::write(output, &table).map_err(|e| format!("cannot write table: {e}"))?;
    Ok(table.lines().count() - 1)
}
