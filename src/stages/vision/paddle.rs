//! Built-in OCR engine: PP-OCRv5 mobile text detection and Latin recognition (Apache-2.0)
//! run with `rten` (ADR 0006, ADR 0007).

use super::single_threaded;
use super::tiles::{self, Tile};
use crate::model::{CropView, ImageData};
use crate::stages::ports::{Region, TextReader, TextRegion, VisionError};
use image::imageops::FilterType;
use rten::{Model, Value};
use rten_tensor::prelude::*;
use rten_tensor::{NdTensor, Tensor};
use std::panic::{catch_unwind, AssertUnwindSafe};

/// Embedded detection model (see `data/models/SOURCES.md`).
pub static DET_MODEL: &[u8] = include_bytes!("../../../data/models/PP-OCRv5_mobile_det.onnx");
/// Embedded Latin recognition model.
pub static REC_MODEL: &[u8] = include_bytes!("../../../data/models/latin_PP-OCRv5_mobile_rec.onnx");
/// Configuration of the recognition model; holds the character dictionary.
pub static REC_CONFIG: &str = include_str!("../../../data/models/latin_PP-OCRv5_mobile_rec.yml");
/// Standard file names when loaded from an external model directory (ADR 0007, ADR 0013).
pub const DET_MODEL_FILE_NAME: &str = "PP-OCRv5_mobile_det.onnx";
pub const REC_MODEL_FILE_NAME: &str = "latin_PP-OCRv5_mobile_rec.onnx";
pub const REC_CONFIG_FILE_NAME: &str = "latin_PP-OCRv5_mobile_rec.yml";
/// Required SHA-256 digests of the PP-OCRv5 files (ADR 0007).
pub const DET_MODEL_SHA256: [u8; 32] = [
    0xa4, 0x31, 0x98, 0x56, 0x59, 0xdc, 0x92, 0x19, 0x74, 0x17, 0x7a, 0x95, 0xad, 0xcf, 0xbb, 0x90,
    0xfd, 0x9e, 0x51, 0x98, 0x9a, 0x5e, 0x04, 0xd7, 0x0d, 0x0b, 0x75, 0xf5, 0x97, 0xb6, 0xe6, 0x1d,
];
pub const REC_MODEL_SHA256: [u8; 32] = [
    0x78, 0x88, 0x11, 0x30, 0x72, 0x26, 0x3c, 0xb4, 0x71, 0xb9, 0x3f, 0x66, 0xdd, 0x5e, 0x2a, 0xd7,
    0x05, 0x48, 0xdc, 0x52, 0x6f, 0xa1, 0xac, 0xe7, 0x60, 0xd0, 0xd9, 0x73, 0xdd, 0x12, 0x14, 0x98,
];
pub const REC_CONFIG_SHA256: [u8; 32] = [
    0x0b, 0xbe, 0x98, 0x45, 0x70, 0xf5, 0x97, 0xaf, 0x36, 0x38, 0xe5, 0x0b, 0xdf, 0x2e, 0x82, 0x76,
    0xf3, 0xab, 0x26, 0xa6, 0x19, 0x66, 0x09, 0x65, 0x38, 0xb3, 0xb0, 0xd1, 0x84, 0x9f, 0x5c, 0x84,
];
/// Number of characters in the dictionary of the Latin model.
pub const DICTIONARY_LEN: usize = 836;
/// Maximum text lines read per photo.
pub const MAX_LINES: usize = 1000;
/// Maximum width of a line passed to the recognition model.
pub const MAX_LINE_WIDTH: u32 = 3200;

pub const DET_LONG_SIDE: f32 = 960.0;
pub const DET_THRESH: f32 = 0.3;
pub const DET_BOX_THRESH: f32 = 0.6;
pub const DET_UNCLIP: f32 = 1.5;
pub const DET_MIN_SIDE: usize = 3;
pub const REC_HEIGHT: u32 = 48;
pub const REC_MIN_WIDTH: u32 = 320;
pub const LINE_MIN_V_OVERLAP: f32 = 0.5;
pub const LINE_MAX_GAP: f32 = 0.8;

const DET_MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const DET_STD: [f32; 3] = [0.229, 0.224, 0.225];
const EDGE_EPSILON: f32 = 0.5;

