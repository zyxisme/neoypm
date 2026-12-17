//! LocalStorage helpers and time/LRC utilities.

use serde_json::Value;

pub fn storage_get(key: &str) -> Option<String> {
    web_sys::window()?
        .local_storage()
        .ok()??
        .get_item(key)
        .ok()?
}

pub fn storage_set(key: &str, value: &str) {
    if let Some(window) = web_sys::window() {
        if let Ok(Some(storage)) = window.local_storage() {
            let _ = storage.set_item(key, value);
        }
    }
}

pub fn storage_set_json(key: &str, value: &Value) {
    storage_set(key, &value.to_string());
}

pub fn storage_remove(key: &str) {
    if let Some(window) = web_sys::window() {
        if let Ok(Some(storage)) = window.local_storage() {
            let _ = storage.remove_item(key);
        }
    }
}

/// Parse an LRC document into (timestamp_seconds, text) lines.
pub fn parse_lrc(input: &str) -> Vec<(f64, String)> {
    let mut lines: Vec<(f64, String)> = Vec::new();
    for raw in input.lines() {
        let mut rest = raw.trim();
        let mut times: Vec<f64> = Vec::new();
        while let Some(start) = rest.find('[') {
            let Some(end_rel) = rest[start..].find(']') else {
                break;
            };
            let end = start + end_rel;
            let tag = &rest[start + 1..end];
            if let Some((mm, ss)) = tag.split_once(':') {
                let minutes: f64 = mm.parse().unwrap_or(0.0);
                let seconds: f64 = ss.parse().unwrap_or(0.0);
                times.push(minutes * 60.0 + seconds);
                rest = &rest[end + 1..];
            } else {
                break;
            }
        }
        if times.is_empty() {
            continue;
        }
        let text = rest.trim().to_string();
        for t in times {
            lines.push((t, text.clone()));
        }
    }
    lines.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    lines
}

pub fn quality_br(quality: &str) -> &'static str {
    match quality {
        "standard" => "128000",
        "higher" => "192000",
        "exhigh" => "320000",
        "lossless" => "999000",
        _ => "320000",
    }
}
