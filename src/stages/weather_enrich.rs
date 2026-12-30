use super::ports::{Stage, StageContext, StageError, UtcHour, Weather};
use crate::model::{
    Document, StageId, Status, TimePrecision, WeatherRecord, WeatherStatus, WEATHER_ATTRIBUTION,
    WEATHER_LICENSE, WEATHER_SOURCE, WEATHER_URL,
};
use jiff::Timestamp;

const CAPTURE_SOURCES: [&str; 4] = [
    "exif_datetime_original",
    "exif_datetime_digitized",
    "exif_datetime",
    "xmp_create_date",
];

/// Emoji of a clear night.
pub(crate) const NIGHT_EMOJI: &str = "🌙";

/// The `weather-enrich` stage: adds historical weather at the capture hour.
pub struct WeatherEnrich;

impl Stage for WeatherEnrich {
    fn id(&self) -> StageId {
        StageId::WeatherEnrich
    }

    fn run(&self, doc: &mut Document, ctx: &StageContext) -> Result<(), StageError> {
        if !(ctx.settings.weather || ctx.settings.weather_config.enabled) || ctx.settings.offline {
            doc.set_weather(WeatherRecord::empty(WeatherStatus::Disabled));
            return Ok(());
        }
        let Some((latitude, longitude)) = doc.exact_coordinates() else {
            undetermined(doc, "weather_no_position", "photo has no coordinates");
            return Ok(());
        };
        let (capture_ok, taken_at, utc_offset) = {
            let timeline = doc.timeline();
            let capture_ok = timeline.status == Status::Found
                && timeline.precision == Some(TimePrecision::Second)
                && timeline
                    .source
                    .as_deref()
                    .is_some_and(|source| CAPTURE_SOURCES.contains(&source))
                && timeline.taken_at.is_some();
            (
                capture_ok,
                timeline.taken_at.clone(),
                timeline.utc_offset.clone(),
            )
        };
        if !capture_ok {
            undetermined(
                doc,
                "weather_no_capture_time",
                "capture time from the photo is unavailable",
            );
            return Ok(());
        }
        let Some(utc_offset) = utc_offset else {
            undetermined(doc, "weather_no_timezone", "capture time has no timezone");
            return Ok(());
        };
        let Some(taken_at) = taken_at else {
            undetermined(
                doc,
                "weather_no_capture_time",
                "capture time from the photo is unavailable",
            );
            return Ok(());
        };
        let timestamp = match format!("{taken_at}{utc_offset}").parse::<Timestamp>() {
            Ok(timestamp) => timestamp,
            Err(_) => {
                undetermined(
                    doc,
                    "weather_unavailable",
                    "capture time could not be converted to UTC",
                );
                return Ok(());
            }
        };
        let hour = UtcHour::new(timestamp);
        let hour_json = hour.json_hour();
        if let Some(previous) = matching_previous_weather(doc, &hour_json) {
            doc.set_weather(previous);
            return Ok(());
        }
        let coord = match super::ports::QueryCoord::new(latitude, longitude) {
            Ok(coord) => coord,
            Err(_) => {
                undetermined(doc, "weather_unavailable", "coordinates are invalid");
                return Ok(());
            }
        };
        let Some(service) = ctx.weather else {
            undetermined(doc, "weather_unavailable", "weather service is unavailable");
            return Ok(());
        };
        match service.at(coord, hour) {
            Ok(Some(weather)) if has_measurement(&weather) => {
                doc.set_weather(record_from_weather(&hour_json, weather));
            }
            Ok(_) => {
                undetermined(doc, "weather_unavailable", "no weather data for this hour");
            }
            Err(error) => {
                undetermined(doc, "weather_unavailable", &error.to_string());
            }
        }
        Ok(())
    }
}

fn undetermined(doc: &mut Document, code: &str, message: &str) {
    doc.add_warning(StageId::WeatherEnrich, code, message);
    doc.set_weather(WeatherRecord::empty(WeatherStatus::Undetermined));
}

/// Whether at least one value was measured.
pub(crate) fn has_measurement(weather: &Weather) -> bool {
    weather.temperature_c.is_some()
        || weather.wmo_code.is_some()
        || weather.humidity_percent.is_some()
        || weather.precipitation_mm.is_some()
}

fn matching_previous_weather(doc: &Document, hour_json: &str) -> Option<WeatherRecord> {
    let previous = doc.previous_weather()?;
    if previous.status == WeatherStatus::Found
        && previous.source.as_deref() == Some(WEATHER_SOURCE)
        && previous.hour.as_deref() == Some(hour_json)
    {
        Some(previous.clone())
    } else {
        None
    }
}

/// Builds the published record; texts and attribution come from the program, not from the service.
pub(crate) fn record_from_weather(hour: &str, weather: Weather) -> WeatherRecord {
    let description = weather
        .wmo_code
        .and_then(|code| condition_and_emoji(code, weather.is_day));
    WeatherRecord {
        status: WeatherStatus::Found,
        hour: Some(hour.to_owned()),
        temperature_c: weather.temperature_c.map(round_one),
        condition: description.map(|(condition, _)| condition.to_owned()),
        wmo_code: weather.wmo_code,
        emoji: description.map(|(_, emoji)| emoji.to_owned()),
        humidity_percent: weather.humidity_percent,
        precipitation_mm: weather.precipitation_mm.map(round_one),
        source: Some(WEATHER_SOURCE.to_owned()),
        attribution: Some(WEATHER_ATTRIBUTION.to_owned()),
        url: Some(WEATHER_URL.to_owned()),
        license: Some(WEATHER_LICENSE.to_owned()),
    }
}

fn round_one(value: f64) -> f64 {
    let rounded = (value * 10.0).round() / 10.0;
    if rounded == 0.0 {
        0.0
    } else {
        rounded
    }
}

/// Maps a WMO weather code to its condition and emoji.
pub fn condition_and_emoji(code: u8, is_day: Option<bool>) -> Option<(&'static str, &'static str)> {
    let night = is_day == Some(false);
    match code {
        0 => Some(("Clear sky", if night { NIGHT_EMOJI } else { "☀️" })),
        1 => Some(("Mainly clear", if night { NIGHT_EMOJI } else { "🌤️" })),
        2 => Some(("Partly cloudy", "⛅")),
        3 => Some(("Overcast", "☁️")),
        45 | 48 => Some(("Fog", "🌫️")),
        51 | 53 | 55 => Some(("Drizzle", "🌦️")),
        56 | 57 => Some(("Freezing drizzle", "🌧️")),
        61 | 63 | 65 => Some(("Rain", "🌧️")),
        66 | 67 => Some(("Freezing rain", "🌧️")),
        71 | 73 | 75 => Some(("Snowfall", "❄️")),
        77 => Some(("Snow grains", "❄️")),
        80..=82 => Some(("Rain showers", "🌦️")),
        85 | 86 => Some(("Snow showers", "🌨️")),
        95 => Some(("Thunderstorm", "⛈️")),
        96 | 99 => Some(("Thunderstorm with hail", "⛈️")),
        _ => None,
    }
}
