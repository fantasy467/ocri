//! 划词翻译：读取前台应用当前选中的文本。
//!
//! 优先通过 Windows UI Automation 直接读取前台焦点元素的选中文本；不可用时回退为
//! “模拟 Ctrl+C + 读取剪贴板”，读取后尽量恢复原纯文本剪贴板。管理员窗口、终端或游戏等
//! 非标准控件可能无法读取，此时返回明确错误由 UI 提示用户；详细诊断写入配置目录的 selection.log。

use std::io::Write as _;
use std::mem::{size_of, zeroed};
use std::path::PathBuf;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationTextPattern,
    IUIAutomationTreeWalker, UIA_TextPatternId,
};

use windows_sys::Win32::Foundation::{GlobalFree, HGLOBAL};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber, OpenClipboard,
    SetClipboardData,
};
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::System::Ole::CF_UNICODETEXT;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MapVirtualKeyW, SendInput, INPUT, INPUT_KEYBOARD, KEYBDINPUT,
    KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, VK_CONTROL, VK_ESCAPE, VK_LBUTTON, VK_LWIN, VK_MENU, VK_RWIN,
    VK_SHIFT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow};

static SELECTION_BUSY: AtomicBool = AtomicBool::new(false);

struct BusyGuard;

impl Drop for BusyGuard {
    fn drop(&mut self) {
        SELECTION_BUSY.store(false, Ordering::SeqCst);
    }
}

fn foreground_class_name() -> String {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return String::new();
        }
        let mut buf = [0u16; 128];
        let len = GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if len <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..len as usize])
    }
}

fn selection_log_path() -> Option<PathBuf> {
    let dir = if let Some(custom) = std::env::var_os("OCRI_CONFIG_DIR") {
        PathBuf::from(custom)
    } else {
        PathBuf::from(std::env::var_os("APPDATA")?).join("Ocri")
    };
    let path = dir.join("selection.log");
    if let Ok(meta) = std::fs::metadata(&path) {
        // 控制日志体积，超过 512KB 时重新开始记录。
        if meta.len() > 512 * 1024 {
            let _ = std::fs::remove_file(&path);
        }
    }
    Some(path)
}

fn write_selection_log(line: &str) {
    let Some(path) = selection_log_path() else {
        return;
    };
    let stamp = chrono::Local::now().format("%m-%d %H:%M:%S%.3f");
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(file, "[{}] {}", stamp, line);
    }
}

fn selection_text_from_element(el: &IUIAutomationElement) -> Option<String> {
    unsafe {
        let pattern = el
            .GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
            .ok()?;
        let ranges = pattern.GetSelection().ok()?;
        let len = ranges.Length().ok()?;
        for i in 0..len.min(8) {
            let Ok(range) = ranges.GetElement(i) else {
                continue;
            };
            let Ok(text) = range.GetText(-1) else {
                continue;
            };
            let value = String::from_utf16_lossy(&text);
            if !value.trim().is_empty() {
                return Some(value);
            }
        }
        None
    }
}

fn selection_from_ancestors(
    walker: &IUIAutomationTreeWalker,
    element: &IUIAutomationElement,
) -> Option<String> {
    unsafe {
        let mut current = element.clone();
        for _ in 0..12 {
            if let Some(text) = selection_text_from_element(&current) {
                return Some(text);
            }
            match walker.GetParentElement(&current) {
                Ok(parent) => current = parent,
                Err(_) => break,
            }
        }
        None
    }
}

fn selection_from_subtree(
    walker: &IUIAutomationTreeWalker,
    element: &IUIAutomationElement,
    depth: usize,
    budget: &mut usize,
) -> Option<String> {
    if *budget == 0 {
        return None;
    }
    *budget -= 1;
    unsafe {
        if let Some(text) = selection_text_from_element(element) {
            return Some(text);
        }
        if depth == 0 || *budget == 0 {
            return None;
        }
        let mut child = walker.GetFirstChildElement(element).ok()?;
        loop {
            if let Some(text) = selection_from_subtree(walker, &child, depth - 1, budget) {
                return Some(text);
            }
            if *budget == 0 {
                break;
            }
            match walker.GetNextSiblingElement(&child) {
                Ok(next) => child = next,
                Err(_) => break,
            }
        }
    }
    None
}

