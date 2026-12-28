//! Native Windows screenshot overlay (window hover preselect, click-window / drag
//! free selection), screenshot review toolbar and lightweight pinned image windows.
//!
//! The selection overlay and pinned images intentionally use lightweight Win32/GDI
//! windows rather than GPUI windows: capture and pinning stay instant and pinned
//! images cost roughly 4 bytes per pixel plus minimal window overhead.

use std::ffi::c_void;
use std::io::Write;
use std::mem::{size_of, zeroed};
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use chrono::Local;
use windows_sys::Win32::Foundation::{
    GlobalFree, COLORREF, HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows_sys::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen,
    CreateRoundRectRgn, CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect,
    GetDC, GetDIBits, GetMonitorInfoW, GetStockObject, InvalidateRect, MonitorFromPoint, PtInRect,
    ReleaseDC, RoundRect, SelectObject, SetBkMode, SetStretchBltMode, SetTextColor, SetWindowRgn,
    StretchDIBits, UpdateWindow, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLACK_BRUSH,
    CLEARTYPE_QUALITY, DEFAULT_CHARSET, DIB_RGB_COLORS, DT_CENTER, DT_LEFT, DT_NOPREFIX,
    DT_SINGLELINE, DT_VCENTER, FW_SEMIBOLD, HALFTONE, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    NULL_BRUSH, NULL_PEN, PAINTSTRUCT, PS_SOLID, SRCCOPY, TRANSPARENT,
};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows_sys::Win32::System::Ole::{CF_DIB, CF_DIBV5};
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, EnumWindows, GetClassNameW, GetClientRect, GetCursorPos, GetDesktopWindow,
    GetMessageW, GetShellWindow, GetSystemMetrics, GetWindowLongPtrW, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, LoadCursorW, MessageBoxW, PostMessageW,
    PostQuitMessage, RegisterClassW, SetForegroundWindow, SetLayeredWindowAttributes,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, TrackPopupMenu, TranslateMessage, CS_HREDRAW,
    CS_VREDRAW, GWLP_USERDATA, HWND_TOPMOST, IDC_ARROW, IDC_CROSS, LWA_ALPHA, MA_NOACTIVATE,
    MB_ICONWARNING, MB_OK, MB_SETFOREGROUND, MF_STRING, MSG, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_SHOWWINDOW, SW_SHOW, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON,
    TPM_TOPALIGN, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NULL, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR,
    WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::{ScreenshotMode, ScreenshotOptions, ScreenshotOutcome, ScreenshotToolbarFlags};

const OVERLAY_CLASS: &str = "OcriSelectionOverlayV2";
const PREVIEW_CLASS: &str = "OcriScreenshotPreview";
const TOOLBAR_CLASS: &str = "OcriScreenshotToolbar";
const PIN_CLASS: &str = "OcriPinWindow";
const DRAG_THRESHOLD: i32 = 4;
const TOOLBAR_BUTTON_H: i32 = 32;
const TOOLBAR_PAD: i32 = 6;
const TOOLBAR_GAP: i32 = 4;
const TOOLBAR_TOP: i32 = 6;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn rgb_to_colorref(rgb: u32) -> COLORREF {
    let r = (rgb >> 16) & 0xff;
    let g = (rgb >> 8) & 0xff;
    let b = rgb & 0xff;
    (b << 16) | (g << 8) | r
}

fn blend_rgb(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let lerp = |x: u32, y: u32| -> u32 {
        ((x as f32 * (1.0 - t) + y as f32 * t).round() as i32).clamp(0, 255) as u32
    };
    (lerp((a >> 16) & 0xff, (b >> 16) & 0xff) << 16)
        | (lerp((a >> 8) & 0xff, (b >> 8) & 0xff) << 8)
        | lerp(a & 0xff, b & 0xff)
}

fn encode_png(rgba: &[u8], w: u32, h: u32) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(rgba).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

fn rgba_to_bgra(rgba: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; rgba.len()];
    for (dst, src) in out.chunks_exact_mut(4).zip(rgba.chunks_exact(4)) {
        dst[0] = src[2];
        dst[1] = src[1];
        dst[2] = src[0];
        dst[3] = src[3];
    }
    out
}

fn bgra_to_rgba(bgra: &[u8]) -> Vec<u8> {
    rgba_to_bgra(bgra)
}

fn decode_png_to_rgba(bytes: &[u8]) -> Result<(Vec<u8>, i32, i32), String> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let src = &buf[..info.buffer_size()];
    let w = info.width as i32;
    let h = info.height as i32;
    if w <= 0 || h <= 0 {
        return Err("图片尺寸无效".into());
    }
    let out = match info.color_type {
        png::ColorType::Rgba => src.to_vec(),
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity((w * h * 4) as usize);
            for px in src.chunks_exact(3) {
                out.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity((w * h * 4) as usize);
            for px in src.chunks_exact(2) {
                out.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
            }
            out
        }
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity((w * h * 4) as usize);
            for &g in src {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
        other => return Err(format!("不支持的 PNG 颜色类型：{other:?}")),
    };
    Ok((out, w, h))
}

fn parse_dib_to_rgba(bytes: &[u8]) -> Result<(Vec<u8>, i32, i32), String> {
    if bytes.len() < 40 {
        return Err("剪贴板 DIB 数据过短".into());
    }
    let header_size = u32::from_le_bytes(bytes[0..4].try_into().unwrap()) as usize;
    let width = i32::from_le_bytes(bytes[4..8].try_into().unwrap());
    let height_raw = i32::from_le_bytes(bytes[8..12].try_into().unwrap());
    let bit_count = u16::from_le_bytes(bytes[14..16].try_into().unwrap());
    let compression = u32::from_le_bytes(bytes[16..20].try_into().unwrap());
    let clr_used = u32::from_le_bytes(bytes[32..36].try_into().unwrap()) as usize;
    if width <= 0 || height_raw == 0 || header_size < 40 || bytes.len() < header_size {
        return Err("剪贴板图片尺寸无效".into());
    }
    if bit_count != 32 && bit_count != 24 {
        return Err("剪贴板图片位深不支持（仅支持 24/32 位）".into());
    }
    if compression != 0 && compression != 3 {
        return Err("剪贴板图片压缩格式不支持".into());
    }
    let top_down = height_raw < 0;
    let height = height_raw.unsigned_abs() as i32;
    let bpp = (bit_count / 8) as usize;
    let row_stride = ((width as usize * bpp + 3) / 4) * 4;
    let mut offset = header_size;
    if compression == 3 && header_size == 40 {
        offset += 12;
    }
    if clr_used > 0 && clr_used <= 256 {
        offset += clr_used * 4;
    }
    if offset + row_stride * height as usize > bytes.len() {
        return Err("剪贴板 DIB 数据不完整".into());
    }
    let mut rgba = vec![0u8; (width as usize) * (height as usize) * 4];
    for y in 0..height {
        let src_y = if top_down { y } else { height - 1 - y } as usize;
        let row_start = offset + src_y * row_stride;
        for x in 0..width {
            let px = row_start + x as usize * bpp;
            let dst = ((y as usize) * width as usize + x as usize) * 4;
            if bpp == 4 {
                rgba[dst] = bytes[px + 2];
                rgba[dst + 1] = bytes[px + 1];
                rgba[dst + 2] = bytes[px];
                rgba[dst + 3] = 255;
            } else {
                rgba[dst] = bytes[px + 2];
                rgba[dst + 1] = bytes[px + 1];
                rgba[dst + 2] = bytes[px];
                rgba[dst + 3] = 255;
            }
        }
    }
    Ok((rgba, width, height))
}

