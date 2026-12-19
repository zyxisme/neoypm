//! LocalStorage helpers and time/LRC utilities.

use serde_json::Value;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};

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

// ---------------- layout helpers ----------------

/// Lock/unlock scrolling of the main content area while a modal/context menu
/// is open (upstream `enableScrolling`).
pub fn lock_main_scroll(lock: bool) {
    let Some(document) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    let Some(main) = document.get_element_by_id("main") else {
        return;
    };
    if let Some(el) = main.dyn_into::<web_sys::HtmlElement>().ok() {
        let _ = el
            .style()
            .set_property("overflow", if lock { "hidden" } else { "" });
    }
}

// ---------------- cover-derived gradients (Vibrant-like) ----------------

/// Average vibrant/muted colours extracted from an album cover.
#[derive(Clone, Copy, Debug)]
pub struct CoverPalette {
    /// `(hue, saturation, lightness)`, hue in degrees, others 0..1.
    pub vibrant: (f64, f64, f64),
    pub muted: (f64, f64, f64),
}

fn rgb_to_hsl(r: f64, g: f64, b: f64) -> (f64, f64, f64) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if (max - min).abs() < f64::EPSILON {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if (max - r).abs() < f64::EPSILON {
        ((g - b) / d) % 6.0
    } else if (max - g).abs() < f64::EPSILON {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    ((h * 60.0 + 360.0) % 360.0, s, l)
}

fn hsl_css(h: f64, s: f64, l: f64) -> String {
    format!(
        "hsl({:.0}, {:.0}%, {:.0}%)",
        h.rem_euclid(360.0),
        (s * 100.0).clamp(0.0, 100.0),
        (l * 100.0).clamp(0.0, 100.0)
    )
}

/// Build the upstream two-stop gradient (`to top left`, darken 10% +
/// lighten/rotate) from a base HSL colour.
pub fn gradient_from_base(base: (f64, f64, f64)) -> String {
    let (h, s, l) = base;
    let c1 = hsl_css(h, s, (l * 0.9).clamp(0.0, 1.0));
    let c2 = hsl_css(
        h - 30.0,
        (s * 1.12).clamp(0.0, 1.0),
        (l * 1.28).clamp(0.0, 1.0),
    );
    format!("linear-gradient(to top left, {c1}, {c2})")
}

/// Extract dominant colours from an image URL using an offscreen canvas.
/// Returns `None` for CORS-tainted/unavailable images (caller keeps fallback).
pub async fn cover_palette(url: &str) -> Option<CoverPalette> {
    if url.is_empty() {
        return None;
    }
    let window = web_sys::window()?;
    let document = window.document()?;
    let img = web_sys::HtmlImageElement::new().ok()?;
    img.set_cross_origin(Some("anonymous"));
    let loaded = js_sys::Promise::new(&mut |resolve, _reject| {
        let img_ref = img.clone();
        let resolve_load = resolve.clone();
        let onload = Closure::once_into_js(move || {
            let _ = resolve_load.call0(&JsValue::UNDEFINED);
        });
        img_ref.set_onload(Some(onload.unchecked_ref()));
        let onerror = Closure::once_into_js(move || {
            let _ = resolve.call0(&JsValue::UNDEFINED);
        });
        img_ref.set_onerror(Some(onerror.unchecked_ref()));
    });
    img.set_src(url);
    // Avoid hanging forever on a stalled image: race with a 5s timer.
    let timeout = js_sys::Promise::new(&mut |resolve, _reject| {
        wasm_bindgen_futures::spawn_local(async move {
            gloo_timers::future::TimeoutFuture::new(5000).await;
            let _ = resolve.call0(&JsValue::UNDEFINED);
        });
    });
    let raced = js_sys::Promise::race(&js_sys::Array::of2(&loaded, &timeout));
    wasm_bindgen_futures::JsFuture::from(raced).await.ok()?;
    if img.natural_width() == 0 || img.natural_height() == 0 {
        return None;
    }

    let canvas: web_sys::HtmlCanvasElement =
        document.create_element("canvas").ok()?.dyn_into().ok()?;
    let size = 24u32;
    canvas.set_width(size);
    canvas.set_height(size);
    let ctx: web_sys::CanvasRenderingContext2d = canvas.get_context("2d").ok()??.dyn_into().ok()?;
    ctx.draw_image_with_html_image_element_and_dw_and_dh(&img, 0.0, 0.0, size as f64, size as f64)
        .ok()?;
    let data = ctx
        .get_image_data(0.0, 0.0, size as f64, size as f64)
        .ok()?
        .data();

    // Vector-average hues so nearby hues blend without wrapping artifacts.
    let mut vx = 0.0;
    let mut vy = 0.0;
    let mut v_s = 0.0;
    let mut v_l = 0.0;
    let mut v_w = 0.0;
    let mut mx = 0.0;
    let mut my = 0.0;
    let mut m_s = 0.0;
    let mut m_l = 0.0;
    let mut m_w = 0.0;
    for px in data.chunks_exact(4) {
        if px[3] < 128 {
            continue;
        }
        let (h, s, l) = rgb_to_hsl(
            px[0] as f64 / 255.0,
            px[1] as f64 / 255.0,
            px[2] as f64 / 255.0,
        );
        let angle = h.to_radians();
        let vibrancy = s * s * (1.0 - (l - 0.5).abs() * 0.8);
        if vibrancy > 0.005 {
            vx += angle.cos() * vibrancy;
            vy += angle.sin() * vibrancy;
            v_s += s * vibrancy;
            v_l += l * vibrancy;
            v_w += vibrancy;
        }
        // Muted: favour mid-light, less saturated pixels.
        let mid = if (0.12..=0.9).contains(&l) { 1.0 } else { 0.25 };
        let muted_w = mid * (1.0 - s * 0.55);
        mx += angle.cos() * muted_w;
        my += angle.sin() * muted_w;
        m_s += s * muted_w;
        m_l += l * muted_w;
        m_w += muted_w;
    }
    if v_w > 0.0 && m_w > 0.0 {
        let v_h = vy.atan2(vx).to_degrees().rem_euclid(360.0);
        let m_h = my.atan2(mx).to_degrees().rem_euclid(360.0);
        let vibrant = (
            v_h,
            (v_s / v_w).clamp(0.2, 0.95),
            (v_l / v_w).clamp(0.22, 0.62),
        );
        let muted = (
            m_h,
            ((m_s / m_w) * 0.85).clamp(0.12, 0.55),
            ((m_l / m_w) * 0.85).clamp(0.18, 0.5),
        );
        return Some(CoverPalette { vibrant, muted });
    }
    None
}
