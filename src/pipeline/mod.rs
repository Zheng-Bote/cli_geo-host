//! Pipeline: discovers photos, runs stages in fixed order and writes outputs.

pub mod description;
pub mod discover;
pub mod duplicates;
pub mod geocode_xyz;
pub mod geocoder;
pub mod http;
pub mod names;
pub mod order;
pub mod output;
pub mod run;
pub mod state;
pub mod tag_model;
pub mod timezone;
pub mod weather;
pub mod writeback;

pub use order::STAGE_ORDER;
pub use run::{
    run, run_with, run_with_progress, PhotoOutcome, PhotoStatus, RunError, RunReport, Services,
    MAX_FILE_BYTES, MAX_PARALLEL_MODEL_RUNS, PIXEL_BUDGET,
};