unsafe fn clipboard_global_bytes(handle: HANDLE) -> Result<Vec<u8>, String> {
    if handle.is_null() {
        return Err("剪贴板数据读取失败".into());
    }
    let hglobal = handle as HGLOBAL;
    let size = GlobalSize(hglobal);
    if size == 0 {
        return Err("剪贴板图片为空".into());
    }
    let ptr = GlobalLock(hglobal) as *const u8;
    if ptr.is_null() {
        return Err("剪贴板图片锁定失败".into());
    }
    let data = std::slice::from_raw_parts(ptr, size).to_vec();
    let _ = GlobalUnlock(hglobal);
    Ok(data)
}

unsafe fn read_clipboard_image() -> Result<(Vec<u8>, i32, i32), String> {
    let mut opened = false;
    for _ in 0..8 {
        if OpenClipboard(null_mut()) != 0 {
            opened = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    if !opened {
        return Err("无法打开剪贴板".into());
    }
    let result = (|| {
        if IsClipboardFormatAvailable(CF_DIB as u32) != 0 {
            let data = clipboard_global_bytes(GetClipboardData(CF_DIB as u32))?;
            return parse_dib_to_rgba(&data);
        }
        if IsClipboardFormatAvailable(CF_DIBV5 as u32) != 0 {
            let data = clipboard_global_bytes(GetClipboardData(CF_DIBV5 as u32))?;
            return parse_dib_to_rgba(&data);
        }
        let png_fmt = RegisterClipboardFormatW(wide("PNG").as_ptr());
        if png_fmt != 0 && IsClipboardFormatAvailable(png_fmt) != 0 {
            let data = clipboard_global_bytes(GetClipboardData(png_fmt))?;
            return decode_png_to_rgba(&data);
        }
        Err("剪贴板里没有图片".into())
    })();
    let _ = CloseClipboard();
    result
}

unsafe fn copy_image_to_clipboard(bgra_top_down: &[u8], w: i32, h: i32) -> Result<(), String> {
    if w <= 0 || h <= 0 {
        return Err("图片尺寸无效".into());
    }
    let pixel_bytes = (w as usize) * (h as usize) * 4;
    if bgra_top_down.len() < pixel_bytes {
        return Err("图片数据不完整".into());
    }
    let total = 40 + pixel_bytes;
    let hglobal = GlobalAlloc(GMEM_MOVEABLE, total);
    if hglobal.is_null() {
        return Err("无法分配剪贴板内存".into());
    }
    let ptr = GlobalLock(hglobal) as *mut u8;
    if ptr.is_null() {
        let _ = GlobalFree(hglobal);
        return Err("无法锁定剪贴板内存".into());
    }
    let mut header: BITMAPINFOHEADER = zeroed();
    header.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    header.biWidth = w;
    header.biHeight = h;
    header.biPlanes = 1;
    header.biBitCount = 32;
    header.biCompression = BI_RGB;
    header.biSizeImage = pixel_bytes as u32;
    std::ptr::copy_nonoverlapping(
        &header as *const BITMAPINFOHEADER as *const u8,
        ptr,
        size_of::<BITMAPINFOHEADER>(),
    );
    let pixels = ptr.add(40);
    for y in 0..h {
        let src_y = (h - 1 - y) as usize;
        let src = &bgra_top_down[src_y * (w as usize) * 4..(src_y + 1) * (w as usize) * 4];
        let dst = pixels.add(y as usize * (w as usize) * 4);
        std::ptr::copy_nonoverlapping(src.as_ptr(), dst, src.len());
    }
    let _ = GlobalUnlock(hglobal);

    let mut opened = false;
    for _ in 0..8 {
        if OpenClipboard(null_mut()) != 0 {
            opened = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    if !opened {
        let _ = GlobalFree(hglobal);
        return Err("无法打开剪贴板".into());
    }
    let _ = EmptyClipboard();
    let res = SetClipboardData(CF_DIB as u32, hglobal as HANDLE);
    let _ = CloseClipboard();
    if res.is_null() {
        let _ = GlobalFree(hglobal);
        Err("写入剪贴板失败".into())
    } else {
        Ok(())
    }
}

fn default_save_dir() -> PathBuf {
    PathBuf::from(crate::default_screenshot_dir())
}

fn save_png_to_dir(dir: &str, png: &[u8]) -> Result<String, String> {
    let base = if dir.trim().is_empty() {
        default_save_dir()
    } else {
        PathBuf::from(dir.trim())
    };
    std::fs::create_dir_all(&base)
        .map_err(|e| format!("无法创建保存目录 {}：{e}", base.display()))?;
    let stem = format!("Ocri_{}", Local::now().format("%Y%m%d_%H%M%S"));
    for idx in 0..1000 {
        let name = if idx == 0 {
            format!("{stem}.png")
        } else {
            format!("{stem}_{idx}.png")
        };
        let path = base.join(name);
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                file.write_all(png)
                    .map_err(|e| format!("写入截图文件失败：{e}"))?;
                return Ok(path.to_string_lossy().to_string());
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("创建截图文件失败：{e}")),
        }
    }
    Err("保存截图失败：同名文件过多".into())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Selecting,
    Review,
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReviewAction {
    Save,
    Copy,
    Pin,
    Ocr,
    Close,
}

#[derive(Clone, Copy)]
struct ToolButton {
    action: ReviewAction,
    label: &'static str,
    rect: RECT,
    primary: bool,
}

// Session 只在创建它的截图线程（含其窗口回调）内使用；HWND 句柄仅作为不透明标识保存。
unsafe impl Send for Session {}

struct Session {
    vx: i32,
    vy: i32,
    vw: i32,
    vh: i32,
    shot: Vec<u8>,
    options: ScreenshotOptions,
    overlay: HWND,
    preview: HWND,
    toolbar: HWND,
    phase: Phase,
    start: Option<(i32, i32)>,
    current: (i32, i32),
    dragging: bool,
    hover_rect: Option<(i32, i32, i32, i32)>,
    selected: Option<(i32, i32, i32, i32)>,
    png: Vec<u8>,
    crop_bgra: Vec<u8>,
    crop_w: i32,
    crop_h: i32,
    buttons: Vec<ToolButton>,
    toolbar_w: i32,
    toolbar_h: i32,
    hover_button: Option<usize>,
    pressed_button: Option<usize>,
    outcome: Option<Result<ScreenshotOutcome, String>>,
}

fn session() -> &'static Mutex<Option<Session>> {
    static S: OnceLock<Mutex<Option<Session>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(None))
}

fn with_session<R>(f: impl FnOnce(&mut Session) -> R) -> Option<R> {
    let mut guard = session().lock().ok()?;
    guard.as_mut().map(f)
}

static CAPTURE_BUSY: AtomicBool = AtomicBool::new(false);

struct BusyGuard;
impl Drop for BusyGuard {
    fn drop(&mut self) {
        CAPTURE_BUSY.store(false, Ordering::SeqCst);
    }
}

fn clear_session() {
    if let Ok(mut guard) = session().lock() {
        *guard = None;
    }
}

unsafe fn ensure_class(name: &str, proc_: WndProc, cursor: *const u16, style: u32) {
    let class_name = wide(name);
    let hinstance = GetModuleHandleW(null());
    let wc = WNDCLASSW {
        style,
        lpfnWndProc: Some(proc_),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: null_mut(),
        hCursor: LoadCursorW(null_mut(), cursor),
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: class_name.as_ptr(),
    };
    let _ = RegisterClassW(&wc);
}

type WndProc = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

fn lparam_xy(lparam: LPARAM) -> (i32, i32) {
    (
        (lparam & 0xffff) as i16 as i32,
        ((lparam >> 16) & 0xffff) as i16 as i32,
    )
}

fn point_in_rect(rect: &RECT, x: i32, y: i32) -> bool {
    x >= rect.left && x < rect.right && y >= rect.top && y < rect.bottom
}

fn end_capture(outcome: Result<ScreenshotOutcome, String>) {
    let hwnds = with_session(|s| {
        if s.outcome.is_some() {
            return None;
        }
        s.outcome = Some(outcome);
        s.phase = Phase::Done;
        Some((s.preview, s.toolbar, s.overlay))
    })
    .flatten();
    if let Some((preview, toolbar, overlay)) = hwnds {
        unsafe {
            if !preview.is_null() {
                DestroyWindow(preview);
            }
            if !toolbar.is_null() {
                DestroyWindow(toolbar);
            }
            if !overlay.is_null() {
                DestroyWindow(overlay);
            }
        }
    }
}

unsafe fn capture_screen_rgba(x: i32, y: i32, w: i32, h: i32) -> Result<Vec<u8>, String> {
    let screen_dc = GetDC(null_mut());
    if screen_dc.is_null() {
        return Err("获取屏幕 DC 失败".into());
    }
    let mem_dc = CreateCompatibleDC(screen_dc);
    let bmp = CreateCompatibleBitmap(screen_dc, w, h);
    let old = SelectObject(mem_dc, bmp);
    let ok = BitBlt(mem_dc, 0, 0, w, h, screen_dc, x, y, SRCCOPY);
    let mut bmi: BITMAPINFO = zeroed();
    bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = w;
    bmi.bmiHeader.biHeight = -h;
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB;
    let mut buf = vec![0u8; (w * h * 4) as usize];
    let lines = GetDIBits(
        mem_dc,
        bmp,
        0,
        h as u32,
        buf.as_mut_ptr() as *mut c_void,
        &mut bmi,
        DIB_RGB_COLORS,
    );
    SelectObject(mem_dc, old);
    let _ = DeleteObject(bmp);
    let _ = DeleteDC(mem_dc);
    ReleaseDC(null_mut(), screen_dc);
    if ok == 0 || lines == 0 {
        return Err("屏幕截图失败".into());
    }
    let mut rgba = vec![0u8; buf.len()];
    for (i, chunk) in buf.chunks_exact(4).enumerate() {
        rgba[i * 4] = chunk[2];
        rgba[i * 4 + 1] = chunk[1];
        rgba[i * 4 + 2] = chunk[0];
        rgba[i * 4 + 3] = 255;
    }
    Ok(rgba)
}

fn tool_button_width(label: &str) -> i32 {
    let text_w: i32 = label
        .chars()
        .map(|c| if c.is_ascii() { 8 } else { 14 })
        .sum();
    (text_w + 24).max(52)
}

fn build_toolbar_buttons(flags: &ScreenshotToolbarFlags) -> (Vec<ToolButton>, i32, i32) {
    let mut defs: Vec<(ReviewAction, &'static str, bool)> = Vec::new();
    if flags.save {
        defs.push((ReviewAction::Save, "保存", true));
    }
    if flags.copy {
        defs.push((ReviewAction::Copy, "复制", false));
    }
    if flags.pin {
        defs.push((ReviewAction::Pin, "贴图", false));
    }
    if flags.ocr {
        defs.push((ReviewAction::Ocr, "OCR 识别", false));
    }
    defs.push((ReviewAction::Close, "关闭", false));
    let mut x = TOOLBAR_PAD;
    let mut buttons = Vec::new();
    for (action, label, primary) in defs {
        let w = tool_button_width(label);
        buttons.push(ToolButton {
            action,
            label,
            rect: RECT {
                left: x,
                top: TOOLBAR_TOP,
                right: x + w,
                bottom: TOOLBAR_TOP + TOOLBAR_BUTTON_H,
            },
            primary,
        });
        x += w + TOOLBAR_GAP;
    }
    let width = (x - TOOLBAR_GAP + TOOLBAR_PAD).max(80);
    let height = TOOLBAR_TOP * 2 + TOOLBAR_BUTTON_H;
    (buttons, width, height)
}

unsafe fn set_round_region(hwnd: HWND, w: i32, h: i32, radius: i32) {
    let rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, radius, radius);
    if !rgn.is_null() {
        let _ = SetWindowRgn(hwnd, rgn, 1);
    }
}

fn enter_review(
    rel_rect: (i32, i32, i32, i32),
    png: Vec<u8>,
    crop_rgba: &[u8],
    cw: i32,
    ch: i32,
    error_note: Option<String>,
) -> Result<(), String> {
    let crop_bgra = rgba_to_bgra(crop_rgba);
    let (vx, vy, vw, vh, overlay, toolbar_w, toolbar_h) = {
        let mut info = None;
        with_session(|s| {
            let (b, w, h) = build_toolbar_buttons(&s.options.toolbar);
            s.phase = Phase::Review;
            s.selected = Some(rel_rect);
            s.png = png;
            s.crop_bgra = crop_bgra;
            s.crop_w = cw;
            s.crop_h = ch;
            s.buttons = b.clone();
            s.toolbar_w = w;
            s.toolbar_h = h;
            s.hover_button = None;
            s.pressed_button = None;
            info = Some((s.vx, s.vy, s.vw, s.vh, s.overlay, w, h));
        })
        .ok_or_else(|| "截图会话已结束".to_string())?;
        info.unwrap()
    };
    let (l, t, r, b) = rel_rect;
    let sx = vx + l;
    let sy = vy + t;
    let sw = r - l;
    let sh = b - t;
    let preview_x = sx - 2;
    let preview_y = sy - 2;
    let preview_w = sw + 4;
    let preview_h = sh + 4;

    let mut tx = sx;
    let max_tx = vx + vw - toolbar_w - 8;
    if tx > max_tx {
        tx = max_tx;
    }
    if tx < vx + 8 {
        tx = vx + 8;
    }
    let mut ty = sy + sh + 8;
    if ty + toolbar_h > vy + vh - 8 {
        ty = sy - toolbar_h - 8;
    }
    if ty < vy + 8 {
        ty = vy + 8;
    }

    unsafe {
        ensure_class(PREVIEW_CLASS, preview_proc, IDC_ARROW, 0);
        ensure_class(TOOLBAR_CLASS, toolbar_proc, IDC_ARROW, 0);
        let hinstance = GetModuleHandleW(null());
        let preview = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            wide(PREVIEW_CLASS).as_ptr(),
            wide("Ocri 截图预览").as_ptr(),
            WS_POPUP,
            preview_x,
            preview_y,
            preview_w,
            preview_h,
            overlay,
            null_mut(),
            hinstance,
            null_mut(),
        );
        if preview.is_null() {
            return Err("创建截图预览窗口失败".into());
        }
        let toolbar = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            wide(TOOLBAR_CLASS).as_ptr(),
            wide("Ocri 截图工具条").as_ptr(),
            WS_POPUP,
            tx,
            ty,
            toolbar_w,
            toolbar_h,
            overlay,
            null_mut(),
            hinstance,
            null_mut(),
        );
        if toolbar.is_null() {
            DestroyWindow(preview);
            return Err("创建截图工具条失败".into());
        }
        set_round_region(toolbar, toolbar_w, toolbar_h, 20);
        with_session(|s| {
            s.preview = preview;
            s.toolbar = toolbar;
        });
        ShowWindow(preview, SW_SHOW);
        ShowWindow(toolbar, SW_SHOW);
        SetWindowPos(
            preview,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        SetWindowPos(
            toolbar,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        InvalidateRect(preview, null(), 1);
        InvalidateRect(toolbar, null(), 1);
        let _ = UpdateWindow(preview);
        let _ = UpdateWindow(toolbar);
        SetForegroundWindow(overlay);
        SetFocus(overlay);
    }
    if let Some(note) = error_note {
        unsafe {
            let text = wide(&format!("保存失败：{note}"));
            let title = wide("Ocri 截图");
            MessageBoxW(
                overlay,
                text.as_ptr(),
                title.as_ptr(),
                MB_OK | MB_ICONWARNING | MB_SETFOREGROUND,
            );
        }
    }
    Ok(())
}

fn execute_review_action(action: ReviewAction) {
    let snapshot = with_session(|s| {
        (
            s.png.clone(),
            s.crop_bgra.clone(),
            s.crop_w,
            s.crop_h,
            s.options.save_dir.clone(),
            s.options.theme.clone(),
            s.vx,
            s.vy,
            s.selected,
            s.overlay,
        )
    });
    let Some((png, bgra, cw, ch, save_dir, _theme, vx, vy, selected, overlay)) = snapshot else {
        return;
    };
    match action {
        ReviewAction::Save => match save_png_to_dir(&save_dir, &png) {
            Ok(path) => end_capture(Ok(ScreenshotOutcome::Saved { path })),
            Err(e) => unsafe {
                let text = wide(&format!("保存失败：{e}"));
                let title = wide("Ocri 截图");
                MessageBoxW(
                    overlay,
                    text.as_ptr(),
                    title.as_ptr(),
                    MB_OK | MB_ICONWARNING | MB_SETFOREGROUND,
                );
                if let Some(toolbar) = with_session(|s| s.toolbar) {
                    if !toolbar.is_null() {
                        InvalidateRect(toolbar, null(), 1);
                    }
                }
            },
        },
        ReviewAction::Copy => match unsafe { copy_image_to_clipboard(&bgra, cw, ch) } {
            Ok(()) => end_capture(Ok(ScreenshotOutcome::Copied)),
            Err(e) => unsafe {
                let text = wide(&format!("复制失败：{e}"));
                let title = wide("Ocri 截图");
                MessageBoxW(
                    overlay,
                    text.as_ptr(),
                    title.as_ptr(),
                    MB_OK | MB_ICONWARNING | MB_SETFOREGROUND,
                );
            },
        },
        ReviewAction::Pin => {
            let (x, y) = selected
                .map(|(l, t, _, _)| (vx + l, vy + t))
                .unwrap_or((vx, vy));
            end_capture(Ok(ScreenshotOutcome::Pin { png, x, y }));
        }
        ReviewAction::Ocr => end_capture(Ok(ScreenshotOutcome::Ocr { png })),
        ReviewAction::Close => end_capture(Ok(ScreenshotOutcome::Cancelled)),
    }
}

fn complete_selection(rel_rect: (i32, i32, i32, i32)) {
    let prepared = with_session(|s| {
        let (l, t, r, b) = rel_rect;
        let cw = r - l;
        let ch = b - t;
        if cw < 2 || ch < 2 {
            return None;
        }
        let vw = s.vw;
        let mut crop = vec![0u8; (cw * ch * 4) as usize];
        for row in 0..ch {
            let src = (((t + row) * vw + l) * 4) as usize;
            let dst = (row * cw * 4) as usize;
            let len = (cw * 4) as usize;
            crop[dst..dst + len].copy_from_slice(&s.shot[src..src + len]);
        }
        // 选区完成后立即释放整张虚拟屏幕截图，避免停留工具条期间多占一份全屏内存。
        s.shot = Vec::new();
        Some((crop, cw, ch, s.options.clone(), s.vx + l, s.vy + t))
    })
    .flatten();
    let Some((crop, cw, ch, options, screen_x, screen_y)) = prepared else {
        return;
    };
    let png = match encode_png(&crop, cw as u32, ch as u32) {
        Ok(png) => png,
        Err(e) => {
            end_capture(Err(format!("编码截图失败：{e}")));
            return;
        }
    };
    match options.mode {
        ScreenshotMode::Ocr => end_capture(Ok(ScreenshotOutcome::Ocr { png })),
        ScreenshotMode::Pin => end_capture(Ok(ScreenshotOutcome::Pin {
            png,
            x: screen_x,
            y: screen_y,
        })),
        ScreenshotMode::Screenshot => {
            if options.auto_save {
                match save_png_to_dir(&options.save_dir, &png) {
                    Ok(path) => end_capture(Ok(ScreenshotOutcome::Saved { path })),
                    Err(e) => {
                        if let Err(err) = enter_review(rel_rect, png, &crop, cw, ch, Some(e)) {
                            end_capture(Err(err));
                        }
                    }
                }
            } else if let Err(err) = enter_review(rel_rect, png, &crop, cw, ch, None) {
                end_capture(Err(err));
            }
        }
    }
}

struct WindowSearchCtx {
    point: POINT,
    own_pid: u32,
    overlay: HWND,
    vx: i32,
    vy: i32,
    vw: i32,
    vh: i32,
    result: Option<RECT>,
}

unsafe extern "system" fn enum_window_proc(hwnd: HWND, lparam: LPARAM) -> i32 {
    if lparam == 0 {
        return 1;
    }
    let ctx = &mut *(lparam as *mut WindowSearchCtx);
    if hwnd == ctx.overlay
        || hwnd == GetShellWindow()
        || hwnd == GetDesktopWindow()
        || IsWindowVisible(hwnd) == 0
        || IsIconic(hwnd) != 0
    {
        return 1;
    }
    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == ctx.own_pid {
        return 1;
    }
    let mut class_buf = [0u16; 128];
    let len = GetClassNameW(hwnd, class_buf.as_mut_ptr(), class_buf.len() as i32);
    if len > 0 {
        let class = String::from_utf16_lossy(&class_buf[..len as usize]);
        if matches!(
            class.as_str(),
            "Progman"
                | "WorkerW"
                | "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "Windows.UI.Core.CoreWindow"
        ) {
            return 1;
        }
    }
    let mut cloaked: u32 = 0;
    if DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED as u32,
        &mut cloaked as *mut u32 as *mut c_void,
        size_of::<u32>() as u32,
    ) == 0
        && cloaked != 0
    {
        return 1;
    }
    let mut rect: RECT = zeroed();
    let dwm_ok = DwmGetWindowAttribute(
        hwnd,
        DWMWA_EXTENDED_FRAME_BOUNDS as u32,
        &mut rect as *mut RECT as *mut c_void,
        size_of::<RECT>() as u32,
    ) == 0;
    if !dwm_ok && GetWindowRect(hwnd, &mut rect) == 0 {
        return 1;
    }
    if rect.right - rect.left < 4 || rect.bottom - rect.top < 4 {
        return 1;
    }
    if PtInRect(&rect, ctx.point) == 0 {
        return 1;
    }
    let left = rect.left.max(ctx.vx);
    let top = rect.top.max(ctx.vy);
    let right = rect.right.min(ctx.vx + ctx.vw);
    let bottom = rect.bottom.min(ctx.vy + ctx.vh);
    if right - left < 4 || bottom - top < 4 {
        return 1;
    }
    ctx.result = Some(RECT {
        left,
        top,
        right,
        bottom,
    });
    0
}

