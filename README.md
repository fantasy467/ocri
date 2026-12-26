# Ocri

**Ocri — 截图 OCR 与翻译。** 纯原生 Rust + GPUI 桌面应用，不依赖 Tauri、React 或 WebView2，安装包轻量、启动快。

## 下载

Windows 安装包见本仓库的 [Releases](https://github.com/fantasy467/ocri/releases)。首次安装后默认启用开机自启动与全局快捷键 `Alt+Shift+O`。

## 功能

- **截图 OCR 与翻译**：全屏选区截图 → OCR → 自动复制到剪贴板并回填翻译；默认全局快捷键 `Alt+Shift+O`，可在设置页点击输入框直接录制新组合键。
- **OCR 单选，多翻译并行**：默认使用 Windows 系统 OCR，也支持下载离线 OCR 引擎包、OCR.space、百度 OCR、腾讯云 OCR、Azure AI Vision、Google Cloud Vision 以及自定义视觉/HTTP OCR。翻译卡片并行返回，互不阻塞。
- **离线 OCR 引擎包**：设置 → OCR 识别 → 离线 OCR 引擎包，可按需下载：
  - **Tesseract 轻量版**（下载约 5.9MB，解压约 14.4MB）：MSVC 精简引擎 + 简体中文/英文 fast 模型；
  - **RapidOCR 增强版**（下载约 21MB，解压约 34.1MB）：PP-OCRv5 mobile + ONNX Runtime，中英混排识别效果最好。
  - 下载完成后自动校验 SHA-256、解压到配置目录并切换为当前 OCR；删除 RapidOCR 时如 ONNX Runtime 正被占用，会在下次启动时自动清理。空闲 40 秒后释放 RapidOCR 会话以降低后台内存。
- **翻译服务**：谷歌翻译、微软翻译、Lingva / 备用翻译、ECDICT 英汉词典、DeepL、智谱 AI、Gemini、OpenAI 兼容接口等。
- **朗读**：每个翻译结果卡片支持 Windows SAPI 本地离线朗读。
- **设置即时生效**：翻译服务、OCR 识别、代理、快捷键、主题配色、开机自启动等设置修改后立即保存并生效，无需“保存并应用”。
- **专注的小窗体验**：OCR 弹出窗口不占任务栏，点击空白处自动收起；关闭主窗隐藏到系统托盘后台驻留；支持置顶、窗口位置/大小记忆、深浅主题与多套配色。
- **系统字体适配**：支持 noMeiryoUI 修改的系统界面字体，并修复 GPUI 下的字体渲染问题。

## 技术结构

| crate | 职责 |
| --- | --- |
| `crates/ocri-core` | 配置（`%APPDATA%/Ocri/config.json`）、数据模型、服务目录、错误格式化 |
| `crates/ocri-net` | reqwest HTTP 客户端、内置代理（HTTP/SOCKS5）、错误友好化 |
| `crates/ocri-services` | 翻译服务实现与内置 LLM 提示词 |
| `crates/ocri-ocr` | OCR 服务实现、离线 OCR 引擎包下载/校验/解压、RapidOCR 接入 |
| `crates/ocri-engine` | 无 UI 应用服务层：翻译调度、OCR 回退链、设置表单校验与写回 |
| `crates/ocri-platform` | Windows 平台能力：DPI 感知、全屏选区截图、全局快捷键、托盘、TTS、单实例等 |
| `crates/ocri-ui` | GPUI 界面与视图适配 |
| `crates/ocri-app` | 程序入口与组装（生成 `ocri.exe`） |

依赖方向：`ocri-core ← ocri-net ← ocri-services / ocri-ocr ← ocri-engine ← ocri-ui ← ocri-app`。

## 构建与测试

```bash
cargo test -p ocri-core -p ocri-services -p ocri-ocr -p ocri-engine -p ocri-platform
cargo build --release -p ocri-app
```

Windows 安装包使用 `installer/ocri.nsi`（NSIS）生成 `Ocri-Setup.exe`。CI 为 `.github/workflows/rust-windows.yml`，在 Windows runner 上执行格式检查、单测、Release 构建和安装包构建并上传工件。

## 配置与数据

- 配置路径：`%APPDATA%/Ocri/config.json`；测试/便携模式可用环境变量 `OCRI_CONFIG_DIR` 覆盖。
- 离线 OCR 引擎包：`%APPDATA%/Ocri/ocr/`。
- 首次启动 Ocri 时，若新配置不存在且旧版 `%APPDATA%/pot-rs/config.json` 存在，会自动把旧配置和离线包复制到 `%APPDATA%/Ocri/`。

## 许可证

[GPL-3.0-only](./LICENSE)。项目起源与第三方组件致谢见 [ATTRIBUTION.md](./ATTRIBUTION.md)。
