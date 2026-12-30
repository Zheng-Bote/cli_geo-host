//! Embedded vision models, optional external model loading, tiling and lazy loading.
//! This is the only module that uses `rten`.

pub mod clip;
mod paddle;
pub mod tiles;
mod yunet;

use crate::model::{ImageData, ModelsConfig};
use crate::stages::ports::{FaceFinder, Region, TextReader, TextRegion, VisionError};
use rten::{RunOptions, ThreadPool};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::sync::{Arc, OnceLock};

pub use clip::ClipTagger;
pub use paddle::{
    PaddleOcrEngine, DET_MODEL, DET_MODEL_FILE_NAME, DET_MODEL_SHA256, REC_CONFIG,
    REC_CONFIG_FILE_NAME, REC_CONFIG_SHA256, REC_MODEL, REC_MODEL_FILE_NAME, REC_MODEL_SHA256,
};
pub use yunet::{
    YuNetDetector, MODEL as FACE_MODEL, MODEL_FILE_NAME as FACE_MODEL_FILE_NAME,
    MODEL_SHA256 as FACE_MODEL_SHA256,
};

/// Options for one model run: a single thread, because the pipeline already works on several photos
/// at once (ADR 0006). Every pipeline thread has its own pool; a shared one would make the photos
/// wait for each other.
fn single_threaded() -> RunOptions {
    thread_local! {
        static POOL: Arc<ThreadPool> = Arc::new(ThreadPool::with_num_threads(1));
    }
    RunOptions::default().with_thread_pool(Some(POOL.with(Arc::clone)))
}

fn load_verified_external(
    explicit: Option<&Path>,
    dir: Option<&Path>,
    file_name: &str,
    expected_len: u64,
    expected_sha256: &[u8; 32],
    label: &str,
) -> Result<Option<Vec<u8>>, VisionError> {
    let path = if let Some(path) = explicit {
        path.to_path_buf()
    } else if let Some(dir) = dir {
        let candidate = dir.join(file_name);
        if !candidate.exists() {
            return Ok(None);
        }
        candidate
    } else {
        return Ok(None);
    };

    let metadata = fs::metadata(&path)
        .map_err(|error| VisionError::Unavailable(format!("cannot read {label}: {error}")))?;
    if !metadata.is_file() {
        return Err(VisionError::Unavailable(format!(
            "{label} path is not a regular file"
        )));
    }
    let len = metadata.len();
    if len != expected_len {
        return Err(VisionError::Unavailable(format!(
            "{label} is {len} bytes, expected {expected_len}"
        )));
    }
    let file = File::open(&path)
        .map_err(|error| VisionError::Unavailable(format!("cannot open {label}: {error}")))?;
    let mut bytes = Vec::new();
    file.take(expected_len + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| VisionError::Unavailable(format!("cannot read {label}: {error}")))?;
    if bytes.len() as u64 != expected_len {
        return Err(VisionError::Unavailable(format!(
            "{label} changed while reading"
        )));
    }
    let digest = Sha256::digest(&bytes);
    if digest.as_slice() != expected_sha256 {
        return Err(VisionError::Unavailable(format!(
            "{label} SHA-256 mismatch"
        )));
    }
    Ok(Some(bytes))
}

/// Lazily loads the face model on first use in one run.
pub struct LazyFaceFinder {
    models: ModelsConfig,
    model: OnceLock<Result<YuNetDetector, VisionError>>,
}

impl LazyFaceFinder {
    /// Creates a finder using the embedded YuNet model.
    pub fn new() -> Self {
        Self::from_config(ModelsConfig::default())
    }

    /// Creates a finder using optional external paths from `[models]`, falling back to embedded.
    pub fn from_config(models: ModelsConfig) -> Self {
        Self {
            models,
            model: OnceLock::new(),
        }
    }

    fn load(&self) -> Result<YuNetDetector, VisionError> {
        let external = load_verified_external(
            self.models.face_model.as_deref(),
            self.models.dir.as_deref(),
            FACE_MODEL_FILE_NAME,
            FACE_MODEL.len() as u64,
            &FACE_MODEL_SHA256,
            "face model",
        )?;
        match external {
            Some(bytes) => YuNetDetector::from_bytes(bytes),
            None => YuNetDetector::new(),
        }
    }
}

impl Default for LazyFaceFinder {
    fn default() -> Self {
        Self::new()
    }
}

impl FaceFinder for LazyFaceFinder {
    fn find(&self, image: &ImageData) -> Result<Vec<Region>, VisionError> {
        let model = self.model.get_or_init(|| self.load());
        match model {
            Ok(detector) => detector.find(image),
            Err(error) => Err(error.clone()),
        }
    }
}

/// Lazily loads the text models on first use in one run.
pub struct LazyTextReader {
    models: ModelsConfig,
    model: OnceLock<Result<PaddleOcrEngine, VisionError>>,
}

impl LazyTextReader {
    /// Creates a reader using the embedded PP-OCRv5 models.
    pub fn new() -> Self {
        Self::from_config(ModelsConfig::default())
    }

    /// Creates a reader using optional external paths from `[models]`, falling back to embedded.
    pub fn from_config(models: ModelsConfig) -> Self {
        Self {
            models,
            model: OnceLock::new(),
        }
    }

    fn load(&self) -> Result<PaddleOcrEngine, VisionError> {
        let det = load_verified_external(
            self.models.ocr_det_model.as_deref(),
            self.models.dir.as_deref(),
            DET_MODEL_FILE_NAME,
            DET_MODEL.len() as u64,
            &DET_MODEL_SHA256,
            "OCR detection model",
        )?;
        let rec = load_verified_external(
            self.models.ocr_rec_model.as_deref(),
            self.models.dir.as_deref(),
            REC_MODEL_FILE_NAME,
            REC_MODEL.len() as u64,
            &REC_MODEL_SHA256,
            "OCR recognition model",
        )?;
        let config_bytes = load_verified_external(
            self.models.ocr_rec_config.as_deref(),
            self.models.dir.as_deref(),
            REC_CONFIG_FILE_NAME,
            REC_CONFIG.len() as u64,
            &REC_CONFIG_SHA256,
            "OCR character dictionary",
        )?;
        let rec_config =
            match config_bytes {
                Some(bytes) => Some(String::from_utf8(bytes).map_err(|_| {
                    VisionError::Unavailable("OCR dictionary is not UTF-8".to_owned())
                })?),
                None => None,
            };
        PaddleOcrEngine::from_parts(det, rec, rec_config)
    }
}

impl Default for LazyTextReader {
    fn default() -> Self {
        Self::new()
    }
}

impl TextReader for LazyTextReader {
    fn read(&self, image: &ImageData) -> Result<Vec<TextRegion>, VisionError> {
        let model = self.model.get_or_init(|| self.load());
        match model {
            Ok(engine) => engine.read(image),
            Err(error) => Err(error.clone()),
        }
    }
}
