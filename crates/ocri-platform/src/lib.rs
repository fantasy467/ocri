//! Windows 平台能力：DPI 感知、全屏选区截图、全局快捷键、窗口唤起、打开外部链接。
//! 非 Windows 平台提供可编译的 stub，便于 Linux 测试与交叉编译检查。

#[cfg(windows)]
mod screenshot;
#[cfg(windows)]
mod selection;
mod theme_icon;
pub mod tts;

pub fn init_process() {
    #[cfg(windows)]
    windows_impl::init_dpi();
}

/// 截图触发入口类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenshotMode {
    /// 截图完成后直接返回 PNG 交给 OCR（原 OCR 识屏流程）。
    Ocr,
    /// 普通截图：选区完成后直接保存 PNG 到设定目录。
    Screenshot,
    /// 框选后直接返回 PNG 用于贴图。
    Pin,
}

/// 精简截图选项：截图与贴图共用同一套窗口预选/自由框选逻辑。
#[derive(Clone, Debug)]
pub struct ScreenshotOptions {
    pub mode: ScreenshotMode,
    pub save_dir: String,
    /// 普通截图完成后是否同时把 PNG 写入 `save_dir`；false 表示只复制到剪贴板。
    pub save_to_file: bool,
    /// 选区高亮边框颜色（0xRRGGBB）。
    pub accent: u32,
}

impl Default for ScreenshotOptions {
    fn default() -> Self {
        Self {
            mode: ScreenshotMode::Screenshot,
            save_dir: String::new(),
            save_to_file: false,
            accent: 0x3A6FB0,
        }
    }
}

/// 截图流程最终结果。
#[derive(Clone, Debug)]
pub enum ScreenshotOutcome {
    Cancelled,
    /// 截取截图并保存到目录，同时复制到剪贴板。
    Saved {
        path: String,
        clipboard_ok: bool,
    },
    /// 仅复制到剪贴板，不写入文件。
    Copied {
        ok: bool,
        error: Option<String>,
    },
    Ocr {
        png: Vec<u8>,
    },
    Pin {
        png: Vec<u8>,
        x: i32,
        y: i32,
    },
}

/// 默认截图保存目录：图片/Ocri，无法获取图片目录时退到配置目录或临时目录。
pub fn default_screenshot_dir() -> String {
    let dir = dirs::picture_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(std::env::temp_dir)
        .join("Ocri");
    dir.to_string_lossy().to_string()
}

/// 鼠标选择截图保存文件夹（Windows 原生目录选择框）。
pub fn pick_folder_dialog(initial_dir: &str) -> Result<String, String> {
    #[cfg(windows)]
    {
        screenshot::pick_folder_dialog(initial_dir)
    }
    #[cfg(not(windows))]
    {
        let _ = initial_dir;
        Err("选择目录仅支持 Windows".into())
    }
}

/// 全屏选区截图（悬停窗口预选、单击窗口/拖动框选、自动保存）。
pub fn capture_screenshot(options: ScreenshotOptions) -> Result<ScreenshotOutcome, String> {
    #[cfg(windows)]
    {
        screenshot::capture_screenshot(options)
    }
    #[cfg(not(windows))]
    {
        let _ = options;
        Err("截图仅支持 Windows".into())
    }
}

/// 兼容旧接口：仅返回 OCR 选区 PNG，取消时返回 `已取消截图`。
pub fn capture_selection() -> Result<Vec<u8>, String> {
    match capture_screenshot(ScreenshotOptions {
        mode: ScreenshotMode::Ocr,
        ..Default::default()
    })? {
        ScreenshotOutcome::Ocr { png } => Ok(png),
        ScreenshotOutcome::Cancelled => Err("已取消截图".into()),
        _ => Err("截图结果异常".into()),
    }
}

/// 把 PNG 字节贴到屏幕上；`x/y` 为初始屏幕坐标，None 时居中显示在主屏工作区。
pub fn create_pin_from_png(png: Vec<u8>, x: Option<i32>, y: Option<i32>) -> Result<(), String> {
    #[cfg(windows)]
    {
        screenshot::create_pin_from_png(png, x, y)
    }
    #[cfg(not(windows))]
    {
        let _ = (png, x, y);
        Err("贴图仅支持 Windows".into())
    }
}

/// 划词翻译：读取前台应用当前选中的文本。
/// Windows 下模拟 Ctrl+C 读取剪贴板，读取后尽量恢复原有纯文本剪贴板内容。
pub fn capture_selected_text() -> Result<String, String> {
    #[cfg(windows)]
    {
        selection::capture_selected_text()
    }
    #[cfg(not(windows))]
    {
        Err("划词翻译仅支持 Windows".into())
    }
}

