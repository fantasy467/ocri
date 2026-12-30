use serde_json::Value;
use std::time::Duration;

pub use reqwest::StatusCode;

#[cfg(target_os = "windows")]
mod win_proxy {
    use std::ptr::null;
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::Foundation::BOOL;
    use windows_sys::Win32::Networking::WinHttp::{
        WinHttpCloseHandle, WinHttpGetIEProxyConfigForCurrentUser, WinHttpGetProxyForUrl,
        WinHttpOpen, WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_NAMED_PROXY,
        WINHTTP_ACCESS_TYPE_NO_PROXY, WINHTTP_AUTOPROXY_CONFIG_URL, WINHTTP_AUTOPROXY_OPTIONS,
        WINHTTP_CURRENT_USER_IE_PROXY_CONFIG, WINHTTP_PROXY_INFO,
    };

    unsafe fn pcwstr_to_string(ptr: *const u16) -> String {
        if ptr.is_null() {
            return String::new();
        }
        let mut len = 0usize;
        while *ptr.add(len) != 0 {
            len += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len))
    }

    fn pick_proxy(raw: &str, target_scheme: &str) -> Option<String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        let mut candidates: Vec<(Option<String>, String)> = Vec::new();
        for part in trimmed.split([';', ',', '|']) {
            let part = part.trim();
            if part.is_empty() || part.eq_ignore_ascii_case("DIRECT") {
                continue;
            }
            let lower = part.to_ascii_lowercase();
            if lower.starts_with("proxy ") {
                candidates.push((None, part[6..].trim().to_string()));
            } else if lower.starts_with("https ") {
                candidates.push((Some("https".into()), part[6..].trim().to_string()));
            } else if lower.starts_with("socks5 ") {
                candidates.push((Some("socks5".into()), part[7..].trim().to_string()));
            } else if lower.starts_with("socks ") {
                candidates.push((Some("socks".into()), part[6..].trim().to_string()));
            } else if let Some((proto, addr)) = part.split_once('=') {
                let proto = proto.trim().to_ascii_lowercase();
                if ["http", "https", "socks", "socks5"].contains(&proto.as_str()) {
                    candidates.push((Some(proto), addr.trim().to_string()));
                }
            } else {
                candidates.push((None, part.to_string()));
            }
        }
        let chosen = candidates
            .iter()
            .find(|(p, _)| p.as_deref() == Some(target_scheme))
            .or_else(|| {
                candidates
                    .iter()
                    .find(|(p, _)| p.as_deref() == Some("http"))
            })
            .or_else(|| candidates.first())?;
        let (proto, addr) = (&chosen.0, &chosen.1);
        if addr.starts_with("http://") || addr.starts_with("https://") || addr.starts_with("socks5")
        {
            return Some(addr.clone());
        }
        if proto.as_deref() == Some("socks5") || proto.as_deref() == Some("socks") {
            return Some(format!("socks5h://{}", addr));
        }
        Some(format!("http://{}", addr))
    }

    fn registry_proxy_enabled() -> bool {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;
        RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings")
            .and_then(|key| key.get_value::<u32, _>("ProxyEnable"))
            .map(|v| v == 1)
            .unwrap_or(false)
    }

    pub fn resolve(target_url: &str) -> Option<String> {
        let target_scheme = target_url
            .split(':')
            .next()
            .unwrap_or("https")
            .to_ascii_lowercase();
        let proxy_enabled = registry_proxy_enabled();
        unsafe {
            let mut ie: WINHTTP_CURRENT_USER_IE_PROXY_CONFIG = std::mem::zeroed();
            if WinHttpGetIEProxyConfigForCurrentUser(&mut ie) == 0 {
                return None;
            }
            let static_proxy = if proxy_enabled && !ie.lpszProxy.is_null() {
                let s = pcwstr_to_string(ie.lpszProxy);
                (!s.trim().is_empty()).then_some(s)
            } else {
                None
            };
            let auto_config = !ie.lpszAutoConfigUrl.is_null();
            let mut resolved = None;
            if let Some(p) = static_proxy {
                resolved = pick_proxy(&p, &target_scheme);
            } else if auto_config {
                let agent: Vec<u16> = "Ocri\0".encode_utf16().collect();
                let session = WinHttpOpen(
                    agent.as_ptr(),
                    WINHTTP_ACCESS_TYPE_NO_PROXY,
                    null(),
                    null(),
                    0,
                );
                if !session.is_null() {
                    WinHttpSetTimeouts(session, 1500, 2000, 2000, 2000);
                    let mut opts: WINHTTP_AUTOPROXY_OPTIONS = std::mem::zeroed();
                    opts.dwFlags = WINHTTP_AUTOPROXY_CONFIG_URL;
                    opts.lpszAutoConfigUrl = ie.lpszAutoConfigUrl;
                    opts.fAutoLogonIfChallenged = 1 as BOOL;
                    let mut info: WINHTTP_PROXY_INFO = std::mem::zeroed();
                    let wide_url: Vec<u16> = target_url
                        .encode_utf16()
                        .chain(std::iter::once(0))
                        .collect();
                    if WinHttpGetProxyForUrl(session, wide_url.as_ptr(), &mut opts, &mut info) != 0
                        && info.dwAccessType == WINHTTP_ACCESS_TYPE_NAMED_PROXY
                        && !info.lpszProxy.is_null()
                    {
                        resolved = pick_proxy(&pcwstr_to_string(info.lpszProxy), &target_scheme);
                    }
                    if !info.lpszProxy.is_null() {
                        GlobalFree(info.lpszProxy as _);
                    }
                    if !info.lpszProxyBypass.is_null() {
                        GlobalFree(info.lpszProxyBypass as _);
                    }
                    WinHttpCloseHandle(session);
                }
            }
            if !ie.lpszAutoConfigUrl.is_null() {
                GlobalFree(ie.lpszAutoConfigUrl as _);
            }
            if !ie.lpszProxy.is_null() {
                GlobalFree(ie.lpszProxy as _);
            }
            if !ie.lpszProxyBypass.is_null() {
                GlobalFree(ie.lpszProxyBypass as _);
            }
            resolved
        }
    }
}

