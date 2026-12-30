use super::ports::{QueryCoord, Stage, StageContext, StageError, TimezoneError, TimezoneService};
use crate::model::{Document, StageId, Status, TimePrecision, TimelineRecord};
use jiff::civil::{Date, Time};
use jiff::tz::{AmbiguousOffset, Offset, TimeZone, TimeZoneDatabase};
use jiff::Timestamp;

const UNKNOWN_TIMEZONE: &str = "unknown";
const OFFSET_LIMIT_MINUTES: u32 = 14 * 60;
const TIMEZONE_OFFSET_LIMIT_MINUTES: u32 = 23 * 60 + 59;

/// The `timeline` stage: determines the capture time and its source.
pub struct Timeline;

impl Stage for Timeline {
    fn id(&self) -> StageId {
        StageId::Timeline
    }

    fn run(&self, doc: &mut Document, ctx: &StageContext) -> Result<(), StageError> {
        let configured = doc
            .settings()
            .timezone
            .as_deref()
            .and_then(parse_configured_zone);
        let (record, warnings) = resolve(doc, configured.as_ref(), ctx.timezone);
        doc.set_timeline(record);
        for (code, message) in warnings {
            doc.add_warning(StageId::Timeline, code, message);
        }
        Ok(())
    }
}

struct ConfiguredZone {
    label: String,
    zone: TimeZone,
}

struct ParsedXmp {
    date: Date,
    time: Option<Time>,
    offset: Option<Offset>,
}

enum NameTime {
    Local { date: Date, time: Option<Time> },
    Absolute(Timestamp),
}

fn parse_configured_zone(value: &str) -> Option<ConfiguredZone> {
    // Never the database of the system, so that every computer gives the same result.
    let zone = TimeZoneDatabase::bundled()
        .get(value)
        .ok()
        .or_else(|| parse_offset(value, TIMEZONE_OFFSET_LIMIT_MINUTES).map(TimeZone::fixed))?;
    Some(ConfiguredZone {
        label: value.to_owned(),
        zone,
    })
}

fn resolve(
    doc: &Document,
    configured: Option<&ConfiguredZone>,
    service: Option<&dyn TimezoneService>,
) -> (TimelineRecord, Vec<(&'static str, &'static str)>) {
    let mut warnings = Vec::new();
    let coords = doc.exact_coordinates();
    let query_decimals = doc.settings().cache.query_decimals;
    if let Some(record) = resolve_exif_time(
        doc.exif_date_time_original(),
        doc.exif_offset_time_original(),
        "exif_datetime_original",
        configured,
        service,
        coords,
        query_decimals,
        &mut warnings,
    ) {
        return (record, warnings);
    }
    if let Some(record) = resolve_exif_time(
        doc.exif_date_time_digitized(),
        doc.exif_offset_time_digitized(),
        "exif_datetime_digitized",
        configured,
        service,
        coords,
        query_decimals,
        &mut warnings,
    ) {
        return (record, warnings);
    }
    if let Some(record) = resolve_exif_time(
        doc.exif_date_time(),
        doc.exif_offset_time(),
        "exif_datetime",
        configured,
        service,
        coords,
        query_decimals,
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
            service,
            coords,
            query_decimals,
            &mut warnings,
        );
        return (record, warnings);
    }
    if let Some(name_time) = find_name_time(doc.name()) {
        return match name_time {
            NameTime::Local { date, time } => (
                finish_local(
                    "file_name",
                    date,
                    time,
                    None,
                    configured,
                    service,
                    coords,
                    query_decimals,
                    &mut warnings,
                ),
                warnings,
            ),
            NameTime::Absolute(instant) => {
                (resolve_absolute("file_name", instant, configured), warnings)
            }
        };
    }
    if let Some(instant) = doc
        .modified_at()
        .and_then(|time| Timestamp::try_from(time).ok())
    {
        return (
            resolve_absolute("file_modified", instant, configured),
            warnings,
        );
    }
    warnings.push(("time_unavailable", "no valid time source found"));
    (TimelineRecord::empty(Status::Undetermined), warnings)
}

