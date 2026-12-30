# fix: CLIP-Tagging-Modell auf FP16 umstellen (x86_64-Sättigung beheben)

## Intent

Auf x86_64-CPUs ohne AVX-512 VNNI führt `clip-vit-b32-vision-int8.onnx` in `rten` 0.28.0 zu `vpmaddubsw`-16-Bit-Sättigung, sodass z. B. `expedition64.jpg` in der `ubuntu-latest`-CI reproduzierbar leere Schlagwörter (`[]`) liefert. Umstellung auf `onnx/vision_model_fp16.onnx` (`clip-vit-b32-vision-fp16.onnx`, 176 MB) aus derselben Hugging-Face-Revision behebt die Sättigung auf allen x86_64- und ARM64-CPUs.

## Feature slug

`clip-fp16-model`

## Scope

`docs/adr/0016-clip-fp16-model.md`, `docs/prd/clip-fp16-model.md`, `src/pipeline/tag_model.rs`, `src/stages/vision/clip.rs`, `tools/fetch-tag-model.sh`, `.github/workflows/rust.yml`, `tests/tags_test.rs`, `flagged_thumbs.toml.example`, `README.md`, `CHANGELOG.md`.

## Constitution check (`constitution.md`)

- [x] **Architecture:** Keine Änderung an Schichtung oder `STAGE_ORDER`.
- [x] **Security:** Externe Datei weiter nur über HTTPS von fester Hugging-Face-Revision mit fester Größe und SHA-256-Prüfung geladen.
- [x] **Dependencies:** Keine neue Abhängigkeit (`rten` 0.28.0 unterstützt FP16 nativ).
- [x] **Standards:** `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test`, `tags_test --ignored` und `sdd gate pre-merge` ohne Fehler.
- [x] **ADR:** ADR 0016 (`docs/adr/0016-clip-fp16-model.md`) vor der Umsetzung entschieden.

## Acceptance criteria

- [x] AC-1: `tags_test::fp16_model_metadata_and_fetch_script_match`
- [x] AC-2: `tags_test::expected_labels_on_test_photos`
- [x] AC-3: `tags_test::fp16_docs_and_schema_consistent`

## Out of scope

Wechsel der Inferenz-Engine (`rten`), Änderung der Label-Liste (`labels.txt`/`labels.bin`), Umstellung der CI von x86_64 auf ARM.