unsafe fn window_rect_below_overlay(
    overlay: HWND,
    screen_x: i32,
    screen_y: i32,
) -> Option<(i32, i32, i32, i32)> {
    let (vx, vy, vw, vh) = with_session(|s| (s.vx, s.vy, s.vw, s.vh))?;
    let mut ctx = WindowSearchCtx {
        point: POINT {
            x: screen_x,
            y: screen_y,
        },
        own_pid: GetCurrentProcessId(),
        overlay,
        vx,
        vy,
        vw,
        vh,
        result: None,
    };
    EnumWindows(
        Some(enum_window_proc),
        &mut ctx as *mut WindowSearchCtx as LPARAM,
    );
    ctx.result
        .map(|r| (r.left - vx, r.top - vy, r.right - vx, r.bottom - vy))
}

unsafe fn update_hover_at(overlay: HWND, x: i32, y: i32) -> bool {
    let Some((vx, vy, enabled, current)) =
        with_session(|s| (s.vx, s.vy, s.options.hover_window, s.hover_rect))
    else {
        return false;
    };
    if !enabled {
        let changed = current.is_some();
        if changed {
            with_session(|s| s.hover_rect = None);
        }
        return changed;
    }
    if let Some((l, t, r, b)) = current {
        if x >= l && x < r && y >= t && y < b {
            return false;
        }
    }
    let rect = window_rect_below_overlay(overlay, vx + x, vy + y);
    let changed = rect != current;
    if changed {
        with_session(|s| s.hover_rect = rect);
    }
    changed
}

