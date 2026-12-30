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
/// GitHub 公开的 Releases Atom 订阅，不需要 Token，也不受 API 每小时 60 次限流影响。
const LATEST_RELEASE_ATOM: &str = "https://github.com/fantasy467/ocri/releases.atom";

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
    match fetch_from_atom(client, current_version).await {
        Ok(info) => Ok(info),
        Err(atom_err) => {
            log::warn!(
                "通过 Releases Atom 检查更新失败，回退 GitHub API：{}",
                atom_err
            );
            match fetch_from_api(client, current_version).await {
                Ok(info) => Ok(info),
                Err(api_raw) => Err(summarize_error(&api_raw)),
            }
        }
    }
}

async fn fetch_from_atom(client: &HttpClient, current_version: &str) -> Result<UpdateInfo, String> {
    let headers = [
        (
            "Accept",
            "application/atom+xml, application/xml;q=0.9, */*;q=0.8".to_string(),
        ),
        ("User-Agent", format!("Ocri/{}", current_version)),
    ];
    let xml = client
        .get_text_with_timeout(LATEST_RELEASE_ATOM, &headers, Duration::from_secs(12))
        .await
        .map_err(|e| summarize_error(&e.to_string()))?;
    parse_latest_atom(&xml)
}

async fn fetch_from_api(client: &HttpClient, current_version: &str) -> Result<UpdateInfo, String> {
    let headers = [
        ("Accept", "application/vnd.github+json".to_string()),
        ("User-Agent", format!("Ocri/{}", current_version)),
    ];
    let value = client
        .get_json_with_timeout(LATEST_RELEASE_API, &headers, &[], Duration::from_secs(12))
        .await
        .map_err(|e| e.to_string())?;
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
    Ok(build_update_info(
        version,
        html_url,
        published_at,
        raw_notes,
    ))
}

fn build_update_info(
    version: String,
    html_url: String,
    published_at: String,
    raw_notes: &str,
) -> UpdateInfo {
    let mut notes: String = raw_notes.chars().take(2000).collect();
    if raw_notes.chars().count() > 2000 {
        notes.push('…');
    }
    if notes.trim().is_empty() {
        notes = "这个版本没有附带更新说明，可前往 Release 页面查看详情。".to_string();
    }
    UpdateInfo {
        version,
        html_url,
        published_at,
        notes,
    }
}

/// 解析 GitHub Releases Atom 订阅的第一条（最新）Release。
pub(crate) fn parse_latest_atom(xml: &str) -> Result<UpdateInfo, String> {
    let entry_start = xml
        .find("<entry>")
        .ok_or_else(|| "Release 订阅中没有找到版本条目".to_string())?;
    let entry_rest = &xml[entry_start + "<entry>".len()..];
    let entry_end = entry_rest
        .find("</entry>")
        .ok_or_else(|| "Release 订阅条目格式不完整".to_string())?;
    let entry = &entry_rest[..entry_end];

    let html_url = atom_link_href(entry).ok_or_else(|| "Release 订阅条目缺少链接".to_string())?;
    let tag = html_url
        .split("/tag/")
        .nth(1)
        .unwrap_or("")
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .trim();
    if tag.is_empty() {
        return Err("Release 订阅条目缺少版本号".to_string());
    }
    let decoded_tag = decode_entities(tag);
    let version = decoded_tag.trim_start_matches(['v', 'V']).to_string();

    let published_at = atom_tag_text(entry, "updated")
        .map(|s| decode_entities(s).chars().take(10).collect::<String>())
        .unwrap_or_default();

    let content_raw = atom_tag_text(entry, "content").unwrap_or("");
    let content = if let Some(cdata) = content_raw
        .strip_prefix("<![CDATA[")
        .and_then(|s| s.strip_suffix("]]>"))
    {
        cdata.to_string()
    } else {
        decode_entities(content_raw)
    };
    let notes = html_to_plain_text(&content);
    Ok(build_update_info(version, html_url, published_at, &notes))
}

fn atom_tag_text<'a>(entry: &'a str, name: &str) -> Option<&'a str> {
    let open_plain = format!("<{}>", name);
    let close = format!("</{}>", name);
    if let Some(i) = entry.find(&open_plain) {
        let start = i + open_plain.len();
        let end = entry[start..].find(&close)? + start;
        return Some(entry[start..end].trim());
    }
    // 带属性的标签，例如 <content type="html">。
    let open_prefix = format!("<{} ", name);
    let i = entry.find(&open_prefix)?;
    let open_end = entry[i..].find('>')? + i;
    let start = open_end + 1;
    let end = entry[start..].find(&close)? + start;
    Some(entry[start..end].trim())
}