/// A text box in tile pixels with its detection score.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Rect {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    score: f32,
}

impl Rect {
    fn height(&self) -> f32 {
        self.y1 - self.y0
    }

    fn v_overlap(&self, other: &Rect) -> f32 {
        let overlap = (self.y1.min(other.y1) - self.y0.max(other.y0)).max(0.0);
        overlap / self.height().min(other.height()).max(1.0)
    }
}

/// Reads the `character_dict` list of a PaddleOCR `inference.yml`.
pub fn load_dictionary(config: &str) -> Result<Vec<String>, String> {
    let section = config
        .split("character_dict:")
        .nth(1)
        .ok_or("no character_dict in the model configuration")?;
    let mut dict = Vec::new();
    for line in section.lines().skip(1) {
        let trimmed = line.trim_start();
        let Some(raw) = trimmed.strip_prefix("- ") else {
            if trimmed.is_empty() {
                continue;
            }
            break;
        };
        let raw = raw.trim_end();
        let entry = if raw.len() >= 2 && raw.starts_with('\'') && raw.ends_with('\'') {
            raw[1..raw.len() - 1].replace("''", "'")
        } else if raw.len() >= 2 && raw.starts_with('"') && raw.ends_with('"') {
            raw[1..raw.len() - 1]
                .replace("\\\"", "\"")
                .replace("\\\\", "\\")
        } else {
            raw.to_string()
        };
        dict.push(entry);
    }
    if dict.len() != DICTIONARY_LEN {
        return Err(format!(
            "character dictionary has {} entries, expected {}",
            dict.len(),
            DICTIONARY_LEN
        ));
    }
    Ok(dict)
}

fn load_model(bytes: &'static [u8], name: &str) -> Result<Model, VisionError> {
    catch_unwind(AssertUnwindSafe(|| Model::load_static_slice(bytes)))
        .map_err(|_| VisionError::Unavailable(format!("cannot load {name}: loader panicked")))?
        .map_err(|error| VisionError::Unavailable(format!("cannot load {name}: {error}")))
}

fn load_owned_model(bytes: Vec<u8>, name: &str) -> Result<Model, VisionError> {
    catch_unwind(AssertUnwindSafe(|| Model::load(bytes)))
        .map_err(|_| VisionError::Unavailable(format!("cannot load {name}: loader panicked")))?
        .map_err(|error| VisionError::Unavailable(format!("cannot load {name}: {error}")))
}

/// PP-OCRv5 mobile OCR engine for Latin script.
pub struct PaddleOcrEngine {
    det: Model,
    rec: Model,
    dict: Vec<String>,
}

impl PaddleOcrEngine {
    /// Loads both embedded models and the dictionary.
    pub fn new() -> Result<Self, VisionError> {
        Self::from_parts(None, None, None)
    }

    /// Loads external verified parts where provided, falling back to the embedded data otherwise.
    pub fn from_parts(
        det_bytes: Option<Vec<u8>>,
        rec_bytes: Option<Vec<u8>>,
        rec_config: Option<String>,
    ) -> Result<Self, VisionError> {
        let det = match det_bytes {
            Some(bytes) => load_owned_model(bytes, "text detection model")?,
            None => load_model(DET_MODEL, "text detection model")?,
        };
        let rec = match rec_bytes {
            Some(bytes) => load_owned_model(bytes, "text recognition model")?,
            None => load_model(REC_MODEL, "text recognition model")?,
        };
        let dict = match rec_config.as_deref() {
            Some(config) => load_dictionary(config).map_err(VisionError::Unavailable)?,
            None => load_dictionary(REC_CONFIG).map_err(VisionError::Unavailable)?,
        };
        Ok(Self { det, rec, dict })
    }

    fn run_tensor(
        &self,
        model: &Model,
        input: NdTensor<f32, 4>,
        label: &str,
    ) -> Result<Tensor<f32>, VisionError> {
        let result = catch_unwind(AssertUnwindSafe(|| {
            model.run_one(Value::from(input).into(), Some(single_threaded()))
        }));
        let output = result
            .map_err(|_| VisionError::Inference(format!("{label} panicked")))?
            .map_err(|error| VisionError::Inference(format!("{label} failed: {error}")))?;
        output.try_into().map_err(|error| {
            VisionError::Inference(format!("unexpected {label} output: {error:?}"))
        })
    }

