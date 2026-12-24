use crate::model::StageId;

/// Fixed pipeline order; no option can change it.
pub const STAGE_ORDER: [StageId; 9] = [
    StageId::Metadata,
    StageId::ImageConvert,
    StageId::ReverseGeo,
    StageId::CountryFlag,
    // later: AiTagging, Duplicate
    StageId::Timeline,
    // later: WeatherEnrich
    StageId::OcrText,
    StageId::FaceDetection,
    StageId::PrivacyRedact,
    StageId::Thumbnail,
];
