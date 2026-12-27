## 本次更新（v0.1.5）

- 智谱 AI：改用标准的 `Authorization: Bearer <API Key>` 鉴权，修复自行签发的 JWT 时间戳/缺少 Bearer 前缀导致请求失败的问题；默认模型更新为当前免费的 `glm-4.7-flash`。
- DeepL：修复设置里填写的 API Key 没有被请求代码读取（表单写 `apiKey`，适配器只读 `authKey` 且默认走免 Key 网页通道）的问题；现在保存后走官方 API，并自动按 `:fx` 后缀区分 Free 与 Pro 端点。修正 DeepL 语言代码映射：简体中文目标 `ZH-HANS`、繁体 `ZH-HANT`、英语目标 `EN-US`、葡萄牙语 `PT-PT`/`PT-BR`、源语言使用大写码。
- OpenAI 兼容 / 自定义 AI 服务：默认模型由过时的 `gpt-3.5-turbo` 对齐为 `gpt-4o-mini`；API Key、模型名和地址首尾空白会自动清理；补充测试确认请求体携带所选模型和 Bearer 鉴权。
- ECDICT 服务说明改为实际的「免 Key 英汉词典与备用翻译」（优先有道词典，查不到时回退 Google / 微软），不再误写为内置离线词典。

## 下载哪个版本

每次发布同时提供两个 Windows 安装包，功能完全相同，唯一区别是是否内置离线 OCR 引擎包：

| 安装包 | 包含内容 | 适合谁 |
| --- | --- | --- |
| **`Ocri-Setup-Full.exe`（完整版）** | 主程序 + Windows 系统 OCR + 全部离线 OCR 引擎：Tesseract 轻量版与 RapidOCR 增强版（PP-OCRv5 mobile + ONNX Runtime） | 想装完即用、在离线环境使用 OCR，不想再在软件内下载 |
| **`Ocri-Setup-Lite.exe`（精简版）** | 主程序 + Windows 系统 OCR；不包含离线 OCR 引擎包 | 安装包尽量小，或只需要 Windows 系统 OCR，其他引擎以后按需下载 |

- **完整版**约32.7MB，安装时会把两个离线引擎预置到 `%APPDATA%\Ocri\ocr\`，装好后在「设置 → OCR 识别」里可直接选择 Tesseract 或 RapidOCR，无需联网下载。
- **精简版**约4.7MB，不包含离线 OCR 引擎；在「设置 → OCR 识别 → 离线 OCR 引擎包」中可一键下载 Tesseract 轻量版（约6.1MB，解压约15.1MB）或 RapidOCR 增强版（约22MB，解压约35.7MB）。
- 两个版本共用同一安装目录、配置与快捷键，安装另一个版本可直接覆盖切换；用户配置目录里已有的离线包会保留。
- 在线 OCR 服务（OCR.space、百度 OCR、腾讯云 OCR、Azure AI Vision、Google Cloud Vision、自定义视觉/HTTP OCR）两版都提供入口，使用时需要联网并填写自己的 Key 或接口地址，不随安装包内置。