    /// Text boxes in tile pixels, unsorted.
    fn detect(&self, image: &ImageData, tile: Tile) -> Result<Vec<Rect>, VisionError> {
        let view = CropView::new(image, tile.x, tile.y, tile.width, tile.height)
            .ok_or_else(|| VisionError::Inference("invalid text detection tile".to_owned()))?;
        let (w, h) = (tile.width, tile.height);
        let ratio = DET_LONG_SIDE / w.max(h) as f32;
        let side = |s: u32| (((s as f32 * ratio) / 32.0).round() as u32 * 32).max(32);
        let (rw, rh) = (side(w), side(h));
        let resized = image::imageops::resize(&view, rw, rh, FilterType::Triangle);
        let mut input = NdTensor::<f32, 4>::zeros([1, 3, rh as usize, rw as usize]);
        for (x, y, p) in resized.enumerate_pixels() {
            let bgr = [p[2], p[1], p[0]];
            for c in 0..3 {
                input[[0, c, y as usize, x as usize]] =
                    (bgr[c] as f32 / 255.0 - DET_MEAN[c]) / DET_STD[c];
            }
        }
        let map = self.run_tensor(&self.det, input, "text detection")?;
        let shape = map.shape().to_vec();
        if shape.len() != 4 {
            return Err(VisionError::Inference(format!(
                "unexpected detection output shape {shape:?}"
            )));
        }
        let (ph, pw) = (shape[2], shape[3]);
        let prob = map.to_vec();
        if prob.len() < ph * pw {
            return Err(VisionError::Inference(
                "detection output is too small".to_owned(),
            ));
        }
        let (sx, sy) = (w as f32 / pw as f32, h as f32 / ph as f32);
        let mut seen = vec![false; ph * pw];
        let mut rects = Vec::new();
        let mut stack = Vec::new();
        for start in 0..ph * pw {
            if seen[start] || prob[start] <= DET_THRESH {
                continue;
            }
            seen[start] = true;
            stack.push(start);
            let (mut x0, mut y0, mut x1, mut y1) = (pw, ph, 0usize, 0usize);
            let (mut sum, mut n) = (0.0f32, 0usize);
            while let Some(i) = stack.pop() {
                let (y, x) = (i / pw, i % pw);
                x0 = x0.min(x);
                x1 = x1.max(x);
                y0 = y0.min(y);
                y1 = y1.max(y);
                sum += prob[i];
                n += 1;
                let mut visit = |j: usize| {
                    if !seen[j] && prob[j] > DET_THRESH {
                        seen[j] = true;
                        stack.push(j);
                    }
                };
                if x > 0 {
                    visit(i - 1);
                }
                if x + 1 < pw {
                    visit(i + 1);
                }
                if y > 0 {
                    visit(i - pw);
                }
                if y + 1 < ph {
                    visit(i + pw);
                }
            }
            let score = sum / n as f32;
            let (bw, bh) = (x1 - x0 + 1, y1 - y0 + 1);
            if score < DET_BOX_THRESH || bw.min(bh) < DET_MIN_SIDE {
                continue;
            }
            let (bw, bh) = (bw as f32, bh as f32);
            let d = bw * bh * DET_UNCLIP / (2.0 * (bw + bh));
            rects.push(Rect {
                x0: ((x0 as f32 - d) * sx).max(0.0),
                y0: ((y0 as f32 - d) * sy).max(0.0),
                x1: ((x1 as f32 + 1.0 + d) * sx).min(w as f32),
                y1: ((y1 as f32 + 1.0 + d) * sy).min(h as f32),
                score,
            });
        }
        Ok(rects)
    }

