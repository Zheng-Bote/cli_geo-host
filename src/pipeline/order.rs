use crate::model::StageId;

/// Fixed pipeline order; no option can change it.
pub const STAGE_ORDER: [StageId; 8] = [
    StageId::Metadata,
    StageId::ImageConvert,
    StageId::ReverseGeo,
    StageId::CountryFlag,
    // later: AiTagging, Duplicate
    StageId::Timeline,
    // later: WeatherEnrich, PrivacyRedact
    StageId::OcrText,
    StageId::FaceDetection,
    StageId::Thumbnail,
];
