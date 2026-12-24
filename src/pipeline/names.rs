use crate::model::{Settings, ThumbnailFormat};
use std::path::{Path, PathBuf};
use thiserror::Error;

/// Maximum length of one file name component in bytes.
pub const MAX_NAME_BYTES: usize = 255;

/// Reason a photo cannot be named in `web`.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum NameError {
    #[error("file name is not valid UTF-8")]
    NotUtf8,
    #[error("output file name exceeds {MAX_NAME_BYTES} bytes")]
    TooLong,
    #[error("invalid original file name")]
    Invalid,
}

/// Folder a photo lies in; `.` for a bare file name.
pub fn folder_of(photo_path: &Path) -> &Path {
    match photo_path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    }
}

/// Folder receiving outputs of a photo.
pub fn output_dir(photo_path: &Path) -> PathBuf {
    folder_of(photo_path).join("web")
}

fn check_original(original: &str) -> Result<(), NameError> {
    if original.is_empty() || original.contains('/') || original.contains('\\') {
        return Err(NameError::Invalid);
    }
    Ok(())
}

fn check_length(name: &str) -> Result<(), NameError> {
    if name.len() > MAX_NAME_BYTES {
        Err(NameError::TooLong)
    } else {
        Ok(())
    }
}

/// Name of the JSON output: `<original>.json`.
pub fn json_file_name(original: &str) -> Result<String, NameError> {
    check_original(original)?;
    let name = format!("{original}.json");
    check_length(&name)?;
    Ok(name)
}

/// Name of a thumbnail: `<original>.<size>.<avif|jpg>`.
pub fn thumbnail_file_name(
    original: &str,
    size: u32,
    format: ThumbnailFormat,
) -> Result<String, NameError> {
    check_original(original)?;
    let name = format!("{original}.{size}.{}", format.extension());
    check_length(&name)?;
    Ok(name)
}

/// `true` when `file_name` follows the output pattern of `original`.
pub fn is_output_of(file_name: &str, original: &str) -> bool {
    if file_name == format!("{original}.json") {
        return true;
    }
    let Some(rest) = file_name
        .strip_prefix(original)
        .and_then(|value| value.strip_prefix('.'))
    else {
        return false;
    };
    let Some((size, extension)) = rest.rsplit_once('.') else {
        return false;
    };
    !size.is_empty()
        && size.bytes().all(|byte| byte.is_ascii_digit())
        && (extension == "avif" || extension == "jpg")
}

/// Validates every file name this run could create for `original`.
pub fn validate_photo_names(original: &str, settings: &Settings) -> Result<(), NameError> {
    json_file_name(original)?;
    for size in &settings.sizes {
        thumbnail_file_name(original, *size, settings.thumbnail_format)?;
    }
    Ok(())
}
