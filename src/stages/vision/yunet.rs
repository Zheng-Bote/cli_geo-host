//! Built-in face detector: YuNet (`face_detection_yunet_2023mar`, MIT) run with `rten`
//! (ADR 0006, ADR 0007).

use super::single_threaded;
use super::tiles::{self, Tile};
use crate::model::{CropView, ImageData};
use crate::stages::ports::{FaceFinder, Region, VisionError};
use image::imageops::FilterType;
use rten::{Model, NodeId, Value};
use rten_tensor::prelude::*;
use rten_tensor::{NdTensor, Tensor};
use std::panic::{catch_unwind, AssertUnwindSafe};

/// The embedded ONNX model (see `data/models/SOURCES.md`).
pub static MODEL: &[u8] = include_bytes!("../../../data/models/face_detection_yunet_2023mar.onnx");
/// Standard file name when loaded from an external model directory (ADR 0007, ADR 0013).
pub const MODEL_FILE_NAME: &str = "face_detection_yunet_2023mar.onnx";
/// Required SHA-256 of the YuNet model (ADR 0007).
pub const MODEL_SHA256: [u8; 32] = [
    0x8f, 0x23, 0x83, 0xe4, 0xdd, 0x3c, 0xfb, 0xb4, 0x55, 0x3e, 0xa8, 0x71, 0x81, 0x07, 0xfc, 0x04,
    0x23, 0x21, 0x0d, 0xc9, 0x64, 0xf9, 0xf4, 0x28, 0x06, 0x04, 0x80, 0x4e, 0xd2, 0x55, 0x2f, 0xa4,
];
/// Side length of the square model input.
pub const INPUT_SIZE: usize = 640;
/// Minimum detection score.
pub const SCORE_THRESHOLD: f32 = 0.7;
/// IoU threshold 0.3 in tenths above which a candidate is treated as a duplicate.
const NMS_IOU_TENTHS: u64 = 3;
/// Share of the candidate area inside a kept detection that marks a duplicate.
const NMS_CONTAINMENT_RATIO: (u64, u64) = (1, 2);
/// Feature-map strides of the model outputs.
pub const STRIDES: [usize; 3] = [8, 16, 32];

/// Output nodes of one stride: class score, objectness and box.
struct StrideOutputs {
    stride: usize,
    cls: NodeId,
    obj: NodeId,
    bbox: NodeId,
}

/// A candidate in model-input pixels.
#[derive(Debug, Clone)]
struct Candidate {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    score: f32,
}

/// A candidate mapped to full-image pixels.
struct Detection {
    region: Region,
    score: f32,
    order: usize,
}

/// Rotation applied to the resized image before running YuNet.
#[derive(Debug, Clone, Copy)]
enum Rotation {
    R0,
    R90,
    R180,
    R270,
}

impl Rotation {
    const ALL: [Self; 4] = [Self::R0, Self::R90, Self::R180, Self::R270];

    /// Maps a point in rotated model-input pixels back into unrotated model-input pixels.
    fn unmap_point(self, rx: f32, ry: f32, new_w: f32, new_h: f32) -> (f32, f32) {
        match self {
            Self::R0 => (rx, ry),
            Self::R90 => (ry, new_h - rx),
            Self::R180 => (new_w - rx, new_h - ry),
            Self::R270 => (new_w - ry, rx),
        }
    }

    /// Maps a bounding box `(rx, ry, rw, rh)` in rotated model-input pixels back into unrotated
    /// model-input pixels.
    fn unmap_box(
        self,
        rx: f32,
        ry: f32,
        rw: f32,
        rh: f32,
        new_w: f32,
        new_h: f32,
    ) -> (f32, f32, f32, f32) {
        let (ax, ay) = self.unmap_point(rx, ry, new_w, new_h);
        let (bx, by) = self.unmap_point(rx + rw, ry + rh, new_w, new_h);
        let x0 = ax.min(bx);
        let y0 = ay.min(by);
        (
            x0,
            y0,
            (ax.max(bx) - x0).max(0.0),
            (ay.max(by) - y0).max(0.0),
        )
    }
}

/// YuNet face detector.
pub struct YuNetDetector {
    model: Model,
    input: NodeId,
    outputs: Vec<StrideOutputs>,
}

impl YuNetDetector {
    /// Loads the embedded model and checks that it has the expected outputs.
    pub fn new() -> Result<Self, VisionError> {
        let model = catch_unwind(AssertUnwindSafe(|| Model::load_static_slice(MODEL)))
            .map_err(|_| {
                VisionError::Unavailable("cannot load YuNet model: loader panicked".to_owned())
            })?
            .map_err(|error| {
                VisionError::Unavailable(format!("cannot load YuNet model: {error}"))
            })?;
        Self::from_model(model)
    }

