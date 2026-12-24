use super::ports::{Stage, StageContext, StageError};
use crate::model::{Document, StageId, Status, TagItem, TagsRecord, TAG_MODEL_NAME};
use crate::stages::ports::VisionError;

/// Maximum number of tags written to JSON.
pub const MAX_TAGS: usize = 5;
/// Minimum probability a tag needs to be kept.
pub const MIN_CONFIDENCE: f32 = 0.10;

/// The `ai-tagging` stage: keeps up to five label probabilities above the threshold.
pub struct AiTagging;

impl Stage for AiTagging {
    fn id(&self) -> StageId {
        StageId::AiTagging
    }

    fn run(&self, doc: &mut Document, ctx: &StageContext) -> Result<(), StageError> {
        let Some(image) = doc.working_image() else {
            return Err(StageError::new(
                StageId::AiTagging,
                "no working image is available",
            ));
        };
        match ctx.tagger.tags(image) {
            Ok(mut tags) => {
                tags.sort_by(|left, right| right.confidence.total_cmp(&left.confidence));
                let items: Vec<TagItem> = tags
                    .into_iter()
                    .filter(|tag| tag.confidence >= MIN_CONFIDENCE)
                    .take(MAX_TAGS)
                    .map(|tag| TagItem {
                        label: tag.label,
                        confidence: round_confidence(tag.confidence),
                    })
                    .collect();
                let status = if items.is_empty() {
                    Status::None
                } else {
                    Status::Found
                };
                doc.set_tags(TagsRecord {
                    status,
                    model: Some(TAG_MODEL_NAME.to_owned()),
                    items,
                });
            }
            Err(VisionError::Unavailable(_)) => {
                doc.set_tags(TagsRecord::empty(Status::Undetermined));
                doc.add_warning(
                    StageId::AiTagging,
                    "tag_model_unavailable",
                    "tag model is unavailable",
                );
            }
            Err(_) => {
                doc.set_tags(TagsRecord::empty(Status::Undetermined));
                doc.add_warning(StageId::AiTagging, "tagging_failed", "tagging failed");
            }
        }
        Ok(())
    }
}

fn round_confidence(confidence: f32) -> f64 {
    (f64::from(confidence) * 100.0).round() / 100.0
}
