## 本次更新（v0.1.11）

- 应用图标最终版：扫描取景框四角加粗到66px并加长，中间 A 字放大并改用 Lato Black 字体、视觉居中；默认蓝色，替换上一版对话气泡图标。
- 窗口、任务栏与托盘图标在启动和切换设置主题配色时仍会实时跟随主题色；exe 文件与安装包静态图标同步更新为最终版。
- 设置界面最底部继续固定显示当前版本号（v0.1.11）。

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
