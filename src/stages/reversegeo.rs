use super::gazetteer::{self, Gazetteer};
use super::ports::{PlaceError, QueryCoord, ServicePlace, Stage, StageContext, StageError};
use crate::model::{join_address_parts, Document, PlaceRecord, StageId, Status};

const MAX_DISTANCE_KM: f64 = 25.0;
const GEONAMES_SOURCE: &str = "geonames";
const GEONAMES_ATTRIBUTION: &str = "GeoNames";
const GEONAMES_LICENSE: &str = "CC BY 4.0";
const OSM_SOURCE: &str = "openstreetmap";
const OSM_ATTRIBUTION: &str = "© OpenStreetMap contributors";
const OSM_LICENSE: &str = "ODbL";

/// The `reversegeo` stage: resolves place names from embedded data or the online service.
pub struct ReverseGeo;

impl Stage for ReverseGeo {
    fn id(&self) -> StageId {
        StageId::ReverseGeo
    }

    fn run(&self, doc: &mut Document, ctx: &StageContext) -> Result<(), StageError> {
        let Some((latitude, longitude)) = doc.exact_coordinates() else {
            let location_status = doc.location_status();
            if location_status == Status::Undetermined {
                doc.add_warning(
                    StageId::ReverseGeo,
                    "location_unavailable",
                    "location could not be determined",
                );
            }
            let status = if location_status == Status::None {
                Status::None
            } else {
                Status::Undetermined
            };
            doc.set_place(PlaceRecord::empty(status));
            return Ok(());
        };

        match Gazetteer::parse(gazetteer::PLACES) {
            Ok(gazetteer) => {
                if let Some((found, _)) = gazetteer.nearest(latitude, longitude, MAX_DISTANCE_KM) {
                    doc.set_place(record_from_gazetteer(found));
                    return Ok(());
                }
            }
            Err(_) => doc.add_warning(
                StageId::ReverseGeo,
                "gazetteer_unreadable",
                "embedded place data could not be read",
            ),
        }

        let previous = doc.previous_place().cloned();
        if let Some(mut place) = previous {
            if place.status == Status::Found {
                if place.address_english.is_none() {
                    place.address_english = join_address_parts(&[
                        place.city.as_deref(),
                        place.region.as_deref(),
                        place.country.as_deref(),
                    ]);
                }
                if place.address_local.is_none() {
                    place.address_local = join_address_parts(&[
                        place.local_city.as_deref(),
                        place.local_region.as_deref(),
                        place.local_country.as_deref(),
                    ]);
                }
            }
            doc.set_place(place);
            return Ok(());
        }

        let coord =
            match QueryCoord::rounded(latitude, longitude, doc.settings().cache.query_decimals) {
                Ok(coord) => coord,
                Err(error) => {
                    doc.add_warning(
                        StageId::ReverseGeo,
                        place_error_code(&error),
                        place_error_message(&error),
                    );
                    doc.set_place(PlaceRecord::empty(Status::Undetermined));
                    return Ok(());
                }
            };
        let Some(service) = ctx.places else {
            doc.add_warning(
                StageId::ReverseGeo,
                "offline",
                "no embedded place found and online lookup is disabled",
            );
            doc.set_place(PlaceRecord::empty(Status::Undetermined));
            return Ok(());
        };
        match service.reverse(coord) {
            Ok(Some(service_place)) => {
                if service_place_has_names(&service_place) {
                    doc.set_place(record_from_service(Status::Found, Some(service_place)));
                } else {
                    doc.set_place(record_from_service(Status::None, None));
                }
            }
            Ok(None) => doc.set_place(record_from_service(Status::None, None)),
            Err(error) => {
                doc.add_warning(
                    StageId::ReverseGeo,
                    place_error_code(&error),
                    place_error_message(&error),
                );
                doc.set_place(PlaceRecord::empty(Status::Undetermined));
            }
        }
        Ok(())
    }
}

