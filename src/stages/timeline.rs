use super::ports::{Stage, StageContext, StageError};
use crate::model::{Document, StageId, Status, TimePrecision, TimelineRecord};
use chrono::{
    DateTime, Datelike, FixedOffset, LocalResult, NaiveDate, NaiveTime, Offset, TimeZone, Utc,
};
use chrono_tz::Tz;
use std::time::{SystemTime, UNIX_EPOCH};

const UNKNOWN_TIMEZONE: &str = "unknown";
const OFFSET_LIMIT_MINUTES: u32 = 14 * 60;
const TIMEZONE_OFFSET_LIMIT_MINUTES: u32 = 23 * 60 + 59;

/// The `timeline` stage: determines the capture time and its source.
pub struct Timeline;

impl Stage for Timeline {
    fn id(&self) -> StageId {
        StageId::Timeline
    }

    fn run(&self, doc: &mut Document, _ctx: &StageContext) -> Result<(), StageError> {
        let configured = doc
            .settings()
            .timezone
            .as_deref()
            .and_then(parse_configured_zone);
        let (record, warnings) = resolve(doc, configured.as_ref());
        doc.set_timeline(record);
        for (code, message) in warnings {
            doc.add_warning(StageId::Timeline, code, message);
        }
        Ok(())
    }
}

enum ZoneKind {
    Named(Tz),
    Fixed(FixedOffset),
}

struct ConfiguredZone {
    label: String,
    kind: ZoneKind,
}

struct ParsedXmp {
    date: NaiveDate,
    time: Option<NaiveTime>,
    offset: Option<FixedOffset>,
}

enum NameTime {
    Local {
        date: NaiveDate,
        time: Option<NaiveTime>,
    },
    Absolute(DateTime<Utc>),
}

fn parse_configured_zone(value: &str) -> Option<ConfiguredZone> {
    if value == "UTC" {
        return Some(ConfiguredZone {
            label: value.to_owned(),
            kind: ZoneKind::Named(Tz::UTC),
        });
    }
    if let Ok(zone) = value.parse::<Tz>() {
        return Some(ConfiguredZone {
            label: value.to_owned(),
            kind: ZoneKind::Named(zone),
        });
    }
    if let Some(offset) = parse_offset(value, TIMEZONE_OFFSET_LIMIT_MINUTES) {
        return Some(ConfiguredZone {
            label: value.to_owned(),
            kind: ZoneKind::Fixed(offset),
        });
    }
    None
}

fn resolve(
    doc: &Document,
    configured: Option<&ConfiguredZone>,
) -> (TimelineRecord, Vec<(&'static str, &'static str)>) {
    let mut warnings = Vec::new();
    if let Some(record) = resolve_exif_time(
        doc.exif_date_time_original(),
        doc.exif_offset_time_original(),
        "exif_datetime_original",
        configured,
        &mut warnings,
    ) {
        return (record, warnings);
    }
    if let Some(record) = resolve_exif_time(
        doc.exif_date_time_digitized(),
        doc.exif_offset_time_digitized(),
        "exif_datetime_digitized",
        configured,
        &mut warnings,
    ) {
        return (record, warnings);
    }
    if let Some(record) = resolve_exif_time(
        doc.exif_date_time(),
        doc.exif_offset_time(),
        "exif_datetime",
        configured,
        &mut warnings,
    ) {
        return (record, warnings);
    }
    if let Some(parsed) = doc.xmp_create_date().map(str::trim).and_then(parse_xmp) {
        let record = finish_local(
            "xmp_create_date",
            parsed.date,
            parsed.time,
            parsed.offset,
            configured,
            &mut warnings,
        );
        return (record, warnings);
    }
    if let Some(name_time) = find_name_time(doc.name()) {
        return match name_time {
            NameTime::Local { date, time } => (
                finish_local("file_name", date, time, None, configured, &mut warnings),
                warnings,
            ),
            NameTime::Absolute(instant) => {
                (resolve_absolute("file_name", instant, configured), warnings)
            }
        };
    }
    if let Some(instant) = doc.modified_at().and_then(system_time_to_utc) {
        return (
            resolve_absolute("file_modified", instant, configured),
            warnings,
        );
    }
    warnings.push(("time_unavailable", "no valid time source found"));
    (TimelineRecord::empty(Status::Undetermined), warnings)
}

