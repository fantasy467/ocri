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
    GetAsyncKeyState, SendInput, INPUT, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VK_CONTROL,
    VK_MENU, VK_SHIFT,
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

    wait_modifiers_released();
    std::thread::sleep(Duration::from_millis(35));

    let backup_text = unsafe { read_clipboard_text() };
    let before_seq = unsafe { GetClipboardSequenceNumber() };

    send_ctrl_c()?;

    let mut captured: Option<String> = None;
    // 给前台应用留出响应 Ctrl+C 的时间，最多等待 800ms。
    for _ in 0..32 {
        std::thread::sleep(Duration::from_millis(25));
        let seq = unsafe { GetClipboardSequenceNumber() };
        if seq == before_seq {
            continue;
        }
        if let Some(text) = unsafe { read_clipboard_text() } {
            if !text.trim().is_empty() {
                captured = Some(text);
                break;
            }
        }
    }

    match captured {
        Some(text) => {
            // 读取成功后恢复原纯文本剪贴板；若原剪贴板不是文本（备份为空）则保留本次复制的文字。
            if let Some(original) = backup_text {
                if !original.is_empty() && original != text {
                    let _ = unsafe { write_clipboard_text(&original) };
                }
            }
            Ok(text)
        }
        None => {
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

/// 等待快捷键的 Alt/Shift 修饰键松开，避免用户仍按住修饰键时模拟 Ctrl+C 被干扰。
fn wait_modifiers_released() {
    for _ in 0..25 {
        if !key_down(VK_MENU) && !key_down(VK_SHIFT) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn send_ctrl_c() -> Result<(), String> {
    let vk_c: u16 = b'C' as u16;
    let entries: [(u16, u32); 4] = [
        (VK_CONTROL, 0),
        (vk_c, 0),
        (vk_c, KEYEVENTF_KEYUP),
        (VK_CONTROL, KEYEVENTF_KEYUP),
    ];
    let mut inputs: [INPUT; 4] = unsafe { zeroed() };
    for (slot, (vk, flags)) in inputs.iter_mut().zip(entries) {
        slot.r#type = INPUT_KEYBOARD;
        slot.Anonymous.ki = KEYBDINPUT {
            wVk: vk,
            wScan: 0,
            dwFlags: flags,
            time: 0,
            dwExtraInfo: 0,
        };
    }
    let sent = unsafe { SendInput(4, inputs.as_ptr(), size_of::<INPUT>() as i32) };
    if sent == 4 {
        Ok(())
    } else {
        Err("模拟复制快捷键失败".into())
    }
}

unsafe fn open_clipboard() -> bool {
    for _ in 0..12 {
        if OpenClipboard(null_mut()) != 0 {
            return true;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    false
}

unsafe fn read_clipboard_text() -> Option<String> {
    if !open_clipboard() {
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
    if !open_clipboard() {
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
