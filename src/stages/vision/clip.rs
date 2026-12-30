//! Image encoder of OpenAI CLIP ViT-B/32 (FP16 ONNX, MIT) run with `rten` (ADR 0006, ADR 0008, ADR 0016).
//!
//! The model bytes come from the pipeline, which checks the file size and SHA-256 before calling
//! [`ClipTagger::from_bytes`]. Tags come from the fixed label list, whose text embeddings are
//! embedded from `data/labels/labels.bin`. The model produces no caption and no output embedding.

use super::single_threaded;
use crate::model::{CropView, ImageData};
use crate::stages::ports::{Tag, Tagger, VisionError};
use image::imageops::FilterType;
use rten::{Model, NodeId, Value};
use rten_tensor::prelude::*;
use rten_tensor::{NdTensor, Tensor};
use std::panic::{catch_unwind, AssertUnwindSafe};

/// Model name written into the JSON record.
pub const MODEL_NAME: &str = crate::model::TAG_MODEL_NAME;
pub const IMAGE_SIZE: u32 = 224;
pub const EMBEDDING_DIM: usize = 512;
pub const LOGIT_SCALE: f32 = 100.0;
/// Longer images are cut to this multiple of their shorter side before scaling. The model sees only
/// the central square; without the cut a very narrow image would need gigabytes when enlarged.
const MAX_ASPECT: u32 = 4;
const MEAN: [f32; 3] = [0.48145466, 0.4578275, 0.40821073];
const STD: [f32; 3] = [0.268_629_54, 0.261_302_6, 0.275_777_1];

/// Text embeddings of the label list.
pub static LABELS: &[u8] = include_bytes!("../../../data/labels/labels.bin");
/// Source text of the embedded label list, in the same order as [`LABELS`].
pub const LABELS_TEXT: &str = include_str!("../../../data/labels/labels.txt");
pub const LABELS_MAGIC: &[u8; 4] = b"FCLB";
pub const LABELS_VERSION: u16 = 1;
const LABELS_HEADER: usize = 4 + 2 + 2 + 4 + 4 + 32 + 32;

/// Parsed `labels.bin`.
#[derive(Debug, Clone)]
pub struct Labels {
    pub names: Vec<String>,
    /// `names.len() * EMBEDDING_DIM` values, each label vector L2-normalised.
    pub vectors: Vec<f32>,
    pub labels_sha256: [u8; 32],
    pub text_model_sha256: [u8; 32],
}

fn labels_error(message: impl Into<String>) -> VisionError {
    VisionError::Unavailable(message.into())
}

impl Labels {
    /// Checks magic, version, dimension and lengths.
    pub fn parse(bytes: &[u8]) -> Result<Self, VisionError> {
        if bytes.len() < LABELS_HEADER || &bytes[0..4] != LABELS_MAGIC {
            return Err(labels_error("labels.bin: not a label file"));
        }
        let u16_at = |offset: usize| u16::from_le_bytes([bytes[offset], bytes[offset + 1]]);
        let u32_at = |offset: usize| {
            u32::from_le_bytes([
                bytes[offset],
                bytes[offset + 1],
                bytes[offset + 2],
                bytes[offset + 3],
            ]) as usize
        };
        let version = u16_at(4);
        if version != LABELS_VERSION {
            return Err(labels_error(format!(
                "labels.bin: unsupported version {version} (expected {LABELS_VERSION})"
            )));
        }
        let (count, dim) = (u32_at(8), u32_at(12));
        if dim != EMBEDDING_DIM {
            return Err(labels_error(format!(
                "labels.bin: dimension {dim} (expected {EMBEDDING_DIM})"
            )));
        }
        let mut labels_sha256 = [0u8; 32];
        labels_sha256.copy_from_slice(&bytes[16..48]);
        let mut text_model_sha256 = [0u8; 32];
        text_model_sha256.copy_from_slice(&bytes[48..80]);
        let vec_end = count
            .checked_mul(dim * 4)
            .and_then(|len| len.checked_add(LABELS_HEADER))
            .filter(|&end| end <= bytes.len())
            .ok_or_else(|| labels_error("labels.bin: truncated vectors"))?;
        let vectors: Vec<f32> = bytes[LABELS_HEADER..vec_end]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|chunk| f32::from_le_bytes(*chunk))
            .collect();
        let mut names = Vec::with_capacity(count);
        let mut pos = vec_end;
        for _ in 0..count {
            let len = bytes
                .get(pos..pos + 2)
                .map(|slice| u16::from_le_bytes([slice[0], slice[1]]) as usize)
                .ok_or_else(|| labels_error("labels.bin: truncated names"))?;
            let name = bytes
                .get(pos + 2..pos + 2 + len)
                .ok_or_else(|| labels_error("labels.bin: truncated names"))?;
            let name = std::str::from_utf8(name)
                .map_err(|_| labels_error("labels.bin: label is not UTF-8"))?;
            names.push(name.to_owned());
            pos += 2 + len;
        }
        if pos != bytes.len() {
            return Err(labels_error("labels.bin: trailing bytes"));
        }
        Ok(Self {
            names,
            vectors,
            labels_sha256,
            text_model_sha256,
        })
    }
}