fn find_button_at(s: &Session, x: i32, y: i32) -> Option<usize> {
    s.buttons.iter().position(|b| point_in_rect(&b.rect, x, y))
}

unsafe fn paint_overlay(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let hdc = BeginPaint(hwnd, &mut ps);
    if hdc.is_null() {
        return;
    }
    let mut full: RECT = zeroed();
    let _ = GetClientRect(hwnd, &mut full);
    let black = GetStockObject(BLACK_BRUSH as _);
    let _ = FillRect(hdc, &full, black as _);
    let info = with_session(|s| {
        let rect = match s.phase {
            Phase::Selecting => {
                if s.dragging {
                    s.start.map(|(sx, sy)| {
                        (
                            sx.min(s.current.0),
                            sy.min(s.current.1),
                            sx.max(s.current.0),
                            sy.max(s.current.1),
                        )
                    })
                } else {
                    s.hover_rect
                }
            }
            Phase::Review => s.selected,
            Phase::Done => None,
        };
        rect.map(|rect| (rect, s.options.theme.primary))
    })
    .flatten();
    if let Some(((l, t, r, b), primary)) = info {
        if r - l > 1 && b - t > 1 {
            let pen = CreatePen(PS_SOLID, 2, rgb_to_colorref(primary));
            let old_pen = SelectObject(hdc, pen);
            let old_brush = SelectObject(hdc, GetStockObject(NULL_BRUSH as _));
            let _ = windows_sys::Win32::Graphics::Gdi::Rectangle(hdc, l, t, r, b);
            SelectObject(hdc, old_brush);
            SelectObject(hdc, old_pen);
            let _ = DeleteObject(pen);
            if r - l > 30 && b - t > 16 {
                let label = format!("{} x {}", r - l, b - t);
                let wlabel = wide(&label);
                let mut rc = RECT {
                    left: l + 4,
                    top: if t >= 26 { t - 24 } else { t + 4 },
                    right: r.max(l + 120),
                    bottom: if t >= 26 { t - 4 } else { t + 24 },
                };
                let font = CreateFontW(
                    -14,
                    0,
                    0,
                    0,
                    600,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET as u32,
                    0,
                    0,
                    CLEARTYPE_QUALITY as u32,
                    0,
                    wide("Microsoft YaHei UI").as_ptr(),
                );
                let old_font = SelectObject(hdc, font as _);
                SetBkMode(hdc, TRANSPARENT as i32);
                SetTextColor(hdc, 0x00FF_FFFF);
                DrawTextW(
                    hdc,
                    wlabel.as_ptr(),
                    -1,
                    &mut rc,
                    DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
                );
                SelectObject(hdc, old_font);
                let _ = DeleteObject(font as _);
            }
        }
    }
    let _ = EndPaint(hwnd, &ps);
}

