use super::record::{
    CopyrightRecord, CountRecord, CountryRecord, DescriptionRecord, DuplicatesRecord, FileRecord,
    GeneratorRecord, LocationRecord, MetadataRecord, PhotoRecord, PlaceRecord, RawMetadataRecord,
    RedactionRecord, RedactionStatus, TagsRecord, TextRecord, ThumbnailItem, ThumbnailsRecord,
    TimelineRecord, WeatherRecord, WeatherStatus, SCHEMA_VERSION,
};
use super::{Fingerprint, ImageFormat, Settings, StageId, Status, ThumbnailFormat, Warning};
use image::GenericImageView;
use jiff::Timestamp;
use std::collections::BTreeMap;
use std::time::SystemTime;
use thiserror::Error;

/// 8-bit RGB image held in memory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageData {
    width: u32,
    height: u32,
    rgb: Vec<u8>,
}

impl ImageData {
    fn new(width: u32, height: u32, rgb: Vec<u8>) -> Result<Self, ModelError> {
        if width == 0 || height == 0 {
            return Err(ModelError::ZeroImageSize);
        }
        let expected = usize::try_from(u64::from(width) * u64::from(height) * 3)
            .map_err(|_| ModelError::ImageSizeOverflow)?;
        if rgb.len() != expected {
            return Err(ModelError::ImageSize {
                actual: rgb.len(),
                expected,
            });
        }
        Ok(Self { width, height, rgb })
    }

    /// Image width in pixels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Image height in pixels.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Tightly packed RGB8 bytes.
    pub fn as_rgb(&self) -> &[u8] {
        &self.rgb
    }

    /// Mutable tightly packed RGB8 bytes for in-place redaction.
    pub(crate) fn as_rgb_mut(&mut self) -> &mut [u8] {
        &mut self.rgb
    }

    /// Pixel at `(x, y)`, if inside the image.
    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 3]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let index = (usize::try_from(y).ok()? * self.width as usize + usize::try_from(x).ok()?) * 3;
        let bytes = self.rgb.get(index..index + 3)?;
        Some([bytes[0], bytes[1], bytes[2]])
    }
}

/// Borrowed view of a crop of an [`ImageData`] without copying the pixels.
pub struct CropView<'a> {
    image: &'a ImageData,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

impl<'a> CropView<'a> {
    /// Creates a view of a rectangle inside `image`.
    pub fn new(image: &'a ImageData, x: u32, y: u32, width: u32, height: u32) -> Option<Self> {
        if width == 0 || height == 0 {
            return None;
        }
        let right = x.checked_add(width)?;
        let bottom = y.checked_add(height)?;
        if right > image.width() || bottom > image.height() {
            return None;
        }
        Some(Self {
            image,
            x,
            y,
            width,
            height,
        })
    }
}

impl GenericImageView for CropView<'_> {
    type Pixel = image::Rgb<u8>;

    fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    fn get_pixel(&self, x: u32, y: u32) -> Self::Pixel {
        let px = self.x.saturating_add(x);
        let py = self.y.saturating_add(y);
        match self.image.pixel(px, py) {
            Some([red, green, blue]) => image::Rgb([red, green, blue]),
            None => image::Rgb([0, 0, 0]),
        }
    }
}

/// Pixel rectangle in the upright working image.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Region {
    /// Creates a rectangle from its top-left corner and size.
    pub const fn new(x: u32, y: u32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Right edge (exclusive).
    pub const fn right(&self) -> u32 {
        self.x.saturating_add(self.width)
    }

    /// Bottom edge (exclusive).
    pub const fn bottom(&self) -> u32 {
        self.y.saturating_add(self.height)
    }

    /// Area in pixels.
    pub const fn area(&self) -> u64 {
        self.width as u64 * self.height as u64
    }

    /// Overlapping rectangle, if the two rectangles intersect.
    pub fn intersection(&self, other: &Region) -> Option<Region> {
        let x0 = self.x.max(other.x);
        let y0 = self.y.max(other.y);
        let x1 = self.right().min(other.right());
        let y1 = self.bottom().min(other.bottom());
        if x1 <= x0 || y1 <= y0 {
            None
        } else {
            Some(Region::new(x0, y0, x1 - x0, y1 - y0))
        }
    }

    /// Smallest rectangle containing both rectangles.
    pub fn union(&self, other: &Region) -> Region {
        let x0 = self.x.min(other.x);
        let y0 = self.y.min(other.y);
        let x1 = self.right().max(other.right());
        let y1 = self.bottom().max(other.bottom());
        Region::new(x0, y0, x1 - x0, y1 - y0)
    }
}

