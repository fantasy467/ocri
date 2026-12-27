//! 系统朗读（TTS）：Windows 使用内置 SAPI 5（SpVoice COM），不打包任何语音模型，
//! 零额外安装体积且离线可用；按目标语言挑选最匹配的系统语音，避免中英混读。
//! 非 Windows 平台返回明确错误，供 Linux 预览与交叉编译使用。

pub fn speak(text: &str, lang: &str, generation: u64) -> Result<(), String> {
    platform::speak(text, lang, generation)
}

pub fn stop() {
    platform::stop();
}

/// 为待朗读文字选择系统语音语言：手动指定源语言时直接采用；
/// 源语言为自动检测时按字形选择中/日/韩/俄/英，避免 OCR 出的中文被英文语音读出。
pub fn speech_lang_for_text(text: &str, configured_from: &str) -> String {
    let configured = configured_from.trim();
    if !configured.is_empty() && configured != "auto" {
        return configured.to_string();
    }
    let (mut kana, mut hangul, mut han, mut cyrillic, mut latin) =
        (false, false, false, false, false);
    for ch in text.chars() {
        let c = ch as u32;
        match c {
            0x3040..=0x30FF | 0x31F0..=0x31FF => kana = true,
            0xAC00..=0xD7AF | 0x1100..=0x11FF | 0x3130..=0x318F => hangul = true,
            0x4E00..=0x9FFF | 0x3400..=0x4DBF | 0xF900..=0xFAFF => han = true,
            0x0400..=0x04FF => cyrillic = true,
            0x0041..=0x005A | 0x0061..=0x007A | 0x00C0..=0x024F => latin = true,
            _ => {}
        }
    }
    if kana {
        "ja".to_string()
    } else if hangul {
        "ko".to_string()
    } else if cyrillic && !latin {
        "ru".to_string()
    } else if han {
        "zh_cn".to_string()
    } else if latin {
        "en".to_string()
    } else {
        "auto".to_string()
    }
}

/// 最近一次已完成/失败/被停止的朗读代次。
pub fn finished_generation() -> u64 {
    platform::finished_generation()
}

/// 取走最近一次朗读失败原因（无错误返回 None）。
pub fn take_last_error() -> Option<String> {
    platform::take_last_error()
}

#[cfg(not(windows))]
mod platform {
    pub fn speak(_text: &str, _lang: &str, _generation: u64) -> Result<(), String> {
        Err("朗读仅支持 Windows 系统语音".to_string())
    }
    pub fn stop() {}
    pub fn finished_generation() -> u64 {
        0
    }
    pub fn take_last_error() -> Option<String> {
        None
    }
}