/// 注册五个全局快捷键（OCR 识屏 / 截图 / 贴图 / 划词翻译 / 输入翻译），分别触发独立回调。
#[allow(clippy::too_many_arguments)]
pub fn start_hotkey_listeners<F1, F2, F3, F4, F5>(
    ocr_hotkey: &str,
    on_ocr: F1,
    screenshot_hotkey: &str,
    on_screenshot: F2,
    pin_hotkey: &str,
    on_pin: F3,
    selection_hotkey: &str,
    on_selection_translate: F4,
    input_hotkey: &str,
    on_input_translate: F5,
) -> Result<(), String>
where
    F1: Fn() + Send + 'static,
    F2: Fn() + Send + 'static,
    F3: Fn() + Send + 'static,
    F4: Fn() + Send + 'static,
    F5: Fn() + Send + 'static,
{
    #[cfg(windows)]
    {
        windows_impl::start_hotkey_listeners(
            ocr_hotkey,
            on_ocr,
            screenshot_hotkey,
            on_screenshot,
            pin_hotkey,
            on_pin,
            selection_hotkey,
            on_selection_translate,
            input_hotkey,
            on_input_translate,
        )
    }
    #[cfg(not(windows))]
    {
        let _ = (
            ocr_hotkey,
            on_ocr,
            screenshot_hotkey,
            on_screenshot,
            pin_hotkey,
            on_pin,
            selection_hotkey,
            on_selection_translate,
            input_hotkey,
            on_input_translate,
        );
        Err("全局快捷键仅支持 Windows".into())
    }
}

/// 运行中更新五个全局快捷键；任意一个注册失败会整体回滚并返回错误。
pub fn update_hotkeys(
    ocr_hotkey: &str,
    screenshot_hotkey: &str,
    pin_hotkey: &str,
    selection_hotkey: &str,
    input_hotkey: &str,
) -> Result<(), String> {
    #[cfg(windows)]
    {
        windows_impl::update_hotkeys(
            ocr_hotkey,
            screenshot_hotkey,
            pin_hotkey,
            selection_hotkey,
            input_hotkey,
        )
    }
    #[cfg(not(windows))]
    {
        let _ = (
            ocr_hotkey,
            screenshot_hotkey,
            pin_hotkey,
            selection_hotkey,
            input_hotkey,
        );
        Err("全局快捷键仅支持 Windows".into())
    }
}

/// 录制快捷键期间临时注销全部全局热键。
pub fn suspend_hotkeys() -> Result<(), String> {
    #[cfg(windows)]
    {
        windows_impl::suspend_hotkeys()
    }
    #[cfg(not(windows))]
    {
        Ok(())
    }
}

/// 恢复录制前暂存的全部全局快捷键。
pub fn resume_hotkeys() -> Result<(), String> {
    #[cfg(windows)]
    {
        windows_impl::resume_hotkeys()
    }
    #[cfg(not(windows))]
    {
        Ok(())
    }
}

pub fn focus_main_window() {
    #[cfg(windows)]
    windows_impl::focus_main_window();
}

/// 截图前隐藏主窗，避免主窗遮挡要识别的区域；OCR 完成/取消后由 `focus_main_window` 重新显示。
pub fn minimize_main_window() {
    #[cfg(windows)]
    windows_impl::minimize_main_window();
}

/// 关闭/最小化到右下角托盘并保持后台热键服务运行。
pub fn hide_main_window() {
    #[cfg(windows)]
    windows_impl::hide_main_window();
}

/// 回收当前进程的工作集页面，使隐藏到托盘后的内存占用尽快回落。
pub fn trim_process_memory() {
    #[cfg(windows)]
    windows_impl::trim_process_memory();
}

/// 启动全局鼠标监听：主窗口可见时，记录用户是否在窗口矩形外按下了鼠标键。
/// 翻译浮窗只据此收起，不跟随前台焦点变化（通知弹窗、Alt+Tab 等不会导致隐藏）。
pub fn init_outside_click_monitor() {
    #[cfg(windows)]
    windows_impl::init_outside_click_monitor();
}