#[expect(
    clippy::too_many_arguments,
    reason = "keeps EXIF source resolution self-contained without coupling to Document"
)]
fn resolve_exif_time(
    value: Option<&str>,
    offset: Option<&str>,
    source: &'static str,
    configured: Option<&ConfiguredZone>,
    service: Option<&dyn TimezoneService>,
    coords: Option<(f64, f64)>,
    query_decimals: u8,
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
        service,
        coords,
        query_decimals,
        warnings,
    ))
}

#[expect(
    clippy::too_many_arguments,
    reason = "keeps local time resolution explicit for own offset, CLI zone and GPS timezone service"
)]
fn finish_local(
    source: &'static str,
    date: Date,
    time: Option<Time>,
    own_offset: Option<Offset>,
    configured: Option<&ConfiguredZone>,
    service: Option<&dyn TimezoneService>,
    coords: Option<(f64, f64)>,
    query_decimals: u8,
    warnings: &mut Vec<(&'static str, &'static str)>,
) -> TimelineRecord {
    let Some(time) = time else {
        return unknown_local_record(source, date.to_string(), TimePrecision::Date);
    };
    let taken_at = format_date_time(date, time);
    if let Some(offset) = own_offset {
        return TimelineRecord {
            status: Status::Found,
            taken_at: Some(taken_at),
            precision: Some(TimePrecision::Second),
            utc_offset: Some(format_offset(offset.seconds())),
            timezone: None,
            timezone_source: None,
            timezone_attribution: None,
            timezone_license: None,
            source: Some(source.to_owned()),
        };
    }
    if let Some(configured) = configured {
        let Some(offset) = resolve_zone_offset(&configured.zone, date, time, warnings) else {
            return unknown_local_record(source, taken_at, TimePrecision::Second);
        };
        return TimelineRecord {
            status: Status::Found,
            taken_at: Some(taken_at),
            precision: Some(TimePrecision::Second),
            utc_offset: Some(format_offset(offset.seconds())),
            timezone: Some(configured.label.clone()),
            timezone_source: Some("cli".to_owned()),
            timezone_attribution: None,
            timezone_license: None,
            source: Some(source.to_owned()),
        };
    }
    if let (Some(service), Some((latitude, longitude))) = (service, coords) {
        let coord = match QueryCoord::rounded(latitude, longitude, query_decimals) {
            Ok(coord) => coord,
            Err(_) => {
                warnings.push(("invalid_coordinates", "coordinates are invalid"));
                return unknown_local_record(source, taken_at, TimePrecision::Second);
            }
        };
        match service.lookup(coord) {
            Ok(Some(lookup)) => {
                let Ok(zone) = TimeZoneDatabase::bundled().get(&lookup.iana) else {
                    warnings.push((
                        "timezone_response",
                        "timezone service returned an unknown IANA timezone",
                    ));
                    return unknown_local_record(source, taken_at, TimePrecision::Second);
                };
                let Some(offset) = resolve_zone_offset(&zone, date, time, warnings) else {
                    return unknown_local_record(source, taken_at, TimePrecision::Second);
                };
                return TimelineRecord {
                    status: Status::Found,
                    taken_at: Some(taken_at),
                    precision: Some(TimePrecision::Second),
                    utc_offset: Some(format_offset(offset.seconds())),
                    timezone: Some(lookup.iana),
                    timezone_source: Some(lookup.source),
                    timezone_attribution: lookup.attribution,
                    timezone_license: lookup.license,
                    source: Some(source.to_owned()),
                };
            }
            Ok(None) => return unknown_local_record(source, taken_at, TimePrecision::Second),
            Err(error) => {
                warnings.push((timezone_error_code(&error), timezone_error_message(&error)));
                return unknown_local_record(source, taken_at, TimePrecision::Second);
            }
        }
    }
    unknown_local_record(source, taken_at, TimePrecision::Second)
}

fn resolve_zone_offset(
    zone: &TimeZone,
    date: Date,
    time: Time,
    warnings: &mut Vec<(&'static str, &'static str)>,
) -> Option<Offset> {
    let local = date.to_datetime(time);
    match zone.to_ambiguous_timestamp(local).offset() {
        AmbiguousOffset::Unambiguous { offset } => Some(offset),
        // The clock shows this time twice; the earlier one counts.
        AmbiguousOffset::Fold { before, .. } => Some(before),
        AmbiguousOffset::Gap { .. } => {
            warnings.push((
                "nonexistent_local_time",
                "local time does not exist in the configured timezone",
            ));
            None
        }
    }
}