#[cfg(windows)]
mod platform {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant};
    use windows::core::{w, IUnknown, PCWSTR};
    use windows::Win32::Media::Speech::{
        ISpObjectToken, ISpObjectTokenCategory, ISpVoice, SpObjectTokenCategory, SpVoice,
        SPF_ASYNC, SPF_IS_NOT_XML, SPF_PURGEBEFORESPEAK, SPRS_IS_SPEAKING, SPVOICESTATUS,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
    };

    static WORKER: OnceLock<Result<Mutex<Sender<TtsCommand>>, String>> = OnceLock::new();
    static FINISHED_GENERATION: AtomicU64 = AtomicU64::new(0);
    static LAST_ERROR: Mutex<Option<String>> = Mutex::new(None);

    enum TtsCommand {
        Speak {
            text: String,
            lang: String,
            generation: u64,
        },
        Stop,
    }

    fn set_error(message: String) {
        if let Ok(mut guard) = LAST_ERROR.lock() {
            *guard = Some(message);
        }
    }

    fn clear_error() {
        if let Ok(mut guard) = LAST_ERROR.lock() {
            *guard = None;
        }
    }

    fn init_worker() -> Result<Mutex<Sender<TtsCommand>>, String> {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();
        std::thread::Builder::new()
            .name("ocri-tts".into())
            .stack_size(1024 * 1024)
            .spawn(move || run_worker(cmd_rx, ready_tx))
            .map_err(|e| format!("启动朗读线程失败：{e}"))?;
        match ready_rx.recv_timeout(Duration::from_secs(3)) {
            Ok(Ok(())) => Ok(Mutex::new(cmd_tx)),
            Ok(Err(e)) => Err(e),
            Err(_) => Err("初始化系统语音超时".to_string()),
        }
    }

    pub fn speak(text: &str, lang: &str, generation: u64) -> Result<(), String> {
        let text = text.trim();
        if text.is_empty() {
            return Err("没有可朗读的文字".to_string());
        }
        let worker = WORKER
            .get_or_init(init_worker)
            .as_ref()
            .map_err(|e| e.clone())?;
        let tx = worker
            .lock()
            .map_err(|_| "朗读服务暂时不可用".to_string())?;
        tx.send(TtsCommand::Speak {
            text: text.to_string(),
            lang: lang.to_string(),
            generation,
        })
        .map_err(|_| "朗读服务已停止".to_string())
    }

    pub fn stop() {
        if let Some(Ok(worker)) = WORKER.get() {
            if let Ok(tx) = worker.lock() {
                let _ = tx.send(TtsCommand::Stop);
            }
        }
    }

    pub fn finished_generation() -> u64 {
        FINISHED_GENERATION.load(Ordering::SeqCst)
    }

    pub fn take_last_error() -> Option<String> {
        LAST_ERROR.lock().ok().and_then(|mut guard| guard.take())
    }

    fn create_voice() -> Result<ISpVoice, String> {
        let voice: ISpVoice =
            unsafe { CoCreateInstance::<_, ISpVoice>(&SpVoice, None::<&IUnknown>, CLSCTX_ALL) }
                .map_err(|e| format!("系统语音引擎不可用：{e}"))?;
        unsafe {
            let _ = voice.SetVolume(100);
            let _ = voice.SetRate(0);
        }
        Ok(voice)
    }

    fn run_worker(rx: Receiver<TtsCommand>, ready: Sender<Result<(), String>>) {
        const IDLE_UNLOAD: Duration = Duration::from_secs(25);

        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if hr.is_err() {
            let _ = ready.send(Err(format!("初始化系统语音失败：0x{:08X}", hr.0 as u32)));
            return;
        }
        let voice = match create_voice() {
            Ok(voice) => voice,
            Err(e) => {
                let _ = ready.send(Err(e));
                unsafe { CoUninitialize() };
                return;
            }
        };
        if ready.send(Ok(())).is_err() {
            drop(voice);
            unsafe { CoUninitialize() };
            return;
        }

        let mut voice = Some(voice);
        let mut speaking = false;
        let mut current_generation = 0u64;
        let mut started_at = Instant::now();
        loop {
            let command = if speaking {
                // 播放中按 40ms 轮询状态并响应停止/切换；空闲时阻塞等待，不再常驻唤醒。
                match rx.recv_timeout(Duration::from_millis(40)) {
                    Ok(command) => Some(command),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            } else if voice.is_some() {
                match rx.recv_timeout(IDLE_UNLOAD) {
                    Ok(command) => Some(command),
                    Err(RecvTimeoutError::Timeout) => {
                        // 朗读结束一段时间后释放 SAPI 语音引擎，避免后台常驻语音包内存。
                        voice = None;
                        log::debug!("朗读空闲超时，已释放系统语音引擎");
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            } else {
                match rx.recv() {
                    Ok(command) => Some(command),
                    Err(_) => break,
                }
            };

            if let Some(command) = command {
                match command {
                    TtsCommand::Speak {
                        text,
                        lang,
                        generation,
                    } => {
                        if voice.is_none() {
                            match create_voice() {
                                Ok(created) => voice = Some(created),
                                Err(e) => {
                                    set_error(e);
                                    FINISHED_GENERATION.store(generation, Ordering::SeqCst);
                                    speaking = false;
                                    continue;
                                }
                            }
                        }
                        let Some(active_voice) = voice.as_ref() else {
                            continue;
                        };
                        select_voice(active_voice, &lang);
                        clear_error();
                        let wide: Vec<u16> =
                            text.encode_utf16().chain(std::iter::once(0)).collect();
                        let flags =
                            (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0 | SPF_IS_NOT_XML.0) as u32;
                        match unsafe { active_voice.Speak(PCWSTR(wide.as_ptr()), flags, None) } {
                            Ok(()) => {
                                speaking = true;
                                current_generation = generation;
                                started_at = Instant::now();
                            }
                            Err(e) => {
                                set_error(format!("语音播放失败：{e}"));
                                FINISHED_GENERATION.store(generation, Ordering::SeqCst);
                                speaking = false;
                            }
                        }
                    }
                    TtsCommand::Stop => {
                        if let Some(active_voice) = voice.as_ref() {
                            let empty = [0u16; 1];
                            let flags = (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0) as u32;
                            unsafe {
                                let _ = active_voice.Speak(PCWSTR(empty.as_ptr()), flags, None);
                            }
                        }
                        if speaking {
                            FINISHED_GENERATION.store(current_generation, Ordering::SeqCst);
                        }
                        speaking = false;
                    }
                }
            }

            if speaking {
                let Some(active_voice) = voice.as_ref() else {
                    FINISHED_GENERATION.store(current_generation, Ordering::SeqCst);
                    speaking = false;
                    continue;
                };
                let mut status = SPVOICESTATUS::default();
                let outcome = unsafe { active_voice.GetStatus(&mut status, std::ptr::null_mut()) };
                let finished = match outcome {
                    Ok(()) => {
                        let is_speaking = (status.dwRunningState as i32 & SPRS_IS_SPEAKING.0) != 0;
                        // SAPI 异步 Speak 刚返回时状态可能短暂为 0，给 120ms 启动宽限避免误判结束。
                        !is_speaking && started_at.elapsed() >= Duration::from_millis(120)
                    }
                    Err(_) => true,
                };
                if finished {
                    FINISHED_GENERATION.store(current_generation, Ordering::SeqCst);
                    speaking = false;
                }
            }
        }
        drop(voice);
        unsafe { CoUninitialize() };
    }

    fn wanted_locale(lang: &str) -> String {
        let key = lang.trim().to_lowercase().replace('_', "-");
        match key.as_str() {
            "" | "auto" => String::new(),
            "zh" | "zh-cn" => "zh-cn".to_string(),
            "zh-tw" => "zh-tw".to_string(),
            "en" | "en-us" => "en-us".to_string(),
            "ja" => "ja-jp".to_string(),
            "ko" => "ko-kr".to_string(),
            "fr" => "fr-fr".to_string(),
            "de" => "de-de".to_string(),
            "es" => "es-es".to_string(),
            "ru" => "ru-ru".to_string(),
            "pt" | "pt-pt" => "pt-br".to_string(),
            "it" => "it-it".to_string(),
            other => other.to_string(),
        }
    }

    /// 枚举系统已安装 SAPI 语音，按目标语言选择最匹配的 Voice Token。
    /// 找不到同语言语音时保留系统默认语音，不影响朗读。
    fn select_voice(voice: &ISpVoice, lang: &str) {
        let wanted = wanted_locale(lang);
        if wanted.is_empty() {
            return;
        }
        let prefix = wanted.split('-').next().unwrap_or(&wanted).to_string();
        unsafe {
            let Ok(category) = CoCreateInstance::<_, ISpObjectTokenCategory>(
                &SpObjectTokenCategory,
                None::<&IUnknown>,
                CLSCTX_ALL,
            ) else {
                return;
            };
            if category
                .SetId(
                    w!("HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Speech\\Voices"),
                    false,
                )
                .is_err()
            {
                return;
            }
            let Ok(tokens) = category.EnumTokens(PCWSTR::null(), PCWSTR::null()) else {
                return;
            };
            let mut count = 0u32;
            if tokens.GetCount(&mut count).is_err() {
                return;
            }
            let hyphen = wanted.clone();
            let underscore = wanted.replace('-', "_");
            let compact = wanted.replace('-', "");
            let mut best: Option<(i32, ISpObjectToken)> = None;
            for index in 0..count {
                let Ok(token) = tokens.Item(index) else {
                    continue;
                };
                let Ok(id_ptr) = token.GetId() else {
                    continue;
                };
                let id = id_ptr.to_string().unwrap_or_default().to_lowercase();
                let mut score = 0;
                if id.contains(&hyphen) || id.contains(&underscore) || id.contains(&compact) {
                    score += 100;
                } else if !prefix.is_empty() && id.contains(&prefix) {
                    score += 20;
                } else {
                    continue;
                }
                if id.contains("natural") || id.contains("neural") {
                    score += 10;
                }
                if id.contains("huihui")
                    || id.contains("xiaoxiao")
                    || id.contains("yaoyao")
                    || id.contains("yunxi")
                    || id.contains("zira")
                    || id.contains("david")
                {
                    score += 1;
                }
                if best.as_ref().map(|(s, _)| score > *s).unwrap_or(true) {
                    best = Some((score, token));
                }
            }
            if let Some((_, token)) = best {
                let _ = voice.SetVoice(&token);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::speech_lang_for_text;

    #[test]
    fn detects_speech_language_for_auto_source() {
        assert_eq!(speech_lang_for_text("你好，世界", "auto"), "zh_cn");
        assert_eq!(speech_lang_for_text("こんにちは世界", "auto"), "ja");
        assert_eq!(speech_lang_for_text("안녕하세요", "auto"), "ko");
        assert_eq!(speech_lang_for_text("Привет мир", "auto"), "ru");
        assert_eq!(speech_lang_for_text("Hello OCR 2026", "auto"), "en");
        assert_eq!(speech_lang_for_text("12345", "auto"), "auto");
        // 手动指定源语言时尊重用户选择。
        assert_eq!(speech_lang_for_text("hello", "fr"), "fr");
    }
}