unsafe fn uia_read_selection(
    uia: &IUIAutomation,
    control_walker: Option<&IUIAutomationTreeWalker>,
    raw_walker: Option<&IUIAutomationTreeWalker>,
    log_focus: Option<&str>,
) -> Option<String> {
    let mut candidates = Vec::new();
    if let Ok(el) = uia.GetFocusedElement() {
        if let Some(tag) = log_focus {
            let control_type = el.CurrentControlType().map(|v| v.0).unwrap_or(-1);
            let class_name = el
                .CurrentClassName()
                .map(|b| String::from_utf16_lossy(&b))
                .unwrap_or_default();
            write_selection_log(&format!(
                "uia-focus[{}] type={} class={}",
                tag, control_type, class_name
            ));
        }
        if let Some(walker) = control_walker.or(raw_walker) {
            if let Some(text) = selection_from_ancestors(walker, &el) {
                return Some(text);
            }
        }
        candidates.push(el);
    }
    let hwnd_raw = GetForegroundWindow();
    if !hwnd_raw.is_null() {
        let hwnd = windows::Win32::Foundation::HWND(hwnd_raw as *mut core::ffi::c_void);
        if let Ok(el) = uia.ElementFromHandle(hwnd) {
            if let Some(walker) = control_walker.or(raw_walker) {
                if let Some(text) = selection_from_ancestors(walker, &el) {
                    return Some(text);
                }
            }
            if let Some(walker) = control_walker {
                let mut budget = 96usize;
                if let Some(text) = selection_from_subtree(walker, &el, 5, &mut budget) {
                    return Some(text);
                }
            }
            candidates.push(el);
        }
    }
    for el in &candidates {
        if let Some(text) = selection_text_from_element(el) {
            return Some(text);
        }
    }
    None
}

/// 通过 Windows UI Automation 直接读取选中文本，成功时无需模拟 Ctrl+C。
/// Chrome 等浏览器的页面选区通常挂在 Document 元素上，而焦点元素可能是子节点，
/// 因此会从焦点元素向上查找，必要时在前台窗口的子树里查找支持 TextPattern 的元素。
fn try_uia_selected_text() -> Option<String> {
    unsafe {
        let init = CoInitializeEx(None, COINIT_MULTITHREADED);
        if init.ok().is_err() {
            return None;
        }
        let result = (|| -> Option<String> {
            let uia: IUIAutomation =
                CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
            let control_walker = uia.ControlViewWalker().ok();
            let raw_walker = uia.RawViewWalker().ok();
            let first = uia_read_selection(
                &uia,
                control_walker.as_ref(),
                raw_walker.as_ref(),
                Some("before"),
            );
            if first.is_some() {
                return first;
            }
            // Chrome 使用 RegisterHotKey 的 Alt 组合键时，Alt 键事件仍可能送达 Chrome 并激活菜单栏，
            // 导致页面选区失去焦点、UI Automation 与 Ctrl+C 都读不到文本；发一次 Esc 退出菜单后重试。
            if foreground_class_name() == "Chrome_WidgetWin_1" {
                let _ = send_key(VK_ESCAPE, false);
                std::thread::sleep(Duration::from_millis(18));
                let _ = send_key(VK_ESCAPE, true);
                std::thread::sleep(Duration::from_millis(60));
                let second = uia_read_selection(
                    &uia,
                    control_walker.as_ref(),
                    raw_walker.as_ref(),
                    Some("after-esc"),
                );
                write_selection_log(&format!(
                    "chrome-esc-retry result={}",
                    if second.is_some() { "text" } else { "none" }
                ));
                return second;
            }
            None
        })();
        CoUninitialize();
        result
    }
}