/// 取走并清除一次“点击主窗口外部”的事件。
pub fn take_outside_click() -> bool {
    #[cfg(windows)]
    {
        windows_impl::take_outside_click()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// 主窗口当前是否可见（隐藏到托盘 / 截图选区期间为 false）。
pub fn main_window_is_visible() -> bool {
    #[cfg(windows)]
    {
        windows_impl::main_window_is_visible()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// 让主窗口不出现在任务栏，同时保留标准标题栏与最小化/最大化/关闭按钮：
/// 不用 WS_EX_TOOLWINDOW（它会退化成仅关闭按钮的小工具标题栏），
/// 改为给主窗口挂一个隐藏的 owner 窗口并移除 WS_EX_APPWINDOW。
pub fn apply_no_taskbar_window_style(hwnd: isize) {
    #[cfg(windows)]
    windows_impl::apply_no_taskbar_window_style(hwnd);
    #[cfg(not(windows))]
    let _ = hwnd;
}

/// 在系统通知区域创建托盘图标（左键显示主窗，右键菜单可显示或退出）。
pub fn init_tray() {
    #[cfg(windows)]
    windows_impl::init_tray();
}

/// 按当前主题配色（0xRRGGBB）更新窗口图标与托盘图标；静态 exe 图标保持默认蓝色。
pub fn set_theme_icon_rgb(rgb: u32) {
    #[cfg(windows)]
    windows_impl::set_theme_icon_rgb(rgb);
    #[cfg(not(windows))]
    let _ = rgb;
}

/// 写入/移除 HKCU\...\Run 开机自启动项；`--background` 启动时后台隐藏运行。
pub fn set_auto_start(enabled: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        windows_impl::set_auto_start(enabled)
    }
    #[cfg(not(windows))]
    {
        let _ = enabled;
        Ok(())
    }
}

#[cfg(windows)]
mod windows_impl {
    use std::mem::{size_of, zeroed};
    use std::ptr::{null, null_mut};
    use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
    use std::sync::{Mutex, OnceLock};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::PtInRect;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        RegisterHotKey, SetFocus, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
        MOD_WIN,
    };
    use windows_sys::Win32::UI::Shell::{
        Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
        NOTIFYICONDATAW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, BringWindowToTop, CallNextHookEx, CreateIconFromResourceEx, CreatePopupMenu,
        CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW,
        FindWindowW, GetCursorPos, GetMessageW, GetWindowLongPtrW, GetWindowRect, IsWindowVisible,
        LoadCursorW, LoadIconW, PeekMessageW, PostMessageW, PostQuitMessage, RegisterClassW,
        SendMessageW, SetForegroundWindow, SetProcessDPIAware, SetWindowLongPtrW, SetWindowPos,
        SetWindowsHookExW, ShowWindow, TrackPopupMenu, TranslateMessage, UnhookWindowsHookEx,
        GWLP_HWNDPARENT, GWL_EXSTYLE, HICON, ICON_BIG, ICON_SMALL, IDC_CROSS, IDI_APPLICATION,
        MF_STRING, MSG, MSLLHOOKSTRUCT, PM_REMOVE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
        SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOWNORMAL, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
        TPM_RETURNCMD, TPM_RIGHTBUTTON, WH_MOUSE_LL, WM_DESTROY, WM_HOTKEY, WM_LBUTTONDBLCLK,
        WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETICON,
        WM_XBUTTONDOWN, WNDCLASSW, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW, WS_POPUP,
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn init_dpi() {
        unsafe {
            let _ = SetProcessDPIAware();
        }
    }

    fn main_window() -> HWND {
        let title = wide("Ocri");
        unsafe { FindWindowW(null(), title.as_ptr()) }
    }

    static OUTSIDE_CLICK_PENDING: AtomicBool = AtomicBool::new(false);

    pub fn take_outside_click() -> bool {
        OUTSIDE_CLICK_PENDING.swap(false, Ordering::SeqCst)
    }

    unsafe extern "system" fn mouse_hook_proc(
        code: i32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if code >= 0 && lparam != 0 {
            let msg = wparam as u32;
            if matches!(
                msg,
                WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN
            ) {
                let info = &*(lparam as *const MSLLHOOKSTRUCT);
                let hwnd = main_window();
                if !hwnd.is_null() && IsWindowVisible(hwnd) != 0 {
                    let mut rect: RECT = zeroed();
                    // 仅当鼠标实际落在主窗口矩形之外时记为“点击空白处”；
                    // 通知抢焦点、标题栏按钮与窗口内交互都不会命中。
                    if GetWindowRect(hwnd, &mut rect) != 0 && PtInRect(&rect, info.pt) == 0 {
                        OUTSIDE_CLICK_PENDING.store(true, Ordering::SeqCst);
                    }
                }
            }
        }
        CallNextHookEx(null_mut(), code, wparam, lparam)
    }

    pub fn init_outside_click_monitor() {
        static STARTED: AtomicBool = AtomicBool::new(false);
        if STARTED.swap(true, Ordering::SeqCst) {
            return;
        }
        let _ = std::thread::Builder::new()
            .name("ocri-mouse-hook".into())
            .stack_size(256 * 1024)
            .spawn(|| unsafe {
                // WH_MOUSE_LL 钩子回调由该线程的消息循环驱动；消息循环持续运行，
                // 钩子便在软件整个生命周期内有效，不需要在前台窗口上额外挂 WndProc。
                let hook = SetWindowsHookExW(
                    WH_MOUSE_LL,
                    Some(mouse_hook_proc),
                    GetModuleHandleW(null()),
                    0,
                );
                if hook.is_null() {
                    log::warn!("安装全局鼠标钩子失败：{}", std::io::Error::last_os_error());
                    return;
                }
                let mut msg: MSG = zeroed();
                while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                let _ = UnhookWindowsHookEx(hook);
            });
    }

    pub fn minimize_main_window() {
        OUTSIDE_CLICK_PENDING.store(false, Ordering::SeqCst);
        unsafe {
            let hwnd = main_window();
            if !hwnd.is_null() {
                // 截图期间临时隐藏主窗，不触发内存回收，避免紧接着弹出结果时重新换页。
                ShowWindow(hwnd, SW_HIDE);
            }
        }
    }

    static MEMORY_TRIM_PENDING: AtomicBool = AtomicBool::new(false);

    pub fn trim_process_memory() {
        unsafe {
            let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        }
    }

    fn schedule_hidden_memory_trim() {
        if MEMORY_TRIM_PENDING.swap(true, Ordering::SeqCst) {
            return;
        }
        let _ = std::thread::Builder::new()
            .name("ocri-memtrim".into())
            .stack_size(256 * 1024)
            .spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(1200));
                MEMORY_TRIM_PENDING.store(false, Ordering::SeqCst);
                if !main_window_is_visible() {
                    trim_process_memory();
                    log::debug!("隐藏到后台，已回收工作集内存");
                }
            });
    }

    pub fn hide_main_window() {
        minimize_main_window();
        schedule_hidden_memory_trim();
    }

    static NO_TASKBAR_OWNER: AtomicIsize = AtomicIsize::new(0);

    fn ensure_no_taskbar_owner() -> HWND {
        let existing = NO_TASKBAR_OWNER.load(Ordering::Relaxed);
        if existing != 0 {
            return existing as HWND;
        }
        unsafe {
            let hinstance = GetModuleHandleW(null());
            let cls_name = wide("OcriNoTaskbarOwner");
            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(DefWindowProcW),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: null_mut(),
                hCursor: null_mut(),
                hbrBackground: null_mut(),
                lpszMenuName: null(),
                lpszClassName: cls_name.as_ptr(),
            };
            let _ = RegisterClassW(&wc);
            let title = wide("");
            let owner = CreateWindowExW(
                0,
                cls_name.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                hinstance,
                null_mut(),
            );
            if owner.is_null() {
                log::warn!("创建隐藏 owner 窗口失败，任务栏隐藏样式可能未生效");
                return owner;
            }
            NO_TASKBAR_OWNER.store(owner as isize, Ordering::Relaxed);
            owner
        }
    }

    pub fn apply_no_taskbar_window_style(hwnd_raw: isize) {
        let hwnd = hwnd_raw as HWND;
        if hwnd.is_null() {
            return;
        }
        unsafe {
            // 挂隐藏 owner：窗口保有标准标题栏三键（最小化/最大化/关闭），但任务栏不建按钮。
            let owner = ensure_no_taskbar_owner();
            if !owner.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, owner as isize);
            }
            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let new_ex_style =
                ex_style & !(WS_EX_APPWINDOW as isize) & !(WS_EX_TOOLWINDOW as isize);
            if new_ex_style != ex_style {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_ex_style);
            }
            SetWindowPos(
                hwnd,
                null_mut(),
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    pub fn focus_main_window() {
        OUTSIDE_CLICK_PENDING.store(false, Ordering::SeqCst);
        let title = wide("Ocri");
        unsafe {
            let hwnd = FindWindowW(null(), title.as_ptr());
            if !hwnd.is_null() {
                // SW_SHOWNORMAL 同时覆盖隐藏到托盘（SW_HIDE）、最小化与后台可见三种状态。
                ShowWindow(hwnd, SW_SHOWNORMAL);
                BringWindowToTop(hwnd);
                SetForegroundWindow(hwnd);
                SetFocus(hwnd);
            }
        }
    }

    pub fn main_window_is_visible() -> bool {
        let title = wide("Ocri");
        unsafe {
            let hwnd = FindWindowW(null(), title.as_ptr());
            !hwnd.is_null() && IsWindowVisible(hwnd) != 0
        }
    }

    // ---------------- 系统托盘 ----------------
    const WM_TRAY_ICON: u32 = 0x8001;
    static TRAY_RESTART_REQUESTED: AtomicBool = AtomicBool::new(false);

    fn restart_from_tray() -> bool {
        let Ok(exe) = std::env::current_exe() else {
            log::warn!("重启 Ocri 失败：无法获取当前程序路径");
            return false;
        };
        let mut cmd = std::process::Command::new(&exe);
        if let Some(dir) = exe.parent() {
            cmd.current_dir(dir);
        }
        match cmd.spawn() {
            Ok(_) => true,
            Err(error) => {
                log::warn!("重启 Ocri 失败：{error}");
                false
            }
        }
    }

    unsafe extern "system" fn tray_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_TRAY_ICON {
            let ev = (lparam & 0xffff) as u32;
            if ev == WM_LBUTTONUP || ev == WM_LBUTTONDBLCLK {
                focus_main_window();
                return 0;
            }
            if ev == WM_RBUTTONUP {
                let menu = CreatePopupMenu();
                if !menu.is_null() {
                    let show = wide("显示主窗口");
                    let restart = wide("重启 Ocri");
                    let quit = wide("退出 Ocri");
                    let _ = AppendMenuW(menu, MF_STRING, 1001, show.as_ptr());
                    let _ = AppendMenuW(menu, MF_STRING, 1003, restart.as_ptr());
                    let _ = AppendMenuW(menu, MF_STRING, 1002, quit.as_ptr());
                    let mut pt: POINT = zeroed();
                    let _ = GetCursorPos(&mut pt);
                    let _ = SetForegroundWindow(hwnd);
                    let cmd = TrackPopupMenu(
                        menu,
                        TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD,
                        pt.x,
                        pt.y,
                        0,
                        hwnd,
                        null(),
                    );
                    let _ = DestroyMenu(menu);
                    let _ = PostMessageW(hwnd, 0, 0, 0); // WM_NULL，确保菜单正常关闭
                    if cmd == 1001 {
                        focus_main_window();
                    } else if cmd == 1003 {
                        // 先拉起新进程，再销毁托盘窗口走正常退出流程：
                        // 消息循环退出后删除旧托盘图标，最后结束当前进程。
                        if restart_from_tray() {
                            TRAY_RESTART_REQUESTED.store(true, Ordering::SeqCst);
                            let _ = DestroyWindow(hwnd);
                        }
                    } else if cmd == 1002 {
                        std::process::exit(0);
                    }
                }
                return 0;
            }
            return 0;
        }
        if msg == WM_TRAY_THEME_ICON {
            let new_icon = TRAY_THEME_ICON_PENDING.swap(0, Ordering::SeqCst);
            if new_icon != 0 {
                let mut nid: NOTIFYICONDATAW = zeroed();
                nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
                nid.hWnd = hwnd;
                nid.uID = 1;
                nid.uFlags = NIF_ICON;
                nid.hIcon = new_icon as HICON;
                if Shell_NotifyIconW(NIM_MODIFY, &nid) != 0 {
                    let old = TRAY_THEME_ICON_CURRENT.swap(new_icon, Ordering::SeqCst);
                    if old != 0 {
                        unsafe { DestroyIcon(old as HICON) };
                    }
                } else {
                    unsafe { DestroyIcon(new_icon as HICON) };
                }
            }
            return 0;
        }
        if msg == WM_DESTROY {
            PostQuitMessage(0);
            return 0;
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    const WM_TRAY_THEME_ICON: u32 = 0x8002;
    static TRAY_THEME_ICON_PENDING: AtomicIsize = AtomicIsize::new(0);
    static TRAY_THEME_ICON_CURRENT: AtomicIsize = AtomicIsize::new(0);
    static TRAY_WINDOW_HWND: AtomicIsize = AtomicIsize::new(0);
    static WINDOW_ICON_BIG: AtomicIsize = AtomicIsize::new(0);
    static WINDOW_ICON_SMALL: AtomicIsize = AtomicIsize::new(0);

    fn create_theme_hicon(rgb: u32, size: u32) -> Result<HICON, String> {
        let png = crate::theme_icon::render_icon_png(rgb, size)?;
        let hicon = unsafe {
            CreateIconFromResourceEx(
                png.as_ptr(),
                png.len() as u32,
                1,
                0x0003_0000,
                size as i32,
                size as i32,
                0,
            )
        };
        if hicon.is_null() {
            Err("CreateIconFromResourceEx 失败".to_string())
        } else {
            Ok(hicon)
        }
    }

    pub fn set_theme_icon_rgb(rgb: u32) {
        let big = match create_theme_hicon(rgb, 64) {
            Ok(h) => h,
            Err(e) => {
                log::warn!("生成应用大图标失败：{e}");
                return;
            }
        };
        let small = match create_theme_hicon(rgb, 32) {
            Ok(h) => h,
            Err(e) => {
                unsafe { DestroyIcon(big) };
                log::warn!("生成应用小图标失败：{e}");
                return;
            }
        };
        let tray = match create_theme_hicon(rgb, 32) {
            Ok(h) => h,
            Err(e) => {
                unsafe {
                    DestroyIcon(big);
                    DestroyIcon(small);
                }
                log::warn!("生成托盘图标失败：{e}");
                return;
            }
        };

        let hwnd = main_window();
        if !hwnd.is_null() {
            unsafe {
                SendMessageW(hwnd, WM_SETICON, ICON_BIG as WPARAM, big as isize as LPARAM);
                SendMessageW(
                    hwnd,
                    WM_SETICON,
                    ICON_SMALL as WPARAM,
                    small as isize as LPARAM,
                );
            }
            let old_big = WINDOW_ICON_BIG.swap(big as isize, Ordering::SeqCst);
            if old_big != 0 {
                unsafe { DestroyIcon(old_big as HICON) };
            }
            let old_small = WINDOW_ICON_SMALL.swap(small as isize, Ordering::SeqCst);
            if old_small != 0 {
                unsafe { DestroyIcon(old_small as HICON) };
            }
        } else {
            unsafe {
                DestroyIcon(big);
                DestroyIcon(small);
            }
        }

        // 托盘线程可能尚未就绪：先挂起最新图标，托盘创建时直接取走；
        // 若已就绪则投递自绘消息让托盘线程做 NIM_MODIFY 并释放旧图标。
        let old_pending = TRAY_THEME_ICON_PENDING.swap(tray as isize, Ordering::SeqCst);
        if old_pending != 0 {
            unsafe { DestroyIcon(old_pending as HICON) };
        }
        let tray_hwnd = TRAY_WINDOW_HWND.load(Ordering::SeqCst) as HWND;
        if !tray_hwnd.is_null() {
            unsafe {
                let _ = PostMessageW(tray_hwnd, WM_TRAY_THEME_ICON, 0, 0);
            }
        }
    }

    pub fn init_tray() {
        static STARTED: AtomicBool = AtomicBool::new(false);
        if STARTED.swap(true, Ordering::SeqCst) {
            return;
        }
        let _ = std::thread::Builder::new()
            .name("ocri-tray".into())
            .stack_size(512 * 1024)
            .spawn(|| unsafe {
                let hinstance = GetModuleHandleW(null());
                let cls_name = wide("OcriTrayWindow");
                let wc = WNDCLASSW {
                    style: 0,
                    lpfnWndProc: Some(tray_proc),
                    cbClsExtra: 0,
                    cbWndExtra: 0,
                    hInstance: hinstance,
                    hIcon: null_mut(),
                    hCursor: LoadCursorW(null_mut(), IDC_CROSS),
                    hbrBackground: null_mut(),
                    lpszMenuName: null(),
                    lpszClassName: cls_name.as_ptr(),
                };
                let _ = RegisterClassW(&wc);
                let title = wide("OcriTrayWindow");
                let hwnd = CreateWindowExW(
                    0,
                    cls_name.as_ptr(),
                    title.as_ptr(),
                    WS_POPUP,
                    0,
                    0,
                    0,
                    0,
                    null_mut(),
                    null_mut(),
                    hinstance,
                    null_mut(),
                );
                if hwnd.is_null() {
                    log::warn!("创建托盘窗口失败");
                    return;
                }
                // 托盘默认使用资源 ID 2 的静态图标；若主题图标已生成（或稍后生成）则改用主题色图标。
                let mut hicon = LoadIconW(hinstance, 2u32 as _);
                if hicon.is_null() {
                    hicon = LoadIconW(hinstance, 1u32 as _);
                }
                if hicon.is_null() {
                    hicon = LoadIconW(null_mut(), IDI_APPLICATION);
                }
                TRAY_WINDOW_HWND.store(hwnd as isize, Ordering::SeqCst);
                let pending_theme_icon = TRAY_THEME_ICON_PENDING.swap(0, Ordering::SeqCst);
                if pending_theme_icon != 0 {
                    hicon = pending_theme_icon as HICON;
                }
                let mut nid: NOTIFYICONDATAW = zeroed();
                nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
                nid.hWnd = hwnd;
                nid.uID = 1;
                nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
                nid.uCallbackMessage = WM_TRAY_ICON;
                nid.hIcon = hicon;
                let tip = wide("Ocri · 点击打开 / 右键菜单");
                for (i, ch) in tip.into_iter().take(128).enumerate() {
                    nid.szTip[i] = ch;
                }
                if Shell_NotifyIconW(NIM_ADD, &nid) == 0 {
                    log::warn!("添加系统托盘图标失败");
                    if pending_theme_icon != 0 {
                        DestroyIcon(pending_theme_icon as HICON);
                    }
                } else if pending_theme_icon != 0 {
                    TRAY_THEME_ICON_CURRENT.store(pending_theme_icon, Ordering::SeqCst);
                }
                let mut msg: MSG = zeroed();
                while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
                let pending = TRAY_THEME_ICON_PENDING.swap(0, Ordering::SeqCst);
                if pending != 0 {
                    DestroyIcon(pending as HICON);
                }
                let current = TRAY_THEME_ICON_CURRENT.swap(0, Ordering::SeqCst);
                if current != 0 {
                    DestroyIcon(current as HICON);
                }
                TRAY_WINDOW_HWND.store(0, Ordering::SeqCst);
                if TRAY_RESTART_REQUESTED.swap(false, Ordering::SeqCst) {
                    std::process::exit(0);
                }
            });
    }

    pub fn set_auto_start(enabled: bool) -> Result<(), String> {
        use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};
        use winreg::RegKey;
        let key = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(
                "Software\\Microsoft\\Windows\\CurrentVersion\\Run",
                KEY_SET_VALUE,
            )
            .map_err(|e| e.to_string())?;
        if enabled {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let cmd = format!("\"{}\" --background", exe.display());
            key.set_value("Ocri", &cmd).map_err(|e| e.to_string())
        } else {
            match key.delete_value("Ocri") {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(e.to_string()),
            }
        }
    }

    // ---------------- 全局快捷键 ----------------
    fn vk_for(token: &str) -> Option<u32> {
        let t = token.trim().to_ascii_uppercase();
        if t.len() == 1 {
            let c = t.as_bytes()[0];
            if c.is_ascii_alphanumeric() {
                return Some(c as u32);
            }
        }
        match t.as_str() {
            "SPACE" => Some(0x20),
            "TAB" => Some(0x09),
            "ESC" | "ESCAPE" => Some(0x1B),
            "ENTER" | "RETURN" => Some(0x0D),
            "BACKSPACE" => Some(0x08),
            "DELETE" | "DEL" => Some(0x2E),
            "PRINTSCREEN" | "PRINT_SCREEN" | "PRTSC" => Some(0x2C),
            "INSERT" => Some(0x2D),
            "HOME" => Some(0x24),
            "END" => Some(0x23),
            "PGUP" | "PAGEUP" | "PAGE_UP" => Some(0x21),
            "PGDN" | "PAGEDOWN" | "PAGE_DOWN" => Some(0x22),
            "UP" | "ARROWUP" => Some(0x26),
            "DOWN" | "ARROWDOWN" => Some(0x28),
            "LEFT" | "ARROWLEFT" => Some(0x25),
            "RIGHT" | "ARROWRIGHT" => Some(0x27),
            _ => {
                if let Some(rest) = t.strip_prefix('F') {
                    if let Ok(n) = rest.parse::<u32>() {
                        if (1..=12).contains(&n) {
                            return Some(0x70 + n - 1);
                        }
                    }
                }
                None
            }
        }
    }

    fn parse_hotkey(spec: &str) -> (u32, u32) {
        let mut mods = MOD_NOREPEAT;
        let mut vk = 0u32;
        let mut has_mod = false;
        for part in spec.split('+') {
            let p = part.trim().to_ascii_lowercase();
            match p.as_str() {
                "alt" => {
                    mods |= MOD_ALT;
                    has_mod = true;
                }
                "ctrl" | "control" => {
                    mods |= MOD_CONTROL;
                    has_mod = true;
                }
                "shift" => {
                    mods |= MOD_SHIFT;
                    has_mod = true;
                }
                "win" | "super" | "meta" => {
                    mods |= MOD_WIN;
                    has_mod = true;
                }
                _ => {
                    if let Some(code) = vk_for(part) {
                        vk = code;
                    }
                }
            }
        }
        let is_function_key = (0x70..=0x7B).contains(&vk);
        if vk == 0 || (!has_mod && !is_function_key) {
            // 避免空快捷键或单字母快捷键抢占正常键盘输入，回退到默认 Alt+Shift+O。
            return (MOD_NOREPEAT | MOD_ALT | MOD_SHIFT, 'O' as u32);
        }
        (mods, vk)
    }

    const HOTKEY_SLOTS: usize = 5;
    const HOTKEY_IDS: [i32; HOTKEY_SLOTS] = [1, 2, 3, 4, 5];

    #[derive(Clone)]
    struct HotkeySlotState {
        spec: String,
        current: Option<(u32, u32)>,
        registered: bool,
    }

    impl HotkeySlotState {
        fn new(spec: &str) -> Self {
            Self {
                spec: spec.to_string(),
                current: parse_optional_hotkey(spec),
                registered: false,
            }
        }
    }

    fn parse_optional_hotkey(spec: &str) -> Option<(u32, u32)> {
        let trimmed = spec.trim();
        if trimmed.is_empty() {
            return None;
        }
        let (mods, vk) = parse_hotkey(trimmed);
        (vk != 0).then_some((mods, vk))
    }

    enum HotkeyCmd {
        Set {
            specs: [String; HOTKEY_SLOTS],
            ack: std::sync::mpsc::SyncSender<Result<(), String>>,
        },
        Suspend {
            ack: std::sync::mpsc::SyncSender<Result<(), String>>,
        },
        Resume {
            ack: std::sync::mpsc::SyncSender<Result<(), String>>,
        },
    }

    fn hotkey_cmd_tx() -> &'static Mutex<Option<std::sync::mpsc::Sender<HotkeyCmd>>> {
        static TX: OnceLock<Mutex<Option<std::sync::mpsc::Sender<HotkeyCmd>>>> = OnceLock::new();
        TX.get_or_init(|| Mutex::new(None))
    }

    fn send_hotkey_cmd(
        build: impl FnOnce(std::sync::mpsc::SyncSender<Result<(), String>>) -> HotkeyCmd,
    ) -> Result<(), String> {
        let tx = hotkey_cmd_tx()
            .lock()
            .ok()
            .and_then(|guard| guard.clone())
            .ok_or_else(|| "快捷键监听尚未启动".to_string())?;
        let (ack_tx, ack_rx) = std::sync::mpsc::sync_channel::<Result<(), String>>(1);
        tx.send(build(ack_tx))
            .map_err(|_| "快捷键监听线程已退出".to_string())?;
        ack_rx
            .recv_timeout(std::time::Duration::from_secs(2))
            .map_err(|_| "快捷键操作超时".to_string())?
    }

    #[allow(clippy::too_many_arguments)]
    pub fn start_hotkey_listeners<F1, F2, F3, F4, F5>(
        ocr_hotkey: &str,
        on_ocr: F1,
        screenshot_hotkey: &str,
        on_screenshot: F2,
        pin_hotkey: &str,
        on_pin: F3,
        selection_hotkey: &str,
        on_selection_translate: F4,
        input_hotkey: &str,
        on_input_translate: F5,
    ) -> Result<(), String>
    where
        F1: Fn() + Send + 'static,
        F2: Fn() + Send + 'static,
        F3: Fn() + Send + 'static,
        F4: Fn() + Send + 'static,
        F5: Fn() + Send + 'static,
    {
        let callbacks: [Box<dyn Fn() + Send>; HOTKEY_SLOTS] = [
            Box::new(on_ocr),
            Box::new(on_screenshot),
            Box::new(on_pin),
            Box::new(on_selection_translate),
            Box::new(on_input_translate),
        ];
        let initial = [
            ocr_hotkey.to_string(),
            screenshot_hotkey.to_string(),
            pin_hotkey.to_string(),
            selection_hotkey.to_string(),
            input_hotkey.to_string(),
        ];
        let (cmd_tx, cmd_rx) = std::sync::mpsc::channel::<HotkeyCmd>();
        let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<Result<(), String>>(1);
        std::thread::Builder::new()
            .name("ocri-hotkey".into())
            .stack_size(512 * 1024)
            .spawn(move || unsafe {
                let mut slots: [HotkeySlotState; HOTKEY_SLOTS] =
                    std::array::from_fn(|i| HotkeySlotState::new(&initial[i]));
                let mut errors: Vec<String> = Vec::new();
                for i in 0..HOTKEY_SLOTS {
                    if let Some(key) = slots[i].current {
                        if RegisterHotKey(null_mut(), HOTKEY_IDS[i], key.0, key.1) != 0 {
                            slots[i].registered = true;
                        } else {
                            errors.push(format!(
                                "全局快捷键 {} 注册失败（可能被其他程序占用）",
                                slots[i].spec
                            ));
                        }
                    }
                }
                let first = if errors.is_empty() {
                    Ok(())
                } else {
                    Err(errors.join("；"))
                };
                let _ = ready_tx.send(first);
                let mut msg: MSG = zeroed();
                loop {
                    while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                        if msg.message == WM_HOTKEY {
                            match msg.wParam as i32 {
                                id @ 1..=5 => callbacks[(id - 1) as usize](),
                                _ => {}
                            }
                        } else {
                            let _ = TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }
                    }
                    loop {
                        match cmd_rx.try_recv() {
                            Ok(HotkeyCmd::Suspend { ack }) => {
                                for i in 0..HOTKEY_SLOTS {
                                    if slots[i].registered {
                                        let _ = UnregisterHotKey(null_mut(), HOTKEY_IDS[i]);
                                        slots[i].registered = false;
                                    }
                                }
                                let _ = ack.send(Ok(()));
                            }
                            Ok(HotkeyCmd::Resume { ack }) => {
                                let mut errors: Vec<String> = Vec::new();
                                for i in 0..HOTKEY_SLOTS {
                                    if slots[i].registered {
                                        continue;
                                    }
                                    if let Some(key) = slots[i].current {
                                        if RegisterHotKey(null_mut(), HOTKEY_IDS[i], key.0, key.1)
                                            != 0
                                        {
                                            slots[i].registered = true;
                                        } else {
                                            errors.push(format!(
                                                "恢复快捷键 {} 失败（可能已被其他程序占用）",
                                                slots[i].spec
                                            ));
                                        }
                                    }
                                }
                                let _ = if errors.is_empty() {
                                    ack.send(Ok(()))
                                } else {
                                    ack.send(Err(errors.join("；")))
                                };
                            }
                            Ok(HotkeyCmd::Set { specs, ack }) => {
                                let unchanged = (0..HOTKEY_SLOTS).all(|i| {
                                    let key = parse_optional_hotkey(&specs[i]);
                                    key == slots[i].current
                                        && (key.is_none() || slots[i].registered)
                                });
                                if unchanged {
                                    let _ = ack.send(Ok(()));
                                    continue;
                                }
                                // 先全部注销，再逐个注册新快捷键；任一失败则回滚旧配置。
                                for i in 0..HOTKEY_SLOTS {
                                    if slots[i].registered {
                                        let _ = UnregisterHotKey(null_mut(), HOTKEY_IDS[i]);
                                        slots[i].registered = false;
                                    }
                                }
                                let mut new_registered = [false; HOTKEY_SLOTS];
                                let mut failed: Option<(usize, String)> = None;
                                for i in 0..HOTKEY_SLOTS {
                                    if let Some(key) = parse_optional_hotkey(&specs[i]) {
                                        if RegisterHotKey(null_mut(), HOTKEY_IDS[i], key.0, key.1)
                                            != 0
                                        {
                                            new_registered[i] = true;
                                        } else {
                                            failed = Some((i, specs[i].clone()));
                                            break;
                                        }
                                    }
                                }
                                if let Some((_, failed_spec)) = failed {
                                    for i in 0..HOTKEY_SLOTS {
                                        if new_registered[i] {
                                            let _ = UnregisterHotKey(null_mut(), HOTKEY_IDS[i]);
                                        }
                                    }
                                    for i in 0..HOTKEY_SLOTS {
                                        if let Some(key) = slots[i].current {
                                            if RegisterHotKey(
                                                null_mut(),
                                                HOTKEY_IDS[i],
                                                key.0,
                                                key.1,
                                            ) != 0
                                            {
                                                slots[i].registered = true;
                                            }
                                        }
                                    }
                                    let _ = ack.send(Err(format!(
                                        "全局快捷键 {} 注册失败（可能被其他程序占用）",
                                        failed_spec
                                    )));
                                    continue;
                                }
                                for i in 0..HOTKEY_SLOTS {
                                    slots[i].spec = specs[i].clone();
                                    slots[i].current = parse_optional_hotkey(&specs[i]);
                                    slots[i].registered = new_registered[i];
                                }
                                let _ = ack.send(Ok(()));
                            }
                            Err(std::sync::mpsc::TryRecvError::Empty) => break,
                            Err(std::sync::mpsc::TryRecvError::Disconnected) => return,
                        }
                    }
                    std::thread::sleep(std::time::Duration::from_millis(15));
                }
            })
            .map_err(|e| e.to_string())?;
        if let Ok(mut guard) = hotkey_cmd_tx().lock() {
            *guard = Some(cmd_tx);
        }
        ready_rx
            .recv_timeout(std::time::Duration::from_secs(2))
            .unwrap_or_else(|_| Err("快捷键监听线程启动超时".into()))
    }

    pub fn update_hotkeys(
        ocr_hotkey: &str,
        screenshot_hotkey: &str,
        pin_hotkey: &str,
        selection_hotkey: &str,
        input_hotkey: &str,
    ) -> Result<(), String> {
        let specs = [
            ocr_hotkey.to_string(),
            screenshot_hotkey.to_string(),
            pin_hotkey.to_string(),
            selection_hotkey.to_string(),
            input_hotkey.to_string(),
        ];
        send_hotkey_cmd(move |ack| HotkeyCmd::Set { specs, ack })
    }

    pub fn suspend_hotkeys() -> Result<(), String> {
        send_hotkey_cmd(|ack| HotkeyCmd::Suspend { ack })
    }

    pub fn resume_hotkeys() -> Result<(), String> {
        send_hotkey_cmd(|ack| HotkeyCmd::Resume { ack })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn non_windows_stubs_are_graceful() {
        #[cfg(not(windows))]
        {
            assert!(capture_selection().is_err());
        }
        init_process();
        focus_main_window();
        assert!(!take_outside_click());
    }
}
