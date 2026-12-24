//! Cleanup rules shared by metadata extraction and recognized text.

const MAX_VALUE_CHARS: usize = 1024;
pub(crate) const MIN_SERIAL_CHARS: usize = 4;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Cleanup<'a> {
    /// In lower case.
    serials: &'a [String],
    coords: Option<(f64, f64)>,
    gps_decimals: u8,
}

impl<'a> Cleanup<'a> {
    pub(crate) fn new(serials: &'a [String], coords: Option<(f64, f64)>, decimals: u8) -> Self {
        Self {
            serials,
            coords,
            gps_decimals: decimals,
        }
    }
}

pub(crate) fn holds_serial(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("serial") || lower.contains("makernote")
}

pub(crate) fn name_is_dropped(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("gps")
        || lower.contains("latitude")
        || lower.contains("longitude")
        || lower.contains("serial")
        || lower.contains("makernote")
}

fn contains_serial(value: &str, list: &[String]) -> bool {
    let value = value.to_lowercase();
    list.iter().any(|serial| value.contains(serial.as_str()))
}

pub(crate) fn sanitize_text(value: &str, cleanup: &Cleanup<'_>) -> Option<String> {
    if value.is_empty() || value.contains('\0') {
        return None;
    }
    if value.chars().count() > MAX_VALUE_CHARS {
        return None;
    }
    if contains_absolute_path(value) {
        return None;
    }
    if contains_serial(value, cleanup.serials) {
        return None;
    }
    if let Some((latitude, longitude)) = cleanup.coords {
        if reveals_coordinates(value, latitude, longitude, cleanup.gps_decimals) {
            return None;
        }
    }
    Some(value.to_owned())
}

fn contains_absolute_path(value: &str) -> bool {
    if contains_file_url(value) {
        return true;
    }
    let bytes = value.as_bytes();
    for (index, &byte) in bytes.iter().enumerate() {
        if byte == b'\\' {
            let boundary = index == 0 || is_path_boundary(bytes[index - 1]);
            let next = bytes.get(index + 1);
            if next == Some(&b'\\')
                || boundary && next.is_some_and(|next| !next.is_ascii_whitespace())
            {
                return true;
            }
        }
        if byte.is_ascii_alphabetic()
            && index + 2 < bytes.len()
            && bytes[index + 1] == b':'
            && (bytes[index + 2] == b'\\' || bytes[index + 2] == b'/')
            && (index == 0 || is_path_boundary(bytes[index - 1]))
        {
            return true;
        }
    }
    for (index, &byte) in bytes.iter().enumerate() {
        if byte == b'/' {
            let previous_ok = index == 0 || is_path_boundary(bytes[index - 1]);
            let next_ok = index + 1 < bytes.len()
                && !bytes[index + 1].is_ascii_whitespace()
                // The scheme of a web address, not a network path.
                && !(bytes[index + 1] == b'/' && index > 0 && bytes[index - 1] == b':');
            if previous_ok && next_ok {
                return true;
            }
        }
    }
    false
}

fn is_path_boundary(byte: u8) -> bool {
    byte.is_ascii_whitespace() || b"\"'=([{<>,;:|".contains(&byte)
}

fn contains_file_url(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut start = 0usize;
    while let Some(index) = lower[start..].find("file:") {
        let absolute = start + index;
        if file_url_boundary(bytes, absolute) {
            return true;
        }
        start = absolute + 5;
    }
    false
}

fn file_url_boundary(bytes: &[u8], index: usize) -> bool {
    if index == 0 {
        return true;
    }
    let previous = bytes[index - 1];
    !previous.is_ascii_alphanumeric() && previous != b'_' && previous != b'-' && previous != b'/'
}

struct NumberToken {
    value: f64,
    decimals: usize,
}

