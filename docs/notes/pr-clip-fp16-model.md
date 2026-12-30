# fix: CLIP-Tagging-Modell auf FP16 umstellen (x86_64-Sättigung beheben)

Closes #<Issue-Nummer>

## Zusammenfassung

Behebt sporadische leere Schlagwörter (`expedition64.jpg: expected "a spacecraft" in []`) auf x86_64-CPUs ohne AVX-512 VNNI nach [ADR 0016](../adr/0016-clip-fp16-model.md) und [PRD `clip-fp16-model`](../prd/clip-fp16-model.md):

- **Ursache:** `onnx/vision_model_int8.onnx` enthält 73 `MatMulInteger`-/`DynamicQuantizeLinear`-Operatoren mit Vollbereichs-`i8`-Gewichten (`-128..122`, ohne `reduce_range=True`). Auf x86_64-CPUs ohne AVX-512 VNNI (z. B. ein Teil der GitHub-Actions-`ubuntu-latest`-Runner) nutzt `rten-gemm` 0.28.0 `vpmaddubsw`, das 16-Bit-Zwischensummen sättigt.
- **Lösung:** Wechsel auf `onnx/vision_model_fp16.onnx` (`clip-vit-b32-vision-fp16.onnx`, 176 080 659 Byte, SHA-256 `35c4e0fb0aeee527dcde1693520b214a34424a786babd530f35366bad5844efd`) aus derselben Hugging-Face-Revision (`6b7c523703ae26e39be4b03774966f8571c7f523`). `rten` 0.28.0 konvertiert FP16 beim Laden nativ nach FP32 (0 quantisierte Ops → null `vpmaddubsw`-Sättigung auf jeder CPU).
- **CI & Diagnose:** `.github/workflows/rust.yml` bleibt auf echtem x86_64 (`ubuntu-latest`) und `macos-latest` und lädt automatisch die FP16-Datei; `tests/tags_test.rs` gibt bei Fehlschlag `tags` und `warnings` mit aus.

## Prüfungen

| Prüfung | Ergebnis |
| :--- | :--- |
| `cargo fmt --all --check` | bestanden |
| `cargo clippy --workspace --all-targets -- -D warnings` | bestanden |
| `cargo test --test tags_test --test pipeline_config_test` | bestanden |
| `FLAGGED_THUMBS_TAG_MODEL=... cargo test --test tags_test -- --ignored` (FP16) | bestanden (6/6 Testfotos) |
| `sdd gate pre-merge` | bestanden (0 Fehler, 0 Warnungen; ADR 0016 in `.sdd/adr-lock.json` gelockt) |
