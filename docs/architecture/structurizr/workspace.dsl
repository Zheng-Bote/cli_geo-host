workspace "flagged_thumbs" "System Context for flagged_thumbs (cli_geo-host)" {

    model {
        user = person "Photographer / CLI User" "Runs flagged_thumbs locally on a photo or folder to generate publishable web galleries and optionally write metadata back."

        system = softwareSystem "flagged_thumbs" "Native Rust single-binary CLI that runs a fixed 12-stage local pipeline for metadata extraction, offline geocoding, vision tagging, privacy redaction, thumbnail generation, and opt-in lossless metadata writeback."

        filesystem = softwareSystem "Local Photo Storage & web/" "Source photos (JPEG, PNG, TIFF, BMP, WebP, HEIC, AVIF), publishable web/ output folder, optional TOML config, and optional persistent cache.json." "Storage"

        nominatim = softwareSystem "Nominatim (OpenStreetMap)" "HTTPS reverse-geocoding fallback used only when embedded GeoNames places.bin has no match within 25 km." "External"
        geocodeXyz = softwareSystem "geocode.xyz" "Optional opt-in HTTPS reverse-geocoding and IANA timezone service (moreinfo=1, role fallback or primary after places.bin)." "ExternalOptional"
        geonamesTz = softwareSystem "GeoNames Timezone" "Optional opt-in HTTPS service resolving GPS coordinates to IANA timezone identifiers." "ExternalOptional"
        openMeteo = softwareSystem "Open-Meteo Archive" "Optional non-commercial HTTPS service providing historical hourly weather for 2-decimal coordinates and UTC capture day." "ExternalOptional"
        localVlm = softwareSystem "Local VLM Server (oMLX / Ollama)" "Optional opt-in local vision-language server generating missing photo descriptions from a resized, metadata-free JPEG." "ExternalOptional"

        user -> system "Invokes via CLI flags and optional flagged_thumbs.toml" "CLI"
        system -> filesystem "Reads originals; writes atomic web/*.json + thumbnails; persists cache.json; optional lossless writeback" "Local Filesystem"
        system -> nominatim "Queries rounded coordinates for English and opt-in local place names" "HTTPS / JSON"
        system -> geocodeXyz "Queries rounded coordinates for place and IANA timezone (opt-in)" "HTTPS / JSON"
        system -> geonamesTz "Queries rounded coordinates for IANA timezone (opt-in)" "HTTPS / JSON"
        system -> openMeteo "Queries 2-decimal coordinates and UTC day for historical weather (opt-in)" "HTTPS / JSON"
        system -> localVlm "Sends resized metadata-free JPEG for caption generation (opt-in)" "HTTP Loopback / HTTPS"
    }

    views {
        systemContext system "SystemContext" "System Context - flagged_thumbs" {
            include *
            autolayout tb
        }

        styles {
            element "Person" {
                shape Person
                background "#334155"
                color "#ffffff"
            }
            element "Software System" {
                background "#c2410c"
                color "#ffffff"
            }
            element "Storage" {
                shape Cylinder
                background "#475569"
                color "#ffffff"
            }
            element "External" {
                background "#1d4ed8"
                color "#ffffff"
            }
            element "ExternalOptional" {
                background "#64748b"
                color "#ffffff"
                border Dashed
            }
            relationship "Relationship" {
                color "#334155"
                thickness 2
            }
        }
    }
}
