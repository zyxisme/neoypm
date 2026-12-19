//! LocalStorage helpers and time/LRC utilities.

use serde_json::Value;
use wasm_bindgen::JsValue;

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

/// A parsed LRC line with its raw timestamp key for translation matching.
#[derive(Clone, Debug, PartialEq)]
pub struct LyricLine {
    pub time: f64,
    pub raw_time: String,
    pub content: String,
}

/// Parse an LRC document into structured lines (same semantics as upstream).
pub fn parse_lrc_lines(input: &str) -> Vec<LyricLine> {
    let mut lines: Vec<LyricLine> = Vec::new();
    for raw in input.trim().lines() {
        let mut rest = raw.trim();
        let mut times: Vec<(f64, String)> = Vec::new();
        while rest.starts_with('[') {
            let Some(end) = rest.find(']') else {
                break;
            };
            let tag = &rest[1..end];
            if let Some((mm, ss)) = tag.split_once(':') {
                let minutes: f64 = mm.parse().unwrap_or(-1.0);
                if minutes < 0.0 {
                    break;
                }
                let (sec_str, frac_str) = match ss.split_once('.') {
                    Some((s, f)) => (s, Some(f)),
                    None => match ss.split_once(':') {
                        Some((s, f)) => (s, Some(f)),
                        None => (ss, None),
                    },
                };
                let seconds: f64 = sec_str.parse().unwrap_or(0.0);
                let centis: f64 = frac_str
                    .map(|f| {
                        let two: String = f.chars().take(2).collect();
                        if two.is_empty() {
                            "00".to_string()
                        } else if two.len() == 1 {
                            format!("{two}0")
                        } else {
                            two
                        }
                    })
                    .and_then(|s| s.parse::<f64>().ok())
                    .unwrap_or(0.0);
                let raw_time = format!(
                    "[{:02}:{:02}.{:02}]",
                    minutes as i64, seconds as i64, centis as i64
                );
                times.push((minutes * 60.0 + seconds + centis * 0.01, raw_time));
                rest = &rest[end + 1..];
            } else {
                break;
            }
        }
        if times.is_empty() {
            continue;
        }
        let text = rest.trim();
        let content = if text.is_empty() {
            rest.to_string()
        } else {
            text.to_string()
        };
        for (time, raw_time) in times {
            let pos = lines
                .binary_search_by(|l| {
                    l.time
                        .partial_cmp(&time)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .unwrap_or_else(|e| e);
            lines.insert(
                pos,
                LyricLine {
                    time,
                    raw_time,
                    content: content.clone(),
                },
            );
        }
    }
    lines
}

pub fn quality_br(quality: &str) -> &'static str {
    match quality {
        "standard" | "128000" => "128000",
        "higher" | "192000" => "192000",
        "lossy" | "exhigh" | "320000" => "320000",
        "lossless" | "flac" => "350000",
        "hires" | "999000" => "999000",
        _ => "320000",
    }
}

fn date_from_ms(ms: i64) -> Option<js_sys::Date> {
    if ms <= 0 {
        return None;
    }
    Some(js_sys::Date::new(&JsValue::from_f64(ms as f64)))
}

pub fn format_date_ms(ms: i64) -> String {
    let Some(date) = date_from_ms(ms) else {
        return String::new();
    };
    format!(
        "{}年{:02}月{:02}日",
        date.get_full_year(),
        date.get_month() + 1,
        date.get_date()
    )
}

/// Local date and time, e.g. `2026-12-19 14:03`.
pub fn format_datetime_ms(ms: i64) -> String {
    let Some(date) = date_from_ms(ms) else {
        return String::new();
    };
    format!(
        "{}-{:02}-{:02} {:02}:{:02}",
        date.get_full_year(),
        date.get_month() + 1,
        date.get_date(),
        date.get_hours(),
        date.get_minutes()
    )
}

pub fn year_from_ms(ms: i64) -> String {
    date_from_ms(ms)
        .map(|d| d.get_full_year().to_string())
        .unwrap_or_default()
}

pub fn format_duration_human(ms: i64) -> String {
    let total_minutes = ms.max(0) / 1000 / 60;
    let hours = total_minutes / 60;
    let minutes = total_minutes % 60;
    if hours > 0 {
        format!("{hours} 小时 {minutes} 分钟")
    } else {
        format!("{minutes} 分钟")
    }
}

pub async fn copy_to_clipboard(text: &str) -> Result<(), String> {
    let window = web_sys::window().ok_or_else(|| "无窗口对象".to_string())?;
    let clipboard = window.navigator().clipboard();
    let promise = clipboard.write_text(text);
    wasm_bindgen_futures::JsFuture::from(promise)
        .await
        .map_err(|_| "复制失败".to_string())?;
    Ok(())
}

pub fn set_document_title(title: &str) {
    if let Some(document) = web_sys::window().and_then(|w| w.document()) {
        document.set_title(title);
    }
}

pub fn split_soundtrack_title(title: &str) -> (String, String) {
    const KEYWORDS: [&str; 24] = [
        "Music from the Original Motion Picture Score",
        "The Original Motion Picture Soundtrack",
        "Original MGM Motion Picture Soundtrack",
        "Complete Original Motion Picture Score",
        "Original Music From The Motion Picture",
        "Music From The Disney+ Original Movie",
        "Original Music From The Netflix Film",
        "Original Score to the Motion Picture",
        "Original Motion Picture Soundtrack",
        "Soundtrack from the Motion Picture",
        "Original Television Soundtrack",
        "Original Motion Picture Score",
        "Music From the Motion Picture",
        "Music From The Motion Picture",
        "Complete Motion Picture Score",
        "Music from the Motion Picture",
        "Original Videogame Soundtrack",
        "La Bande Originale du Film",
        "Music from the Miniseries",
        "Bande Originale du Film",
        "Die Original Filmmusik",
        "Original Soundtrack",
        "Complete Score",
        "Original Score",
    ];
    for keyword in KEYWORDS {
        if title.contains(keyword) {
            let cleaned = title
                .replace(&format!("({keyword})"), "")
                .replace(&format!(": {keyword}"), "")
                .replace(&format!("[{keyword}]"), "")
                .replace(&format!("- {keyword}"), "")
                .replace(keyword, "");
            return (cleaned.trim().to_string(), keyword.to_string());
        }
    }
    (title.to_string(), String::new())
}

pub fn split_album_title(title: &str) -> (String, String) {
    const KEYWORDS: [&str; 5] = [
        "Bonus Tracks Edition",
        "Complete Edition",
        "Deluxe Edition",
        "Deluxe Version",
        "Tour Edition",
    ];
    for keyword in KEYWORDS {
        if title.contains(keyword) {
            let cleaned = title
                .replace(&format!("({keyword})"), "")
                .replace(&format!(": {keyword}"), "")
                .replace(&format!("[{keyword}]"), "")
                .replace(&format!("- {keyword}"), "")
                .replace(keyword, "");
            return (cleaned.trim().to_string(), keyword.to_string());
        }
    }
    (title.to_string(), String::new())
}
