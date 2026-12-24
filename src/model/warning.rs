use super::StageId;
use serde::{Deserialize, Serialize};

/// A non-fatal warning recorded for a photo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Warning {
    pub stage: StageId,
    pub code: String,
    pub message: String,
}

impl Warning {
    /// Creates a warning for `stage`.
    pub fn new(stage: StageId, code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            stage,
            code: code.into(),
            message: message.into(),
        }
    }
}