fn resolve_exif_time(
    value: Option<&str>,
    offset: Option<&str>,
    source: &'static str,
    configured: Option<&ConfiguredZone>,
    warnings: &mut Vec<(&'static str, &'static str)>,
) -> Option<TimelineRecord> {
    let (date, time) = parse_exif(value?.trim())?;
    let own_offset = offset.and_then(|value| parse_offset(value.trim(), OFFSET_LIMIT_MINUTES));
    Some(finish_local(
        source,
        date,
        Some(time),
        own_offset,
        configured,
        warnings,
    ))
}

fn finish_local(
    source: &'static str,
    date: NaiveDate,
    time: Option<NaiveTime>,
    own_offset: Option<FixedOffset>,
    configured: Option<&ConfiguredZone>,
    warnings: &mut Vec<(&'static str, &'static str)>,
) -> TimelineRecord {
    let precision = if time.is_some() {
        TimePrecision::Second
    } else {
        TimePrecision::Date
    };
    let taken_at = match time {
        Some(time) => format_date_time(date, time),
        None => date.format("%Y-%m-%d").to_string(),
    };
    let Some(time) = time else {
        return TimelineRecord {
            status: Status::Found,
            taken_at: Some(taken_at),
            precision: Some(TimePrecision::Date),
            utc_offset: None,
            timezone: Some(UNKNOWN_TIMEZONE.to_owned()),
            source: Some(source.to_owned()),
        };
    };
    if let Some(offset) = own_offset {
        return TimelineRecord {
            status: Status::Found,
            taken_at: Some(taken_at),
            precision: Some(precision),
            utc_offset: Some(format_offset(offset.local_minus_utc())),
            timezone: None,
            source: Some(source.to_owned()),
        };
    }
    let Some(configured) = configured else {
        return unknown_local_record(source, taken_at, precision);
    };
    let naive = date.and_time(time);
    match &configured.kind {
        ZoneKind::Named(zone) => match zone.from_local_datetime(&naive) {
            LocalResult::Single(local) => TimelineRecord {
                status: Status::Found,
                taken_at: Some(taken_at),
                precision: Some(precision),
                utc_offset: Some(format_offset(local.offset().fix().local_minus_utc())),
                timezone: Some(configured.label.clone()),
                source: Some(source.to_owned()),
            },
            LocalResult::Ambiguous(first, second) => {
                let local = if first <= second { first } else { second };
                TimelineRecord {
                    status: Status::Found,
                    taken_at: Some(taken_at),
                    precision: Some(precision),
                    utc_offset: Some(format_offset(local.offset().fix().local_minus_utc())),
                    timezone: Some(configured.label.clone()),
                    source: Some(source.to_owned()),
                }
            }
            LocalResult::None => {
                warnings.push((
                    "nonexistent_local_time",
                    "local time does not exist in the configured timezone",
                ));
                unknown_local_record(source, taken_at, precision)
            }
        },
        ZoneKind::Fixed(offset) => TimelineRecord {
            status: Status::Found,
            taken_at: Some(taken_at),
            precision: Some(precision),
            utc_offset: Some(format_offset(offset.local_minus_utc())),
            timezone: Some(configured.label.clone()),
            source: Some(source.to_owned()),
        },
    }
}

fn unknown_local_record(
    source: &'static str,
    taken_at: String,
    precision: TimePrecision,
) -> TimelineRecord {
    TimelineRecord {
        status: Status::Found,
        taken_at: Some(taken_at),
        precision: Some(precision),
        utc_offset: None,
        timezone: Some(UNKNOWN_TIMEZONE.to_owned()),
        source: Some(source.to_owned()),
    }
}

fn resolve_absolute(
    source: &'static str,
    instant: DateTime<Utc>,
    configured: Option<&ConfiguredZone>,
) -> TimelineRecord {
    let (date, time, offset_seconds, timezone) = match configured {
        Some(ConfiguredZone {
            label,
            kind: ZoneKind::Named(zone),
        }) => {
            let local = instant.with_timezone(zone);
            (
                local.date_naive(),
                local.time(),
                local.offset().fix().local_minus_utc(),
                Some(label.clone()),
            )
        }
        Some(ConfiguredZone {
            label,
            kind: ZoneKind::Fixed(offset),
        }) => {
            let local = instant.with_timezone(offset);
            (
                local.date_naive(),
                local.time(),
                local.offset().fix().local_minus_utc(),
                Some(label.clone()),
            )
        }
        None => (instant.date_naive(), instant.time(), 0, None),
    };
    TimelineRecord {
        status: Status::Found,
        taken_at: Some(format_date_time(date, time)),
        precision: Some(TimePrecision::Second),
        utc_offset: Some(format_offset(offset_seconds)),
        timezone,
        source: Some(source.to_owned()),
    }
}

