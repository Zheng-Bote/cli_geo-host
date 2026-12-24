# Embedded models

Unchanged files, chosen in ADR 0007. A test checks the SHA-256 values.

| File | Source | Licence | SHA-256 |
| :--- | :--- | :--- | :--- |
| `face_detection_yunet_2023mar.onnx` | OpenCV Zoo, <https://github.com/opencv/opencv_zoo/tree/main/models/face_detection_yunet> | MIT, Copyright (c) 2020 Shiqi Yu ([text](LICENSE-YuNet)) | `8f2383e4dd3cfbb4553ea8718107fc0423210dc964f9f4280604804ed2552fa4` |
| `PP-OCRv5_mobile_det.onnx` | <https://huggingface.co/PaddlePaddle/PP-OCRv5_mobile_det_onnx>, `inference.onnx` | Apache-2.0, PaddlePaddle Authors ([text](LICENSE-PP-OCRv5)) | `a431985659dc921974177a95adcfbb90fd9e51989a5e04d70d0b75f597b6e61d` |
| `latin_PP-OCRv5_mobile_rec.onnx` | <https://huggingface.co/PaddlePaddle/latin_PP-OCRv5_mobile_rec_onnx>, `inference.onnx` | Apache-2.0, as above | `7888113072263cb471b93f66dd5e2ad70548dc526fa1ace760d0d973dd121498` |
| `latin_PP-OCRv5_mobile_rec.yml` | same, `inference.yml`; holds the character list | Apache-2.0, as above | `0bbe984570f597af3638e50bdf2e8276f3ab26a61966096538b3b0d1849f5c84` |

Retrieved on 2026-11-27 for wasm_geo-host and copied from there on 2026-12-24.
