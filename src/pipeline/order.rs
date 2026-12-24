use crate::model::StageId;

/// Fixed pipeline order; no option can change it.
pub const STAGE_ORDER: [StageId; 12] = [
    StageId::Metadata,
    StageId::ImageConvert,
    StageId::ReverseGeo,
    StageId::CountryFlag,
    StageId::AiTagging,
    StageId::Duplicate,
    StageId::Timeline,
    StageId::WeatherEnrich,
    StageId::OcrText,
    StageId::FaceDetection,
    StageId::PrivacyRedact,
    StageId::Thumbnail,
];