fn number_tokens(text: &str) -> Vec<NumberToken> {
    let bytes = text.as_bytes();
    let mut tokens = Vec::new();
    let mut index = 0usize;
    while index < bytes.len() {
        let start = index;
        let mut end = index;
        if bytes[end] == b'+' || bytes[end] == b'-' {
            end += 1;
        }
        let digits_start = end;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
        }
        let mut has_digits = end > digits_start;
        let mut decimals = 0usize;
        if end < bytes.len() && bytes[end] == b'.' {
            let dot = end;
            end += 1;
            let fraction_start = end;
            while end < bytes.len() && bytes[end].is_ascii_digit() {
                end += 1;
            }
            decimals = end - fraction_start;
            if end > fraction_start {
                has_digits = true;
            } else {
                end = dot;
            }
        }
        if has_digits {
            let parsed = match std::str::from_utf8(&bytes[start..end]) {
                Ok(number) => number.parse::<f64>().ok(),
                Err(_) => None,
            };
            if let Some(value) = parsed.filter(|value| value.is_finite()) {
                tokens.push(NumberToken { value, decimals });
            }
            index = end;
        } else {
            let length = text[index..].chars().next().map_or(1, char::len_utf8);
            index += length;
        }
    }
    tokens
}

/// Whether `value` holds the latitude or longitude of the photo with more decimal places than
/// configured, also with decimal commas or as degrees, minutes and seconds.
fn reveals_coordinates(value: &str, latitude: f64, longitude: f64, gps_decimals: u8) -> bool {
    let hit = |number: f64| {
        [latitude, longitude]
            .iter()
            .any(|exact| (number.abs() - exact.abs()).abs() <= 0.01)
    };
    let too_precise = |tokens: &[NumberToken]| {
        tokens
            .iter()
            .any(|token| token.decimals > usize::from(gps_decimals) && hit(token.value))
    };
    let whole = |token: &NumberToken| token.decimals == 0;
    let sixtieth = |token: &NumberToken| (0.0..60.0).contains(&token.value);
    // A whole minute is about 0.017 degrees, which is finer than one decimal place.
    let fine_minute = |token: &NumberToken| token.decimals > 0 || gps_decimals < 2;
    let sexagesimal = |tokens: &[NumberToken]| {
        tokens.windows(2).any(|part| {
            whole(&part[0])
                && fine_minute(&part[1])
                && sixtieth(&part[1])
                && hit(part[0].value.abs() + part[1].value / 60.0)
        }) || tokens.windows(3).any(|part| {
            whole(&part[0])
                && whole(&part[1])
                && sixtieth(&part[1])
                && sixtieth(&part[2])
                && hit(part[0].value.abs() + part[1].value / 60.0 + part[2].value / 3600.0)
        })
    };
    // A comma separates two numbers or is a decimal comma; both readings are checked.
    [
        number_tokens(value),
        number_tokens(&value.replace(',', ".")),
    ]
    .iter()
    .any(|tokens| too_precise(tokens) || sexagesimal(tokens))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean(value: &str) -> Option<String> {
        let serials = ["sn-4711".to_owned()];
        let cleanup = Cleanup {
            serials: &serials,
            coords: Some((48.137_29, -11.575_49)),
            gps_decimals: 2,
        };
        sanitize_text(value, &cleanup)
    }

    #[test]
    fn exact_coordinates_are_found_in_any_notation() {
        for value in [
            "48.13729, -11.57549",
            "lat 48.13729 N, 519 m, lon 11.57549 W",
            "48,13729 / 11,57549",
            "48.137",
            "48,8.2374N",
            "48\u{b0} 8,2374' N",
            "48\u{b0} 8' 14.24\" N",
        ] {
            assert_eq!(clean(value), None, "{value}");
        }
        for value in ["48.14, -11.58", "1/250 s", "2026:05:03 14:05:09", "f/2.8"] {
            assert_eq!(clean(value).as_deref(), Some(value));
        }
    }

    #[test]
    fn serials_and_paths_are_dropped() {
        for value in [
            "No. SN-4711",
            "see /srv/x",
            "D:\\x",
            "\\\\host\\x",
            "file:x",
            "no. sn-4711",
            "in //host/x",
            "at \\Users\\x",
        ] {
            assert_eq!(clean(value), None, "{value}");
        }
        assert!(clean("http://ns.adobe.com/xap/1.0/").is_some());
    }

    #[test]
    fn whole_minutes_reveal_more_than_one_decimal() {
        for (gps_decimals, kept) in [(1, false), (2, true)] {
            let cleanup = Cleanup {
                serials: &[],
                coords: Some((48.137_29, 11.575_49)),
                gps_decimals,
            };
            assert_eq!(sanitize_text("48\u{b0} 8' N", &cleanup).is_some(), kept);
        }
    }
}