pub fn capture_selected_text() -> Result<String, String> {
    if SELECTION_BUSY.swap(true, Ordering::SeqCst) {
        return Err("正在读取选中文字，请稍候".into());
    }
    let _guard = BusyGuard;

    let fg_class = foreground_class_name();
    // 等快捷键修饰键、鼠标左键都松开后再读取/复制，避免用户仍按着 Alt/Shift 或正在拖选时读取不稳定。
    wait_user_input_released();
    std::thread::sleep(Duration::from_millis(60));

    // 先并行启动 UI Automation 读取，多数浏览器/编辑器可直接拿到选中文本，不依赖模拟按键。
    let (uia_tx, uia_rx) = std::sync::mpsc::channel::<Option<String>>();
    std::thread::spawn(move || {
        let _ = uia_tx.send(try_uia_selected_text());
    });

    let started = std::time::Instant::now();
    match uia_rx.recv_timeout(Duration::from_millis(260)) {
        Ok(Some(text)) if !text.trim().is_empty() => {
            write_selection_log(&format!(
                "fg={} source=uia elapsed={}ms chars={}",
                fg_class,
                started.elapsed().as_millis(),
                text.chars().count()
            ));
            return Ok(text);
        }
        Ok(_) => {}
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {}
    }

    let backup_text = unsafe { read_clipboard_text(10, 12) };
    let before_seq = unsafe { GetClipboardSequenceNumber() };

    let mut attempts = 0usize;
    let mut last_send = std::time::Instant::now();
    if let Err(e) = send_ctrl_c() {
        log::warn!("划词翻译发送 Ctrl+C 失败：{}", e);
        write_selection_log(&format!(
            "fg={} source=clipboard send_error={}",
            fg_class, e
        ));
        return Err(e);
    }
    attempts += 1;

    let mut captured: Option<String> = None;
    let mut source = "clipboard";
    // 同时等待剪贴板复制结果与 UIA 结果；剪贴板超过 350ms 无变化时重发 Ctrl+C，最多尝试 3 次。
    while started.elapsed() < Duration::from_millis(1800) {
        std::thread::sleep(Duration::from_millis(25));
        match uia_rx.try_recv() {
            Ok(Some(text)) if !text.trim().is_empty() => {
                captured = Some(text);
                source = "uia-late";
                break;
            }
            Ok(_) => {}
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {}
        }
        let seq = unsafe { GetClipboardSequenceNumber() };
        if seq != before_seq {
            if let Some(text) = unsafe { read_clipboard_text(3, 10) } {
                if !text.trim().is_empty() {
                    captured = Some(text);
                    break;
                }
            }
        }
        if attempts < 3 && last_send.elapsed() >= Duration::from_millis(350) {
            std::thread::sleep(Duration::from_millis(60));
            match send_ctrl_c() {
                Ok(()) => {
                    attempts += 1;
                    last_send = std::time::Instant::now();
                }
                Err(e) => {
                    log::warn!("划词翻译重试发送 Ctrl+C 失败：{}", e);
                }
            }
        }
    }

    match captured {
        Some(text) => {
            log::info!(
                "划词翻译读取成功：耗时{}ms，尝试{}次，来源{}，{}字",
                started.elapsed().as_millis(),
                attempts,
                source,
                text.chars().count()
            );
            write_selection_log(&format!(
                "fg={} source={} elapsed={}ms attempts={} chars={} seq={}->{}",
                fg_class,
                source,
                started.elapsed().as_millis(),
                attempts,
                text.chars().count(),
                before_seq,
                unsafe { GetClipboardSequenceNumber() }
            ));
            // 读取成功后恢复原纯文本剪贴板；若原剪贴板不是文本（备份为空）则保留本次复制的文字。
            if let Some(original) = backup_text {
                if !original.is_empty() && original != text {
                    let _ = unsafe { write_clipboard_text(&original) };
                }
            }
            Ok(text)
        }
        None => {
            log::warn!(
                "划词翻译未读取到选中文字：耗时{}ms，尝试{}次，剪贴板序号{}→{}",
                started.elapsed().as_millis(),
                attempts,
                before_seq,
                unsafe { GetClipboardSequenceNumber() }
            );
            write_selection_log(&format!(
                "fg={} source=none elapsed={}ms attempts={} seq={}->{}",
                fg_class,
                started.elapsed().as_millis(),
                attempts,
                before_seq,
                unsafe { GetClipboardSequenceNumber() }
            ));
            if let Some(original) = backup_text {
                if !original.is_empty() {
                    let _ = unsafe { write_clipboard_text(&original) };
                }
            }
            Err("未读取到选中文字，请先选中文本再按快捷键（管理员窗口或终端可能不支持）".into())
        }
    }
}