#[derive(Clone)]
pub struct HttpClient {
    ocri_proxy: Option<ProxyOptions>,
    direct: reqwest::Client,
    default_system: Option<reqwest::Client>,
    system_proxy: std::sync::Arc<std::sync::OnceLock<Option<String>>>,
    cache: std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, reqwest::Client>>>,
}

#[derive(Clone, Debug)]
pub struct ProxyOptions {
    pub url: String,
    pub username: Option<String>,
    pub password: Option<String>,
}

fn build_with_proxy(
    proxy_url: Option<&str>,
    auth: Option<(&str, Option<&str>)>,
) -> Result<reqwest::Client, String> {
    #[allow(unused_mut)]
    let mut b = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .connect_timeout(Duration::from_secs(8))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/133.0.0.0 Safari/537.36");
    #[cfg(target_os = "windows")]
    {
        b = b.no_proxy();
    }
    if let Some(url) = proxy_url {
        let mut p = reqwest::Proxy::all(url).map_err(|e| e.to_string())?;
        if let Some((user, pass)) = auth {
            if !user.is_empty() {
                p = p.basic_auth(user, pass.unwrap_or(""));
            }
        }
        b = b.proxy(p);
    }
    b.build().map_err(|e| e.to_string())
}

impl HttpClient {
    pub fn new() -> Result<Self, String> {
        Self::with_options(None)
    }

    /// Mirrors original Ocri proxy settings: when `proxy_enable` is true, use the configured
    /// HTTP proxy for all requests (with optional basic auth); otherwise resolve Windows system
    /// proxy / PAC per target URL, falling back to direct connection.
    pub fn with_options(ocri_proxy: Option<ProxyOptions>) -> Result<Self, String> {
        let direct = build_with_proxy(None, None)?;
        let default_system = {
            #[cfg(not(target_os = "windows"))]
            {
                Some(
                    reqwest::Client::builder()
                        .timeout(Duration::from_secs(15))
                        .connect_timeout(Duration::from_secs(5))
                        .build()
                        .map_err(|e| e.to_string())?,
                )
            }
            #[cfg(target_os = "windows")]
            {
                None
            }
        };
        Ok(Self {
            ocri_proxy,
            direct,
            default_system,
            system_proxy: std::sync::Arc::new(std::sync::OnceLock::new()),
            cache: std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
        })
    }

    fn ocri_client(&self, p: &ProxyOptions) -> reqwest::Client {
        let key = format!("ocri:{}", p.url);
        if let Ok(cache) = self.cache.lock() {
            if let Some(c) = cache.get(&key) {
                return c.clone();
            }
        }
        if let Ok(c) = build_with_proxy(
            Some(&p.url),
            Some((p.username.as_deref().unwrap_or(""), p.password.as_deref())),
        ) {
            if let Ok(mut cache) = self.cache.lock() {
                cache.insert(key, c.clone());
            }
            return c;
        }
        self.direct.clone()
    }

    fn client_for(&self, url: &str) -> reqwest::Client {
        let local = url.contains("://127.0.0.1")
            || url.contains("://localhost")
            || url.contains("://[::1]");
        if !local {
            if let Some(p) = &self.ocri_proxy {
                return self.ocri_client(p);
            }
        }
        self.direct.clone()
    }

    pub fn raw(&self) -> &reqwest::Client {
        &self.direct
    }