    /// Reads one line; returns the text and its mean character probability.
    fn read_line(
        &self,
        image: &ImageData,
        tile: Tile,
        rect: &Rect,
    ) -> Result<(String, f32), VisionError> {
        let x0 = (rect.x0.floor() as u32).min(tile.width.saturating_sub(1));
        let y0 = (rect.y0.floor() as u32).min(tile.height.saturating_sub(1));
        let x1 = (rect.x1.ceil() as u32).clamp(x0 + 1, tile.width);
        let y1 = (rect.y1.ceil() as u32).clamp(y0 + 1, tile.height);
        let cw = x1 - x0;
        let ch = y1 - y0;
        let crop = CropView::new(image, tile.x + x0, tile.y + y0, cw, ch)
            .ok_or_else(|| VisionError::Inference("invalid text line crop".to_owned()))?;
        let line_width =
            ((REC_HEIGHT as f32 * cw as f32 / ch as f32).ceil() as u32).clamp(1, MAX_LINE_WIDTH);
        let tensor_width = line_width.max(REC_MIN_WIDTH);
        let resized = image::imageops::resize(&crop, line_width, REC_HEIGHT, FilterType::Triangle);
        let mut input =
            NdTensor::<f32, 4>::zeros([1, 3, REC_HEIGHT as usize, tensor_width as usize]);
        for (x, y, p) in resized.enumerate_pixels() {
            let bgr = [p[2], p[1], p[0]];
            for c in 0..3 {
                input[[0, c, y as usize, x as usize]] = (bgr[c] as f32 / 255.0 - 0.5) / 0.5;
            }
        }
        let probs = self.run_tensor(&self.rec, input, "text recognition")?;
        let shape = probs.shape().to_vec();
        if shape.len() != 3 || shape[2] != self.dict.len() + 2 {
            return Err(VisionError::Inference(format!(
                "unexpected recognition output shape {shape:?}"
            )));
        }
        let (steps, classes) = (shape[1], shape[2]);
        let v = probs.to_vec();
        if v.len() < steps * classes {
            return Err(VisionError::Inference(
                "recognition output is too small".to_owned(),
            ));
        }
        let (mut text, mut confidences, mut last) = (String::new(), Vec::new(), 0usize);
        for step in 0..steps {
            let row = &v[step * classes..(step + 1) * classes];
            let (idx, p) = row
                .iter()
                .enumerate()
                .fold(
                    (0usize, f32::MIN),
                    |best, (i, &x)| if x > best.1 { (i, x) } else { best },
                );
            if idx != 0 && idx != last {
                text.push_str(if idx <= self.dict.len() {
                    self.dict[idx - 1].as_str()
                } else {
                    " "
                });
                confidences.push(p);
            }
            last = idx;
        }
        let confidence = if confidences.is_empty() {
            0.0
        } else {
            confidences.iter().sum::<f32>() / confidences.len() as f32
        };
        Ok((text.trim().to_string(), confidence.clamp(0.0, 1.0)))
    }
}

/// Merges boxes on the same line that are close to each other, then sorts in reading order.
fn merge_lines(mut rects: Vec<Rect>) -> Vec<Rect> {
    rects.sort_by(|a, b| {
        (a.y0 + a.y1)
            .total_cmp(&(b.y0 + b.y1))
            .then(a.x0.total_cmp(&b.x0))
    });
    // A box can close the gap between two lines found earlier, so repeat until nothing changes.
    // Otherwise a tilted plate could fall into parts that do not count as a plate.
    let mut lines = rects;
    loop {
        let before = lines.len();
        lines = merge_pass(lines);
        if lines.len() == before {
            break;
        }
    }
    // Reading order: rows (boxes overlapping vertically by >= 50 %), then left to right.
    lines.sort_by(|a, b| a.y0.total_cmp(&b.y0));
    let mut rows: Vec<Vec<Rect>> = Vec::new();
    for l in lines {
        match rows.last_mut() {
            Some(row) if row.iter().any(|o| o.v_overlap(&l) >= LINE_MIN_V_OVERLAP) => row.push(l),
            _ => rows.push(vec![l]),
        }
    }
    rows.into_iter()
        .flat_map(|mut row| {
            row.sort_by(|a, b| a.x0.total_cmp(&b.x0));
            row
        })
        .collect()
}

