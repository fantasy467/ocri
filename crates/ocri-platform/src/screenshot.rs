//! 精简版原生 Windows 截图选区与贴图窗口。
//!
//! - 截图/贴图共用同一套选区：鼠标悬停窗口默认预选，单击（移动不超过4px）截窗口，
//!   按住拖动则从按下位置自由框选；Esc/右键取消。
//! - 截图完成后直接保存 PNG 到设定目录，不弹任何窗口、无工具条。
//! - 贴图直接把选区图片贴在屏幕原位置，可拖动，双击关闭。

use std::ffi::c_void;
use std::io::Write;
use std::mem::{size_of, zeroed};
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use chrono::Local;
use windows_sys::Win32::Foundation::{
    GlobalFree, COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows_sys::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateBitmap, CreateCompatibleBitmap, CreateCompatibleDC, CreateDIBSection,
    CreateFontW, CreatePen, DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect, GetDC,
    GetDIBits, GetMonitorInfoW, GetStockObject, InvalidateRect, MonitorFromPoint, ReleaseDC,
    SelectObject, SetBkMode, SetStretchBltMode, SetTextColor, StretchDIBits, UpdateWindow,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLACK_BRUSH, CLEARTYPE_QUALITY, DEFAULT_CHARSET,
    DIB_RGB_COLORS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, HALFTONE, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, NULL_BRUSH, PAINTSTRUCT, PS_SOLID, SRCCOPY, TRANSPARENT,
};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, CreateWindowExW, DefWindowProcW, DestroyCursor, DestroyWindow,
    DispatchMessageW, FindWindowW, GetAncestor, GetClassNameW, GetCursorPos, GetDesktopWindow,
    GetMessageW, GetShellWindow, GetSystemMetrics, GetTopWindow, GetWindow, GetWindowLongPtrW,
    GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible, LoadCursorW,
    PostQuitMessage, RegisterClassW, SetCursor, SetForegroundWindow, SetLayeredWindowAttributes,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage, WindowFromPoint, CS_DBLCLKS,
    CS_HREDRAW, CS_VREDRAW, GA_ROOT, GWLP_USERDATA, GWL_EXSTYLE, GW_HWNDNEXT, HCURSOR,
    HWND_TOPMOST, ICONINFO, IDC_ARROW, IDC_CROSS, LWA_ALPHA, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_SHOWWINDOW, SW_SHOW, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDBLCLK,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCHITTEST, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR,
    WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    WS_POPUP,
};

use windows::core::{IUnknown, PCWSTR};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx as WinCoInitializeEx, CoTaskMemFree as WinCoTaskMemFree,
    CoUninitialize as WinCoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Shell::{
    FileOpenDialog, IFileOpenDialog, IShellItem, SHCreateItemFromParsingName, FOS_FORCEFILESYSTEM,
    FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
};

use crate::{ScreenshotMode, ScreenshotOptions, ScreenshotOutcome};

