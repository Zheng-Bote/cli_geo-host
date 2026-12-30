//! Locates, checks and loads the tag model file (ADR 0008).

use crate::model::{ImageData, Settings};
use crate::stages::ports::{Tag, Tagger, VisionError};
use crate::stages::vision::clip::ClipTagger;
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

/// Model name written into the JSON record.
pub const MODEL_NAME: &str = crate::model::TAG_MODEL_NAME;
/// File name next to the executable when `--tag-model` is not given.
pub const MODEL_FILE_NAME: &str = "clip-vit-b32-vision-int8.onnx";
/// Required model file size in bytes (ADR 0008).
pub const MODEL_SIZE_BYTES: u64 = 88_648_877;
/// Required SHA-256 of the model file (ADR 0008).
pub const MODEL_SHA256: [u8; 32] = [
    0x0a, 0xb0, 0xc1, 0xb3, 0xac, 0xe7, 0x08, 0xe5, 0x39, 0x63, 0x3a, 0xf1, 0x74, 0x4d, 0x5a, 0x95,
    0x24, 0x7f, 0xe4, 0xe1, 0x4d, 0x3e, 0x08, 0xff, 0x19, 0x7e, 0xf8, 0x2a, 0x6c, 0xb9, 0xbd, 0x93,
];

struct UnavailableTagger {
    message: String,
}

impl Tagger for UnavailableTagger {
    fn tags(&self, _image: &ImageData) -> Result<Vec<Tag>, VisionError> {
        Err(VisionError::Unavailable(self.message.clone()))
    }
}

/// Creates a tagger that always reports the model as unavailable.
pub fn unavailable(message: impl Into<String>) -> Box<dyn Tagger> {
    Box::new(UnavailableTagger {
        message: message.into(),
    })
}

/// Loads the tag model once for a run.
///
/// Returns a usable tagger, or a tagger that always fails together with one English notice that
/// names the cause, the path and the download script.
pub fn load(settings: &Settings) -> (Box<dyn Tagger>, Option<String>) {
    let path = match resolved_path(settings) {
        Ok(path) => path,
        Err(cause) => {
            let fallback = settings
                .tag_model
                .clone()
                .or_else(|| settings.models.tag_model.clone())
                .unwrap_or_else(|| PathBuf::from(MODEL_FILE_NAME));
            return failed(cause, &fallback);
        }
    };
    match load_at(&path) {
        Ok(tagger) => (Box::new(tagger), None),
        Err(cause) => failed(cause, &path),
    }
}

fn failed(cause: String, path: &Path) -> (Box<dyn Tagger>, Option<String>) {
    let notice = format!(
        "tag model unavailable: {cause} ({}); run tools/fetch-tag-model.sh to download it",
        path.display()
    );
    (unavailable(cause), Some(notice))
}

/// Resolves the path to the CLIP tag model according to precedence:
/// `--tag-model` -> `[models].tag_model` -> `[models].dir/<file>` -> next to executable.
pub fn resolved_path(settings: &Settings) -> Result<PathBuf, String> {
    if let Some(path) = &settings.tag_model {
        return Ok(path.clone());
    }
    if let Some(path) = &settings.models.tag_model {
        return Ok(path.clone());
    }
    if let Some(dir) = &settings.models.dir {
        return Ok(dir.join(MODEL_FILE_NAME));
    }
    let executable = std::env::current_exe()
        .map_err(|error| format!("cannot locate executable: {error}"))?
        .canonicalize()
        .map_err(|error| format!("cannot resolve executable: {error}"))?;
    let folder = executable
        .parent()
        .ok_or_else(|| "executable has no folder".to_owned())?;
    Ok(folder.join(MODEL_FILE_NAME))
}

fn load_at(path: &Path) -> Result<ClipTagger, String> {
    let metadata =
        fs::metadata(path).map_err(|error| format!("cannot read model file: {error}"))?;
    if !metadata.is_file() {
        return Err("model path is not a regular file".to_owned());
    }
    let len = metadata.len();
    if len != MODEL_SIZE_BYTES {
        return Err(format!("file is {len} bytes, expected {MODEL_SIZE_BYTES}"));
    }
    let file = File::open(path).map_err(|error| format!("cannot open model file: {error}"))?;
    let mut bytes = Vec::new();
    file.take(MODEL_SIZE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("cannot read model file: {error}"))?;
    if bytes.len() as u64 != MODEL_SIZE_BYTES {
        return Err(format!(
            "file changed while reading: read {} bytes, expected {MODEL_SIZE_BYTES}",
            bytes.len()
        ));
    }
    let digest = Sha256::digest(&bytes);
    let mut actual = [0u8; 32];
    actual.copy_from_slice(&digest);
    if actual != MODEL_SHA256 {
        return Err(format!(
            "SHA-256 is {}, expected {}",
            hex(&actual),
            hex(&MODEL_SHA256)
        ));
    }
    ClipTagger::from_bytes(bytes).map_err(|error| error.to_string())
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}