    pub async fn send(
        &self,
        method: reqwest::Method,
        url: &str,
        headers: &[(&str, String)],
        query: &[(&str, String)],
        body: Option<reqwest::Body>,
        timeout: Option<Duration>,
    ) -> Result<HttpResponse, NetError> {
        let client = self.client_for(url);
        let mut req = client.request(method, url);
        if !query.is_empty() {
            req = req.query(query);
        }
        for (k, v) in headers {
            req = req.header(*k, v);
        }
        if let Some(body) = body {
            req = req.body(body);
        }
        if let Some(t) = timeout {
            req = req.timeout(t);
        }
        let resp = req.send().await.map_err(|e| {
            if e.is_timeout() {
                NetError::Transport("请求超时，请检查网络或代理设置".into())
            } else {
                NetError::Transport(format!("网络请求失败，请检查网络或代理设置（{}）", e))
            }
        })?;
        let status = resp.status();
        let text = resp
            .text()
            .await
            .map_err(|e| NetError::Transport(e.to_string()))?;
        Ok(HttpResponse { status, text })
    }

    /// 下载二进制资源（如可选 OCR 引擎包）并持续回报已接收字节数与总大小。
    pub async fn get_bytes_with_progress<F>(
        &self,
        url: &str,
        timeout: Option<Duration>,
        mut on_progress: F,
    ) -> Result<Vec<u8>, NetError>
    where
        F: FnMut(u64, Option<u64>),
    {
        let client = self.client_for(url);
        let mut req = client.get(url);
        if let Some(t) = timeout {
            req = req.timeout(t);
        }
        let mut resp = req.send().await.map_err(|e| {
            if e.is_timeout() {
                NetError::Transport("下载超时，请检查网络或代理设置".into())
            } else {
                NetError::Transport(format!("下载失败，请检查网络或代理设置（{}）", e))
            }
        })?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(NetError::Http {
                status: status.as_u16(),
                body: body.chars().take(400).collect(),
            });
        }
        let total = resp.content_length();
        let estimated = (total.unwrap_or(0) as usize).min(64 * 1024 * 1024);
        let mut bytes = Vec::with_capacity(estimated);
        on_progress(0, total);
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| NetError::Transport(format!("下载中断：{}", e)))?
        {
            bytes.extend_from_slice(&chunk);
            if bytes.len() > 256 * 1024 * 1024 {
                return Err(NetError::Transport("下载文件超过安全大小限制".into()));
            }
            on_progress(bytes.len() as u64, total);
        }
        Ok(bytes)
    }

    pub async fn get_json(
        &self,
        url: &str,
        headers: &[(&str, String)],
        query: &[(&str, String)],
    ) -> Result<Value, NetError> {
        let r = self
            .send(reqwest::Method::GET, url, headers, query, None, None)
            .await?;
        r.json()
    }

    pub async fn get_json_with_timeout(
        &self,
        url: &str,
        headers: &[(&str, String)],
        query: &[(&str, String)],
        timeout: Duration,
    ) -> Result<Value, NetError> {
        let r = self
            .send(
                reqwest::Method::GET,
                url,
                headers,
                query,
                None,
                Some(timeout),
            )
            .await?;
        r.json()
    }

    /// 读取文本资源（如 GitHub Releases Atom 订阅），不依赖 JSON 解析。
    pub async fn get_text_with_timeout(
        &self,
        url: &str,
        headers: &[(&str, String)],
        timeout: Duration,
    ) -> Result<String, NetError> {
        let r = self
            .send(reqwest::Method::GET, url, headers, &[], None, Some(timeout))
            .await?;
        if !r.status.is_success() {
            return Err(NetError::Http {
                status: r.status.as_u16(),
                body: r.text.chars().take(400).collect(),
            });
        }
        Ok(r.text)
    }

    pub async fn post_json(
        &self,
        url: &str,
        headers: &[(&str, String)],
        body: &Value,
    ) -> Result<Value, NetError> {
        let mut all = vec![("content-type", "application/json".to_string())];
        all.extend(headers.iter().map(|(k, v)| (*k, v.clone())));
        let r = self
            .send(
                reqwest::Method::POST,
                url,
                &all,
                &[],
                Some(reqwest::Body::from(body.to_string())),
                None,
            )
            .await?;
        r.json()
    }
}

#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: StatusCode,
    pub text: String,
}

impl HttpResponse {
    pub fn json(&self) -> Result<Value, NetError> {
        if !self.status.is_success() {
            return Err(NetError::Http {
                status: self.status.as_u16(),
                body: self.text.clone(),
            });
        }
        if self.text.trim().is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_str(&self.text).map_err(|_| NetError::Http {
            status: self.status.as_u16(),
            body: self.text.clone(),
        })
    }
}

#[derive(Debug, Clone)]
pub enum NetError {
    Http { status: u16, body: String },
    Transport(String),
}

impl NetError {
    pub fn friendly(&self, service: &str) -> String {
        match self {
            NetError::Http { status, body } => {
                let raw = format!("Http Request Error\nHttp Status: {}\n{}", status, body);
                ocri_core::format_translate_error(&raw)
            }
            NetError::Transport(msg) => {
                format!("{}（{}）", ocri_core::format_translate_error(msg), service)
            }
        }
    }
}

impl std::fmt::Display for NetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NetError::Http { status, body } => write!(f, "HTTP {}: {}", status, body),
            NetError::Transport(s) => write!(f, "{}", s),
        }
    }
}
impl std::error::Error for NetError {}
