//! Pipeline: discovers photos, runs stages in fixed order and writes outputs.

pub mod discover;
pub mod geocoder;
pub mod names;
pub mod order;
pub mod output;
pub mod run;

pub use order::STAGE_ORDER;
pub use run::{run, PhotoOutcome, PhotoStatus, RunError, RunReport, MAX_FILE_BYTES, PIXEL_BUDGET};
