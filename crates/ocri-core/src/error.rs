/// Turn raw service errors (HTML block pages, JSON bodies, reqwest strings) into concise Chinese messages.
pub fn format_translate_error(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "请求失败，请稍后重试或检查服务配置".into();
    }
    let lower = trimmed.to_ascii_lowercase();
    let status = extract_status(trimmed);

    if let Some(code) = status {
        return match code {
            429 => "请求过于频繁（HTTP 429），请稍后重试".into(),
            402 => "账户余额不足（HTTP 402），请检查服务商余额或更换 Key".into(),
            403 => "请求失败（HTTP 403），请检查 Key 或模型权限".into(),
            401 => "鉴权失败（HTTP 401），请检查 API Key".into(),
            400 => "请求参数有误（HTTP 400），请检查模型名称与配置".into(),
            404 => "接口或模型不存在（HTTP 404），请检查请求地址与模型名称".into(),
            408 | 504 => format!("请求超时（HTTP {}），请稍后重试", code),
            500..=599 => format!("服务商暂时不可用（HTTP {}），请稍后重试", code),
            _ => format!("请求失败（HTTP {}），请检查服务配置或稍后重试", code),
        };
    }

    if lower.contains("insufficient")
        || lower.contains("balance") && (lower.contains("low") || lower.contains("not enough"))
        || lower.contains("quota") && lower.contains("exceed")
    {
        return "账户余额不足，请检查服务商余额或更换 Key".into();
    }
    if lower.contains("tier_not_allowed") || lower.contains("not available in your subscription") {
        return "当前账号套餐不可用该模型，请检查模型权限或更换 Key".into();
    }
    if lower.contains("invalid api key")
        || lower.contains("invalid_api_key")
        || lower.contains("incorrect api key")
    {
        return "API Key 无效，请检查服务配置".into();
    }
    if lower.contains("language not supported") {
        return "不支持当前语言组合，请检查源语言与目标语言".into();
    }
    if trimmed.contains("<html") || trimmed.contains("<!doctype") || trimmed.contains("<body") {
        return "服务端返回了异常页面，请稍后重试；如需排查，请检查网络或代理设置".into();
    }
    if lower.contains("timed out") || lower.contains("timeout") {
        return "请求超时，请检查网络或代理设置后重试".into();
    }
    if lower.contains("failed to fetch")
        || lower.contains("network")
        || lower.contains("connection")
        || lower.contains("dns")
        || lower.contains("error sending request")
        || lower.contains("connect")
    {
        return "网络请求失败，请检查网络或代理设置".into();
    }
    if let Some(msg) = extract_json_message(trimmed) {
        return format!("请求失败：{}", truncate(&msg, 140));
    }
    if trimmed.contains("Google 暂时限制")
        || lower.contains("automated queries")
        || lower.contains("unusual traffic")
    {
        return "Google 暂时限制了此网络出口的自动翻译请求，请切换代理节点、稍后重试，或在谷歌翻译设置中更换可用地址".into();
    }
    format!("请求失败：{}", truncate(trimmed, 140))
}

fn truncate(s: &str, max_chars: usize) -> String {
    let mut out: String = s.chars().take(max_chars).collect();
    if s.chars().count() > max_chars {
        out.push('…');
    }
    out
}

fn extract_status(text: &str) -> Option<u16> {
    for marker in [
        "Http Status:",
        "Http Status：",
        "HTTP/1.1 ",
        "HTTP/2 ",
        "HTTP ",
    ] {
        if let Some(pos) = text.find(marker) {
            let tail = &text[pos + marker.len()..];
            let digits: String = tail
                .chars()
                .skip_while(|c| !c.is_ascii_digit())
                .take(3)
                .collect();
            if digits.len() == 3 {
                if let Ok(code) = digits.parse::<u16>() {
                    if (100..=599).contains(&code) {
                        return Some(code);
                    }
                }
            }
        }
    }
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(text) {
        return status_from_json(&v);
    }
    for tag in [
        "\"raw_status_code\":",
        "\"status_code\":",
        "\"statusCode\":",
        "\"status\":",
    ] {
        if let Some(pos) = text.find(tag) {
            let tail = &text[pos + tag.len()..];
            let digits: String = tail
                .chars()
                .skip_while(|c| !c.is_ascii_digit())
                .take(3)
                .collect();
            if let Ok(code) = digits.parse::<u16>() {
                if (100..=599).contains(&code) {
                    return Some(code);
                }
            }
        }
    }
    None
}

fn status_from_json(v: &serde_json::Value) -> Option<u16> {
    if let Some(obj) = v.as_object() {
        for key in [
            "raw_status_code",
            "status_code",
            "statusCode",
            "http_status",
            "status",
            "code",
        ] {
            if let Some(n) = obj.get(key).and_then(|x| x.as_u64()) {
                if (100..=599).contains(&n) {
                    return Some(n as u16);
                }
            }
        }
        if let Some(err) = obj.get("error") {
            return status_from_json(err);
        }
    }
    None
}

fn extract_json_message(text: &str) -> Option<String> {
    let start = text.find('{').or_else(|| text.find('['))?;
    let parsed: serde_json::Value = serde_json::from_str(&text[start..]).ok()?;
    fn pick(v: &serde_json::Value) -> Option<String> {
        match v {
            serde_json::Value::Object(map) => {
                for key in ["message", "msg", "error_description", "detail", "error"] {
                    if let Some(x) = map.get(key) {
                        if let Some(s) = x.as_str() {
                            if !s.trim().is_empty() {
                                return Some(s.trim().to_string());
                            }
                        } else if let Some(s) = pick(x) {
                            return Some(s);
                        }
                    }
                }
                None
            }
            serde_json::Value::Array(arr) => arr.first().and_then(pick),
            _ => None,
        }
    }
    pick(&parsed)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn friendly_statuses() {
        assert!(format_translate_error(
            "Http Request Error\nHttp Status: 429\n<html>Sorry...</html>"
        )
        .contains("429"));
        assert!(format_translate_error(
            "{\"code\":30001,\"message\":\"Sorry, your account balance is insufficient\"}"
        )
        .contains("余额不足"));
        assert!(format_translate_error(
            "{\"error\":{\"code\":403,\"message\":\"This model is not available\"}}"
        )
        .contains("403"));
        assert!(format_translate_error("error sending request for url").contains("网络请求失败"));
    }
}