fn key_down(vk: u16) -> bool {
    unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
}

/// 等待快捷键修饰键以及鼠标左键松开，避免修饰键状态或拖选动作干扰模拟复制。
fn wait_user_input_released() {
    let keys = [VK_MENU, VK_SHIFT, VK_CONTROL, VK_LWIN, VK_RWIN, VK_LBUTTON];
    for _ in 0..40 {
        if keys.iter().all(|vk| !key_down(*vk)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn send_key(vk: u16, key_up: bool) -> bool {
    let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) as u16 };
    let mut input: INPUT = unsafe { zeroed() };
    input.r#type = INPUT_KEYBOARD;
    input.Anonymous.ki = KEYBDINPUT {
        wVk: vk,
        wScan: scan,
        dwFlags: if key_up { KEYEVENTF_KEYUP } else { 0 },
        time: 0,
        dwExtraInfo: 0,
    };
    unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) == 1 }
}

/// 分步发送 Ctrl+C（带扫描码和按键间隔），比一次性塞入四条输入事件更容易被浏览器等应用稳定接收。
fn send_ctrl_c() -> Result<(), String> {
    let vk_c = b'C' as u16;
    // 先补发修饰键抬起，清除前台应用可能残留的 Alt/Shift 逻辑按下状态，避免 Ctrl+C 被识别成组合键。
    for vk in [VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN] {
        let _ = send_key(vk, true);
    }
    std::thread::sleep(Duration::from_millis(12));
    let ctrl_down = send_key(VK_CONTROL, false);
    std::thread::sleep(Duration::from_millis(18));
    let c_down = send_key(vk_c, false);
    std::thread::sleep(Duration::from_millis(30));
    let c_up = send_key(vk_c, true);
    std::thread::sleep(Duration::from_millis(12));
    let ctrl_up = send_key(VK_CONTROL, true);
    if ctrl_down && c_down && c_up && ctrl_up {
        Ok(())
    } else {
        Err("模拟复制快捷键失败".into())
    }
}

unsafe fn open_clipboard(attempts: usize, interval_ms: u64) -> bool {
    for _ in 0..attempts.max(1) {
        if OpenClipboard(null_mut()) != 0 {
            return true;
        }
        std::thread::sleep(Duration::from_millis(interval_ms));
    }
    false
}

unsafe fn read_clipboard_text(attempts: usize, interval_ms: u64) -> Option<String> {
    if !open_clipboard(attempts, interval_ms) {
        return None;
    }
    let handle = GetClipboardData(CF_UNICODETEXT as u32);
    let text = if handle.is_null() {
        None
    } else {
        let hglobal = handle as HGLOBAL;
        let ptr = GlobalLock(hglobal);
        if ptr.is_null() {
            None
        } else {
            let data = ptr as *const u16;
            let mut len = 0usize;
            while *data.add(len) != 0 {
                len += 1;
            }
            let value = String::from_utf16_lossy(std::slice::from_raw_parts(data, len));
            GlobalUnlock(hglobal);
            Some(value)
        }
    };
    CloseClipboard();
    text
}

unsafe fn write_clipboard_text(text: &str) -> bool {
    if !open_clipboard(12, 15) {
        return false;
    }
    let mut ok = false;
    if EmptyClipboard() != 0 {
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        wide.push(0);
        let hmem = GlobalAlloc(GMEM_MOVEABLE, wide.len() * size_of::<u16>());
        if !hmem.is_null() {
            let ptr = GlobalLock(hmem);
            if ptr.is_null() {
                GlobalFree(hmem);
            } else {
                std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr as *mut u16, wide.len());
                GlobalUnlock(hmem);
                if SetClipboardData(CF_UNICODETEXT as u32, hmem).is_null() {
                    GlobalFree(hmem);
                } else {
                    ok = true;
                }
            }
        }
    }
    CloseClipboard();
    ok
}
