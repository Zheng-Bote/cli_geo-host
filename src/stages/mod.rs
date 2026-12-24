//! Pipeline stages. A stage only reads and extends the shared document.

pub mod ai_tagging;
pub mod countryflag;
pub mod duplicate;
pub mod face_detection;
pub mod gazetteer;
pub mod image_convert;
pub mod metadata;
pub mod ocr_text;
pub mod ports;
pub mod privacy_redact;
pub mod reversegeo;
pub mod thumbnail;
pub mod timeline;
pub mod vision;
pub mod weather_enrich;
