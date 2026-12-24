//! Compares fingerprints of one run and writes the result back into the photo JSON files.

use crate::model::{
    DuplicateItem, DuplicateKind, DuplicatesRecord, Fingerprint, PhotoRecord, StageId, Status,
    Warning, SCHEMA_VERSION,
};
use crate::pipeline::output::{self, OutputError};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use thiserror::Error;

/// Maximum Hamming distance between two similar dHashes.
pub const MAX_DISTANCE: u32 = 4;
/// Maximum number of matches kept per photo.
pub const MAX_MATCHES: usize = 100;
/// Maximum size of a JSON file read for the backfill (8 MiB).
const MAX_JSON_BYTES: u64 = 8 * 1024 * 1024;

/// Fingerprint of one successful photo relative to the passed folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: String,
    pub fingerprint: Fingerprint,
}

/// Duplicate matches of one photo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Matches {
    pub path: String,
    pub items: Vec<DuplicateItem>,
    pub truncated: bool,
}

/// Compares all entries and returns one result per entry, sorted by path.
pub fn find(entries: &[Entry]) -> Vec<Matches> {
    let mut sorted: Vec<&Entry> = entries.iter().collect();
    sorted.sort_by(|left, right| left.path.cmp(&right.path));
    let mut results = Vec::with_capacity(sorted.len());
    for (index, entry) in sorted.iter().enumerate() {
        let mut items = Vec::new();
        let mut truncated = false;
        for (other_index, other) in sorted.iter().enumerate() {
            if index == other_index {
                continue;
            }
            let Some(kind) = classify(&entry.fingerprint, &other.fingerprint) else {
                continue;
            };
            if items.len() == MAX_MATCHES {
                truncated = true;
                break;
            }
            items.push(DuplicateItem {
                file: other.path.clone(),
                kind,
            });
        }
        results.push(Matches {
            path: entry.path.clone(),
            items,
            truncated,
        });
    }
    results
}

fn classify(left: &Fingerprint, right: &Fingerprint) -> Option<DuplicateKind> {
    if left.sha256 == right.sha256 {
        return Some(DuplicateKind::Identical);
    }
    let (Some(left_hash), Some(right_hash)) = (left.dhash, right.dhash) else {
        return None;
    };
    if (left_hash ^ right_hash).count_ones() > MAX_DISTANCE {
        return None;
    }
    similar_aspect(left, right).then_some(DuplicateKind::Similar)
}

fn similar_aspect(left: &Fingerprint, right: &Fingerprint) -> bool {
    // a / b compared with c / d as a * d compared with c * b
    let first = u64::from(left.width) * u64::from(right.height);
    let second = u64::from(right.width) * u64::from(left.height);
    first.abs_diff(second) <= first.max(second) / 50
}

/// Path of `photo` relative to `root`, using `/` as separator on every platform.
pub(crate) fn relative_path(root: &Path, photo: &Path) -> Option<String> {
    let relative = photo.strip_prefix(root).ok()?;
    let mut parts = Vec::new();
    for component in relative.components() {
        match component {
            Component::Normal(part) => parts.push(part.to_str()?.to_owned()),
            Component::CurDir => {}
            _ => return None,
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

#[derive(Debug, Error)]
enum DuplicatesError {
    #[error("cannot read {path}: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("not a regular file: {}", .0.display())]
    NotRegular(PathBuf),
    #[error("file is larger than {limit} bytes: {}", path.display())]
    TooLarge { path: PathBuf, limit: u64 },
    #[error("file does not describe this photo: {}", .0.display())]
    OtherPhoto(PathBuf),
    #[error("cannot parse JSON: {0}")]
    Parse(String),
    #[error("cannot serialize JSON: {0}")]
    Serialize(String),
    #[error(transparent)]
    Output(#[from] OutputError),
}

/// Reads the JSON of one photo, replaces `duplicates`, updates the warning and writes atomically.
pub(crate) fn apply_matches(
    web: &Path,
    photo_name: &str,
    json_name: &str,
    matches: &Matches,
) -> Result<(), String> {
    write_matches(web, photo_name, json_name, matches).map_err(|error| error.to_string())
}

fn write_matches(
    web: &Path,
    photo_name: &str,
    json_name: &str,
    matches: &Matches,
) -> Result<(), DuplicatesError> {
    // The folder may have been replaced since the photo was written.
    output::check_web_dir(web)?;
    let path = web.join(json_name);
    let metadata = fs::symlink_metadata(&path).map_err(|source| DuplicatesError::Read {
        path: path.clone(),
        source,
    })?;
    if !metadata.is_file() {
        return Err(DuplicatesError::NotRegular(path));
    }
    if metadata.len() > MAX_JSON_BYTES {
        return Err(DuplicatesError::TooLarge {
            path,
            limit: MAX_JSON_BYTES,
        });
    }
    let file = File::open(&path).map_err(|source| DuplicatesError::Read {
        path: path.clone(),
        source,
    })?;
    let mut bytes = Vec::new();
    file.take(MAX_JSON_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|source| DuplicatesError::Read {
            path: path.clone(),
            source,
        })?;
    if bytes.len() as u64 > MAX_JSON_BYTES {
        return Err(DuplicatesError::TooLarge {
            path,
            limit: MAX_JSON_BYTES,
        });
    }
    let mut record: PhotoRecord = serde_json::from_slice(&bytes)
        .map_err(|error| DuplicatesError::Parse(error.to_string()))?;
    if record.schema_version != SCHEMA_VERSION || record.file.name != photo_name {
        return Err(DuplicatesError::OtherPhoto(path));
    }
    record.duplicates = DuplicatesRecord {
        status: if matches.items.is_empty() {
            Status::None
        } else {
            Status::Found
        },
        items: matches.items.clone(),
    };
    record.warnings.retain(|warning| {
        !(warning.stage == StageId::Duplicate && warning.code == "duplicates_not_compared")
    });
    if matches.truncated {
        record.warnings.push(Warning::new(
            StageId::Duplicate,
            "too_many_duplicates",
            "only the first 100 matches are listed",
        ));
    }
    let mut json = serde_json::to_vec_pretty(&record)
        .map_err(|error| DuplicatesError::Serialize(error.to_string()))?;
    json.push(b'\n');
    output::write_atomic(web, json_name, &json, false)?;
    Ok(())
}
