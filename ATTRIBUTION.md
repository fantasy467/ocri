# 致谢与出处

Ocri 最初从一个 Pot 相关的纯 Rust + GPUI 重写实验发展而来，现在是独立维护的项目，与 Pot 项目没有维护、发布或商业关联，也不代表 Pot 原作者的观点。

- **Pot / pot-app/pot-desktop**：早期形态与部分功能设计的来源，原项目采用 GPL-3.0 许可证：<https://github.com/pot-app/pot-desktop>。本仓库按 GPL-3.0-only 发布，并保留完整的许可证文本（[LICENSE](./LICENSE)）。
- **GPUI / GPUI Kit / GPUI Component**：界面与渲染基础，按 Apache-2.0 / MIT 许可使用；`vendor/` 中保存了 GPUI 相关补丁与各自的许可证文件，修改说明见 `vendor/README-PATCHES.md`。
- **Tesseract OCR / Leptonica / tessdata_fast**：Tesseract 轻量版离线包使用 Tesseract 5.5.5、Leptonica 1.87.0 及 tessdata_fast 模型；许可文件随离线包一起分发（包内 `LICENSES.txt`）。
- **PP-OCRv5 / RapidOCR / ONNX Runtime**：RapidOCR 增强版离线包使用 PaddleOCR PP-OCRv5 mobile 模型、RapidOCR 的 Rust 接入库以及 ONNX Runtime；许可文件随离线包一起分发。

如果你认为本项目的署名或素材归属有遗漏，欢迎提 Issue 指出。
