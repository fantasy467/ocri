//! 划词翻译：读取前台应用当前选中的文本。
//!
//! 第一版采用“模拟 Ctrl+C + 读取剪贴板”的通用方案：先等待用户松开快捷键修饰键，
//! 记录原剪贴板纯文本，再向前台窗口发送 Ctrl+C；检测到剪贴板更新后读取 Unicode 文本，
//! 并尽量把原纯文本恢复回去。管理员窗口、终端或游戏等非标准控件可能无法读取，
//! 此时返回明确错误由 UI 提示用户。

use std::mem::{size_of, zeroed};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use windows_sys::Win32::Foundation::{GlobalFree, HGLOBAL};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber, OpenClipboard,
    SetClipboardData,
};
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::System::Ole::CF_UNICODETEXT;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MapVirtualKeyW, SendInput, INPUT, INPUT_KEYBOARD, KEYBDINPUT,
    KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, VK_CONTROL, VK_LBUTTON, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};

static SELECTION_BUSY: AtomicBool = AtomicBool::new(false);

struct BusyGuard;

impl Drop for BusyGuard {
    fn drop(&mut self) {
        SELECTION_BUSY.store(false, Ordering::SeqCst);
    }
}

pub fn capture_selected_text() -> Result<String, String> {
    if SELECTION_BUSY.swap(true, Ordering::SeqCst) {
        return Err("正在读取选中文字，请稍候".into());
    }
    let _guard = BusyGuard;

    // 等快捷键修饰键、鼠标左键都松开后再模拟 Ctrl+C，避免用户仍按着 Alt/Shift 或正在拖选时复制不稳定。
    wait_user_input_released();
    std::thread::sleep(Duration::from_millis(80));

    let backup_text = unsafe { read_clipboard_text(10, 12) };
    let before_seq = unsafe { GetClipboardSequenceNumber() };

    let started = std::time::Instant::now();
    let mut attempts = 0usize;
    let mut last_send = std::time::Instant::now();
    if let Err(e) = send_ctrl_c() {
        log::warn!("划词翻译发送 Ctrl+C 失败：{}", e);
        return Err(e);
    }
    attempts += 1;

    let mut captured: Option<String> = None;
    // 最多等待约 2.6 秒；超过 450ms 仍未检测到复制结果时重新发送一次 Ctrl+C，最多尝试 3 次。
    while started.elapsed() < Duration::from_millis(2600) {
        std::thread::sleep(Duration::from_millis(25));
        let seq = unsafe { GetClipboardSequenceNumber() };
        if seq != before_seq {
            if let Some(text) = unsafe { read_clipboard_text(3, 10) } {
                if !text.trim().is_empty() {
                    captured = Some(text);
                    break;
                }
            }
        }
        if attempts < 3 && last_send.elapsed() >= Duration::from_millis(450) {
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
                "划词翻译读取成功：耗时{}ms，尝试{}次，{}字",
                started.elapsed().as_millis(),
                attempts,
                text.chars().count()
            );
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