const OVERLAY_CLASS: &str = "OcriScreenshotOverlaySimple";
const PIN_CLASS: &str = "OcriPinWindowSimple";
const DRAG_THRESHOLD: i32 = 4;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn rgb_to_colorref(rgb: u32) -> COLORREF {
    let r = (rgb >> 16) & 0xff;
    let g = (rgb >> 8) & 0xff;
    let b = rgb & 0xff;
    (b << 16) | (g << 8) | r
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

/// 把截图同时写入剪贴板：优先提供通用 CF_DIB（BMP），并附加注册格式 PNG，
/// 方便直接粘贴到聊天窗口、浏览器、文档与图片工具。
fn copy_rgba_to_clipboard(rgba: &[u8], cw: i32, ch: i32, png: &[u8]) -> Result<(), String> {
    if cw <= 0 || ch <= 0 {
        return Err("截图尺寸无效".into());
    }
    let pixel_bytes = (cw as usize)
        .checked_mul(ch as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "截图尺寸过大".to_string())?;
    if rgba.len() < pixel_bytes {
        return Err("截图数据不完整".into());
    }
    let bmi = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: cw,
        biHeight: ch,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        biSizeImage: pixel_bytes as u32,
        biXPelsPerMeter: 0,
        biYPelsPerMeter: 0,
        biClrUsed: 0,
        biClrImportant: 0,
    };
    let mut dib = Vec::with_capacity(size_of::<BITMAPINFOHEADER>() + pixel_bytes);
    unsafe {
        let hdr = std::slice::from_raw_parts(
            &bmi as *const BITMAPINFOHEADER as *const u8,
            size_of::<BITMAPINFOHEADER>(),
        );
        dib.extend_from_slice(hdr);
    }
    // CF_DIB 像素为 bottom-up、32bpp BGRX；alpha 写入 255 避免部分软件按透明处理。
    for row in (0..ch as usize).rev() {
        for col in 0..cw as usize {
            let i = (row * cw as usize + col) * 4;
            dib.push(rgba[i + 2]);
            dib.push(rgba[i + 1]);
            dib.push(rgba[i]);
            dib.push(255);
        }
    }
    unsafe {
        let mut opened = false;
        for _ in 0..8 {
            if OpenClipboard(null_mut()) != 0 {
                opened = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        if !opened {
            return Err("剪贴板被其它程序占用".into());
        }
        let res = (|| -> Result<(), String> {
            if EmptyClipboard() == 0 {
                return Err("清空剪贴板失败".into());
            }
            let hdib = GlobalAlloc(GMEM_MOVEABLE, dib.len());
            if hdib.is_null() {
                return Err("分配剪贴板内存失败".into());
            }
            let ptr = GlobalLock(hdib);
            if ptr.is_null() {
                GlobalFree(hdib);
                return Err("锁定剪贴板内存失败".into());
            }
            std::ptr::copy_nonoverlapping(dib.as_ptr(), ptr as *mut u8, dib.len());
            GlobalUnlock(hdib);
            const CF_DIB: u32 = 8;
            if SetClipboardData(CF_DIB, hdib).is_null() {
                GlobalFree(hdib);
                return Err("写入图片剪贴板失败".into());
            }
            let png_name = wide("PNG");
            let png_format = RegisterClipboardFormatW(png_name.as_ptr());
            if png_format != 0 && !png.is_empty() {
                let hpng = GlobalAlloc(GMEM_MOVEABLE, png.len());
                if !hpng.is_null() {
                    let pptr = GlobalLock(hpng);
                    if !pptr.is_null() {
                        std::ptr::copy_nonoverlapping(png.as_ptr(), pptr as *mut u8, png.len());
                        GlobalUnlock(hpng);
                        if SetClipboardData(png_format, hpng).is_null() {
                            GlobalFree(hpng);
                        }
                    } else {
                        GlobalFree(hpng);
                    }
                }
            }
            Ok(())
        })();
        CloseClipboard();
        res
    }
}

/// 新版系统文件夹选择器（IFileOpenDialog + FOS_PICKFOLDERS），在独立 STA 线程运行，
/// 避免在 GPUI 事件线程里嵌套模态消息循环导致闪退。
pub fn pick_folder_dialog(initial_dir: &str) -> Result<String, String> {
    let initial = initial_dir.trim().to_string();
    let initial = if initial.is_empty() {
        default_save_dir().to_string_lossy().to_string()
    } else {
        initial
    };
    let join = std::thread::Builder::new()
        .name("ocri-folder-picker".into())
        .stack_size(2 * 1024 * 1024)
        .spawn(move || -> Result<String, String> {
            unsafe {
                let hr = WinCoInitializeEx(None, COINIT_APARTMENTTHREADED);
                let should_uninit = hr.is_ok();
                let result = (|| -> Result<String, String> {
                    let dialog: IFileOpenDialog =
                        CoCreateInstance(&FileOpenDialog, None::<&IUnknown>, CLSCTX_ALL)
                            .map_err(|e| format!("创建文件夹选择窗口失败：{e}"))?;
                    let options = dialog.GetOptions().unwrap_or_default();
                    dialog
                        .SetOptions(
                            options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST,
                        )
                        .map_err(|e| format!("设置文件夹选择模式失败：{e}"))?;
                    let title = wide("选择截图保存目录");
                    let ok_label = wide("选择此文件夹");
                    let _ = dialog.SetTitle(PCWSTR(title.as_ptr()));
                    let _ = dialog.SetOkButtonLabel(PCWSTR(ok_label.as_ptr()));
                    if !initial.is_empty() {
                        let init_w = wide(&initial);
                        if let Ok(folder) = SHCreateItemFromParsingName::<_, _, IShellItem>(
                            PCWSTR(init_w.as_ptr()),
                            None::<&windows::Win32::System::Com::IBindCtx>,
                        ) {
                            let _ = dialog.SetFolder(&folder);
                        }
                    }
                    match dialog.Show(None) {
                        Ok(()) => {}
                        Err(e) if e.code().0 == 0x800704C7u32 as i32 => {
                            return Err("已取消选择目录".to_string());
                        }
                        Err(e) => return Err(format!("打开文件夹选择窗口失败：{e}")),
                    }
                    let item = dialog
                        .GetResult()
                        .map_err(|e| format!("获取所选文件夹失败：{e}"))?;
                    let pw = item
                        .GetDisplayName(SIGDN_FILESYSPATH)
                        .map_err(|e| format!("获取文件夹路径失败：{e}"))?;
                    let path = pw
                        .to_string()
                        .map_err(|_| "文件夹路径不是有效文本".to_string());
                    WinCoTaskMemFree(Some(pw.0 as *const c_void));
                    path
                })();
                if should_uninit {
                    WinCoUninitialize();
                }
                result
            }
        })
        .map_err(|e| format!("无法启动文件夹选择窗口：{e}"))?;
    join.join()
        .map_err(|_| "文件夹选择窗口异常退出".to_string())?
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Selecting,
    Done,
}

struct Session {
    vx: i32,
    vy: i32,
    vw: i32,
    vh: i32,
    shot: Vec<u8>,
    options: ScreenshotOptions,
    overlay: HWND,
    phase: Phase,
    start: Option<(i32, i32)>,
    press_hover: Option<(i32, i32, i32, i32)>,
    current: (i32, i32),
    dragging: bool,
    hover_rect: Option<(i32, i32, i32, i32)>,
    outcome: Option<Result<ScreenshotOutcome, String>>,
    cursor: HCURSOR,
}

unsafe impl Send for Session {}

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
        if let Some(s) = guard.take() {
            unsafe {
                if !s.cursor.is_null() {
                    DestroyCursor(s.cursor);
                }
            }
        }
    }
}

