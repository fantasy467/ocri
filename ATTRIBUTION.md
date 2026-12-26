# 致谢与出处

Ocri 是独立维护的项目，按 GPL-3.0-only 许可证发布（完整许可证文本见 [LICENSE](./LICENSE)）。

- 早期概念曾受开源项目 [pot-app/pot-desktop](https://github.com/pot-app/pot-desktop)（GPL-3.0）启发，在此致谢；本项目与 Pot 项目没有维护、发布或商业关联，也不代表其原作者的观点。
- **GPUI / GPUI Kit / GPUI Component**：界面与渲染基础，按 Apache-2.0 / MIT 许可使用；`vendor/` 中保存了 GPUI 相关补丁与各自的许可证文件，修改说明见 `vendor/README-PATCHES.md`。
- **Tesseract OCR / Leptonica / tessdata_fast**：Tesseract 轻量版离线包使用 Tesseract 5.5.5、Leptonica 1.87.0 及 tessdata_fast 模型；许可文件随离线包一起分发（包内 `LICENSES.txt`）。
- **PP-OCRv5 / RapidOCR / ONNX Runtime**：RapidOCR 增强版离线包使用 PaddleOCR PP-OCRv5 mobile 模型、RapidOCR 的 Rust 接入库以及 ONNX Runtime；许可文件随离线包一起分发。

如果你认为本项目的署名或素材归属有遗漏，欢迎提 Issue 指出。
