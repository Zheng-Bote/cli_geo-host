use serde::{Deserialize, Serialize};
use std::fmt;

/// Identifier of a pipeline stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum StageId {
    #[serde(rename = "metadata")]
    Metadata,
    #[serde(rename = "image-convert")]
    ImageConvert,
    #[serde(rename = "reversegeo")]
    ReverseGeo,
    #[serde(rename = "countryflag")]
    CountryFlag,
    #[serde(rename = "ai-tagging")]
    AiTagging,
    #[serde(rename = "duplicate")]
    Duplicate,
    #[serde(rename = "timeline")]
    Timeline,
    #[serde(rename = "weather-enrich")]
    WeatherEnrich,
    #[serde(rename = "ocr-text")]
    OcrText,
    #[serde(rename = "face-detection")]
    FaceDetection,
    #[serde(rename = "privacy-redact")]
    PrivacyRedact,
    #[serde(rename = "thumbnail")]
    Thumbnail,
}

impl StageId {
    /// Name used in JSON warnings and messages.
    pub const fn as_str(self) -> &'static str {
        match self {
            StageId::Metadata => "metadata",
            StageId::ImageConvert => "image-convert",
            StageId::ReverseGeo => "reversegeo",
            StageId::CountryFlag => "countryflag",
            StageId::AiTagging => "ai-tagging",
            StageId::Duplicate => "duplicate",
            StageId::Timeline => "timeline",
            StageId::WeatherEnrich => "weather-enrich",
            StageId::OcrText => "ocr-text",
            StageId::FaceDetection => "face-detection",
            StageId::PrivacyRedact => "privacy-redact",
            StageId::Thumbnail => "thumbnail",
        }
    }
}

impl fmt::Display for StageId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