/// Parses the embedded label file.
pub fn parse_labels() -> Result<Labels, VisionError> {
    Labels::parse(LABELS)
}

/// Central part of the image that is scaled for the model: `(x, y, width, height)`.
fn central_window(width: u32, height: u32) -> (u32, u32, u32, u32) {
    let limit = width.min(height).saturating_mul(MAX_ASPECT);
    let (window_width, window_height) = (width.min(limit), height.min(limit));
    (
        (width - window_width) / 2,
        (height - window_height) / 2,
        window_width,
        window_height,
    )
}

/// CLIP ViT-B/32 image encoder with the embedded label vectors.
pub struct ClipTagger {
    model: Model,
    input: NodeId,
    output: NodeId,
    labels: Labels,
}

impl ClipTagger {
    /// Loads the model from already verified bytes and reads the embedded label vectors.
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, VisionError> {
        let model = catch_unwind(AssertUnwindSafe(|| Model::load(bytes)))
            .map_err(|_| {
                VisionError::Unavailable("cannot load CLIP model: loader panicked".to_owned())
            })?
            .map_err(|error| {
                VisionError::Unavailable(format!("cannot load CLIP model: {error}"))
            })?;
        let input = model
            .node_id("pixel_values")
            .map_err(|error| VisionError::Unavailable(format!("CLIP model input: {error}")))?;
        let output = model
            .node_id("image_embeds")
            .map_err(|error| VisionError::Unavailable(format!("CLIP model output: {error}")))?;
        let labels = parse_labels()?;
        Ok(Self {
            model,
            input,
            output,
            labels,
        })
    }