unsafe fn paint_preview(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let hdc = BeginPaint(hwnd, &mut ps);
    if hdc.is_null() {
        return;
    }
    let data = with_session(|s| {
        if s.crop_w <= 0 || s.crop_h <= 0 {
            return None;
        }
        Some((
            s.crop_bgra.clone(),
            s.crop_w,
            s.crop_h,
            s.options.theme.primary,
        ))
    })
    .flatten();
    if let Some((bgra, cw, ch, primary)) = data {
        let mut client: RECT = zeroed();
        let _ = GetClientRect(hwnd, &mut client);
        let brush = CreateSolidBrush(rgb_to_colorref(primary));
        let mut edge = RECT {
            left: 0,
            top: 0,
            right: client.right,
            bottom: 2,
        };
        let _ = FillRect(hdc, &edge, brush);
        edge = RECT {
            left: 0,
            top: client.bottom - 2,
            right: client.right,
            bottom: client.bottom,
        };
        let _ = FillRect(hdc, &edge, brush);
        edge = RECT {
            left: 0,
            top: 0,
            right: 2,
            bottom: client.bottom,
        };
        let _ = FillRect(hdc, &edge, brush);
        edge = RECT {
            left: client.right - 2,
            top: 0,
            right: client.right,
            bottom: client.bottom,
        };
        let _ = FillRect(hdc, &edge, brush);
        let _ = DeleteObject(brush);
        let mut bmi: BITMAPINFO = zeroed();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = cw;
        bmi.bmiHeader.biHeight = -ch;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;
        SetStretchBltMode(hdc, HALFTONE);
        StretchDIBits(
            hdc,
            2,
            2,
            cw,
            ch,
            0,
            0,
            cw,
            ch,
            bgra.as_ptr() as *const c_void,
            &bmi,
            DIB_RGB_COLORS,
            SRCCOPY,
        );
    }
    let _ = EndPaint(hwnd, &ps);
}

