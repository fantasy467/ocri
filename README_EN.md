# Ocri

English | [简体中文](./README.md)

**Ocri — Screenshot OCR & Translation.** A fully native desktop app built with Rust + GPUI, with no Tauri, React, or WebView2 dependencies — small installers and fast startup.

[Download](#download) · [Features](#features) · [Architecture](#architecture) · [Build & Test](#build--test) · [Configuration & Data](#configuration--data)

## Download

Every release ships two Windows installers; see [Releases](https://github.com/fantasy467/ocri/releases). They are the same application with identical features, and **both include a built-in local OCR engine powered by Windows (Windows 10/11 system OCR, ready out of the box, no network connection or download required)**. The only difference is whether the two optional offline OCR engine packs, Tesseract and RapidOCR, are bundled:

| Installer | Contents | Who it's for |
| --- | --- | --- |
| **`Ocri-Setup-Full.exe` (Full)** | Main app + Windows built-in local OCR + bundled Tesseract Lightweight and RapidOCR Enhanced (PP-OCRv5 mobile + ONNX Runtime) | You want everything ready out of the box, or need Tesseract/RapidOCR directly in an offline environment without downloading anything in the app |
| **`Ocri-Setup-Lite.exe` (Lite)** | Main app + Windows built-in local OCR (ready out of the box); does not bundle the extra Tesseract and RapidOCR engine packs | You want the smallest installer, or only need Windows built-in OCR and can download other engines later on demand |

### Edition notes

- **Windows System OCR (both editions)**: the local recognition engine built into Windows 10/11, so OCR works offline right after installation — no network connection, extra download, or engine configuration required.
- **Full (about 33 MB)**: also pre-installs the Tesseract and RapidOCR offline packs into `%APPDATA%\Ocri\ocr\`. Once installed, you can select Tesseract or RapidOCR directly in Settings → OCR, with no download needed.
- **Lite (about 4.7 MB)**: only omits the two optional Tesseract/RapidOCR packs — **it still has offline OCR**. Windows System OCR works as usual, and you can download Tesseract Lightweight (about 6.1 MB, about 15.1 MB extracted) or RapidOCR Enhanced (about 22 MB, about 35.7 MB extracted) with one click in Settings → OCR → Offline OCR engine packs; SHA-256 is verified and the downloaded pack is extracted and selected automatically.
- **Upgrading in place**: both editions share the same install directory, settings, and hotkeys; installing the other edition over an existing installation switches cleanly, and offline packs already present in your user data directory are kept.
- **Online OCR**: OCR.space, Baidu OCR, Tencent Cloud OCR, Azure AI Vision, Google Cloud Vision, and custom vision/HTTP OCR are available in both editions; they require a network connection and your own API key or endpoint and are not bundled with the installer.

### Default shortcuts

On first install, launch at startup is enabled and the following global shortcuts are registered. Every shortcut can be re-recorded in Settings → 设置 and applied immediately, or cleared with its "清除" (Clear) button to leave it unset.

| Action | Default shortcut | Description |
| --- | --- | --- |
| OCR | `Alt+Shift+O` | Full-screen region capture → OCR → copy text to the clipboard and fill it into the translation box |
| Input Translation | `Alt+Shift+T` | Bring up the main window and focus the input box |
| Selection Translation | `Alt+Shift+D` | Read the selected text in the foreground app and translate it automatically |
| Screenshot | `Alt+Shift+S` | Active after enabling Screenshot & Pin; copies to the clipboard by default |
| Pin | `Alt+Shift+P` | Active after enabling Screenshot & Pin |

## Features

### OCR & Translation

- **Screenshot OCR & translation**: full-screen region capture → OCR → automatically copy the text to the clipboard and fill it into the translation box. The default global shortcut is `Alt+Shift+O`; click the input in Settings to record a new key combination.
- **One OCR engine at a time, parallel translations**: uses Windows built-in System OCR by default (local, offline, ready out of the box, no download required). Full can use the bundled Tesseract and RapidOCR directly; Lite can download those engine packs in the app when needed. OCR.space, Baidu OCR, Tencent Cloud OCR, Azure AI Vision, Google Cloud Vision, and custom vision/HTTP OCR are also supported. Translation cards run in parallel and do not block each other.
- **Offline OCR engine packs**: downloadable on demand in Settings → OCR → Offline OCR engine packs:
  - **Tesseract Lightweight**: stripped-down MSVC engine + Simplified Chinese/English fast models; small size, suitable for basic offline recognition.
  - **RapidOCR Enhanced**: PP-OCRv5 mobile + ONNX Runtime; best for mixed Chinese/English text, small fonts, and varied typefaces in screenshots.
  - Downloads are verified with SHA-256, extracted to the data directory, and selected as the active OCR engine. If ONNX Runtime is still in use when deleting RapidOCR, cleanup is retried on the next launch. The RapidOCR session is released after 40 seconds idle to reduce background memory; the idle check uses a non-blocking `try_lock`, so recognition in progress never stalls UI polling.
- **Translation services**: Google Translate (legacy GTX endpoint), Google Translate 2 (new web RPC / `batchexecute`), Google Cloud Translation, Microsoft Translator, Lingva / fallback, ECDICT English–Chinese dictionary, Volcengine Translate, Tencent Translator, Tencent TranSmart, Caiyun Translate, DeepL, Zhipu AI, Gemini, OpenAI-compatible APIs, etc. Both Google Translate entries, Volcengine Translate, Tencent Translator, Tencent TranSmart, Caiyun Translate, Microsoft Translator, and Lingva need no API key configuration.
- **Custom translation card order**: drag the handle to the left of a result card's title and drop it onto a target card to reorder. Hovering highlights the target card with a themed outline. The order is written to settings immediately and survives restarts, language changes, and other settings edits.
- **Read aloud**: every translation result card and the input toolbar support offline Windows SAPI text-to-speech. The input toolbar reads the current OCR result or typed text, automatically selects a matching system voice for Chinese, English, Japanese, Korean, or Russian, and clicking again stops playback.

### Input Translation & Selection Translation

- **Input Translation**: press `Alt+Shift+T` to bring up the main window and focus the input box, whether you are in Settings or Ocri is hidden in the tray.
- **Selection Translation**: press `Alt+Shift+D` to read the currently selected text in the foreground app, fill it into the input box, and translate it automatically. It reads the selection through the clipboard: the clipboard is used temporarily and the original plain text is restored when possible. Admin windows, terminals, or games may not support it, in which case the status bar explains the failure.
- **Clearable shortcuts**: every shortcut row (OCR, Input Translation, Selection Translation, Screenshot, and Pin) has a "清除" (Clear) button that removes the shortcut, sets it to unset, and releases the global hotkey. The recorder then shows "未设置" and can be clicked to record again; the cleared state persists across restarts.

### Screenshot & Pin (disabled by default)

Enable the master switch in Settings → 设置 → 截图与贴图 to use them. Screenshot and Pin each have their own global shortcut (defaults `Alt+Shift+S` and `Alt+Shift+P`).

- **Color-coded selection**: OCR, Screenshot, and Pin use different selection outline colors (OCR follows the theme primary color, Screenshot is green, Pin is orange), and the crosshair cursor is also colored by mode.
- **How to capture**: the window under the mouse is highlighted by default; click to capture the whole window, or press and drag to select a free region.
- **Clipboard only by default**: **a screenshot is copied to the clipboard only and no file is written by default**, so you can paste it into chat windows, documents, or browsers right away. Enable "Also save screenshots to folder" in the Screenshot card to copy to the clipboard and save a PNG to the configured folder (use "Choose Folder" to pick a folder with the modern Windows folder picker; leave empty to use the Ocri folder under Pictures).
- **Main window stays untouched**: triggering Screenshot/Pin never hides or alters the main window. If it is hidden it stays hidden; if it is open it stays visible and can be selected and captured itself. Nothing pops up or gets restored after capture (OCR still hides the main window first).
- **No popup and no toolbar**: Pin uses the same selection method, places the region directly at its original screen position, can be dragged, and closes on double-click.

### Interface & Experience

- **Focused small-window experience**: the OCR popup does not appear in the taskbar and hides when you click outside it. Closing the main window hides it to the system tray and keeps background services running. Supports always-on-top, remembered window position/size, light/dark themes, and multiple color palettes.
- **Immediate settings**: changes to translation services, OCR, proxy, hotkeys, theme colors, launch at startup, etc. are saved and applied immediately — no "Save & Apply" step.
- **Service self-test & collapsible cards**: every OCR/translation service parameter card has a "Test service" button that sends a real built-in test image or test phrase and shows Testing, Success (with elapsed time and result preview), or the failure reason. Click the active OCR service or a translation service name again to collapse/expand its parameters, links, and test button.
- **Theme-colored icon**: redesigned viewfinder + Lato Black letter A icon (thicker corners, blue by default). Window, taskbar, and tray icons update live to the active theme palette at startup and whenever the palette changes; the `.exe` and installers use a static default blue icon. The current version is always shown at the bottom of Settings.
- **System font support**: supports system UI fonts modified by noMeiryoUI (v2.0 adaptation spec, single "Follow system UI font" toggle, takes effect after restart, log written to `system_font.log`), plus fixes for GPUI font rendering issues.
- **Cirrus atomic controls & motion**: stateless spring solving preserves velocity across interrupted animations; Switch uses three springs for color, position, and thumb diameter; button press produces radius deformation with 15% squeeze feedback; connected button groups expand on press and let neighbors shrink synchronously with a 4 px safety gap; ripples and hover state layers are clipped to each host's four independent corner radii, avoiding square gray corners; Tabs indicator slides smoothly, dropdowns spring-scale/fade in, and the 2 px linear progress bar sweeps across the full container width.
- **Atom gallery `--gallery`**: run `ocri.exe --gallery` to open a dedicated gallery window (add `--gallery-dark` for the dark theme) for interactive checks of Switch, buttons, connected button groups, rounded ripples, Tabs, dropdowns, and the 2 px linear progress bar. It does not affect normal startup or the main UI.

### About & Updates

- At the bottom of the Settings tab is a collapsed-by-default About card; click its title to expand and see the current version, update check, and links to the GitHub repository, Releases, Issues, license, and third-party attribution.
- The first expansion checks the latest stable GitHub release automatically, and you can also click "Check for updates" manually. The update check prefers GitHub's public Releases Atom feed (no token, not subject to anonymous API rate limits) and falls back to the GitHub API if the feed cannot be read.
- When a newer version is found it shows the version, release date, release notes, and a button to open the Release page for download.

## Architecture

| Crate | Responsibility |
| --- | --- |
| `crates/ocri-core` | Settings (`%APPDATA%/Ocri/config.json`), data models, service catalog, error formatting |
| `crates/ocri-net` | reqwest HTTP client, built-in proxy (HTTP/SOCKS5), friendly error messages |
| `crates/ocri-services` | Translation service implementations and built-in LLM prompts |
| `crates/ocri-ocr` | OCR services, offline OCR pack download/checksum/extract, RapidOCR integration |
| `crates/ocri-engine` | UI-free application services: translation scheduling, OCR fallback chain, settings validation and persistence |
| `crates/ocri-platform` | Windows platform capabilities: DPI awareness, full-screen selection capture, global hotkeys, tray, TTS, single instance, etc. |
| `crates/ocri-ui` | GPUI UI and view adapters |
| `crates/ocri-app` | Entry point and assembly (produces `ocri.exe`) |

Dependency direction: `ocri-core ← ocri-net ← ocri-services / ocri-ocr ← ocri-engine ← ocri-ui ← ocri-app`.

## Build & Test

```bash
cargo test -p ocri-core -p ocri-services -p ocri-ocr -p ocri-engine -p ocri-platform
cargo build --release -p ocri-app
```

Build both installers on Windows (requires NSIS 3):

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-installers.ps1
```

The script downloads and verifies two pinned offline OCR engine packs into `ocr-bundled/`, then invokes `installer/ocri.nsi` to produce:

- `Ocri-Setup-Lite.exe`: without the extra Tesseract/RapidOCR offline engine packs (still includes Windows built-in local OCR);
- `Ocri-Setup-Full.exe`: packages Tesseract and RapidOCR from `ocr-bundled/` via `/DFULL_EDITION`.

CI is `.github/workflows/rust-windows.yml`. On every run it performs format checks, unit tests, the release build, and both Lite and Full installer builds, then uploads the installer artifacts. Pushing a `v*` tag automatically creates a GitHub Release with `Ocri-Setup-Full.exe`, `Ocri-Setup-Lite.exe`, and `ocri.exe`, using the current release's update notes and edition notes in `.github/RELEASE_BODY.md`.

## Configuration & Data

| Item | Path | Notes |
| --- | --- | --- |
| Settings file | `%APPDATA%/Ocri/config.json` | Set the `OCRI_CONFIG_DIR` environment variable for testing/portable mode |
| Offline OCR engine packs | `%APPDATA%/Ocri/ocr/` | Pre-installed by Full; downloaded in-app by Lite |

## License

[GPL-3.0-only](./LICENSE). Third-party components and credits are listed in [ATTRIBUTION.md](./ATTRIBUTION.md).
