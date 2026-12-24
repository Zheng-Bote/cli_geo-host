use serde::{Deserialize, Serialize};

/// Outcome status of a section or value in the output record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// Determined successfully.
    Found,
    /// Determined that nothing was found.
    None,
    /// Could not be determined; a warning explains why.
    Undetermined,
}

impl Status {
    /// JSON spelling of the status.
    pub const fn as_str(self) -> &'static str {
        match self {
            Status::Found => "found",
            Status::None => "none",
            Status::Undetermined => "undetermined",
        }
    }
}
