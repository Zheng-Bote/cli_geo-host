# feat: Offline-Länderdaten um cca3, capital, Währungscode und Sprachen aus GeoNames countryInfo.txt erweitern

Issue: #26

## Feature slug

`country-details-offline`

## Acceptance criteria

- [x] AC-1: `country_test::countries_tsv_sha256_and_extended_fields_complete` & `geodata-import::countries_test`
- [x] AC-2: `country_test::country_record_includes_details_and_omits_absent_fields`
- [x] AC-3: `writeback_test::country_flag_writeback_writes_cca3_and_capital`
- [x] AC-4: `country_test::country_details_keep_schema_v1_stage_order_and_notice`