/// 生成与当前选区模式同色的 32×32 十字光标：彩色主体 + 1px 白色描边，热点在中心。
unsafe fn make_colored_cross_cursor(accent: u32) -> HCURSOR {
    const SIZE: usize = 32;
    let mut solid = [[false; SIZE]; SIZE];
    // 上下左右四段彩色十字臂 + 中心 2×2 点，中间留空避免挡住目标像素。
    for y in 2..12 {
        solid[y][15] = true;
        solid[y][16] = true;
    }
    for y in 20..30 {
        solid[y][15] = true;
        solid[y][16] = true;
    }
    for x in 2..12 {
        solid[15][x] = true;
        solid[16][x] = true;
    }
    for x in 20..30 {
        solid[15][x] = true;
        solid[16][x] = true;
    }
    for y in 15..17 {
        for x in 15..17 {
            solid[y][x] = true;
        }
    }
    let mut pixels = vec![0u8; SIZE * SIZE * 4];
    let r = ((accent >> 16) & 0xff) as u8;
    let g = ((accent >> 8) & 0xff) as u8;
    let b = (accent & 0xff) as u8;
    for y in 0..SIZE {
        for x in 0..SIZE {
            let i = (y * SIZE + x) * 4;
            if solid[y][x] {
                pixels[i] = b;
                pixels[i + 1] = g;
                pixels[i + 2] = r;
                pixels[i + 3] = 255;
            } else {
                let mut halo = false;
                for dy in -1i32..=1 {
                    for dx in -1i32..=1 {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let nx = x as i32 + dx;
                        let ny = y as i32 + dy;
                        if (0..SIZE as i32).contains(&nx)
                            && (0..SIZE as i32).contains(&ny)
                            && solid[ny as usize][nx as usize]
                        {
                            halo = true;
                        }
                    }
                }
                if halo {
                    pixels[i] = 255;
                    pixels[i + 1] = 255;
                    pixels[i + 2] = 255;
                    pixels[i + 3] = 255;
                }
            }
        }
    }
    let mut bmi: BITMAPINFO = zeroed();
    bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = SIZE as i32;
    bmi.bmiHeader.biHeight = -(SIZE as i32);
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB;
    let dc = GetDC(null_mut());
    let mut bits: *mut c_void = null_mut();
    let hbm_color = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS as u32, &mut bits, null_mut(), 0);
    ReleaseDC(null_mut(), dc);
    if hbm_color.is_null() || bits.is_null() {
        if !hbm_color.is_null() {
            DeleteObject(hbm_color as _);
        }
        return null_mut();
    }
    std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits as *mut u8, pixels.len());
    let mask_bits = [0u8; 128]; // 32×32 1bpp，每行 4 字节对齐，全 0
    let hbm_mask = CreateBitmap(
        SIZE as i32,
        SIZE as i32,
        1,
        1,
        mask_bits.as_ptr() as *const c_void,
    );
    if hbm_mask.is_null() {
        DeleteObject(hbm_color as _);
        return null_mut();
    }
    let ii = ICONINFO {
        fIcon: 0,
        xHotspot: 16,
        yHotspot: 16,
        hbmMask: hbm_mask,
        hbmColor: hbm_color,
    };
    let cursor = CreateIconIndirect(&ii) as HCURSOR;
    DeleteObject(hbm_mask as _);
    DeleteObject(hbm_color as _);
    cursor
}

