## 本次更新（v0.1.30）

- 所有全局快捷键（OCR 识屏、输入翻译、划词翻译、截图、贴图）都新增「清除」按钮，可以把该项快捷键取消并设为空，不再占用全局热键。
- 清除后录制框显示「未设置」，可随时重新点击录制新快捷键；清空状态会写入配置，重启后保持为空。

## 下载哪个版本

每次发布同时提供两个 Windows 安装包，功能完全相同，**都内置 Windows 系统自带的本地 OCR 识别引擎（Windows 10/11 系统 OCR，开箱即用、无需联网或下载）**；唯一区别是是否额外附带 Tesseract 和 RapidOCR 两个离线 OCR 引擎包：

| 安装包 | 包含内容 | 适合谁 |
| --- | --- | --- |
| **`Ocri-Setup-Full.exe`（完整版）** | 主程序 + Windows 系统自带本地 OCR + 额外附带的 Tesseract 轻量版与 RapidOCR 增强版（PP-OCRv5 mobile + ONNX Runtime） | 想开箱即用，或需要在离线环境下直接使用 Tesseract/RapidOCR 而不想在软件内再下载 |
| **`Ocri-Setup-Lite.exe`（精简版）** | 主程序 + Windows 系统自带本地 OCR（开箱即用）；不额外附带 Tesseract 与 RapidOCR 引擎包 | 安装包尽量小，或只需要 Windows 自带 OCR，其他引擎以后按需下载 |

- **两个版本都内置 Windows 系统 OCR**：它是 Windows 10/11 自带的本地识别引擎，装完即可离线识别，不需要联网，也不需要额外下载或配置任何引擎包。
- **完整版**约33MB，额外预置 Tesseract 与 RapidOCR 两个离线引擎包到 `%APPDATA%\Ocri\ocr\`，装好后在「设置 → OCR 识别」里可直接选择 Tesseract 或 RapidOCR，无需联网下载。
- **精简版**约4.7MB，只是不额外附带 Tesseract 与 RapidOCR 这两个可选引擎包，**并不是没有离线 OCR**；Windows 系统 OCR 照常可用，也可以在「设置 → OCR 识别 → 离线 OCR 引擎包」中按需一键下载 Tesseract 轻量版（约6.1MB，解压约15.1MB）或 RapidOCR 增强版（约22MB，解压约35.7MB）。
- 两个版本共用同一安装目录、配置与快捷键，安装另一个版本可直接覆盖切换；用户配置目录里已有的离线包会保留。
- 在线 OCR 服务（OCR.space、百度 OCR、腾讯云 OCR、Azure AI Vision、Google Cloud Vision、自定义视觉/HTTP OCR）两版都提供入口，使用时需要联网并填写自己的 Key 或接口地址，不随安装包内置。