fn format_date_time(date: NaiveDate, time: NaiveTime) -> String {
    format!("{}T{}", date.format("%Y-%m-%d"), time.format("%H:%M:%S"))
}

fn format_offset(seconds: i32) -> String {
    let sign = if seconds < 0 { '-' } else { '+' };
    let absolute = seconds.unsigned_abs();
    let hours = absolute / 3600;
    let minutes = (absolute % 3600) / 60;
    format!("{sign}{hours:02}:{minutes:02}")
}

fn parse_digits(bytes: &[u8], start: usize, len: usize) -> Option<u32> {
    let end = start.checked_add(len)?;
    let mut value = 0u32;
    for byte in bytes.get(start..end)? {
        let digit = *byte;
        if !digit.is_ascii_digit() {
            return None;
        }
        value = value
            .checked_mul(10)?
            .checked_add(u32::from(digit - b'0'))?;
    }
    Some(value)
}

fn parse_exif(value: &str) -> Option<(NaiveDate, NaiveTime)> {
    if !value.is_ascii() {
        return None;
    }
    let bytes = value.as_bytes();
    if bytes.len() != 19 {
        return None;
    }
    if bytes.get(4) != Some(&b':')
        || bytes.get(7) != Some(&b':')
        || bytes.get(10) != Some(&b' ')
        || bytes.get(13) != Some(&b':')
        || bytes.get(16) != Some(&b':')
    {
        return None;
    }
    let year = parse_digits(bytes, 0, 4)?;
    let month = parse_digits(bytes, 5, 2)?;
    let day = parse_digits(bytes, 8, 2)?;
    let hour = parse_digits(bytes, 11, 2)?;
    let minute = parse_digits(bytes, 14, 2)?;
    let second = parse_digits(bytes, 17, 2)?;
    if year == 0 {
        return None;
    }
    let date = NaiveDate::from_ymd_opt(i32::try_from(year).ok()?, month, day)?;
    let time = NaiveTime::from_hms_opt(hour, minute, second)?;
    Some((date, time))
}

fn parse_offset(value: &str, limit_minutes: u32) -> Option<FixedOffset> {
    if !value.is_ascii() {
        return None;
    }
    let bytes = value.as_bytes();
    if bytes.len() != 6 || bytes.get(3) != Some(&b':') {
        return None;
    }
    let sign = match bytes.first().copied()? {
        b'+' => 1i32,
        b'-' => -1i32,
        _ => return None,
    };
    let hours = parse_digits(bytes, 1, 2)?;
    let minutes = parse_digits(bytes, 4, 2)?;
    if minutes >= 60 {
        return None;
    }
    let total_minutes = hours.checked_mul(60)?.checked_add(minutes)?;
    if total_minutes > limit_minutes {
        return None;
    }
    let seconds = i32::try_from(total_minutes.checked_mul(60)?).ok()?;
    FixedOffset::east_opt(sign * seconds)
}

fn parse_xmp(value: &str) -> Option<ParsedXmp> {
    if !value.is_ascii() {
        return None;
    }
    let bytes = value.as_bytes();
    if bytes.len() < 10 {
        return None;
    }
    if bytes.get(4) != Some(&b'-') || bytes.get(7) != Some(&b'-') {
        return None;
    }
    let year = parse_digits(bytes, 0, 4)?;
    let month = parse_digits(bytes, 5, 2)?;
    let day = parse_digits(bytes, 8, 2)?;
    if year == 0 {
        return None;
    }
    let date = NaiveDate::from_ymd_opt(i32::try_from(year).ok()?, month, day)?;
    if bytes.len() == 10 {
        return Some(ParsedXmp {
            date,
            time: None,
            offset: None,
        });
    }
    if bytes.get(10) != Some(&b'T') {
        return None;
    }
    if bytes.len() < 16 || bytes.get(13) != Some(&b':') {
        return None;
    }
    let hour = parse_digits(bytes, 11, 2)?;
    let minute = parse_digits(bytes, 14, 2)?;
    let mut pos = 16usize;
    let mut second = 0u32;
    if bytes.get(pos) == Some(&b':') {
        if bytes.len() < pos + 3 {
            return None;
        }
        second = parse_digits(bytes, pos + 1, 2)?;
        pos += 3;
        if bytes.get(pos) == Some(&b'.') {
            pos += 1;
            let fraction_start = pos;
            while bytes.get(pos).is_some_and(|byte| byte.is_ascii_digit()) {
                pos += 1;
            }
            if pos == fraction_start {
                return None;
            }
        }
    }
    let time = NaiveTime::from_hms_opt(hour, minute, second)?;
    let offset = if pos == bytes.len() {
        None
    } else if pos + 1 == bytes.len() && bytes.get(pos) == Some(&b'Z') {
        Some(FixedOffset::east_opt(0)?)
    } else {
        let rest = value.get(pos..)?;
        Some(parse_offset(rest, OFFSET_LIMIT_MINUTES)?)
    };
    Some(ParsedXmp {
        date,
        time: Some(time),
        offset,
    })
}

