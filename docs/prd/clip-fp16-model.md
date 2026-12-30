---
feature: clip-fp16-model
status: draft
archive-after:
touches:
  - src/pipeline/tag_model.rs
  - src/stages/vision/clip.rs
  - tools/fetch-tag-model.sh
  - .github/workflows/rust.yml
  - tests/tags_test.rs
  - tests/pipeline_config_test.rs
  - flagged_thumbs.toml.example
  - README.md
  - CHANGELOG.md
  - docs/notes/**
---

# PRD — Sättigungsfreies CLIP-FP16-Modell für x86_64 (`clip-fp16-model`)

## Problem

Auf x86_64-Systemen ohne AVX-512 VNNI führt das bisherige int8-CLIP-Modell (`clip-vit-b32-vision-int8.onnx`, [ADR 0008](../adr/0008-tagging-model.md)) unter `rten` 0.28.0 zu 16-Bit-Sättigung (`vpmaddubsw`), wodurch Fotos wie `expedition64.jpg` leere Schlagwortlisten (`[]`) erhalten.

## Ziel

Wechsel des externen CLIP-Bildmodells auf `onnx/vision_model_fp16.onnx` (`clip-vit-b32-vision-fp16.onnx`, 176 080 659 Byte) aus derselben Hugging-Face-Revision nach [ADR 0016](../adr/0016-clip-fp16-model.md), sodass `ai-tagging` auf allen x86_64- und ARM64-CPUs deterministisch und sättigungsfrei arbeitet.

## Nicht-Ziele

- Wechsel der Inferenz-Engine (`rten`) oder Einbetten des CLIP-Modells ins Binary.
- Änderung der Begriffsliste (`data/labels/labels.txt`, `labels.bin`) oder der Vertrauensschwelle (`0.10`).
- Umstellung der Linux-CI von x86_64 (`ubuntu-latest`) auf ARM.

## Akzeptanzkriterien

- **AC-1** `tag_model` und `tools/fetch-tag-model.sh` prüfen exakt `clip-vit-b32-vision-fp16.onnx` mit 176 080 659 Byte und SHA-256 `35c4e0fb0aeee527dcde1693520b214a34424a786babd530f35366bad5844efd`.
- **AC-2** `tags_test::expected_labels_on_test_photos` prüft alle 6 Testfotos mit `clip-vit-b32-vision-fp16.onnx` (inkl. Diagnoseausgabe von `tags` und `warnings` bei Fehlschlag); `.github/workflows/rust.yml` nutzt `clip-vit-b32-vision-fp16.onnx` weiter auf `ubuntu-latest` (x86_64) und `macos-latest`.
- **AC-3** `README.md`, `CHANGELOG.md` und `flagged_thumbs.toml.example` dokumentieren den neuen Dateinamen (`clip-vit-b32-vision-fp16.onnx`, ca. 176 MB); `SCHEMA_VERSION` (`1`) und `tags.model` (`"clip-vit-b32"`) bleiben unverändert.

## Entscheidungen zur Umsetzung

Vor der Umsetzung ist [ADR 0016](../adr/0016-clip-fp16-model.md) zu entscheiden (`status: accepted`).