fn record_from_gazetteer(place: gazetteer::Place<'_>) -> PlaceRecord {
    let country = place.country_name().map(str::to_owned);
    let region = place.region().map(str::to_owned);
    let city = place.city().map(str::to_owned);
    let local_country = place.local_country().map(str::to_owned);
    let local_region = place.local_region().map(str::to_owned);
    let local_city = place.local_city().map(str::to_owned);
    let address_english =
        join_address_parts(&[city.as_deref(), region.as_deref(), country.as_deref()]);
    let address_local = join_address_parts(&[
        local_city.as_deref(),
        local_region.as_deref(),
        local_country.as_deref(),
    ]);
    PlaceRecord {
        status: Status::Found,
        source: Some(GEONAMES_SOURCE.to_owned()),
        attribution: Some(GEONAMES_ATTRIBUTION.to_owned()),
        license: Some(GEONAMES_LICENSE.to_owned()),
        country_code: place.country_code().map(str::to_owned),
        country,
        region,
        city,
        county: place.county().map(str::to_owned),
        local_country,
        local_region,
        local_city,
        local_language: place.local_language().map(str::to_owned),
        address_english,
        address_local,
    }
}

fn non_empty(value: Option<String>) -> Option<String> {
    value.filter(|text| !text.is_empty())
}

fn record_from_service(status: Status, place: Option<ServicePlace>) -> PlaceRecord {
    let place = place.unwrap_or_default();
    let country = non_empty(place.country);
    let region = non_empty(place.region);
    let city = non_empty(place.city);
    let local_country = non_empty(place.local_country);
    let local_region = non_empty(place.local_region);
    let local_city = non_empty(place.local_city);
    let source = non_empty(place.source).unwrap_or_else(|| OSM_SOURCE.to_owned());
    let (attribution, license) = if source == OSM_SOURCE {
        (
            non_empty(place.attribution).or_else(|| Some(OSM_ATTRIBUTION.to_owned())),
            non_empty(place.license).or_else(|| Some(OSM_LICENSE.to_owned())),
        )
    } else {
        (non_empty(place.attribution), non_empty(place.license))
    };
    let address_english = if status == Status::Found {
        join_address_parts(&[city.as_deref(), region.as_deref(), country.as_deref()])
    } else {
        None
    };
    let address_local = if status == Status::Found {
        join_address_parts(&[
            local_city.as_deref(),
            local_region.as_deref(),
            local_country.as_deref(),
        ])
    } else {
        None
    };
    PlaceRecord {
        status,
        source: Some(source),
        attribution,
        license,
        country_code: non_empty(place.country_code),
        country,
        region,
        city,
        county: non_empty(place.county),
        local_country,
        local_region,
        local_city,
        local_language: non_empty(place.local_language),
        address_english,
        address_local,
    }
}

fn has_text(value: &Option<String>) -> bool {
    value.as_deref().is_some_and(|text| !text.is_empty())
}

fn service_place_has_names(place: &ServicePlace) -> bool {
    has_text(&place.country_code)
        || has_text(&place.country)
        || has_text(&place.region)
        || has_text(&place.city)
        || has_text(&place.county)
        || has_text(&place.local_country)
        || has_text(&place.local_region)
        || has_text(&place.local_city)
        || has_text(&place.local_language)
}

fn place_error_code(error: &PlaceError) -> &'static str {
    match error {
        PlaceError::InvalidCoordinates => "invalid_coordinates",
        PlaceError::Request(_) => "geocoder_error",
        PlaceError::Response(_) => "geocoder_response",
        PlaceError::Unavailable(_) => "geocoder_unavailable",
        PlaceError::LimitReached => "geocoder_limit",
        PlaceError::Blocked(_) => "geocoder_blocked",
    }
}

fn place_error_message(error: &PlaceError) -> &'static str {
    match error {
        PlaceError::InvalidCoordinates => "coordinates are invalid",
        PlaceError::Request(_) => "geocoder request failed",
        PlaceError::Response(_) => "geocoder response is invalid",
        PlaceError::Unavailable(_) => "geocoder is unavailable",
        PlaceError::LimitReached => "geocoder limit reached",
        PlaceError::Blocked(_) => "geocoder refused further requests",
    }
}