fn atom_link_href(entry: &str) -> Option<String> {
    let mut rest = entry;
    while let Some(i) = rest.find("<link ") {
        let tail = &rest[i + "<link ".len()..];
        let end = tail.find('>')?;
        let tag = &tail[..end];
        if let Some(href_i) = tag.find("href=\"") {
            let value = &tag[href_i + 6..];
            if let Some(value_end) = value.find('"') {
                let href = decode_entities(&value[..value_end]);
                if !href.trim().is_empty() {
                    return Some(href.trim().to_string());
                }
            }
        }
        rest = &tail[end + 1..];
    }
    None
}

fn decode_entities(raw: &str) -> String {
    // 先处理常见命名实体和数字实体，最后再还原 &amp;，避免 &amp;lt; 被二次解码。
    let mut out = raw
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ");
    out = decode_numeric_entities(&out);
    out.replace("&amp;", "&")
}

fn decode_numeric_entities(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(i) = rest.find("&#") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 2..];
        let Some(end) = after.find(';') else {
            out.push_str(&rest[i..]);
            return out;
        };
        let entity = &after[..end];
        let code = if let Some(hex) = entity
            .strip_prefix('x')
            .or_else(|| entity.strip_prefix('X'))
        {
            u32::from_str_radix(hex, 16).ok()
        } else {
            entity.parse::<u32>().ok()
        };
        match code.and_then(char::from_u32) {
            Some(ch) => out.push(ch),
            None => {
                out.push_str("&#");
                out.push_str(entity);
                out.push(';');
            }
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

fn html_to_plain_text(html: &str) -> String {
    let mut text = String::with_capacity(html.len());
    let mut rest = html;
    while !rest.is_empty() {
        if let Some(i) = rest.find('<') {
            text.push_str(&rest[..i]);
            let tail = &rest[i..];
            let Some(end) = tail.find('>') else {
                break;
            };
            let tag = tail[1..end].trim().to_ascii_lowercase();
            let breaks_line = tag.starts_with("br")
                || tag.starts_with("/p")
                || tag.starts_with("p ")
                || tag.starts_with("/li")
                || tag.starts_with("/h")
                || tag.starts_with("h1")
                || tag.starts_with("h2")
                || tag.starts_with("h3")
                || tag.starts_with("/tr")
                || tag.starts_with("/div");
            if breaks_line {
                text.push('\n');
            } else if tag.starts_with("/td") || tag.starts_with("/th") {
                text.push(' ');
            }
            rest = &tail[end + 1..];
        } else {
            text.push_str(rest);
            break;
        }
    }
    let mut lines: Vec<String> = Vec::new();
    for line in text.lines() {
        let cleaned = line.trim();
        if cleaned.is_empty() {
            if !lines.is_empty() && lines.last().map(|l| !l.is_empty()).unwrap_or(false) {
                lines.push(String::new());
            }
        } else {
            lines.push(cleaned.to_string());
        }
    }
    while lines.last().map(|l| l.is_empty()).unwrap_or(false) {
        lines.pop();
    }
    lines.join("\n").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atom_feed_parses_latest_release() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <entry>
    <updated>2026-12-30T12:20:10Z</updated>
    <link rel="alternate" type="text/html" href="https://github.com/fantasy467/ocri/releases/tag/v0.1.30"/>
    <title>Ocri v0.1.30</title>
    <content type="html">&lt;h2&gt;本次更新（v0.1.30）&lt;/h2&gt;
&lt;ul&gt;
&lt;li&gt;所有全局快捷键新增「清除」按钮&lt;/li&gt;
&lt;li&gt;支持 &amp; 和 &lt;code&gt;ocri.exe&lt;/code&gt; 状态&lt;/li&gt;
&lt;/ul&gt;
&lt;p&gt;下载：https://aka.doubaocdn.com/s/test&lt;/p&gt;</content>
  </entry>
  <entry>
    <updated>2026-12-29T16:27:48Z</updated>
    <link rel="alternate" type="text/html" href="https://github.com/fantasy467/ocri/releases/tag/v0.1.29"/>
  </entry>
</feed>"#;
        let info = parse_latest_atom(xml).unwrap();
        assert_eq!(info.version, "0.1.30");
        assert_eq!(
            info.html_url,
            "https://github.com/fantasy467/ocri/releases/tag/v0.1.30"
        );
        assert_eq!(info.published_at, "2026-12-30");
        assert!(info.notes.contains("本次更新（v0.1.30）"));
        assert!(info.notes.contains("所有全局快捷键新增「清除」按钮"));
        assert!(info.notes.contains("支持 & 和 ocri.exe 状态"));
        assert!(info
            .notes
            .contains("下载：https://aka.doubaocdn.com/s/test"));
        assert!(!info.notes.contains("<h2>"));
    }

    #[test]
    fn atom_feed_rejects_missing_entries() {
        assert!(parse_latest_atom("<feed></feed>").is_err());
    }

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
