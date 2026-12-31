# feat: XMP aus HEIF/HEIC lesen und verlustfreies Metadaten-Writeback für HEIF/HEIC unterstützen

Issue: #27

## Feature slug

`heif-xmp-writeback`

## Acceptance criteria

- [x] AC-1: `writeback_test::heic_reads_xmp_and_applies_cleanup`
- [x] AC-2: `writeback_test::heic_writes_xmp_and_exif_copyright_losslessly`
- [x] AC-3: `writeback_test::heic_overwrite_false_and_true_preserve_foreign_tags`
- [x] AC-4: `description_test::heic_description_writeback_skips_vlm_on_rerun`
- [x] AC-5: `writeback_test::heic_malformed_and_symlink_warn_without_failing`
