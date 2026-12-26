//! 无 UI 的 HTTP 客户端构造：代理只读本应用自有配置，不读取旧 Ocri 配置或系统代理。

use ocri_core::Config;
pub use ocri_net::HttpClient;
use ocri_net::ProxyOptions;

/// 按配置构建 HttpClient；代理启用时全部远程请求走代理，关闭时强制直连。
pub fn try_client_from_config(config: &Config) -> Result<HttpClient, String> {
    HttpClient::with_options(
        config
            .proxy_config()
            .map(|(url, username, password)| ProxyOptions {
                url,
                username,
                password,
            }),
    )
}

/// UI 既有的 infallible 入口：构建失败时保留明确日志并回退直连。
pub fn client_from_config(config: &Config) -> HttpClient {
    match try_client_from_config(config) {
        Ok(c) => c,
        Err(e) => {
            log::error!("构建 HTTP 客户端失败，回退直连：{}", e);
            HttpClient::new().unwrap_or_else(|_| panic!("http client: {}", e))
        }
    }
}
