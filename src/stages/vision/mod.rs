//! Embedded vision models, tiling and lazy loading. This is the only module that uses `rten`.

pub mod clip;
mod paddle;
pub mod tiles;
mod yunet;

use crate::model::ImageData;
use crate::stages::ports::{FaceFinder, Region, TextReader, TextRegion, VisionError};
use rten::{RunOptions, ThreadPool};
use std::sync::{Arc, OnceLock};

pub use clip::ClipTagger;
pub use paddle::{PaddleOcrEngine, DET_MODEL, REC_CONFIG, REC_MODEL};
pub use yunet::{YuNetDetector, MODEL as FACE_MODEL};

/// Options for one model run: a single thread, because the pipeline already works on several photos
/// at once (ADR 0006). Every pipeline thread has its own pool; a shared one would make the photos
/// wait for each other.
fn single_threaded() -> RunOptions {
    thread_local! {
        static POOL: Arc<ThreadPool> = Arc::new(ThreadPool::with_num_threads(1));
    }
    RunOptions::default().with_thread_pool(Some(POOL.with(Arc::clone)))
}

/// Lazily loads the face model on first use in one run.
pub struct LazyFaceFinder {
    model: OnceLock<Result<YuNetDetector, VisionError>>,
}

impl LazyFaceFinder {
    /// Creates a finder whose model is loaded on first use.
    pub fn new() -> Self {
        Self {
            model: OnceLock::new(),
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
        let model = self.model.get_or_init(YuNetDetector::new);
        match model {
            Ok(detector) => detector.find(image),
            Err(error) => Err(error.clone()),
        }
    }
}

/// Lazily loads the text models on first use in one run.
pub struct LazyTextReader {
    model: OnceLock<Result<PaddleOcrEngine, VisionError>>,
}

impl LazyTextReader {
    /// Creates a reader whose models are loaded on first use.
    pub fn new() -> Self {
        Self {
            model: OnceLock::new(),
        }
    }
}

impl Default for LazyTextReader {
    fn default() -> Self {
        Self::new()
    }
}

impl TextReader for LazyTextReader {
    fn read(&self, image: &ImageData) -> Result<Vec<TextRegion>, VisionError> {
        let model = self.model.get_or_init(PaddleOcrEngine::new);
        match model {
            Ok(engine) => engine.read(image),
            Err(error) => Err(error.clone()),
        }
    }
}
