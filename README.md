# Ocri

简体中文 | [English](./README_EN.md)

**Ocri — 截图 OCR 与翻译。** 纯原生 Rust + GPUI 桌面应用，不依赖 Tauri、React 或 WebView2，安装包轻量、启动快。

[下载](#下载) · [功能](#功能) · [技术结构](#技术结构) · [构建与测试](#构建与测试) · [配置与数据](#配置与数据)

## 下载

每次发布同时提供两个 Windows 安装包，见 [Releases](https://github.com/fantasy467/ocri/releases)。两者是同一个软件、功能完全相同，**都内置 Windows 系统自带的本地 OCR 识别引擎（Windows 10/11 系统 OCR，开箱即用、无需联网或下载）**；唯一区别是是否额外附带 Tesseract 和 RapidOCR 两个离线 OCR 引擎包。

| 安装包 | 包含内容 | 适合谁 |
| --- | --- | --- |
| **`Ocri-Setup-Full.exe`（完整版）** | 主程序 + Windows 系统自带本地 OCR + 额外附带的 Tesseract 轻量版与 RapidOCR 增强版（PP-OCRv5 mobile + ONNX Runtime） | 想开箱即用，或需要在离线环境下直接使用 Tesseract/RapidOCR 而不想在软件内再下载 |
| **`Ocri-Setup-Lite.exe`（精简版）** | 主程序 + Windows 系统自带本地 OCR（开箱即用）；不额外附带 Tesseract 与 RapidOCR 引擎包 | 安装包尽量小，或只需要 Windows 自带 OCR，其他引擎以后按需下载 |

### 版本说明

- **Windows 系统 OCR（两版都有）**：Windows 10/11 自带的本地识别引擎，装完即可离线识别，不需要联网，也不需要额外下载或配置任何引擎包。
- **完整版（约33MB）**：额外预置 Tesseract 与 RapidOCR 两个离线引擎包到 `%APPDATA%\Ocri\ocr\`，装好后在「设置 → OCR 识别」里可直接选择，无需联网下载。
- **精简版（约4.7MB）**：只是不额外附带 Tesseract 与 RapidOCR 这两个可选引擎包，**并不是没有离线 OCR**；Windows 系统 OCR 照常可用，也可在「设置 → OCR 识别 → 离线 OCR 引擎包」中按需一键下载 Tesseract 轻量版（约6.1MB，解压约15.1MB）或 RapidOCR 增强版（约22MB，解压约35.7MB），下载后自动校验 SHA-256、解压并切换为当前 OCR。
- **覆盖安装**：两个版本共用同一安装目录、配置与快捷键，安装另一个版本可直接覆盖切换；完整版已安装的离线包会保留在用户配置目录，供程序继续使用。
- **在线 OCR**：OCR.space、百度 OCR、腾讯云 OCR、Azure AI Vision、Google Cloud Vision、自定义视觉/HTTP OCR 两版都提供入口，使用时需要联网并填写自己的 Key 或接口地址，不随安装包内置。

### 默认快捷键

首次安装后默认启用开机自启动，并注册以下全局快捷键；均可在「设置 → 设置」中点击录制修改并立即生效，也可点击右侧「清除」设为未设置。

| 功能 | 默认快捷键 | 说明 |
| --- | --- | --- |
| OCR 识屏 | `Alt+Shift+O` | 全屏选区 → OCR → 自动复制文本并回填翻译 |
| 输入翻译 | `Alt+Shift+T` | 呼出主窗口并聚焦输入框 |
| 划词翻译 | `Alt+Shift+D` | 读取当前前台应用选中的文字并自动翻译 |
| 截图 | `Alt+Shift+S` | 开启「截图与贴图」后生效，默认只复制到剪贴板 |
| 贴图 | `Alt+Shift+P` | 开启「截图与贴图」后生效 |

## 功能

### OCR 与翻译

- **截图 OCR 与翻译**：全屏选区截图 → OCR → 自动复制到剪贴板并回填翻译；默认全局快捷键 `Alt+Shift+O`，可在设置页点击输入框直接录制新组合键。
- **OCR 单选，多翻译并行**：默认使用 Windows 自带的系统 OCR（本地离线识别，开箱即用、无需下载）；完整版可直接使用额外附带的 Tesseract 与 RapidOCR，精简版可在软件内按需下载这两个引擎包；同时支持 OCR.space、百度 OCR、腾讯云 OCR、Azure AI Vision、Google Cloud Vision 以及自定义视觉/HTTP OCR。翻译卡片并行返回，互不阻塞。
- **离线 OCR 引擎包**：在「设置 → OCR 识别 → 离线 OCR 引擎包」中按需下载：
  - **Tesseract 轻量版**：MSVC 精简引擎 + 简体中文/英文 fast 模型，体积小，适合离线基础识别；
  - **RapidOCR 增强版**：PP-OCRv5 mobile + ONNX Runtime，中英混排、小字与多字体截图识别效果最好。
  - 下载完成后自动校验 SHA-256、解压到配置目录并切换为当前 OCR。删除 RapidOCR 时如 ONNX Runtime 正被占用，会在下次启动时自动清理；空闲40秒后释放 RapidOCR 会话以降低后台内存，空闲检查使用非阻塞 `try_lock`，识别进行中也不会卡住界面轮询。
- **翻译服务**：谷歌翻译（GTX 老接口）、谷歌翻译 2（新版网页 RPC / `batchexecute`）、Google Cloud 翻译、微软翻译、Lingva / 备用翻译、ECDICT 英汉词典、火山翻译、腾讯翻译君、腾讯交互翻译、彩云小译、DeepL、智谱 AI、Gemini、OpenAI 兼容接口等。其中两个谷歌翻译、火山翻译、腾讯翻译君、腾讯交互翻译、彩云小译、微软翻译和 Lingva 无需配置 Key。
- **翻译卡片自定义排序**：按住翻译结果卡片标题左侧的拖动抓手，拖到目标卡片上松开即可调整顺序；鼠标悬停时目标卡片会显示主题色描边。顺序会立即写入配置，重启、切换语言或修改其它设置后保持不变。
- **朗读**：每个翻译结果卡片和输入框底部工具栏都支持 Windows SAPI 本地离线朗读；输入框朗读按钮会朗读当前 OCR 识别结果或手动输入的文字，自动检测为中文、英文、日文、韩文、俄文时自动匹配对应系统语音，再次点击可停止。

### 输入翻译与划词翻译

- **输入翻译**：按 `Alt+Shift+T` 直接呼出主窗口并聚焦输入框，无论当前在设置页还是已隐藏到托盘。
- **划词翻译**：按 `Alt+Shift+D` 读取当前前台应用选中的文字，填入输入框并自动翻译。它通过剪贴板读取选中文本，会临时使用剪贴板并尽量恢复原纯文本；管理员窗口、终端或游戏等非标准控件可能读取失败，此时会在窗口状态栏提示原因。
- **快捷键可清除**：每一项快捷键（OCR 识屏、输入翻译、划词翻译、截图、贴图）旁边都有「清除」按钮，点击即可取消该快捷键并设为未设置，不再占用全局热键；录制框显示「未设置」，之后仍可点击重新录制，清空状态重启后保持。

### 截图与贴图（默认关闭）

在「设置 → 设置 → 截图与贴图」中打开总开关后生效，截图与贴图分别设置独立全局快捷键（默认 `Alt+Shift+S`、`Alt+Shift+P`）。

- **选区颜色区分**：OCR 识屏、截图、贴图的选区选框颜色不同（识屏跟随主题色、截图绿色、贴图橙色），十字光标也会按当前模式着色。
- **截图方式**：鼠标悬停的窗口会默认高亮框选，单击直接截整个窗口，按住拖动则从按下位置自由框选。
- **默认只复制到剪贴板**：**截图完成后默认只复制到剪贴板、不保存文件**，可直接粘贴到聊天窗口、文档或浏览器；需要留档时可在截图设置里开启「同时保存截图到文件夹」，之后截图会复制到剪贴板并保存 PNG 到指定目录（可用「选择目录」按钮鼠标选文件夹，留空使用图片目录下的 Ocri 文件夹）。
- **不改变主窗口**：截图/贴图触发时不会隐藏或改动主窗口；窗口已隐藏则保持隐藏，窗口打开时保持显示，可直接框选并截取 Ocri 窗口本身，完成后也不会额外弹出或恢复主窗口（OCR 识屏仍会先隐藏主窗口）。
- **无弹窗、无工具条**：贴图使用同样的框选方式，完成后将选区直接贴在屏幕原位置，可拖动，双击关闭。

### 界面与体验

- **专注的小窗体验**：OCR 弹出窗口不占任务栏，点击空白处自动收起；关闭主窗隐藏到系统托盘后台驻留；支持置顶、窗口位置/大小记忆、深浅主题与多套配色。
- **设置即时生效**：翻译服务、OCR 识别、代理、快捷键、主题配色、开机自启动等设置修改后立即保存并生效，无需“保存并应用”。
- **服务自测与折叠**：每个 OCR / 翻译服务的参数卡片底部都有「测试服务」按钮，会真实发送内置测试图或测试词，并显示测试中、测试成功（附耗时与结果预览）或测试失败原因；再次点击当前 OCR 服务或翻译服务名称可收起 / 展开其参数、链接与测试按钮。
- **主题同色图标**：全新的扫描取景框 + Lato Black 字母 A 图标（四角加粗、默认蓝色），窗口、任务栏与右下角托盘图标会在启动及切换设置主题配色时实时变为对应的主题色；exe 文件与安装包使用静态默认蓝色图标。设置页最底部固定显示当前版本号。
- **系统字体适配**：支持 noMeiryoUI 修改的系统界面字体（v2.0 适配规范，唯一开关「跟随系统界面字体」重启生效，日志写入 `system_font.log`），并修复 GPUI 下的字体渲染问题。
- **Cirrus 原子控件与动效**：无状态解析弹簧支持动画中断速度连续，Switch 三弹簧分别驱动颜色、位移与滑块直径；按钮按压有圆角形变与 15% 挤压反馈，连接按钮组按下时扩张并让相邻按钮同步让宽且保留 4px 安全边距；Ripple 与悬停状态层按宿主四独立圆角严格裁切，不再出现尖角矩形灰块；Tabs 指示条平滑滑动，下拉菜单弹簧缩放淡入，2px 线性加载条按容器宽度完整扫过。
- **原子验收页 `--gallery`**：运行 `ocri.exe --gallery` 打开独立验收窗口（附加 `--gallery-dark` 可直接查看深色主题），集中交互验收 Switch、按钮与连接按钮组、圆角水波纹、Tabs、下拉菜单与 2px 线性加载条；不影响默认启动与主界面。

### 关于与更新

- 设置页最底部有一个默认收起的「关于」折叠卡片，点击标题展开，提供当前版本、检查更新、GitHub 仓库、Release、Issues、开源许可和第三方组件说明入口。
- 首次展开会自动检查 GitHub 最新正式版，也可手动点击「检查更新」；检查更新优先读取 GitHub 公开的 Releases Atom 订阅（无需 Token，不受 API 匿名限流影响），读取失败时回退 GitHub API。
- 发现新版本时显示版本号、发布日期、更新说明和打开 Release 页面下载的按钮。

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

在 Windows 上构建两个安装包（需要 NSIS 3）：

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-installers.ps1
```

脚本会下载并校验两个固定版本的离线 OCR 引擎包到 `ocr-bundled/`，然后调用 `installer/ocri.nsi` 分别生成：

- `Ocri-Setup-Lite.exe`：不带额外的 Tesseract/RapidOCR 离线引擎包（仍包含 Windows 系统自带的本地 OCR）；
- `Ocri-Setup-Full.exe`：通过 `/DFULL_EDITION` 把 `ocr-bundled/` 中的 Tesseract 与 RapidOCR 一并打包。

CI 为 `.github/workflows/rust-windows.yml`，每次在 Windows runner 上执行格式检查、单测、Release 构建、精简版与完整版安装包构建，并上传两个安装包工件。推送 `v*` 标签时，CI 会自动创建对应的 GitHub Release，上传 `Ocri-Setup-Full.exe`、`Ocri-Setup-Lite.exe` 与 `ocri.exe`，发布说明使用 `.github/RELEASE_BODY.md` 中的本次更新与版本区别说明。

## 配置与数据

| 内容 | 路径 | 说明 |
| --- | --- | --- |
| 配置文件 | `%APPDATA%/Ocri/config.json` | 测试/便携模式可用环境变量 `OCRI_CONFIG_DIR` 覆盖路径 |
| 离线 OCR 引擎包 | `%APPDATA%/Ocri/ocr/` | 完整版安装时预置；精简版在软件内下载 |

## 许可证

[GPL-3.0-only](./LICENSE)。第三方组件与出处致谢见 [ATTRIBUTION.md](./ATTRIBUTION.md)。