fn timezone_error_code(error: &TimezoneError) -> &'static str {
    match error {
        TimezoneError::InvalidCoordinates => "invalid_coordinates",
        TimezoneError::Unconfigured(_) => "timezone_unconfigured",
        TimezoneError::Request(_) => "timezone_error",
        TimezoneError::Response(_) => "timezone_response",
        TimezoneError::Unavailable(_) => "timezone_unavailable",
        TimezoneError::LimitReached => "timezone_limit",
        TimezoneError::Blocked(_) => "timezone_blocked",
    }
}

fn timezone_error_message(error: &TimezoneError) -> &'static str {
    match error {
        TimezoneError::InvalidCoordinates => "coordinates are invalid",
        TimezoneError::Unconfigured(_) => "timezone service is missing required credentials",
        TimezoneError::Request(_) => "timezone request failed",
        TimezoneError::Response(_) => "timezone response is invalid",
        TimezoneError::Unavailable(_) => "timezone service is unavailable",
        TimezoneError::LimitReached => "timezone daily limit reached",
        TimezoneError::Blocked(_) => "timezone service refused further requests",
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
        timezone_source: None,
        timezone_attribution: None,
        timezone_license: None,
        source: Some(source.to_owned()),
    }
}

fn resolve_absolute(
    source: &'static str,
    instant: Timestamp,
    configured: Option<&ConfiguredZone>,
) -> TimelineRecord {
    let offset = configured.map_or(Offset::UTC, |configured| configured.zone.to_offset(instant));
    let local = offset.to_datetime(instant);
    TimelineRecord {
        status: Status::Found,
        taken_at: Some(format_date_time(local.date(), local.time())),
        precision: Some(TimePrecision::Second),
        utc_offset: Some(format_offset(offset.seconds())),
        timezone: configured.map(|configured| configured.label.clone()),
        timezone_source: configured.map(|_| "cli".to_owned()),
        timezone_attribution: None,
        timezone_license: None,
        source: Some(source.to_owned()),
    }
}

fn format_date_time(date: Date, time: Time) -> String {
    format!("{date}T{}", time.strftime("%H:%M:%S"))
}

fn new_date(year: u32, month: u32, day: u32) -> Option<Date> {
    if year == 0 {
        return None;
    }
    Date::new(
        year.try_into().ok()?,
        month.try_into().ok()?,
        day.try_into().ok()?,
    )
    .ok()
}

fn new_time(hour: u32, minute: u32, second: u32) -> Option<Time> {
    Time::new(
        hour.try_into().ok()?,
        minute.try_into().ok()?,
        second.try_into().ok()?,
        0,
    )
    .ok()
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

fn parse_exif(value: &str) -> Option<(Date, Time)> {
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
    let date = new_date(year, month, day)?;
    let time = new_time(hour, minute, second)?;
    Some((date, time))
}

fn parse_offset(value: &str, limit_minutes: u32) -> Option<Offset> {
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
    Offset::from_seconds(sign * seconds).ok()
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
    let date = new_date(year, month, day)?;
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
    let time = new_time(hour, minute, second)?;
    let offset = if pos == bytes.len() {
        None
    } else if pos + 1 == bytes.len() && bytes.get(pos) == Some(&b'Z') {
        Some(Offset::UTC)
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

fn parse_name_date(bytes: &[u8], start: usize) -> Option<Date> {
    if bytes.get(start + 4) != Some(&b'-') || bytes.get(start + 7) != Some(&b'-') {
        return None;
    }
    let year = parse_digits(bytes, start, 4)?;
    let month = parse_digits(bytes, start + 5, 2)?;
    let day = parse_digits(bytes, start + 8, 2)?;
    new_date(year, month, day)
}

fn parse_name_datetime_at(bytes: &[u8], start: usize) -> Option<(Date, Time)> {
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
    let time = new_time(hour, minute, second)?;
    Some((date, time))
}

fn parse_name_date_at(bytes: &[u8], start: usize) -> Option<Date> {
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

fn unix_millis_to_datetime(millis: i64) -> Option<Timestamp> {
    let instant = Timestamp::from_millisecond(millis).ok()?;
    let year = Offset::UTC.to_datetime(instant).year();
    if (2000..=2099).contains(&year) {
        Some(instant)
    } else {
        None
    }
}
