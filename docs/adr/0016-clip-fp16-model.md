---
status: accepted
date: 2026-12-30
supersedes: []
references:
  - docs/adr/0008-tagging-model.md
  - docs/adr/0006-inference-runtime.md
---

# ADR 0016 — Wechsel des CLIP-Bildmodells von int8 auf FP16 (`vision_model_fp16.onnx`)

## Kontext

[ADR 0008](0008-tagging-model.md) legt `onnx/vision_model_int8.onnx` (88 648 877 Byte) aus `Xenova/clip-vit-base-patch32` (Revision `6b7c523703ae26e39be4b03774966f8571c7f523`) fest. Dieses Modell enthält 73 `MatMulInteger`- und 50 `DynamicQuantizeLinear`-Operatoren mit Vollbereichs-`i8`-Gewichten (`-128..122`, ohne `reduce_range=True`).

Auf x86_64-Prozessoren ohne AVX-512 VNNI (z. B. AMD Ryzen 1000–5000, ältere Intel-CPUs sowie ein Teil der GitHub-Actions-`ubuntu-latest`-Runner) führt `rten-gemm` 0.28.0 den `Avx2Int8Kernel` mit `_mm256_maddubs_epi16` (`vpmaddubsw`) aus. Diese Instruktion sättigt 16-Bit-Zwischensummen (`may_saturate() == true`). Bei `u8 × i8` aus `DynamicQuantizeLinear` greift die `i8 × i8`-Ausweichlogik von `rten` nicht; in der Folge driften Embeddings auf x86_64 ohne VNNI ab (reproduzierbar bei `expedition64.jpg`: `tags.items = []` statt `"a spacecraft"` mit `0.18`).

Messung vom 2026-12-30 mit `onnx/vision_model_fp16.onnx` aus derselben Hugging-Face-Revision mit `rten` 0.28.0 (Debug-Build, Apple Silicon, alle 6 lizenzierten Testfotos):

| Größe | Wert |
| :--- | --: |
| Dateigröße | 176 080 659 Byte (ca. 176 MB) |
| `MatMulInteger` / `ConvInteger` / `DynamicQuantizeLinear` | 0 / 0 / 0 |
| Laden inkl. FP16→FP32-Konvertierung in `rten` | 73 ms |
| Auswertung je Testfoto (Debug-Build) | 183–190 ms |
| Trefferquote auf den 6 Testfotos aus `tags_test` | 6 von 6 (`expedition64.jpg`: `outer space 0.22`, `a space suit 0.17`, `a spacecraft 0.15`) |

## Varianten

| Variante | Bewertung |
| :--- | :--- |
| **`onnx/vision_model_fp16.onnx`** (176 MB, gleiche Revision) | `rten` 0.28.0 lädt FP16 nativ als FP32; null `vpmaddubsw`-Sättigung auf jeder CPU (x86_64 AVX2/AVX-512, ARM64, generisch); höhere Genauigkeit; keine neue Abhängigkeit; Binary-Größe unverändert |
| `onnx/vision_model.onnx` (FP32, 352 MB) | doppelte Downloadgröße ohne nennenswerten Qualitätsgewinn gegenüber FP16 |
| Nur CI auf `ubuntu-24.04-arm` umstellen | versteckt den Fehler nur in der CI; reale x86_64-Nutzer ohne VNNI behalten fehlerhafte/leere Schlagwörter |
| Eigene `reduce_range=True`-Neuquantisierung pflegen | erfordert eigenes Quantisierungs-Hosting statt fester Hugging-Face-Revision |

## Entscheidung

1. **Modell.** Punkt 1 von [ADR 0008](0008-tagging-model.md) wird aktualisiert auf `onnx/vision_model_fp16.onnx` aus `Xenova/clip-vit-base-patch32` auf Hugging Face, unveränderte Revision `6b7c523703ae26e39be4b03774966f8571c7f523`, 176 080 659 Byte, SHA-256 `35c4e0fb0aeee527dcde1693520b214a34424a786babd530f35366bad5844efd`.
2. **Dateiname.** Standardname der externen Datei wird `clip-vit-b32-vision-fp16.onnx` (in `src/pipeline/tag_model.rs`, `tools/fetch-tag-model.sh`, `.github/workflows/rust.yml`, `README.md`, `flagged_thumbs.toml.example`).
3. **Unveränderte Regeln aus ADR 0008.** Alle übrigen Punkte aus ADR 0008 (Ablage als externe Datei, Größen- und SHA-256-Prüfung, Begriffsliste `labels.txt`/`labels.bin`, Ausschluss persönlicher Merkmale, Schwelle `0.10`, `rten`, `tags.model = "clip-vit-b32"`, Lizenz) bleiben unverändert gültig.
4. **CI & Diagnose.** `.github/workflows/rust.yml` testet weiterhin echtes x86_64 (`ubuntu-latest`) sowie `macos-latest`; `tests/tags_test.rs` gibt bei Fehlschlag `tags` und `warnings` mit aus.

## Konsequenzen

**Positiv**

- Deterministische, sättigungsfreie CLIP-Schlagwörter auf allen CPUs (insbesondere x86_64 ohne AVX-512 VNNI).
- `ubuntu-latest`-CI bleibt repräsentativ für x86_64 und wird frei von Sättigungs-Ausfällen.
- Keine neue Abhängigkeit und kein Größenwachstum des Binaries.

**Negativ**

- Der einmalige externe Download über `tools/fetch-tag-model.sh` wächst von 89 MB auf 176 MB.
- Bestehende Installationen mit `clip-vit-b32-vision-int8.onnx` müssen `tools/fetch-tag-model.sh` einmalig erneut ausführen (fehlende Datei führt wie bisher sauber zu einem Hinweis ohne Abbruch).

**Verfassung:** Keine Regel ändert sich.
