use super::ports::{Stage, StageContext, StageError};
use crate::model::{CountryRecord, Document, StageId, Status};

/// Embedded country table (CLDR 49.1 + GeoNames countryInfo.txt: code, name, continent,
/// region, cca3, capital, currency_code, languages).
pub const COUNTRIES_TSV: &str = include_str!("../../data/countries.tsv");

/// Expected SHA-256 of the embedded `data/countries.tsv` (ADR 0018).
pub const COUNTRIES_TSV_SHA256: &str =
    "bc9add394191d92803b93cdd82e07de83225187d9b5d0ea1d404fb8b9bdfe32a";

/// One row of the embedded country table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CountryInfo {
    pub code: &'static str,
    pub name: &'static str,
    pub continent: &'static str,
    pub region: &'static str,
    pub cca3: &'static str,
    pub capital: Option<&'static str>,
    pub currency_code: Option<&'static str>,
    pub languages: &'static str,
}

impl CountryInfo {
    /// Non-empty language tags parsed from the comma-separated `languages` column.
    pub fn language_list(&self) -> Vec<String> {
        self.languages
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect()
    }
}

/// Returns whether `code` is a two-letter uppercase country code.
pub fn is_valid_country_code(code: &str) -> bool {
    let bytes = code.as_bytes();
    bytes.len() == 2 && bytes.iter().all(u8::is_ascii_uppercase)
}

fn non_empty_opt(value: &'static str) -> Option<&'static str> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then_some(trimmed)
}

/// Looks up a country by its ISO 3166-1 alpha-2 code (or `XK`).
pub fn lookup_country(code: &str) -> Option<CountryInfo> {
    if !is_valid_country_code(code) {
        return None;
    }
    for line in COUNTRIES_TSV.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.trim_end_matches('\r');
        let mut fields = line.split('\t');
        let Some(row_code) = fields.next() else {
            continue;
        };
        let Some(name) = fields.next() else {
            continue;
        };
        let Some(continent) = fields.next() else {
            continue;
        };
        let Some(region) = fields.next() else {
            continue;
        };
        let Some(cca3) = fields.next() else {
            continue;
        };
        let Some(capital) = fields.next() else {
            continue;
        };
        let Some(currency_code) = fields.next() else {
            continue;
        };
        let Some(languages) = fields.next() else {
            continue;
        };
        if fields.next().is_some() || row_code != code {
            continue;
        }
        return Some(CountryInfo {
            code: row_code,
            name,
            continent,
            region,
            cca3,
            capital: non_empty_opt(capital),
            currency_code: non_empty_opt(currency_code),
            languages,
        });
    }
    None
}

/// Computes the flag emoji of a known country code; unassigned codes have none.
pub fn flag_emoji(code: &str) -> Option<String> {
    lookup_country(code)?;
    let mut flag = String::new();
    for byte in code.bytes() {
        let scalar = 0x1F1E6u32 + u32::from(byte - b'A');
        flag.push(char::from_u32(scalar)?);
    }
    Some(flag)
}

/// The `countryflag` stage: adds country name, flag, continent and region.
pub struct CountryFlag;

impl Stage for CountryFlag {
    fn id(&self) -> StageId {
        StageId::CountryFlag
    }

    fn run(&self, doc: &mut Document, _ctx: &StageContext) -> Result<(), StageError> {
        let place = doc.place();
        let status = place.status;
        let record = if status != Status::Found {
            CountryRecord::empty(status)
        } else if let Some(info) = place.country_code.as_deref().and_then(lookup_country) {
            CountryRecord {
                status: Status::Found,
                code: Some(info.code.to_owned()),
                name: Some(info.name.to_owned()),
                flag_emoji: flag_emoji(info.code),
                continent: Some(info.continent.to_owned()),
                region: Some(info.region.to_owned()),
                cca3: Some(info.cca3.to_owned()),
                capital: info.capital.map(str::to_owned),
                currency_code: info.currency_code.map(str::to_owned),
                languages: info.language_list(),
            }
        } else {
            CountryRecord::empty(Status::Undetermined)
        };
        let undetermined = record.status == Status::Undetermined;
        doc.set_country(record);
        if undetermined {
            doc.add_warning(
                StageId::CountryFlag,
                "place_unavailable",
                "country could not be determined",
            );
        }
        Ok(())
    }
}