type WndProc = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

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

fn lparam_xy(lparam: LPARAM) -> (i32, i32) {
    (
        (lparam & 0xffff) as i16 as i32,
        ((lparam >> 16) & 0xffff) as i16 as i32,
    )
}

fn end_capture(outcome: Result<ScreenshotOutcome, String>) {
    let overlay = with_session(|s| {
        if s.outcome.is_some() {
            return None;
        }
        s.outcome = Some(outcome);
        s.phase = Phase::Done;
        Some(s.overlay)
    })
    .flatten();
    if let Some(overlay) = overlay {
        unsafe {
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

static QUERY_BELOW: AtomicBool = AtomicBool::new(false);

unsafe fn validated_window_rect(
    hwnd: HWND,
    overlay: HWND,
    own_pid: u32,
    vx: i32,
    vy: i32,
    vw: i32,
    vh: i32,
    screen_x: i32,
    screen_y: i32,
) -> Option<(i32, i32, i32, i32)> {
    if hwnd.is_null()
        || hwnd == overlay
        || hwnd == GetShellWindow()
        || hwnd == GetDesktopWindow()
        || IsWindowVisible(hwnd) == 0
        || IsIconic(hwnd) != 0
    {
        return None;
    }
    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == own_pid {
        // 允许选中 Ocri 主窗口本身；选区覆层/贴图窗仍跳过。
        let title = wide("Ocri");
        let main = FindWindowW(null(), title.as_ptr());
        if main.is_null() || hwnd != main {
            return None;
        }
    }
    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    // 跳过点击穿透/不激活悬浮层。
    if ex & WS_EX_TRANSPARENT != 0 || ex & WS_EX_NOACTIVATE != 0 {
        return None;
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
                | "ApplicationManager_ImmersiveShellWindow"
        ) {
            return None;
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
        return None;
    }
    let mut rect: RECT = zeroed();
    let dwm_ok = DwmGetWindowAttribute(
        hwnd,
        DWMWA_EXTENDED_FRAME_BOUNDS as u32,
        &mut rect as *mut RECT as *mut c_void,
        size_of::<RECT>() as u32,
    ) == 0;
    if !dwm_ok && GetWindowRect(hwnd, &mut rect) == 0 {
        return None;
    }
    let pt = POINT {
        x: screen_x,
        y: screen_y,
    };
    if windows_sys::Win32::Graphics::Gdi::PtInRect(&rect, pt) == 0
        || rect.right - rect.left < 4
        || rect.bottom - rect.top < 4
    {
        return None;
    }
    let left = rect.left.max(vx);
    let top = rect.top.max(vy);
    let right = rect.right.min(vx + vw);
    let bottom = rect.bottom.min(vy + vh);
    if right - left < 4 || bottom - top < 4 {
        return None;
    }
    Some((left - vx, top - vy, right - vx, bottom - vy))
}

/// 查找鼠标下方真实窗口：优先用 WindowFromPoint（查询期间让选区层对命中测试透明），
/// 失败时再按 Z 序从顶到底回退查找。
unsafe fn window_rect_below_overlay(
    overlay: HWND,
    screen_x: i32,
    screen_y: i32,
) -> Option<(i32, i32, i32, i32)> {
    let (vx, vy, vw, vh) = with_session(|s| (s.vx, s.vy, s.vw, s.vh))?;
    let own_pid = GetCurrentProcessId();
    let pt = POINT {
        x: screen_x,
        y: screen_y,
    };
    QUERY_BELOW.store(true, Ordering::SeqCst);
    let mut hit = WindowFromPoint(pt);
    QUERY_BELOW.store(false, Ordering::SeqCst);
    if !hit.is_null() {
        let root = GetAncestor(hit, GA_ROOT);
        if !root.is_null() {
            hit = root;
        }
        if let Some(rect) =
            validated_window_rect(hit, overlay, own_pid, vx, vy, vw, vh, screen_x, screen_y)
        {
            return Some(rect);
        }
    }
    let mut hwnd = GetTopWindow(null_mut());
    while !hwnd.is_null() {
        let next = GetWindow(hwnd, GW_HWNDNEXT);
        if let Some(rect) =
            validated_window_rect(hwnd, overlay, own_pid, vx, vy, vw, vh, screen_x, screen_y)
        {
            return Some(rect);
        }
        hwnd = next;
    }
    None
}

unsafe fn update_hover_at(overlay: HWND, x: i32, y: i32) -> bool {
    let Some((vx, vy, current)) = with_session(|s| (s.vx, s.vy, s.hover_rect)) else {
        return false;
    };
    // 每次移动都重新命中：大窗口（如最大化的背景窗口）的矩形会覆盖前方小窗口，
    // 不能只判断坐标是否仍在旧 hover 矩形内，否则会一直锁在背景大窗口上。
    let rect = window_rect_below_overlay(overlay, vx + x, vy + y);
    let changed = rect != current;
    if changed {
        with_session(|s| s.hover_rect = rect);
    }
    changed
}

unsafe fn paint_overlay(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let hdc = BeginPaint(hwnd, &mut ps);
    if hdc.is_null() {
        return;
    }
    let mut full: RECT = zeroed();
    let _ = windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut full);
    let black = GetStockObject(BLACK_BRUSH as _);
    let _ = FillRect(hdc, &full, black as _);
    let info = with_session(|s| {
        if s.phase != Phase::Selecting {
            return None;
        }
        let rect = if s.dragging {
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
        };
        rect.map(|rect| {
            let mode_label = match s.options.mode {
                ScreenshotMode::Ocr => "OCR",
                ScreenshotMode::Screenshot => "截图",
                ScreenshotMode::Pin => "贴图",
            };
            (rect, s.options.accent, mode_label)
        })
    })
    .flatten();
    if let Some(((l, t, r, b), accent, mode_label)) = info {
        if r - l > 1 && b - t > 1 {
            let pen = CreatePen(PS_SOLID, 2, rgb_to_colorref(accent));
            let old_pen = SelectObject(hdc, pen);
            let old_brush = SelectObject(hdc, GetStockObject(NULL_BRUSH as _));
            let _ = windows_sys::Win32::Graphics::Gdi::Rectangle(hdc, l, t, r, b);
            SelectObject(hdc, old_brush);
            SelectObject(hdc, old_pen);
            let _ = DeleteObject(pen);
            if r - l > 30 && b - t > 16 {
                let label = format!("{}  {} x {}", mode_label, r - l, b - t);
                let wlabel = wide(&label);
                let mut rc = RECT {
                    left: l + 4,
                    top: if t >= 26 { t - 24 } else { t + 4 },
                    right: r.max(l + 120),
                    bottom: if t >= 26 { t - 4 } else { t + 24 },
                };
                let face = wide("Microsoft YaHei UI");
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
                    face.as_ptr(),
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

unsafe extern "system" fn overlay_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_LBUTTONDOWN => {
            let (x, y) = lparam_xy(lparam);
            with_session(|s| {
                if s.phase == Phase::Selecting {
                    s.start = Some((x, y));
                    s.current = (x, y);
                    s.dragging = false;
                    s.press_hover = s.hover_rect;
                }
            });
            SetCapture(hwnd);
            InvalidateRect(hwnd, null(), 0);
            0
        }
        WM_MOUSEMOVE => {
            let (x, y) = lparam_xy(lparam);
            let dragging = with_session(|s| {
                if s.phase != Phase::Selecting {
                    return false;
                }
                if let Some((sx, sy)) = s.start {
                    s.current = (x, y);
                    if !s.dragging
                        && ((x - sx).abs() > DRAG_THRESHOLD || (y - sy).abs() > DRAG_THRESHOLD)
                    {
                        s.dragging = true;
                    }
                    return s.dragging;
                }
                false
            })
            .unwrap_or(false);
            if dragging {
                InvalidateRect(hwnd, null(), 0);
            } else {
                let phase = with_session(|s| s.phase);
                if phase == Some(Phase::Selecting) && update_hover_at(hwnd, x, y) {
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
                let press_hover = s.press_hover.take();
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
                    press_hover.filter(|&(l, t, r, b)| {
                        start.0 >= l && start.0 < r && start.1 >= t && start.1 < b
                    })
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
            if wparam as u32 == 0x1B {
                end_capture(Ok(ScreenshotOutcome::Cancelled));
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_NCHITTEST => {
            if QUERY_BELOW.load(Ordering::SeqCst) {
                -1 // HTTRANSPARENT：仅供 WindowFromPoint 命中测试时穿透选区层
            } else {
                1 // HTCLIENT
            }
        }
        WM_PAINT => {
            paint_overlay(hwnd);
            0
        }
        WM_SETCURSOR => {
            let custom = with_session(|s| s.cursor).unwrap_or(null_mut());
            let cursor = if !custom.is_null() {
                custom
            } else {
                LoadCursorW(null_mut(), IDC_CROSS)
            };
            SetCursor(cursor);
            1
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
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
        s.shot = Vec::new();
        Some((
            crop,
            cw,
            ch,
            s.options.mode,
            s.options.save_dir.clone(),
            s.options.save_to_file,
            s.vx + l,
            s.vy + t,
        ))
    })
    .flatten();
    let Some((crop, cw, ch, mode, save_dir, save_to_file, screen_x, screen_y)) = prepared else {
        return;
    };
    let png = match encode_png(&crop, cw as u32, ch as u32) {
        Ok(png) => png,
        Err(e) => {
            end_capture(Err(format!("编码截图失败：{e}")));
            return;
        }
    };
    match mode {
        ScreenshotMode::Ocr => end_capture(Ok(ScreenshotOutcome::Ocr { png })),
        ScreenshotMode::Pin => end_capture(Ok(ScreenshotOutcome::Pin {
            png,
            x: screen_x,
            y: screen_y,
        })),
        ScreenshotMode::Screenshot => {
            if save_to_file {
                match save_png_to_dir(&save_dir, &png) {
                    Ok(path) => {
                        let clipboard_ok = match copy_rgba_to_clipboard(&crop, cw, ch, &png) {
                            Ok(()) => true,
                            Err(e) => {
                                log::warn!("截图复制到剪贴板失败：{}", e);
                                false
                            }
                        };
                        end_capture(Ok(ScreenshotOutcome::Saved { path, clipboard_ok }))
                    }
                    Err(e) => end_capture(Err(e)),
                }
            } else {
                match copy_rgba_to_clipboard(&crop, cw, ch, &png) {
                    Ok(()) => end_capture(Ok(ScreenshotOutcome::Copied {
                        ok: true,
                        error: None,
                    })),
                    Err(e) => {
                        log::warn!("截图复制到剪贴板失败：{}", e);
                        end_capture(Ok(ScreenshotOutcome::Copied {
                            ok: false,
                            error: Some(e),
                        }))
                    }
                }
            }
        }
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
                phase: Phase::Selecting,
                start: None,
                press_hover: None,
                current: (0, 0),
                dragging: false,
                hover_rect: None,
                outcome: None,
                cursor: null_mut(),
            });
        }
        ensure_class(
            OVERLAY_CLASS,
            overlay_proc,
            IDC_CROSS,
            CS_HREDRAW | CS_VREDRAW,
        );
        let hinstance = GetModuleHandleW(null());
        let class_name = wide(OVERLAY_CLASS);
        let title = wide("Ocri 选区");
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
            class_name.as_ptr(),
            title.as_ptr(),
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
        let accent = with_session(|s| s.options.accent).unwrap_or(0);
        let custom_cursor = make_colored_cross_cursor(accent);
        if !custom_cursor.is_null() {
            with_session(|s| s.cursor = custom_cursor);
        }
        SetLayeredWindowAttributes(hwnd, 0, 110, LWA_ALPHA);
        ShowWindow(hwnd, SW_SHOW);
        let _ = UpdateWindow(hwnd);
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
        let initial_cursor = with_session(|s| s.cursor).unwrap_or(null_mut());
        if !initial_cursor.is_null() {
            SetCursor(initial_cursor);
        }
        let mut cursor: POINT = zeroed();
        if GetCursorPos(&mut cursor) != 0 {
            update_hover_at(hwnd, cursor.x - vx, cursor.y - vy);
            InvalidateRect(hwnd, null(), 0);
        }
        let mut msg: windows_sys::Win32::UI::WindowsAndMessaging::MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let session_opt = session().lock().ok().and_then(|mut guard| guard.take());
        if let Some(s) = &session_opt {
            if !s.cursor.is_null() {
                DestroyCursor(s.cursor);
            }
        }
        let outcome = session_opt.and_then(|mut s| s.outcome.take());
        match outcome {
            Some(res) => res,
            None => Ok(ScreenshotOutcome::Cancelled),
        }
    }
}

// ---------------- 贴图窗口 ----------------

struct PinState {
    bgra: Vec<u8>,
    width: i32,
    height: i32,
    drag: Option<(i32, i32, i32, i32)>, // cursor x/y, window left/top
}

fn clamp_work_pos(x: i32, y: i32, w: i32, h: i32) -> (i32, i32) {
    unsafe {
        let pt = POINT { x, y };
        let monitor = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut mi) != 0 {
            let work = mi.rcWork;
            let nx = x.clamp(work.left, (work.right - w).max(work.left));
            let ny = y.clamp(work.top, (work.bottom - h).max(work.top));
            return (nx, ny);
        }
        (x, y)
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

unsafe extern "system" fn pin_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PinState;
    match msg {
        WM_LBUTTONDBLCLK => {
            let _ = DestroyWindow(hwnd);
            0
        }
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
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            if !hdc.is_null() {
                if !ptr.is_null() {
                    let state = &*ptr;
                    let mut client: RECT = zeroed();
                    let _ = windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect(
                        hwnd,
                        &mut client,
                    );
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
            ensure_class(PIN_CLASS, pin_proc, IDC_ARROW, CS_DBLCLKS);
            let hinstance = GetModuleHandleW(null());
            let class_name = wide(PIN_CLASS);
            let title = wide("Ocri 贴图");
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                class_name.as_ptr(),
                title.as_ptr(),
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
            let mut msg: windows_sys::Win32::UI::WindowsAndMessaging::MSG = zeroed();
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