/// A thumbnail encoded by the thumbnail stage; the pipeline supplies the file name.
#[derive(Debug, Clone)]
pub(crate) struct EncodedThumbnail {
    pub label: String,
    pub size: u32,
    pub width: u32,
    pub height: u32,
    pub format: ThumbnailFormat,
    pub bytes: Vec<u8>,
    pub file_name: Option<String>,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ModelError {
    #[error("image width and height must be non-zero")]
    ZeroImageSize,
    #[error("image buffer length {actual} does not match expected {expected}")]
    ImageSize { actual: usize, expected: usize },
    #[error("image size does not fit in memory")]
    ImageSizeOverflow,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum DisplayImageError {
    #[error("redaction is required but no redacted image is available")]
    RedactionUnavailable,
    #[error("no working image is available")]
    NoImage,
}

#[derive(Debug, Error)]
pub enum RecordError {
    #[error("image format has not been determined")]
    MissingFormat,
    #[error("image dimensions are not available")]
    MissingDimensions,
    #[error("thumbnail {label} has no output file name")]
    MissingThumbnailFileName { label: String },
}

/// Raw date and offset strings read from metadata, kept for the timeline stage.
#[derive(Debug, Clone, Default)]
pub(crate) struct RawTimeData {
    pub exif_date_time_original: Option<String>,
    pub exif_offset_time_original: Option<String>,
    pub exif_date_time_digitized: Option<String>,
    pub exif_offset_time_digitized: Option<String>,
    pub exif_date_time: Option<String>,
    pub exif_offset_time: Option<String>,
    pub xmp_create_date: Option<String>,
}

/// In-memory document of one photo. It contains non-publishable values and is
/// deliberately not serializable; only [`PhotoRecord`] is written to JSON.
#[derive(Debug, Clone)]
pub struct Document {
    name: String,
    original_bytes: Vec<u8>,
    modified_at: Option<SystemTime>,
    settings: Settings,
    format: Option<ImageFormat>,
    width: Option<u32>,
    height: Option<u32>,
    working_image: Option<ImageData>,
    redacted_image: Option<ImageData>,
    metadata_status: Status,
    camera_make: Option<String>,
    camera_model: Option<String>,
    copyright: CopyrightRecord,
    description: DescriptionRecord,
    raw_exif: BTreeMap<String, serde_json::Value>,
    raw_iptc: BTreeMap<String, serde_json::Value>,
    raw_xmp: BTreeMap<String, serde_json::Value>,
    serials: Vec<String>,
    location_status: Status,
    exact_latitude: Option<f64>,
    exact_longitude: Option<f64>,
    altitude_m: Option<f64>,
    place: PlaceRecord,
    previous_place: Option<PlaceRecord>,
    country: CountryRecord,
    tags: TagsRecord,
    duplicates: DuplicatesRecord,
    fingerprint: Option<Fingerprint>,
    timeline: TimelineRecord,
    weather: WeatherRecord,
    previous_weather: Option<WeatherRecord>,
    text_status: Status,
    text_items: Vec<String>,
    plate_status: Status,
    plate_regions: Vec<Region>,
    faces_status: Status,
    face_regions: Vec<Region>,
    exif_date_time_original: Option<String>,
    exif_offset_time_original: Option<String>,
    exif_date_time_digitized: Option<String>,
    exif_offset_time_digitized: Option<String>,
    exif_date_time: Option<String>,
    exif_offset_time: Option<String>,
    xmp_create_date: Option<String>,
    thumbnails_status: Status,
    thumbnails: Vec<EncodedThumbnail>,
    warnings: Vec<Warning>,
}

impl Document {
    /// Creates a document for one source file. Settings are cloned for the photo.
    pub fn new(
        name: String,
        original_bytes: Vec<u8>,
        modified_at: Option<SystemTime>,
        settings: Settings,
    ) -> Self {
        Self {
            name,
            original_bytes,
            modified_at,
            settings,
            format: None,
            width: None,
            height: None,
            working_image: None,
            redacted_image: None,
            metadata_status: Status::Undetermined,
            camera_make: None,
            camera_model: None,
            copyright: CopyrightRecord::empty(Status::None),
            description: DescriptionRecord::empty(Status::None),
            raw_exif: BTreeMap::new(),
            raw_iptc: BTreeMap::new(),
            raw_xmp: BTreeMap::new(),
            serials: Vec::new(),
            location_status: Status::Undetermined,
            exact_latitude: None,
            exact_longitude: None,
            altitude_m: None,
            place: PlaceRecord::empty(Status::Undetermined),
            previous_place: None,
            country: CountryRecord::empty(Status::Undetermined),
            tags: TagsRecord::empty(Status::Undetermined),
            duplicates: DuplicatesRecord::empty(Status::Undetermined),
            fingerprint: None,
            timeline: TimelineRecord::empty(Status::Undetermined),
            weather: WeatherRecord::empty(WeatherStatus::Undetermined),
            previous_weather: None,
            text_status: Status::Undetermined,
            text_items: Vec::new(),
            plate_status: Status::Undetermined,
            plate_regions: Vec::new(),
            faces_status: Status::Undetermined,
            face_regions: Vec::new(),
            exif_date_time_original: None,
            exif_offset_time_original: None,
            exif_date_time_digitized: None,
            exif_offset_time_digitized: None,
            exif_date_time: None,
            exif_offset_time: None,
            xmp_create_date: None,
            thumbnails_status: Status::Undetermined,
            thumbnails: Vec::new(),
            warnings: Vec::new(),
        }
    }

    /// Original UTF-8 file name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Bytes of the original file, read-only.
    pub fn original_bytes(&self) -> &[u8] {
        &self.original_bytes
    }

    /// Size of the original file in bytes.
    pub fn size_bytes(&self) -> u64 {
        self.original_bytes.len() as u64
    }

    /// Modification time of the original file, if available.
    pub fn modified_at(&self) -> Option<SystemTime> {
        self.modified_at
    }

    /// Effective run settings.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Detected image format, once known.
    pub fn format(&self) -> Option<ImageFormat> {
        self.format
    }

    /// Width of the upright working image, once known.
    pub fn width(&self) -> Option<u32> {
        self.width
    }

    /// Height of the upright working image, once known.
    pub fn height(&self) -> Option<u32> {
        self.height
    }

    /// Warnings collected so far.
    pub fn warnings(&self) -> &[Warning] {
        &self.warnings
    }

    /// Status of the metadata section.
    pub fn metadata_status(&self) -> Status {
        self.metadata_status
    }

    /// Camera make after privacy cleanup.
    pub fn camera_make(&self) -> Option<&str> {
        self.camera_make.as_deref()
    }

    /// Camera model after privacy cleanup.
    pub fn camera_model(&self) -> Option<&str> {
        self.camera_model.as_deref()
    }

    /// Resolved copyright notice (from CLI, config or embedded metadata).
    pub fn copyright(&self) -> &CopyrightRecord {
        &self.copyright
    }

    /// Resolved or generated photo description.
    pub fn description(&self) -> &DescriptionRecord {
        &self.description
    }

    /// Status of the location section.
    pub fn location_status(&self) -> Status {
        self.location_status
    }

    /// Exact latitude and longitude, when valid.
    pub fn exact_coordinates(&self) -> Option<(f64, f64)> {
        match (self.exact_latitude, self.exact_longitude) {
            (Some(latitude), Some(longitude)) => Some((latitude, longitude)),
            _ => None,
        }
    }

    /// Altitude in whole metres, when valid.
    pub fn altitude_m(&self) -> Option<f64> {
        self.altitude_m
    }

    /// Place result of the reverse-geo stage.
    pub fn place(&self) -> &PlaceRecord {
        &self.place
    }

    /// Country result of the country-flag stage.
    pub fn country(&self) -> &CountryRecord {
        &self.country
    }

    /// Tag result of the ai-tagging stage.
    pub fn tags(&self) -> &TagsRecord {
        &self.tags
    }

    /// Duplicate comparison result of the duplicate stage.
    pub fn duplicates(&self) -> &DuplicatesRecord {
        &self.duplicates
    }

    /// In-memory fingerprint of the duplicate stage.
    pub fn fingerprint(&self) -> Option<&Fingerprint> {
        self.fingerprint.as_ref()
    }

    /// Timeline result of the timeline stage.
    pub fn timeline(&self) -> &TimelineRecord {
        &self.timeline
    }

    /// Weather result of the weather-enrich stage.
    pub fn weather(&self) -> &WeatherRecord {
        &self.weather
    }

    /// Raw EXIF DateTimeOriginal value.
    pub fn exif_date_time_original(&self) -> Option<&str> {
        self.exif_date_time_original.as_deref()
    }

    /// Raw EXIF OffsetTimeOriginal value.
    pub fn exif_offset_time_original(&self) -> Option<&str> {
        self.exif_offset_time_original.as_deref()
    }

    /// Raw EXIF DateTimeDigitized value.
    pub fn exif_date_time_digitized(&self) -> Option<&str> {
        self.exif_date_time_digitized.as_deref()
    }

    /// Raw EXIF OffsetTimeDigitized value.
    pub fn exif_offset_time_digitized(&self) -> Option<&str> {
        self.exif_offset_time_digitized.as_deref()
    }

    /// Raw EXIF DateTime value.
    pub fn exif_date_time(&self) -> Option<&str> {
        self.exif_date_time.as_deref()
    }

    /// Raw EXIF OffsetTime value.
    pub fn exif_offset_time(&self) -> Option<&str> {
        self.exif_offset_time.as_deref()
    }

    /// Raw XMP CreateDate value.
    pub fn xmp_create_date(&self) -> Option<&str> {
        self.xmp_create_date.as_deref()
    }

    /// Serial numbers found in metadata, kept only in memory for text cleanup.
    pub(crate) fn serials(&self) -> &[String] {
        &self.serials
    }

    /// Upright working image, if the image stage has run.
    pub(crate) fn working_image(&self) -> Option<&ImageData> {
        self.working_image.as_ref()
    }

    /// Removes and returns the upright working image for in-place redaction.
    pub(crate) fn take_working_image(&mut self) -> Option<ImageData> {
        self.working_image.take()
    }

    /// Status of the text recognition result.
    pub(crate) fn text_status(&self) -> Status {
        self.text_status
    }

    /// Status of the face detection result.
    pub(crate) fn faces_status(&self) -> Status {
        self.faces_status
    }

    /// Status of the plate recognition result.
    pub(crate) fn plate_status(&self) -> Status {
        self.plate_status
    }

    /// Face regions kept in memory for redaction.
    pub(crate) fn face_regions(&self) -> &[Region] {
        &self.face_regions
    }

    /// Plate regions kept in memory for redaction.
    pub(crate) fn plate_regions(&self) -> &[Region] {
        &self.plate_regions
    }

    /// Previous service place passed in by the pipeline, if it matches this run.
    pub(crate) fn previous_place(&self) -> Option<&PlaceRecord> {
        self.previous_place.as_ref()
    }

    /// Previous service weather passed in by the pipeline, if coordinates match.
    pub(crate) fn previous_weather(&self) -> Option<&WeatherRecord> {
        self.previous_weather.as_ref()
    }

    /// The only way to obtain an image for thumbnails. With redaction enabled
    /// it fails until the redaction stage has produced a redacted image.
    pub fn display_image(&self) -> Result<&ImageData, DisplayImageError> {
        if self.settings.no_redact || !self.settings.privacy_redact.enabled {
            self.working_image
                .as_ref()
                .ok_or(DisplayImageError::NoImage)
        } else {
            self.redacted_image
                .as_ref()
                .ok_or(DisplayImageError::RedactionUnavailable)
        }
    }

    pub(crate) fn set_format(&mut self, format: ImageFormat) {
        self.format = Some(format);
    }

    pub(crate) fn set_working_image(
        &mut self,
        width: u32,
        height: u32,
        rgb: Vec<u8>,
    ) -> Result<(), ModelError> {
        let image = ImageData::new(width, height, rgb)?;
        self.width = Some(image.width);
        self.height = Some(image.height);
        self.working_image = Some(image);
        Ok(())
    }

    /// Stores the redacted image produced from the working image.
    pub(crate) fn set_redacted_image(&mut self, image: ImageData) {
        self.redacted_image = Some(image);
    }

    pub(crate) fn set_metadata_status(&mut self, status: Status) {
        self.metadata_status = status;
    }

    pub(crate) fn set_camera(&mut self, make: Option<String>, model: Option<String>) {
        self.camera_make = make;
        self.camera_model = model;
    }

    pub(crate) fn set_copyright(&mut self, copyright: CopyrightRecord) {
        self.copyright = copyright;
    }

    pub(crate) fn set_description(&mut self, description: DescriptionRecord) {
        self.description = description;
    }

    pub(crate) fn set_raw_metadata(
        &mut self,
        exif: BTreeMap<String, serde_json::Value>,
        iptc: BTreeMap<String, serde_json::Value>,
        xmp: BTreeMap<String, serde_json::Value>,
    ) {
        self.raw_exif = exif;
        self.raw_iptc = iptc;
        self.raw_xmp = xmp;
    }

    pub(crate) fn set_serials(&mut self, serials: Vec<String>) {
        self.serials = serials;
    }

    pub(crate) fn set_text(&mut self, status: Status, items: Vec<String>) {
        self.text_status = status;
        self.text_items = items;
    }

    pub(crate) fn set_plates(&mut self, status: Status, regions: Vec<Region>) {
        self.plate_status = status;
        self.plate_regions = regions;
    }

    pub(crate) fn set_faces(&mut self, status: Status, regions: Vec<Region>) {
        self.faces_status = status;
        self.face_regions = regions;
    }

    pub(crate) fn set_location(
        &mut self,
        status: Status,
        latitude: Option<f64>,
        longitude: Option<f64>,
        altitude_m: Option<f64>,
    ) {
        self.location_status = status;
        self.exact_latitude = latitude;
        self.exact_longitude = longitude;
        self.altitude_m = altitude_m;
    }

    pub(crate) fn set_place(&mut self, place: PlaceRecord) {
        self.place = place;
    }

    pub(crate) fn set_previous_place(&mut self, place: PlaceRecord) {
        self.previous_place = Some(place);
    }

    pub(crate) fn set_country(&mut self, country: CountryRecord) {
        self.country = country;
    }

    pub(crate) fn set_tags(&mut self, tags: TagsRecord) {
        self.tags = tags;
    }

    pub(crate) fn set_duplicates(&mut self, duplicates: DuplicatesRecord) {
        self.duplicates = duplicates;
    }

    pub(crate) fn set_fingerprint(&mut self, fingerprint: Fingerprint) {
        self.fingerprint = Some(fingerprint);
    }

    pub(crate) fn set_timeline(&mut self, timeline: TimelineRecord) {
        self.timeline = timeline;
    }

    pub(crate) fn set_weather(&mut self, weather: WeatherRecord) {
        self.weather = weather;
    }

    /// Stores previous weather for the weather-enrich stage.
    pub fn set_previous_weather(&mut self, weather: WeatherRecord) {
        self.previous_weather = Some(weather);
    }

    pub(crate) fn set_raw_times(&mut self, times: RawTimeData) {
        self.exif_date_time_original = times.exif_date_time_original;
        self.exif_offset_time_original = times.exif_offset_time_original;
        self.exif_date_time_digitized = times.exif_date_time_digitized;
        self.exif_offset_time_digitized = times.exif_offset_time_digitized;
        self.exif_date_time = times.exif_date_time;
        self.exif_offset_time = times.exif_offset_time;
        self.xmp_create_date = times.xmp_create_date;
    }

    pub(crate) fn thumbnails(&self) -> &[EncodedThumbnail] {
        &self.thumbnails
    }

    pub(crate) fn thumbnails_mut(&mut self) -> &mut [EncodedThumbnail] {
        &mut self.thumbnails
    }

    pub(crate) fn set_thumbnails(&mut self, status: Status, thumbnails: Vec<EncodedThumbnail>) {
        self.thumbnails_status = status;
        self.thumbnails = thumbnails;
    }

    /// Adds a warning without deduplication.
    pub fn add_warning(
        &mut self,
        stage: StageId,
        code: impl Into<String>,
        message: impl Into<String>,
    ) {
        self.warnings.push(Warning::new(stage, code, message));
    }

    /// Builds the publishable record; exact coordinates are rounded here.
    pub fn photo_record(&self, processed_at: Timestamp) -> Result<PhotoRecord, RecordError> {
        let format = self.format.ok_or(RecordError::MissingFormat)?;
        let width = self.width.ok_or(RecordError::MissingDimensions)?;
        let height = self.height.ok_or(RecordError::MissingDimensions)?;
        let decimals = self.settings.gps_decimals.min(6);
        let mut items = Vec::with_capacity(self.thumbnails.len());
        for thumb in &self.thumbnails {
            let file =
                thumb
                    .file_name
                    .clone()
                    .ok_or_else(|| RecordError::MissingThumbnailFileName {
                        label: thumb.label.clone(),
                    })?;
            items.push(ThumbnailItem {
                label: thumb.label.clone(),
                file,
                format: thumb.format,
                width: thumb.width,
                height: thumb.height,
            });
        }
        let redaction = if self.settings.no_redact || !self.settings.privacy_redact.enabled {
            RedactionStatus::Disabled
        } else if self.redacted_image.is_some() {
            let any_face =
                self.settings.privacy_redact.redact_faces && !self.face_regions.is_empty();
            let any_plate =
                self.settings.privacy_redact.redact_plates && !self.plate_regions.is_empty();
            if !any_face && !any_plate {
                RedactionStatus::NotNeeded
            } else {
                RedactionStatus::Applied
            }
        } else {
            RedactionStatus::Unavailable
        };
        Ok(PhotoRecord {
            schema_version: SCHEMA_VERSION,
            generator: GeneratorRecord {
                name: env!("CARGO_PKG_NAME").to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
            },
            processed_at: format!("{processed_at:.0}"),
            file: FileRecord {
                name: self.name.clone(),
                format,
                size_bytes: self.size_bytes(),
                width,
                height,
            },
            metadata: MetadataRecord {
                status: self.metadata_status,
                camera_make: self.camera_make.clone(),
                camera_model: self.camera_model.clone(),
                raw: RawMetadataRecord {
                    exif: self.raw_exif.clone(),
                    iptc: self.raw_iptc.clone(),
                    xmp: self.raw_xmp.clone(),
                },
            },
            copyright: Some(self.copyright.clone()),
            description: Some(self.description.clone()),
            location: LocationRecord {
                status: self.location_status,
                latitude: self.exact_latitude.map(|v| round_coord(v, decimals)),
                longitude: self.exact_longitude.map(|v| round_coord(v, decimals)),
                altitude_m: self.altitude_m,
                place: self.place.clone(),
            },
            country: self.country.clone(),
            tags: self.tags.clone(),
            duplicates: self.duplicates.clone(),
            timeline: self.timeline.clone(),
            weather: self.weather.clone(),
            text: TextRecord {
                status: self.text_status,
                items: self.text_items.clone(),
            },
            faces: CountRecord {
                status: self.faces_status,
                count: count_for(self.faces_status, self.face_regions().len()),
            },
            plates: CountRecord {
                status: self.plate_status,
                count: count_for(self.plate_status, self.plate_regions().len()),
            },
            redaction: RedactionRecord { status: redaction },
            thumbnails: ThumbnailsRecord {
                status: self.thumbnails_status,
                items,
            },
            warnings: self.warnings.clone(),
        })
    }
}

fn count_for(status: Status, count: usize) -> Option<usize> {
    match status {
        Status::Found => Some(count),
        Status::None => Some(0),
        Status::Undetermined => None,
    }
}

fn round_coord(value: f64, decimals: u8) -> f64 {
    let factor = 10f64.powi(i32::from(decimals));
    let rounded = (value * factor).round() / factor;
    if rounded == 0.0 {
        0.0
    } else {
        rounded
    }
}
