# Terms for the tags

Copied unchanged from wasm_geo-host (`plugins/ai-tagging/labels/`) on 2026-12-24, chosen in ADR 0008.

| File | Content | SHA-256 |
| :--- | :--- | :--- |
| `labels.txt` | 278 English terms; no personal attributes of people | `dfbd505bf9189242f4a2fb2744358820e6989793bfdda9c3ebb1cd18da1cee21` |
| `labels.bin` | CLIP text vector of "a photo of {term}" for each term, and the SHA-256 of `labels.txt` | `ab23eab5c38d890be018470d949cb9daea1972e8f3f739d7adb91d9d49e5b312` |

The vectors were computed with the text part of OpenAI CLIP ViT-B/32 (MIT, [text](LICENSE-CLIP)).
After a change of `labels.txt`, compute them again with `make labels` in wasm_geo-host.

The image part of the model is not in this repository. `tools/fetch-tag-model.sh` downloads it from
<https://huggingface.co/Xenova/clip-vit-base-patch32> and checks its SHA-256.