fn merge_pass(rects: Vec<Rect>) -> Vec<Rect> {
    let mut lines: Vec<Rect> = Vec::new();
    for r in rects {
        let target = lines.iter_mut().find(|l| {
            let gap = if r.x0 > l.x1 {
                r.x0 - l.x1
            } else if l.x0 > r.x1 {
                l.x0 - r.x1
            } else {
                0.0
            };
            l.v_overlap(&r) >= LINE_MIN_V_OVERLAP
                && gap <= LINE_MAX_GAP * l.height().max(r.height())
        });
        match target {
            Some(l) => {
                let weight = |x: &Rect| (x.x1 - x.x0) * x.height();
                let (wl, wr) = (weight(l), weight(&r));
                l.score = (l.score * wl + r.score * wr) / (wl + wr).max(1.0);
                l.x0 = l.x0.min(r.x0);
                l.y0 = l.y0.min(r.y0);
                l.x1 = l.x1.max(r.x1);
                l.y1 = l.y1.max(r.y1);
            }
            None => lines.push(r),
        }
    }
    lines
}

fn touches_inner_tile_edge(width: u32, height: u32, tile: Tile, rect: &Rect) -> bool {
    let left = tile.x > 0 && rect.x0 <= EDGE_EPSILON;
    let top = tile.y > 0 && rect.y0 <= EDGE_EPSILON;
    let right = tile.x + tile.width < width && rect.x1 >= tile.width as f32 - EDGE_EPSILON;
    let bottom = tile.y + tile.height < height && rect.y1 >= tile.height as f32 - EDGE_EPSILON;
    left || top || right || bottom
}

fn line_to_region(width: u32, height: u32, tile: Tile, rect: &Rect) -> Option<Region> {
    let left = (tile.x as f32 + rect.x0).floor().clamp(0.0, width as f32) as u32;
    let top = (tile.y as f32 + rect.y0).floor().clamp(0.0, height as f32) as u32;
    let right = (tile.x as f32 + rect.x1).ceil().clamp(0.0, width as f32) as u32;
    let bottom = (tile.y as f32 + rect.y1).ceil().clamp(0.0, height as f32) as u32;
    if right > left && bottom > top {
        Some(Region::new(left, top, right - left, bottom - top))
    } else {
        None
    }
}

impl TextReader for PaddleOcrEngine {
    fn read(&self, image: &ImageData) -> Result<Vec<TextRegion>, VisionError> {
        let (width, height) = (image.width(), image.height());
        if width == 0 || height == 0 {
            return Err(VisionError::EmptyImage);
        }
        let mut passes = Vec::new();
        let mut total_lines = 0usize;
        let tile_list = tiles::tiles(width, height, DET_LONG_SIDE as u32);
        for (index, tile) in tile_list.into_iter().enumerate() {
            let lines = merge_lines(self.detect(image, tile)?);
            total_lines = total_lines.saturating_add(lines.len());
            if total_lines > MAX_LINES {
                return Err(VisionError::TooManyLines { limit: MAX_LINES });
            }
            passes.push((tile, index > 0, lines));
        }
        let mut regions = Vec::new();
        for (tile, is_tile, lines) in passes {
            for line in &lines {
                let (text, confidence) = self.read_line(image, tile, line)?;
                if text.is_empty() {
                    continue;
                }
                let clipped = is_tile && touches_inner_tile_edge(width, height, tile, line);
                if let Some(region) = line_to_region(width, height, tile, line) {
                    regions.push(TextRegion {
                        region,
                        text,
                        confidence,
                        clipped,
                    });
                }
            }
        }
        Ok(regions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // privacy-redaction AC-11: a tilted plate found in three parts stays one line
    #[test]
    fn tilted_parts_form_one_line() {
        let part = |x0: f32, y0: f32, x1: f32| Rect {
            x0,
            y0,
            x1,
            y1: y0 + 20.0,
            score: 0.9,
        };
        let lines = merge_lines(vec![
            part(0.0, 10.0, 30.0),
            part(40.0, 12.0, 70.0),
            part(80.0, 11.0, 130.0),
        ]);
        assert_eq!(lines.len(), 1);
        assert_eq!((lines[0].x0, lines[0].x1), (0.0, 130.0));
    }

    #[test]
    fn dictionary_has_umlauts() {
        let d = load_dictionary(REC_CONFIG).unwrap();
        for c in ["ä", "ö", "ü", "Ä", "Ö", "Ü", "ß", "€"] {
            assert!(d.iter().any(|e| e == c), "{}", c);
        }
    }
}
