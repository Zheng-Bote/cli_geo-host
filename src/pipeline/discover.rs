use super::names;
use crate::stages::image_convert::detect_format;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use thiserror::Error;

const SNIFF_BYTES: usize = 4096;

/// Whether the input was one photo or a folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputMode {
    Single,
    Folder,
}

/// Result of finding photos for a run.
#[derive(Debug, Clone)]
pub struct Discovery {
    pub mode: InputMode,
    pub photos: Vec<PathBuf>,
    pub skipped: usize,
    /// Subfolders and entries that could not be read, with the reason.
    pub unreadable: Vec<(PathBuf, String)>,
}

/// Invalid input paths or unreadable input.
#[derive(Debug, Error)]
pub enum DiscoverError {
    #[error("cannot read input {path}: {source}")]
    Unreadable {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("input is neither a file nor a folder: {}", path.display())]
    NotFileOrFolder { path: PathBuf },
    #[error("a folder named web cannot be used as input")]
    InputIsWeb,
    #[error("a photo inside a folder named web cannot be used as input")]
    PhotoInWeb,
    #[error("unsupported file format as single input")]
    UnsupportedSingle,
    #[error("cannot read folder {path}: {source}")]
    ReadFolder {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

/// Finds photos for a single file or folder input. Unsupported folder files are counted as skipped.
pub fn discover(input: &Path, recursive: bool) -> Result<Discovery, DiscoverError> {
    let metadata = fs::metadata(input).map_err(|source| DiscoverError::Unreadable {
        path: input.to_path_buf(),
        source,
    })?;
    if metadata.is_dir() {
        if is_web(&canonical(input)?) {
            return Err(DiscoverError::InputIsWeb);
        }
        let mut photos = Vec::new();
        let mut skipped = 0usize;
        // Only the input folder itself must be readable; a broken subfolder does not end the run.
        fs::read_dir(input).map_err(|source| DiscoverError::ReadFolder {
            path: input.to_path_buf(),
            source,
        })?;
        let mut unreadable = Vec::new();
        collect_dir(input, recursive, &mut photos, &mut skipped, &mut unreadable);
        photos.sort();
        Ok(Discovery {
            mode: InputMode::Folder,
            photos,
            skipped,
            unreadable,
        })
    } else if metadata.is_file() {
        // Not the target of a linked photo, but the folder the output would go to.
        if is_web(&canonical(names::folder_of(input))?) {
            return Err(DiscoverError::PhotoInWeb);
        }
        let prefix = read_prefix(input).map_err(|source| DiscoverError::Unreadable {
            path: input.to_path_buf(),
            source,
        })?;
        match detect_format(&prefix) {
            Ok(_) => Ok(Discovery {
                mode: InputMode::Single,
                photos: vec![input.to_path_buf()],
                skipped: 0,
                unreadable: Vec::new(),
            }),
            Err(_) => Err(DiscoverError::UnsupportedSingle),
        }
    } else {
        Err(DiscoverError::NotFileOrFolder {
            path: input.to_path_buf(),
        })
    }
}

fn is_web(folder: &Path) -> bool {
    folder.file_name() == Some(OsStr::new("web"))
}

fn canonical(path: &Path) -> Result<PathBuf, DiscoverError> {
    fs::canonicalize(path).map_err(|source| DiscoverError::Unreadable {
        path: path.to_path_buf(),
        source,
    })
}

fn collect_dir(
    dir: &Path,
    recursive: bool,
    photos: &mut Vec<PathBuf>,
    skipped: &mut usize,
    unreadable: &mut Vec<(PathBuf, String)>,
) {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) => {
            unreadable.push((dir.to_path_buf(), error.to_string()));
            return;
        }
    };
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                unreadable.push((dir.to_path_buf(), error.to_string()));
                continue;
            }
        };
        let path = entry.path();
        let hidden = entry.file_name().as_encoded_bytes().starts_with(b".");
        // Follows links: linked photos count like photos, linked folders are not entered.
        let metadata = match fs::metadata(&path) {
            Ok(metadata) => metadata,
            Err(_) if hidden => {
                *skipped += 1;
                continue;
            }
            Err(error) => {
                unreadable.push((path, error.to_string()));
                continue;
            }
        };
        if metadata.is_dir() {
            let linked = entry.file_type().is_ok_and(|kind| kind.is_symlink());
            if recursive && !hidden && !linked && !is_web(&path) {
                collect_dir(&path, recursive, photos, skipped, unreadable);
            }
        } else if hidden || !metadata.is_file() {
            *skipped += 1;
        } else {
            match read_prefix(&path) {
                Ok(prefix) if detect_format(&prefix).is_err() => *skipped += 1,
                // An unreadable file fails later, with its own message.
                _ => photos.push(path),
            }
        }
    }
}

fn read_prefix(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut file = File::open(path)?;
    let mut bytes = Vec::with_capacity(SNIFF_BYTES);
    let mut chunk = [0u8; 1024];
    while bytes.len() < SNIFF_BYTES {
        let read = file.read(&mut chunk)?;
        if read == 0 {
            break;
        }
        bytes.extend_from_slice(&chunk[..read]);
    }
    bytes.truncate(SNIFF_BYTES);
    Ok(bytes)
}