    /// The L2-normalised image embedding, using a borrowed view without copying the full image.
    fn embed(&self, image: &ImageData) -> Result<Vec<f32>, VisionError> {
        let (x, y, width, height) = central_window(image.width(), image.height());
        if width == 0 || height == 0 {
            return Err(VisionError::EmptyImage);
        }
        let scale = IMAGE_SIZE as f32 / width.min(height) as f32;
        let new_width = ((width as f32 * scale).round() as u32).max(IMAGE_SIZE);
        let new_height = ((height as f32 * scale).round() as u32).max(IMAGE_SIZE);
        let view = CropView::new(image, x, y, width, height)
            .ok_or_else(|| VisionError::Inference("invalid CLIP image view".to_owned()))?;
        let resized = image::imageops::resize(&view, new_width, new_height, FilterType::CatmullRom);
        let offset_x = (new_width - IMAGE_SIZE) / 2;
        let offset_y = (new_height - IMAGE_SIZE) / 2;
        let size = IMAGE_SIZE as usize;
        let mut input = NdTensor::<f32, 4>::zeros([1, 3, size, size]);
        for y in 0..IMAGE_SIZE {
            for x in 0..IMAGE_SIZE {
                let pixel = resized.get_pixel(x + offset_x, y + offset_y);
                for channel in 0..3 {
                    input[[0, channel, y as usize, x as usize]] =
                        (pixel[channel] as f32 / 255.0 - MEAN[channel]) / STD[channel];
                }
            }
        }
        let result = catch_unwind(AssertUnwindSafe(|| {
            self.model.run(
                vec![(self.input, Value::from(input).into())],
                &[self.output],
                Some(single_threaded()),
            )
        }));
        let values = result
            .map_err(|_| VisionError::Inference("CLIP inference panicked".to_owned()))?
            .map_err(|error| VisionError::Inference(format!("CLIP inference failed: {error}")))?;
        let value = values
            .into_iter()
            .next()
            .ok_or_else(|| VisionError::Inference("CLIP model returned no output".to_owned()))?;
        let tensor: Tensor<f32> = value.try_into().map_err(|error| {
            VisionError::Inference(format!("unexpected CLIP output: {error:?}"))
        })?;
        let vector = tensor.to_vec();
        if vector.len() != EMBEDDING_DIM {
            return Err(VisionError::Inference(format!(
                "CLIP embedding has dimension {}, expected {EMBEDDING_DIM}",
                vector.len()
            )));
        }
        let norm = vector.iter().map(|value| value * value).sum::<f32>().sqrt();
        if !norm.is_finite() || norm == 0.0 {
            return Err(VisionError::Inference(
                "CLIP embedding is zero or not finite".to_owned(),
            ));
        }
        Ok(vector.into_iter().map(|value| value / norm).collect())
    }

    /// Label probabilities (softmax over `LOGIT_SCALE · cosine`), in label order.
    fn label_probabilities(&self, embedding: &[f32]) -> Vec<f32> {
        let logits: Vec<f32> = self
            .labels
            .vectors
            .as_chunks::<EMBEDDING_DIM>()
            .0
            .iter()
            .map(|label| {
                LOGIT_SCALE
                    * label
                        .iter()
                        .zip(embedding)
                        .map(|(left, right)| left * right)
                        .sum::<f32>()
            })
            .collect();
        let max = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let exp: Vec<f32> = logits.iter().map(|logit| (logit - max).exp()).collect();
        let sum: f32 = exp.iter().sum();
        exp.into_iter().map(|value| value / sum).collect()
    }
}

impl Tagger for ClipTagger {
    fn tags(&self, image: &ImageData) -> Result<Vec<Tag>, VisionError> {
        let embedding = self.embed(image)?;
        let probabilities = self.label_probabilities(&embedding);
        let mut ranked: Vec<(usize, f32)> = probabilities.into_iter().enumerate().collect();
        ranked.sort_by(|left, right| right.1.total_cmp(&left.1).then(left.0.cmp(&right.0)));
        let mut tags = Vec::with_capacity(ranked.len());
        for (index, confidence) in ranked {
            let Some(label) = self.labels.names.get(index) else {
                return Err(VisionError::Inference(
                    "CLIP label index is out of range".to_owned(),
                ));
            };
            tags.push(Tag {
                label: label.clone(),
                confidence,
            });
        }
        Ok(tags)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // photo-insights AC-18: very narrow images do not need more memory than others
    #[test]
    fn narrow_images_are_cut_around_the_centre() {
        assert_eq!(central_window(4000, 3000), (0, 0, 4000, 3000));
        assert_eq!(central_window(4000, 1000), (0, 0, 4000, 1000));
        assert_eq!(central_window(200_000, 10), (99_980, 0, 40, 10));
        assert_eq!(central_window(1, 65_536), (0, 32_766, 1, 4));
    }
}