fn boundary_ok(bytes: &[u8], start: usize, len: usize) -> bool {
    let Some(end) = start.checked_add(len) else {
        return false;
    };
    if end > bytes.len() {
        return false;
    }
    let before = start == 0
        || !bytes
            .get(start - 1)
            .is_some_and(|byte| byte.is_ascii_digit());
    let after = end == bytes.len() || !bytes.get(end).is_some_and(|byte| byte.is_ascii_digit());
    before && after
}

fn parse_name_date(bytes: &[u8], start: usize) -> Option<NaiveDate> {
    if bytes.get(start + 4) != Some(&b'-') || bytes.get(start + 7) != Some(&b'-') {
        return None;
    }
    let year = parse_digits(bytes, start, 4)?;
    let month = parse_digits(bytes, start + 5, 2)?;
    let day = parse_digits(bytes, start + 8, 2)?;
    if year == 0 {
        return None;
    }
    NaiveDate::from_ymd_opt(i32::try_from(year).ok()?, month, day)
}

fn parse_name_datetime_at(bytes: &[u8], start: usize) -> Option<(NaiveDate, NaiveTime)> {
    if !boundary_ok(bytes, start, 17) {
        return None;
    }
    if bytes.get(start + 10) != Some(&b'_') {
        return None;
    }
    let date = parse_name_date(bytes, start)?;
    let hour = parse_digits(bytes, start + 11, 2)?;
    let minute = parse_digits(bytes, start + 13, 2)?;
    let second = parse_digits(bytes, start + 15, 2)?;
    let time = NaiveTime::from_hms_opt(hour, minute, second)?;
    Some((date, time))
}

fn parse_name_date_at(bytes: &[u8], start: usize) -> Option<NaiveDate> {
    if !boundary_ok(bytes, start, 10) {
        return None;
    }
    parse_name_date(bytes, start)
}

fn find_name_time(name: &str) -> Option<NameTime> {
    let bytes = name.as_bytes();
    for start in 0..bytes.len() {
        if let Some((date, time)) = parse_name_datetime_at(bytes, start) {
            return Some(NameTime::Local {
                date,
                time: Some(time),
            });
        }
    }
    for start in 0..bytes.len() {
        if let Some(date) = parse_name_date_at(bytes, start) {
            return Some(NameTime::Local { date, time: None });
        }
    }
    let mut index = 0usize;
    while index < bytes.len() {
        let Some(byte) = bytes.get(index).copied() else {
            break;
        };
        if !byte.is_ascii_digit() {
            index += 1;
            continue;
        }
        let start = index;
        while bytes.get(index).is_some_and(|byte| byte.is_ascii_digit()) {
            index += 1;
        }
        if index - start == 13 {
            let Some(run) = bytes.get(start..index) else {
                continue;
            };
            let mut millis = 0i64;
            for &digit in run {
                millis = millis * 10 + i64::from(digit - b'0');
            }
            if let Some(instant) = unix_millis_to_datetime(millis) {
                return Some(NameTime::Absolute(instant));
            }
        }
    }
    None
}

fn unix_millis_to_datetime(millis: i64) -> Option<DateTime<Utc>> {
    let instant = DateTime::<Utc>::from_timestamp_millis(millis)?;
    let year = instant.year();
    if (2000..=2099).contains(&year) {
        Some(instant)
    } else {
        None
    }
}

fn system_time_to_utc(time: SystemTime) -> Option<DateTime<Utc>> {
    match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => {
            let seconds = i64::try_from(duration.as_secs()).ok()?;
            DateTime::<Utc>::from_timestamp(seconds, duration.subsec_nanos())
        }
        Err(error) => {
            let duration = error.duration();
            let seconds = i64::try_from(duration.as_secs()).ok()?;
            let nanos = duration.subsec_nanos();
            if nanos == 0 {
                DateTime::<Utc>::from_timestamp(-seconds, 0)
            } else {
                DateTime::<Utc>::from_timestamp(-seconds - 1, 1_000_000_000 - nanos)
            }
        }
    }
}