    /// Loads a verified external YuNet model from owned bytes.
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, VisionError> {
        let model = catch_unwind(AssertUnwindSafe(|| Model::load(bytes)))
            .map_err(|_| {
                VisionError::Unavailable("cannot load YuNet model: loader panicked".to_owned())
            })?
            .map_err(|error| {
                VisionError::Unavailable(format!("cannot load YuNet model: {error}"))
            })?;
        Self::from_model(model)
    }

    fn from_model(model: Model) -> Result<Self, VisionError> {
        let input = *model
            .input_ids()
            .first()
            .ok_or_else(|| VisionError::Unavailable("YuNet model has no input".to_owned()))?;
        let node = |name: String| {
            model.node_id(&name).map_err(|error| {
                VisionError::Unavailable(format!("YuNet output '{name}': {error}"))
            })
        };
        let mut outputs = Vec::with_capacity(STRIDES.len());
        for stride in STRIDES {
            outputs.push(StrideOutputs {
                stride,
                cls: node(format!("cls_{stride}"))?,
                obj: node(format!("obj_{stride}"))?,
                bbox: node(format!("bbox_{stride}"))?,
            });
        }
        Ok(Self {
            model,
            input,
            outputs,
        })
    }

    /// Runs YuNet on `resized` in one orientation and collects all candidates mapped back to
    /// unrotated model-input pixels.
    fn run_orientation(
        &self,
        resized: &image::RgbImage,
        rot: Rotation,
        ids: &[NodeId],
        candidates: &mut Vec<Candidate>,
    ) -> Result<(), VisionError> {
        let (new_w, new_h) = (resized.width(), resized.height());
        // BGR, 0..255, rotated image in the top-left corner, zero padding.
        let mut input = NdTensor::<f32, 4>::zeros([1, 3, INPUT_SIZE, INPUT_SIZE]);
        for (x, y, p) in resized.enumerate_pixels() {
            let (dx, dy) = match rot {
                Rotation::R0 => (x as usize, y as usize),
                Rotation::R90 => ((new_h - 1 - y) as usize, x as usize),
                Rotation::R180 => ((new_w - 1 - x) as usize, (new_h - 1 - y) as usize),
                Rotation::R270 => (y as usize, (new_w - 1 - x) as usize),
            };
            input[[0, 0, dy, dx]] = p[2] as f32;
            input[[0, 1, dy, dx]] = p[1] as f32;
            input[[0, 2, dy, dx]] = p[0] as f32;
        }

        let result = catch_unwind(AssertUnwindSafe(|| {
            self.model.run(
                vec![(self.input, Value::from(input).into())],
                ids,
                Some(single_threaded()),
            )
        }));
        let values = result
            .map_err(|_| VisionError::Inference("YuNet inference panicked".to_owned()))?
            .map_err(|error| VisionError::Inference(format!("YuNet inference failed: {error}")))?;
        let mut tensors = Vec::with_capacity(values.len());
        for value in values {
            let tensor: Tensor<f32> = value.try_into().map_err(|error| {
                VisionError::Inference(format!("unexpected YuNet output: {error:?}"))
            })?;
            tensors.push(tensor.to_vec());
        }
        if tensors.len() < self.outputs.len() * 3 {
            return Err(VisionError::Inference(
                "YuNet returned too few outputs".to_owned(),
            ));
        }

        let (rw, rh) = (new_w as f32, new_h as f32);
        for (k, out) in self.outputs.iter().enumerate() {
            let (cls, obj, bbox) = (&tensors[3 * k], &tensors[3 * k + 1], &tensors[3 * k + 2]);
            let cols = INPUT_SIZE / out.stride;
            let cells = cols * cols;
            if cls.len() < cells || obj.len() < cells || bbox.len() < cells * 4 {
                return Err(VisionError::Inference(format!(
                    "YuNet output of stride {} has an unexpected size",
                    out.stride
                )));
            }
            let s = out.stride as f32;
            for i in 0..cells {
                let score = (cls[i].clamp(0.0, 1.0) * obj[i].clamp(0.0, 1.0)).sqrt();
                if score < SCORE_THRESHOLD || !score.is_finite() {
                    continue;
                }
                let (row, col) = ((i / cols) as f32, (i % cols) as f32);
                let cx = (col + bbox[4 * i]) * s;
                let cy = (row + bbox[4 * i + 1]) * s;
                let w = bbox[4 * i + 2].exp() * s;
                let h = bbox[4 * i + 3].exp() * s;
                let (ux, uy, uw, uh) = rot.unmap_box(cx - w / 2.0, cy - h / 2.0, w, h, rw, rh);
                candidates.push(Candidate {
                    x: ux,
                    y: uy,
                    w: uw,
                    h: uh,
                    score,
                });
            }
        }
        Ok(())
    }

