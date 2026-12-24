# feat: Schlagwörter, Duplikate und Wetter

## Intent

Das JSON nennt zu jedem Foto auch, was darauf zu sehen ist, welche Fotos desselben Laufs gleich oder fast gleich sind und, nur auf Wunsch, das Wetter zur Aufnahme. Damit sind alle zwölf Stufen des Quellprojekts übertragen.

## Feature slug

`photo-insights`

## Scope

Stufen `ai-tagging`, `duplicate` und `weather-enrich`, Optionen `--tag-model` und `--weather`, `tools/fetch-tag-model.sh`, `data/labels/`, Rust-CI, `README.md`, `CHANGELOG.md`, `NOTICE`.

## Extension point

Neue Stufen in `src/stages/` an ihrem Platz in `STAGE_ORDER`; Modell und Wetterdienst hinter den Schnittstellen `Tagger` und `WeatherService`.

## Constitution check (`constitution.md`)

- [x] **Architecture:** Reihenfolge wie im Quellprojekt.
- [x] **Security:** Anfragen an Open-Meteo nur mit `--weather`, mit gerundeter Position und Tag. _Security_ 5 wurde dafür mit ADR 0009 geändert.
- [x] **No data loss:** Originale bleiben unverändert; Duplikate werden nur genannt.
- [x] **Standards:** Format, `clippy` und Tests ohne Fehler.
- [x] **Dependencies:** `sha2` (ADR 0010).
- [x] **ADR:** 0008, 0009 und 0010.

## Acceptance criteria

- [x] AC-1: `tags_test::expected_labels_on_test_photos`
- [x] AC-2: `tags_test::at_most_five_known_labels`
- [x] AC-3: `tags_test::no_personal_attributes_in_labels`
- [x] AC-4: `tags_test::missing_or_changed_model_gives_one_notice`
- [x] AC-5: `tags_test::none_differs_from_undetermined`
- [x] AC-6: `duplicates_test::identical_files_name_each_other`
- [x] AC-7: `duplicates_test::copies_are_similar_other_photos_are_not`
- [x] AC-8: `duplicates_test::result_is_independent_of_finish_order`
- [x] AC-9: `duplicates_test::relative_paths_and_untouched_originals`
- [x] AC-10: `duplicates_test::single_and_failed_photos`
- [x] AC-11: `weather_test::values_of_the_capture_hour`
- [x] AC-12: `weather_test::undetermined_without_requirements`
- [x] AC-13: `weather_test::request_holds_only_rounded_place_and_day`
- [x] AC-14: `weather_test::disabled_without_option_or_offline`
- [x] AC-15: `weather_test::one_request_per_place_and_day_and_limits`
- [x] AC-16: `weather_test::bad_answers_only_warn`
- [x] AC-17: `insights_test::all_stages_in_source_order`
- [x] AC-18: `insights_test::tagging_shares_the_model_limit`
- [x] AC-19: `insights_test::record_is_complete_before_comparison`
- [x] AC-20: `insights_test::schema_version_stays_one`

## Out of scope

Bildbeschreibungen in Sätzen, Vergleich über mehrere Läufe hinweg, Löschen von Duplikaten, Wettervorhersage.

## Definition of done

- [x] README, CHANGELOG und NOTICE sind aktuell.
- [ ] `sdd gate pre-merge` läuft lokal und in der CI ohne Fehler.
