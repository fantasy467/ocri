//! GitHub Release 更新检查：只查询最新正式版并比较版本号，下载安装交给 Release 页面。

use ocri_engine::HttpClient;
use std::time::Duration;

pub(crate) const REPO_URL: &str = "https://github.com/fantasy467/ocri";
pub(crate) const RELEASES_URL: &str = "https://github.com/fantasy467/ocri/releases";
pub(crate) const ISSUES_URL: &str = "https://github.com/fantasy467/ocri/issues";
pub(crate) const LICENSE_URL: &str = "https://github.com/fantasy467/ocri/blob/main/LICENSE";
pub(crate) const ATTRIBUTION_URL: &str =
    "https://github.com/fantasy467/ocri/blob/main/ATTRIBUTION.md";
const LATEST_RELEASE_API: &str = "https://api.github.com/repos/fantasy467/ocri/releases/latest";

#[derive(Clone, Debug)]
pub(crate) struct UpdateInfo {
    pub(crate) version: String,
    pub(crate) html_url: String,
    pub(crate) published_at: String,
    pub(crate) notes: String,
}

#[derive(Clone, Debug)]
pub(crate) enum UpdateCheckState {
    Idle,
    Checking,
    UpToDate { version: String },
    Available(UpdateInfo),
    Failed(String),
}

fn parse_version(raw: &str) -> Option<Vec<u64>> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next().unwrap_or(trimmed);
    let parts: Option<Vec<u64>> = core
        .split('.')
        .map(|part| part.parse::<u64>().ok())
        .collect();
    let parts = parts?;
    if parts.is_empty() {
        None
    } else {
        Some(parts)
    }
}

/// 判断 latest 是否比 current 更新；无法解析时视为不更新，避免误报。
pub(crate) fn version_is_newer(latest: &str, current: &str) -> bool {
    let (Some(a), Some(b)) = (parse_version(latest), parse_version(current)) else {
        return false;
    };
    let len = a.len().max(b.len());
    for i in 0..len {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        if x != y {
            return x > y;
        }
    }
    false
}

fn summarize_error(raw: &str) -> String {
    if raw.contains("HTTP 403") || raw.contains("HTTP 429") {
        "GitHub API 请求受限，请稍后重试，或直接打开 Release 页面查看".to_string()
    } else if raw.contains("HTTP 404") {
        "还没有发布正式的 Release 版本".to_string()
    } else {
        let cleaned = raw.replace(['\r', '\n'], " ");
        let mut out: String = cleaned.chars().take(160).collect();
        if cleaned.chars().count() > 160 {
            out.push('…');
        }
        out
    }
}

pub(crate) async fn fetch_latest_release(
    client: &HttpClient,
    current_version: &str,
) -> Result<UpdateInfo, String> {
    let headers = [
        ("Accept", "application/vnd.github+json".to_string()),
        ("User-Agent", format!("Ocri/{}", current_version)),
    ];
    let value = client
        .get_json_with_timeout(LATEST_RELEASE_API, &headers, &[], Duration::from_secs(12))
        .await
        .map_err(|e| summarize_error(&e.to_string()))?;
    let tag = value
        .get("tag_name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("");
    if tag.is_empty() {
        return Err("Release 信息缺少版本号".to_string());
    }
    let version = tag.trim_start_matches(['v', 'V']).to_string();
    let html_url = value
        .get("html_url")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("https://github.com/fantasy467/ocri/releases/tag/{tag}"));
    let published_at = value
        .get("published_at")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .chars()
        .take(10)
        .collect::<String>();
    let raw_notes = value
        .get("body")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    let mut notes: String = raw_notes.chars().take(2000).collect();
    if raw_notes.chars().count() > 2000 {
        notes.push('…');
    }
    if notes.is_empty() {
        notes = "这个版本没有附带更新说明，可前往 Release 页面查看详情。".to_string();
    }
    Ok(UpdateInfo {
        version,
        html_url,
        published_at,
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_comparison() {
        assert!(version_is_newer("0.1.27", "0.1.26"));
        assert!(version_is_newer("v0.1.27", "0.1.26"));
        assert!(version_is_newer("0.2.0", "0.1.99"));
        assert!(version_is_newer("1.0", "0.9.9"));
        assert!(!version_is_newer("0.1.26", "0.1.26"));
        assert!(!version_is_newer("0.1.25", "0.1.26"));
        assert!(!version_is_newer("garbage", "0.1.26"));
        assert!(!version_is_newer("0.1.27", "garbage"));
    }
}
