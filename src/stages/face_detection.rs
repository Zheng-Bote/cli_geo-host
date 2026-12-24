use super::ports::{Stage, StageContext, StageError};
use crate::model::{Document, StageId, Status};

/// The `face-detection` stage: finds faces and keeps their regions in memory.
pub struct FaceDetection;

impl Stage for FaceDetection {
    fn id(&self) -> StageId {
        StageId::FaceDetection
    }

    fn run(&self, doc: &mut Document, ctx: &StageContext) -> Result<(), StageError> {
        let Some(image) = doc.working_image() else {
            return Err(StageError::new(
                StageId::FaceDetection,
                "no working image is available",
            ));
        };
        match ctx.faces.find(image) {
            Ok(regions) => {
                let status = if regions.is_empty() {
                    Status::None
                } else {
                    Status::Found
                };
                doc.set_faces(status, regions);
            }
            Err(_) => {
                doc.set_faces(Status::Undetermined, Vec::new());
                doc.add_warning(
                    StageId::FaceDetection,
                    "face_detection_unavailable",
                    "face detection failed",
                );
            }
        }
        Ok(())
    }
}
