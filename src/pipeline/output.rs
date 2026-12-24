use super::names;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use tempfile::Builder;
use thiserror::Error;

const TEMP_PREFIX: &str = ".flagged_thumbs-";
/// Marks temporary thumbnails of a run with `--no-redact`; starts with [`TEMP_PREFIX`].
const UNREDACTED_TEMP_PREFIX: &str = ".flagged_thumbs-unredacted-";
const TEMP_SUFFIX: &str = ".tmp";
const STALE_TEMP_AGE: Duration = Duration::from_secs(60 * 60);

/// State of the `web` folder before writing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebState {
    Missing,
    Directory,
}

/// Output folder or file writes failed.
#[derive(Debug, Error)]
pub enum OutputError {
    #[error("web path is a symbolic link: {}", .0.display())]
    WebIsSymlink(PathBuf),
    #[error("web path is not a directory: {}", .0.display())]
    WebNotDirectory(PathBuf),
    #[error("cannot access {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("cannot write temporary file in {}: {source}", path.display())]
    TempFile {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("cannot finalize {path}: {source}")]
    Persist {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("invalid output file name: {0}")]
    InvalidName(String),
}

/// Checks whether `web` is missing or a real directory, rejecting symlinks.
pub fn check_web_dir(web: &Path) -> Result<WebState, OutputError> {
    match fs::symlink_metadata(web) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            Err(OutputError::WebIsSymlink(web.to_path_buf()))
        }
        Ok(metadata) if !metadata.is_dir() => Err(OutputError::WebNotDirectory(web.to_path_buf())),
        Ok(_) => Ok(WebState::Directory),
        Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(WebState::Missing),
        Err(source) => Err(OutputError::Io {
            path: web.to_path_buf(),
            source,
        }),
    }
}

/// Ensures `web` exists as a real directory (creating it when missing).
pub fn ensure_web_dir(web: &Path) -> Result<(), OutputError> {
    match check_web_dir(web)? {
        WebState::Directory => Ok(()),
        WebState::Missing => match fs::create_dir(web) {
            Ok(()) => Ok(()),
            Err(source) if source.kind() == io::ErrorKind::AlreadyExists => {
                match check_web_dir(web)? {
                    WebState::Directory => Ok(()),
                    WebState::Missing => Err(OutputError::Io {
                        path: web.to_path_buf(),
                        source,
                    }),
                }
            }
            Err(source) => Err(OutputError::Io {
                path: web.to_path_buf(),
                source,
            }),
        },
    }
}

/// Removes temporary remnants older than one hour from `web`. If this run redacts, unredacted
/// remnants of an interrupted run go at any age.
pub fn cleanup_stale_temps(web: &Path, now: SystemTime, redact: bool) -> Result<(), OutputError> {
    let entries = fs::read_dir(web).map_err(|source| OutputError::Io {
        path: web.to_path_buf(),
        source,
    })?;
    for entry in entries {
        let entry = entry.map_err(|source| OutputError::Io {
            path: web.to_path_buf(),
            source,
        })?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !name.starts_with(TEMP_PREFIX) || !name.ends_with(TEMP_SUFFIX) {
            continue;
        }
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path).map_err(|source| OutputError::Io {
            path: path.clone(),
            source,
        })?;
        if !metadata.is_file() {
            continue;
        }
        let stale = metadata
            .modified()
            .ok()
            .and_then(|modified| now.duration_since(modified).ok())
            .is_some_and(|age| age >= STALE_TEMP_AGE);
        if stale || redact && name.starts_with(UNREDACTED_TEMP_PREFIX) {
            fs::remove_file(&path).map_err(|source| OutputError::Io {
                path: path.clone(),
                source,
            })?;
        }
    }
    Ok(())
}

/// Removes previous outputs of exactly this photo; foreign files are untouched. The JSON file goes
/// first: as long as it exists, the output is complete.
pub fn remove_old_outputs(web: &Path, original_name: &str) -> Result<(), OutputError> {
    remove_file_if_present(&web.join(format!("{original_name}.json")))?;
    let folder_error = |source| OutputError::Io {
        path: web.to_path_buf(),
        source,
    };
    for entry in fs::read_dir(web).map_err(folder_error)? {
        let entry = entry.map_err(folder_error)?;
        let name = entry.file_name();
        if name
            .to_str()
            .is_some_and(|name| names::is_output_of(name, original_name))
        {
            remove_file_if_present(&entry.path())?;
        }
    }
    Ok(())
}

/// Removes a file or link without following it; folders and missing files are left alone.
fn remove_file_if_present(path: &Path) -> Result<(), OutputError> {
    let error = |source| OutputError::Io {
        path: path.to_path_buf(),
        source,
    };
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => Ok(()),
        Ok(_) => fs::remove_file(path).map_err(error),
        Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(error(source)),
    }
}

/// Writes `bytes` through a temporary file in `web` and renames it atomically to `file_name`.
/// `unredacted` marks the temporary file as an image that was not redacted.
pub fn write_atomic(
    web: &Path,
    file_name: &str,
    bytes: &[u8],
    unredacted: bool,
) -> Result<(), OutputError> {
    let component = Path::new(file_name);
    if file_name.is_empty()
        || component.components().count() != 1
        || file_name.contains('/')
        || file_name.contains('\\')
    {
        return Err(OutputError::InvalidName(file_name.to_owned()));
    }
    let mut builder = Builder::new();
    let prefix = if unredacted {
        UNREDACTED_TEMP_PREFIX
    } else {
        TEMP_PREFIX
    };
    builder.prefix(prefix).suffix(TEMP_SUFFIX);
    // Temporary files are private by default, but a web server must be able to read the output.
    // The umask of the user still applies.
    #[cfg(unix)]
    builder.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o666));
    let mut temp = builder
        .tempfile_in(web)
        .map_err(|source| OutputError::TempFile {
            path: web.to_path_buf(),
            source,
        })?;
    temp.write_all(bytes)
        .map_err(|source| OutputError::TempFile {
            path: web.to_path_buf(),
            source,
        })?;
    temp.as_file()
        .sync_all()
        .map_err(|source| OutputError::TempFile {
            path: web.to_path_buf(),
            source,
        })?;
    let target = web.join(file_name);
    let file = temp
        .persist(&target)
        .map_err(|error| OutputError::Persist {
            path: target.clone(),
            source: error.error,
        })?;
    drop(file);
    Ok(())
}