unsafe fn paint_toolbar(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let hdc = BeginPaint(hwnd, &mut ps);
    if hdc.is_null() {
        return;
    }
    let data = with_session(|s| {
        (
            s.buttons.clone(),
            s.toolbar_w,
            s.toolbar_h,
            s.hover_button,
            s.pressed_button,
            s.options.theme.clone(),
        )
    });
    let Some((buttons, tw, th, hover, pressed, theme)) = data else {
        let _ = EndPaint(hwnd, &ps);
        return;
    };
    let bg = CreateSolidBrush(rgb_to_colorref(theme.surface));
    let mut full = RECT {
        left: 0,
        top: 0,
        right: tw,
        bottom: th,
    };
    let _ = FillRect(hdc, &full, bg);
    let _ = DeleteObject(bg);
    let font = CreateFontW(
        -14,
        0,
        0,
        0,
        FW_SEMIBOLD as i32,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        0,
        0,
        CLEARTYPE_QUALITY as u32,
        0,
        wide("Microsoft YaHei UI").as_ptr(),
    );
    let old_font = SelectObject(hdc, font as _);
    SetBkMode(hdc, TRANSPARENT as i32);
    for (idx, button) in buttons.iter().enumerate() {
        let is_hover = hover == Some(idx);
        let is_pressed = pressed == Some(idx);
        let (fill, text_color) = if button.primary {
            let c = if is_pressed {
                blend_rgb(theme.primary, 0x000000, 0.12)
            } else if is_hover {
                blend_rgb(theme.primary, 0xFFFFFF, 0.08)
            } else {
                theme.primary
            };
            (c, theme.on_primary)
        } else if is_pressed {
            (
                blend_rgb(theme.surface, theme.on_surface, 0.12),
                theme.on_surface,
            )
        } else if is_hover {
            (
                blend_rgb(theme.surface, theme.on_surface, 0.08),
                theme.on_surface,
            )
        } else {
            (theme.surface, theme.on_surface)
        };
        if button.primary || is_hover || is_pressed {
            let brush = CreateSolidBrush(rgb_to_colorref(fill));
            let old_brush = SelectObject(hdc, brush);
            let old_pen = SelectObject(hdc, GetStockObject(NULL_PEN as _));
            let r = button.rect;
            let _ = RoundRect(hdc, r.left, r.top, r.right, r.bottom, 16, 16);
            SelectObject(hdc, old_pen);
            SelectObject(hdc, old_brush);
            let _ = DeleteObject(brush);
        }
        let label = wide(button.label);
        let mut rc = button.rect;
        SetTextColor(hdc, rgb_to_colorref(text_color));
        DrawTextW(
            hdc,
            label.as_ptr(),
            -1,
            &mut rc,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
    }
    SelectObject(hdc, old_font);
    let _ = DeleteObject(font as _);
    let _ = EndPaint(hwnd, &ps);
}

unsafe extern "system" fn overlay_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_LBUTTONDOWN => {
            let phase = with_session(|s| s.phase);
            if phase == Some(Phase::Review) {
                end_capture(Ok(ScreenshotOutcome::Cancelled));
                return 0;
            }
            let (x, y) = lparam_xy(lparam);
            with_session(|s| {
                if s.phase == Phase::Selecting {
                    s.start = Some((x, y));
                    s.current = (x, y);
                    s.dragging = false;
                }
            });
            SetCapture(hwnd);
            InvalidateRect(hwnd, null(), 0);
            0
        }
        WM_MOUSEMOVE => {
            let (x, y) = lparam_xy(lparam);
            let mut need_repaint = false;
            let phase = with_session(|s| {
                if s.phase != Phase::Selecting {
                    return Phase::Done;
                }
                if let Some((sx, sy)) = s.start {
                    s.current = (x, y);
                    if !s.dragging
                        && ((x - sx).abs() > DRAG_THRESHOLD || (y - sy).abs() > DRAG_THRESHOLD)
                    {
                        s.dragging = true;
                    }
                    need_repaint = s.dragging;
                }
                s.phase
            });
            if phase == Some(Phase::Selecting) {
                let selecting_drag =
                    with_session(|s| s.start.is_some() && s.dragging) == Some(true);
                if !selecting_drag && update_hover_at(hwnd, x, y) {
                    need_repaint = true;
                }
                if need_repaint || selecting_drag {
                    InvalidateRect(hwnd, null(), 0);
                }
            }
            0
        }
        WM_LBUTTONUP => {
            let (x, y) = lparam_xy(lparam);
            let _ = ReleaseCapture();
            let finished = with_session(|s| {
                if s.phase != Phase::Selecting {
                    return None;
                }
                let start = s.start.take()?;
                s.current = (x, y);
                let dragging = s.dragging
                    || (x - start.0).abs() > DRAG_THRESHOLD
                    || (y - start.1).abs() > DRAG_THRESHOLD;
                s.dragging = false;
                if dragging {
                    let l = start.0.min(x);
                    let t = start.1.min(y);
                    let r = start.0.max(x);
                    let b = start.1.max(y);
                    let (l, t, r, b) = (l.max(0), t.max(0), r.min(s.vw), b.min(s.vh));
                    if r - l >= 4 && b - t >= 4 {
                        Some((l, t, r, b))
                    } else {
                        None
                    }
                } else {
                    let hover = s.hover_rect;
                    if s.options.hover_window {
                        hover.filter(|&(l, t, r, b)| {
                            start.0 >= l && start.0 < r && start.1 >= t && start.1 < b
                        })
                    } else {
                        None
                    }
                }
            })
            .flatten();
            if let Some(rect) = finished {
                complete_selection(rect);
            } else {
                InvalidateRect(hwnd, null(), 0);
            }
            0
        }
        WM_RBUTTONUP => {
            end_capture(Ok(ScreenshotOutcome::Cancelled));
            0
        }
        WM_KEYDOWN => {
            let vk = wparam as u32;
            let phase = with_session(|s| s.phase);
            if vk == 0x1B {
                end_capture(Ok(ScreenshotOutcome::Cancelled));
                return 0;
            }
            if phase == Some(Phase::Review) {
                let ctrl = (GetKeyState(0x11) as u16 & 0x8000) != 0;
                if ctrl && vk == 0x53 {
                    execute_review_action(ReviewAction::Save);
                    return 0;
                }
                if ctrl && vk == 0x43 {
                    execute_review_action(ReviewAction::Copy);
                    return 0;
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_PAINT => {
            paint_overlay(hwnd);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        WM_SETCURSOR => {
            let cursor = LoadCursorW(null_mut(), IDC_CROSS);
            windows_sys::Win32::UI::WindowsAndMessaging::SetCursor(cursor);
            return 1;
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn preview_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            paint_preview(hwnd);
            0
        }
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_LBUTTONDOWN => 0,
        WM_RBUTTONUP => {
            end_capture(Ok(ScreenshotOutcome::Cancelled));
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn toolbar_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_MOUSEMOVE => {
            let (x, y) = lparam_xy(lparam);
            let changed = with_session(|s| {
                let hit = find_button_at(s, x, y);
                if hit != s.hover_button {
                    s.hover_button = hit;
                    true
                } else {
                    false
                }
            })
            .unwrap_or(false);
            if changed {
                InvalidateRect(hwnd, null(), 0);
            }
            0
        }
        WM_LBUTTONDOWN => {
            let (x, y) = lparam_xy(lparam);
            with_session(|s| {
                s.pressed_button = find_button_at(s, x, y);
                s.hover_button = s.pressed_button;
            });
            SetCapture(hwnd);
            InvalidateRect(hwnd, null(), 0);
            0
        }
        WM_LBUTTONUP => {
            let (x, y) = lparam_xy(lparam);
            let _ = ReleaseCapture();
            let action = with_session(|s| {
                let hit = find_button_at(s, x, y);
                let pressed = s.pressed_button.take();
                s.hover_button = hit;
                hit.filter(|h| Some(*h) == pressed)
                    .and_then(|h| s.buttons.get(h).map(|b| b.action))
            })
            .flatten();
            InvalidateRect(hwnd, null(), 0);
            if let Some(action) = action {
                execute_review_action(action);
            }
            0
        }
        WM_PAINT => {
            paint_toolbar(hwnd);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn capture_screenshot(options: ScreenshotOptions) -> Result<ScreenshotOutcome, String> {
    if CAPTURE_BUSY.swap(true, Ordering::SeqCst) {
        return Err("已有截图正在进行".into());
    }
    let _guard = BusyGuard;
    unsafe {
        let vx = GetSystemMetrics(76);
        let vy = GetSystemMetrics(77);
        let vw = GetSystemMetrics(78);
        let vh = GetSystemMetrics(79);
        if vw <= 0 || vh <= 0 {
            return Err("无法获取屏幕尺寸".into());
        }
        let shot = capture_screen_rgba(vx, vy, vw, vh)?;
        {
            let mut guard = session().lock().map_err(|_| "截图状态锁失败".to_string())?;
            *guard = Some(Session {
                vx,
                vy,
                vw,
                vh,
                shot,
                options,
                overlay: null_mut(),
                preview: null_mut(),
                toolbar: null_mut(),
                phase: Phase::Selecting,
                start: None,
                current: (0, 0),
                dragging: false,
                hover_rect: None,
                selected: None,
                png: Vec::new(),
                crop_bgra: Vec::new(),
                crop_w: 0,
                crop_h: 0,
                buttons: Vec::new(),
                toolbar_w: 0,
                toolbar_h: 0,
                hover_button: None,
                pressed_button: None,
                outcome: None,
            });
        }
        ensure_class(
            OVERLAY_CLASS,
            overlay_proc,
            IDC_CROSS,
            CS_HREDRAW | CS_VREDRAW,
        );
        let hinstance = GetModuleHandleW(null());
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
            wide(OVERLAY_CLASS).as_ptr(),
            wide("Ocri 选区").as_ptr(),
            WS_POPUP,
            vx,
            vy,
            vw,
            vh,
            null_mut(),
            null_mut(),
            hinstance,
            null_mut(),
        );
        if hwnd.is_null() {
            clear_session();
            return Err("创建选区窗口失败".into());
        }
        with_session(|s| s.overlay = hwnd);
        SetLayeredWindowAttributes(hwnd, 0, 110, LWA_ALPHA);
        ShowWindow(hwnd, SW_SHOW);
        let _ = UpdateWindow(hwnd);
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
        let mut cursor: POINT = zeroed();
        if GetCursorPos(&mut cursor) != 0 {
            update_hover_at(hwnd, cursor.x - vx, cursor.y - vy);
            InvalidateRect(hwnd, null(), 0);
        }
        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let outcome = session()
            .lock()
            .ok()
            .and_then(|mut guard| guard.take())
            .and_then(|mut s| s.outcome.take());
        match outcome {
            Some(res) => res,
            None => Ok(ScreenshotOutcome::Cancelled),
        }
    }
}

// ---------------- Pinned image windows ----------------

static PIN_OCR_TX: OnceLock<Mutex<Option<Sender<Vec<u8>>>>> = OnceLock::new();

pub fn set_pin_ocr_sender(tx: Sender<Vec<u8>>) {
    let slot = PIN_OCR_TX.get_or_init(|| Mutex::new(None));
    if let Ok(mut guard) = slot.lock() {
        *guard = Some(tx);
    }
}

fn send_pin_ocr(png: Vec<u8>) -> bool {
    let Some(slot) = PIN_OCR_TX.get() else {
        return false;
    };
    let Some(tx) = slot.lock().ok().and_then(|g| g.clone()) else {
        return false;
    };
    tx.send(png).is_ok()
}

struct PinState {
    bgra: Vec<u8>,
    width: i32,
    height: i32,
    scale: f32,
    drag: Option<(i32, i32, i32, i32)>, // cursor x/y, window left/top
}

fn clamp_work_pos(x: i32, y: i32, w: i32, h: i32) -> (i32, i32) {
    unsafe {
        let mut pt = POINT { x, y };
        let monitor = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut mi) != 0 {
            let work = mi.rcWork;
            let nx = x.clamp(work.left, (work.right - w).max(work.left));
            let ny = y.clamp(work.top, (work.bottom - h).max(work.top));
            return (nx, ny);
        }
        pt = POINT { x, y };
        (pt.x, pt.y)
    }
}

fn center_on_cursor_monitor(w: i32, h: i32) -> (i32, i32) {
    unsafe {
        let mut cursor: POINT = zeroed();
        if GetCursorPos(&mut cursor) == 0 {
            cursor = POINT { x: 0, y: 0 };
        }
        let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut mi) == 0 {
            return (100, 100);
        }
        let work = mi.rcWork;
        (
            work.left + (work.right - work.left - w) / 2,
            work.top + (work.bottom - work.top - h) / 2,
        )
    }
}

unsafe fn pin_handle_copy(state: &PinState) {
    if let Err(e) = copy_image_to_clipboard(&state.bgra, state.width, state.height) {
        let text = wide(&format!("复制失败：{e}"));
        let title = wide("Ocri 贴图");
        let hwnd = foreground_window();
        MessageBoxW(hwnd, text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONWARNING);
    }
}

unsafe fn foreground_window() -> HWND {
    windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow()
}

unsafe fn pin_handle_ocr(state: &PinState) {
    let rgba = bgra_to_rgba(&state.bgra);
    if let Ok(png) = encode_png(&rgba, state.width as u32, state.height as u32) {
        if !send_pin_ocr(png) {
            let text = wide("OCR 识别暂不可用");
            let title = wide("Ocri 贴图");
            MessageBoxW(
                foreground_window(),
                text.as_ptr(),
                title.as_ptr(),
                MB_OK | MB_ICONWARNING,
            );
        }
    }
}

unsafe fn pin_reset_scale(hwnd: HWND, state: &mut PinState) {
    if (state.scale - 1.0).abs() < 0.001 {
        return;
    }
    let mut rect: RECT = zeroed();
    if GetWindowRect(hwnd, &mut rect) == 0 {
        return;
    }
    let cx = (rect.left + rect.right) / 2;
    let cy = (rect.top + rect.bottom) / 2;
    let nw = state.width.max(1);
    let nh = state.height.max(1);
    let x = cx - nw / 2;
    let y = cy - nh / 2;
    let (x, y) = clamp_work_pos(x, y, nw, nh);
    state.scale = 1.0;
    SetWindowPos(hwnd, HWND_TOPMOST, x, y, nw, nh, SWP_NOACTIVATE);
    InvalidateRect(hwnd, null(), 1);
}

unsafe extern "system" fn pin_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PinState;
    match msg {
        WM_LBUTTONDOWN => {
            if !ptr.is_null() {
                let state = &mut *ptr;
                let mut cursor: POINT = zeroed();
                GetCursorPos(&mut cursor);
                let mut rect: RECT = zeroed();
                GetWindowRect(hwnd, &mut rect);
                state.drag = Some((cursor.x, cursor.y, rect.left, rect.top));
                SetCapture(hwnd);
            }
            0
        }
        WM_MOUSEMOVE => {
            if !ptr.is_null() {
                let state = &mut *ptr;
                if let Some((cx, cy, wx, wy)) = state.drag {
                    let mut cursor: POINT = zeroed();
                    GetCursorPos(&mut cursor);
                    let nx = wx + (cursor.x - cx);
                    let ny = wy + (cursor.y - cy);
                    SetWindowPos(
                        hwnd,
                        HWND_TOPMOST,
                        nx,
                        ny,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
            }
            0
        }
        WM_LBUTTONUP => {
            if !ptr.is_null() {
                (*ptr).drag = None;
            }
            let _ = ReleaseCapture();
            0
        }
        WM_MOUSEWHEEL => {
            if !ptr.is_null() {
                let state = &mut *ptr;
                let delta = ((wparam >> 16) & 0xffff) as i16;
                let factor = if delta > 0 { 1.1 } else { 1.0 / 1.1 };
                let new_scale = (state.scale * factor).clamp(0.1, 8.0);
                if (new_scale - state.scale).abs() > 0.001 {
                    let mut rect: RECT = zeroed();
                    if GetWindowRect(hwnd, &mut rect) != 0 {
                        let cx = (rect.left + rect.right) / 2;
                        let cy = (rect.top + rect.bottom) / 2;
                        let nw = ((state.width as f32) * new_scale).round().max(1.0) as i32;
                        let nh = ((state.height as f32) * new_scale).round().max(1.0) as i32;
                        let (x, y) = clamp_work_pos(cx - nw / 2, cy - nh / 2, nw, nh);
                        state.scale = new_scale;
                        SetWindowPos(hwnd, HWND_TOPMOST, x, y, nw, nh, SWP_NOACTIVATE);
                        InvalidateRect(hwnd, null(), 1);
                    }
                }
            }
            0
        }
        WM_RBUTTONUP => {
            if !ptr.is_null() {
                let state = &mut *ptr;
                let menu = CreatePopupMenu();
                if !menu.is_null() {
                    let _ = AppendMenuW(menu, MF_STRING, 1, wide("复制图片").as_ptr());
                    let _ = AppendMenuW(menu, MF_STRING, 2, wide("识别文字").as_ptr());
                    let _ = AppendMenuW(menu, MF_STRING, 3, wide("还原大小").as_ptr());
                    let _ = AppendMenuW(menu, MF_STRING, 4, wide("关闭贴图").as_ptr());
                    let mut cursor: POINT = zeroed();
                    GetCursorPos(&mut cursor);
                    SetForegroundWindow(hwnd);
                    let cmd = TrackPopupMenu(
                        menu,
                        TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_TOPALIGN | TPM_LEFTALIGN,
                        cursor.x,
                        cursor.y,
                        0,
                        hwnd,
                        null(),
                    );
                    let _ = DestroyMenu(menu);
                    PostMessageW(hwnd, WM_NULL, 0, 0);
                    match cmd {
                        1 => pin_handle_copy(state),
                        2 => pin_handle_ocr(state),
                        3 => pin_reset_scale(hwnd, state),
                        4 => {
                            let _ = DestroyWindow(hwnd);
                        }
                        _ => {}
                    }
                }
            }
            0
        }
        WM_KEYDOWN => {
            if wparam as u32 == 0x1B {
                let _ = DestroyWindow(hwnd);
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            if !hdc.is_null() {
                if !ptr.is_null() {
                    let state = &*ptr;
                    let mut client: RECT = zeroed();
                    let _ = GetClientRect(hwnd, &mut client);
                    let mut bmi: BITMAPINFO = zeroed();
                    bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
                    bmi.bmiHeader.biWidth = state.width;
                    bmi.bmiHeader.biHeight = -state.height;
                    bmi.bmiHeader.biPlanes = 1;
                    bmi.bmiHeader.biBitCount = 32;
                    bmi.bmiHeader.biCompression = BI_RGB;
                    SetStretchBltMode(hdc, HALFTONE);
                    StretchDIBits(
                        hdc,
                        0,
                        0,
                        client.right,
                        client.bottom,
                        0,
                        0,
                        state.width,
                        state.height,
                        state.bgra.as_ptr() as *const c_void,
                        &bmi,
                        DIB_RGB_COLORS,
                        SRCCOPY,
                    );
                }
                let _ = EndPaint(hwnd, &ps);
            }
            0
        }
        WM_ERASEBKGND => 1,
        WM_DESTROY => {
            let ptr = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) as *mut PinState;
            if !ptr.is_null() {
                drop(Box::from_raw(ptr));
            }
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn spawn_pin_window(rgba: Vec<u8>, w: i32, h: i32, pos: Option<(i32, i32)>) -> Result<(), String> {
    if w <= 0 || h <= 0 || rgba.len() < (w as usize) * (h as usize) * 4 {
        return Err("贴图尺寸无效".into());
    }
    let bgra = rgba_to_bgra(&rgba);
    let (x, y) = pos.unwrap_or_else(|| center_on_cursor_monitor(w, h));
    let (x, y) = clamp_work_pos(x, y, w, h);
    std::thread::Builder::new()
        .name("ocri-pin".into())
        .stack_size(512 * 1024)
        .spawn(move || unsafe {
            ensure_class(PIN_CLASS, pin_proc, IDC_ARROW, 0);
            let hinstance = GetModuleHandleW(null());
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                wide(PIN_CLASS).as_ptr(),
                wide("Ocri 贴图").as_ptr(),
                WS_POPUP,
                x,
                y,
                w,
                h,
                null_mut(),
                null_mut(),
                hinstance,
                null_mut(),
            );
            if hwnd.is_null() {
                return;
            }
            let state = Box::new(PinState {
                bgra,
                width: w,
                height: h,
                scale: 1.0,
                drag: None,
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);
            ShowWindow(hwnd, SW_SHOW);
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            );
            let _ = UpdateWindow(hwnd);
            let mut msg: MSG = zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn create_pin_from_png(png: Vec<u8>, x: Option<i32>, y: Option<i32>) -> Result<(), String> {
    let (rgba, w, h) = decode_png_to_rgba(&png)?;
    let pos = x.zip(y);
    spawn_pin_window(rgba, w, h, pos)
}

pub fn create_pin_from_clipboard() -> Result<(), String> {
    let (rgba, w, h) = unsafe { read_clipboard_image()? };
    spawn_pin_window(rgba, w, h, None)
}
