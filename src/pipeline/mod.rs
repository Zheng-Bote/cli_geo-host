//! Pipeline: discovers photos, runs stages in fixed order and writes outputs.

pub mod discover;
pub mod geocoder;
pub mod names;
pub mod order;
pub mod output;
pub mod run;

pub use order::STAGE_ORDER;
pub use run::{
    run, run_with, PhotoOutcome, PhotoStatus, RunError, RunReport, MAX_FILE_BYTES,
    MAX_PARALLEL_MODEL_RUNS, PIXEL_BUDGET,
};
