//! Cookie helpers mirroring `util/index.js` of NeteaseCloudMusicApi.

use serde_json::{Map, Value};

pub type CookieMap = Map<String, Value>;

/// Parse a `Cookie` / `cookie` parameter string into an ordered map.
pub fn cookie_to_json(cookie: &str) -> CookieMap {
    let mut map = CookieMap::new();
    if cookie.trim().is_empty() {
        return map;
    }
    for item in cookie.split(';') {
        if let Some(sep) = item.find('=')
            && sep > 0
            && sep + 1 < item.len()
        {
            let key = item[..sep].trim();
            let value = item[sep + 1..].trim();
            if !key.is_empty() {
                map.insert(key.to_string(), Value::String(value.to_string()));
            }
        }
    }
    map
}

/// JS `encodeURIComponent` compatible escaping.
pub fn encode_uri_component(input: &str) -> String {
    const UNRESERVED: &[u8] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_.!~*'()";
    let mut out = String::with_capacity(input.len());
    for &byte in input.as_bytes() {
        if UNRESERVED.contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Format a cookie map as an HTTP `Cookie` header value.
pub fn cookie_obj_to_string(cookie: &CookieMap) -> String {
    cookie
        .iter()
        .map(|(k, v)| {
            let value = match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            format!(
                "{}={}",
                encode_uri_component(k),
                encode_uri_component(&value)
            )
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// Whether a cookie map is non-empty (matches `hasCookie`).
pub fn has_cookie(cookie: &CookieMap) -> bool {
    !cookie.is_empty()
}

/// Remove `Domain=...` from a Set-Cookie value (mirrors Node `cleanCookie`).
pub fn clean_set_cookie(input: &str) -> String {
    input
        .split(';')
        .map(str::trim)
        .filter(|part| !part.is_empty() && !part.to_ascii_lowercase().starts_with("domain="))
        .collect::<Vec<_>>()
        .join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_format_cookie() {
        let map = cookie_to_json("MUSIC_U=abc==; os=pc;  __csrf=xyz");
        assert_eq!(map.get("MUSIC_U").unwrap(), "abc==");
        assert_eq!(map.get("os").unwrap(), "pc");
        let formatted = cookie_obj_to_string(&map);
        assert!(formatted.contains("MUSIC_U=abc%3D%3D"));
    }

    #[test]
    fn clean_domain() {
        assert_eq!(
            clean_set_cookie("MUSIC_U=abc; Domain=.music.163.com; Path=/"),
            "MUSIC_U=abc; Path=/"
        );
        assert_eq!(
            clean_set_cookie("MUSIC_U=abc;Domain=.music.163.com;Path=/;HTTPOnly"),
            "MUSIC_U=abc; Path=/; HTTPOnly"
        );
    }
}