    /// Detects faces in the upright image across all tiles and four rotations.
    pub fn detect(&self, image: &ImageData) -> Result<Vec<Region>, VisionError> {
        let (width, height) = (image.width(), image.height());
        if width == 0 || height == 0 {
            return Err(VisionError::EmptyImage);
        }
        let ids: Vec<NodeId> = self
            .outputs
            .iter()
            .flat_map(|o| [o.cls, o.obj, o.bbox])
            .collect();
        let mut detections = Vec::new();
        let mut order = 0usize;
        for tile in tiles::tiles(width, height, INPUT_SIZE as u32) {
            let view = CropView::new(image, tile.x, tile.y, tile.width, tile.height)
                .ok_or_else(|| VisionError::Inference("invalid detection tile".to_owned()))?;
            let scale = INPUT_SIZE as f32 / tile.width.max(tile.height) as f32;
            let new_w = ((tile.width as f32 * scale).round() as u32).clamp(1, INPUT_SIZE as u32);
            let new_h = ((tile.height as f32 * scale).round() as u32).clamp(1, INPUT_SIZE as u32);
            let resized = image::imageops::resize(&view, new_w, new_h, FilterType::Triangle);
            for rot in Rotation::ALL {
                let mut candidates = Vec::new();
                self.run_orientation(&resized, rot, &ids, &mut candidates)?;
                for candidate in candidates {
                    let region = candidate_to_region(&candidate, tile, scale, width, height);
                    if let Some(region) = region {
                        detections.push(Detection {
                            region,
                            score: candidate.score,
                            order,
                        });
                        order = order.saturating_add(1);
                    }
                }
            }
        }
        Ok(merge_detections(detections))
    }
}

fn candidate_to_region(
    candidate: &Candidate,
    tile: Tile,
    scale: f32,
    image_width: u32,
    image_height: u32,
) -> Option<Region> {
    let tile_width = tile.width as f32;
    let tile_height = tile.height as f32;
    let x0 = tile.x as f32 + (candidate.x / scale).clamp(0.0, tile_width);
    let y0 = tile.y as f32 + (candidate.y / scale).clamp(0.0, tile_height);
    let x1 = tile.x as f32 + ((candidate.x + candidate.w) / scale).clamp(0.0, tile_width);
    let y1 = tile.y as f32 + ((candidate.y + candidate.h) / scale).clamp(0.0, tile_height);
    let x0 = x0.floor().clamp(0.0, image_width as f32) as u32;
    let y0 = y0.floor().clamp(0.0, image_height as f32) as u32;
    let x1 = x1.ceil().clamp(0.0, image_width as f32) as u32;
    let y1 = y1.ceil().clamp(0.0, image_height as f32) as u32;
    if x1 > x0 && y1 > y0 {
        Some(Region::new(x0, y0, x1 - x0, y1 - y0))
    } else {
        None
    }
}

fn duplicate(kept: &Region, candidate: &Region) -> bool {
    let Some(overlap) = kept.intersection(candidate) else {
        return false;
    };
    let overlap = overlap.area();
    let candidate_area = candidate.area();
    let union = kept
        .area()
        .saturating_add(candidate_area)
        .saturating_sub(overlap);
    if candidate_area == 0 || union == 0 {
        return false;
    }
    overlap.saturating_mul(10) >= union.saturating_mul(NMS_IOU_TENTHS)
        || overlap.saturating_mul(NMS_CONTAINMENT_RATIO.1)
            >= candidate_area.saturating_mul(NMS_CONTAINMENT_RATIO.0)
}

fn merge_detections(mut detections: Vec<Detection>) -> Vec<Region> {
    detections.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.order.cmp(&b.order)));
    let mut kept: Vec<Region> = Vec::new();
    for detection in detections {
        if let Some(index) = kept
            .iter()
            .position(|kept_region| duplicate(kept_region, &detection.region))
        {
            kept[index] = kept[index].union(&detection.region);
        } else {
            kept.push(detection.region);
        }
    }
    kept.sort_by_key(|region| (region.y, region.x, region.height, region.width));
    kept
}

impl FaceFinder for YuNetDetector {
    fn find(&self, image: &ImageData) -> Result<Vec<Region>, VisionError> {
        self.detect(image)
    }
}
