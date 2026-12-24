use crate::model::StageId;

/// Fixed pipeline order; no option can change it.
pub const STAGE_ORDER: [StageId; 6] = [
    StageId::Metadata,
    StageId::ImageConvert,
    StageId::ReverseGeo,
    StageId::CountryFlag,
    // later: AiTagging, Duplicate
    StageId::Timeline,
    // later: WeatherEnrich, OcrText, FaceDetection, PrivacyRedact
    StageId::Thumbnail,
];
