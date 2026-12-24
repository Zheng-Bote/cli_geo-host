use super::ports::{Region, Stage, StageContext, StageError, TextRegion};
use crate::model::cleanup::{sanitize_text, Cleanup};
use crate::model::{Document, StageId, Status};
use std::cmp::Ordering;

/// Maximum number of text items written to JSON.
pub const MAX_ITEMS: usize = 200;
/// Maximum number of characters per text item.
pub const MAX_ITEM_CHARS: usize = 200;

/// Texts read with less confidence are noise, such as single letters in foliage. Plates are found in
/// every reading, however uncertain.
pub const MIN_TEXT_CONFIDENCE: f32 = 0.5;

/// The `ocr-text` stage: reads text lines, finds plates and cleans publishable texts.
pub struct OcrText;

impl Stage for OcrText {
    fn id(&self) -> StageId {
        StageId::OcrText
    }

    fn run(&self, doc: &mut Document, ctx: &StageContext) -> Result<(), StageError> {
        let Some(image) = doc.working_image() else {
            return Err(StageError::new(
                StageId::OcrText,
                "no working image is available",
            ));
        };
        let readings = match ctx.text.read(image) {
            Ok(readings) => readings,
            Err(_) => {
                doc.set_text(Status::Undetermined, Vec::new());
                doc.set_plates(Status::Undetermined, Vec::new());
                doc.add_warning(
                    StageId::OcrText,
                    "text_unavailable",
                    "text recognition failed",
                );
                return Ok(());
            }
        };
        let (text_status, items, plate_regions, limited) = {
            let cleanup = Cleanup::new(
                doc.serials(),
                doc.exact_coordinates(),
                doc.settings().gps_decimals,
            );
            let groups = group_readings(&readings);
            let mut items_with_region = Vec::new();
            let mut plate_regions = Vec::new();
            let mut text_status = Status::None;
            for group in groups {
                let mut region = readings[group[0]].region;
                for &index in &group[1..] {
                    region = region.union(&readings[index].region);
                }
                if group.iter().any(|&index| is_plate(&readings[index].text)) {
                    plate_regions.push(region);
                    text_status = Status::Found;
                    continue;
                }
                let chosen = &readings[choose_reading(&readings, &group)];
                if chosen.confidence < MIN_TEXT_CONFIDENCE {
                    continue;
                }
                text_status = Status::Found;
                if let Some(text) = sanitize_text(&chosen.text, &cleanup) {
                    items_with_region.push((region, text));
                }
            }
            let items_with_region = in_reading_order(items_with_region);
            let mut limited = false;
            let mut items = Vec::new();
            for (_, text) in items_with_region {
                if items.len() >= MAX_ITEMS {
                    limited = true;
                    continue;
                }
                let text = if text.chars().count() > MAX_ITEM_CHARS {
                    limited = true;
                    text.chars().take(MAX_ITEM_CHARS).collect()
                } else {
                    text
                };
                items.push(text);
            }
            (text_status, items, plate_regions, limited)
        };

        if limited {
            doc.add_warning(
                StageId::OcrText,
                "text_limit",
                "recognized text was limited to 200 items of 200 characters",
            );
        }
        let plate_status = if plate_regions.is_empty() {
            Status::None
        } else {
            Status::Found
        };
        doc.set_text(text_status, items);
        doc.set_plates(plate_status, plate_regions);
        Ok(())
    }
}

/// Rows from top to bottom, each from left to right. Texts share a row if they overlap vertically
/// by at least half of the lower one.
fn in_reading_order(mut items: Vec<(Region, String)>) -> Vec<(Region, String)> {
    items.sort_by_key(|(region, _)| (region.y, region.x));
    let mut rows: Vec<Vec<(Region, String)>> = Vec::new();
    for item in items {
        let same_row = |other: &(Region, String)| {
            let top = other.0.y.max(item.0.y);
            let bottom = other.0.bottom().min(item.0.bottom());
            bottom.saturating_sub(top) * 2 >= other.0.height.min(item.0.height)
        };
        match rows.last_mut() {
            Some(row) if row.first().is_some_and(same_row) => row.push(item),
            _ => rows.push(vec![item]),
        }
    }
    for row in &mut rows {
        row.sort_by_key(|(region, _)| region.x);
    }
    rows.into_iter().flatten().collect()
}

/// Whether `text` counts as a licence plate under the PRD rule.
pub fn is_plate(text: &str) -> bool {
    if plate_candidate(text) {
        return true;
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    for (start, word) in words.iter().enumerate() {
        if word.chars().any(char::is_lowercase) {
            continue;
        }
        let mut count = 0usize;
        let mut has_letter = false;
        let mut has_digit = false;
        for next in &words[start..] {
            if next.chars().any(char::is_lowercase) {
                break;
            }
            for ch in next.chars().filter(|ch| ch.is_alphanumeric()) {
                count += 1;
                has_letter |= ch.is_alphabetic();
                has_digit |= ch.is_ascii_digit();
            }
            if count > 10 {
                break;
            }
            if (3..=10).contains(&count) && has_letter && has_digit {
                return true;
            }
        }
    }
    false
}

fn plate_candidate(text: &str) -> bool {
    let mut count = 0usize;
    let mut has_letter = false;
    let mut has_digit = false;
    for ch in text.chars().filter(|ch| ch.is_alphanumeric()) {
        count += 1;
        has_letter |= ch.is_alphabetic();
        has_digit |= ch.is_ascii_digit();
    }
    (3..=10).contains(&count) && has_letter && has_digit
}

fn same_location(a: &Region, b: &Region) -> bool {
    let Some(overlap) = a.intersection(b) else {
        return false;
    };
    let smaller = a.area().min(b.area());
    smaller > 0 && overlap.area().saturating_mul(2) >= smaller
}

fn find_root(parent: &mut [usize], mut index: usize) -> usize {
    while parent[index] != index {
        parent[index] = parent[parent[index]];
        index = parent[index];
    }
    index
}

fn group_readings(readings: &[TextRegion]) -> Vec<Vec<usize>> {
    let count = readings.len();
    let mut parent: Vec<usize> = (0..count).collect();
    for i in 0..count {
        for j in 0..i {
            if same_location(&readings[i].region, &readings[j].region) {
                let root_i = find_root(&mut parent, i);
                let root_j = find_root(&mut parent, j);
                if root_i != root_j {
                    parent[root_i] = root_j;
                }
            }
        }
    }
    let mut roots: Vec<usize> = Vec::new();
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for index in 0..count {
        let root = find_root(&mut parent, index);
        if let Some(position) = roots.iter().position(|&existing| existing == root) {
            groups[position].push(index);
        } else {
            roots.push(root);
            groups.push(vec![index]);
        }
    }
    groups
}

fn choose_reading(readings: &[TextRegion], group: &[usize]) -> usize {
    let unclipped: Vec<usize> = group
        .iter()
        .copied()
        .filter(|&index| !readings[index].clipped)
        .collect();
    let candidates = if unclipped.is_empty() {
        group
    } else {
        unclipped.as_slice()
    };
    let mut best = candidates[0];
    for &index in &candidates[1..] {
        let ordering = readings[index]
            .confidence
            .total_cmp(&readings[best].confidence);
        if ordering == Ordering::Greater || (ordering == Ordering::Equal && index < best) {
            best = index;
        }
    }
    best
}
