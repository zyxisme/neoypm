//! Browser fetch wrapper + typed NetEase API calls.
//! All requests are same-origin against `/api/*` served by the embedded server.

use serde::de::DeserializeOwned;
use serde_json::Value;
use shared::{Album, ArtistRef, LyricPayload, Playlist, Track, UserProfile};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{Headers, Request, RequestInit, Response};

pub fn encode_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char)
            }
            b' ' => out.push_str("%20"),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

fn build_query(params: &[(&str, String)]) -> String {
    params
        .iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| format!("{}={}", encode_component(k), encode_component(v)))
        .collect::<Vec<_>>()
        .join("&")
}

async fn read_response(response_value: JsValue) -> Result<Value, String> {
    let response: Response = response_value
        .dyn_into()
        .map_err(|_| "响应转换失败".to_string())?;
    let text_promise = response.text().map_err(|e| format!("{e:?}"))?;
    let text_value = JsFuture::from(text_promise)
        .await
        .map_err(|e| format!("网络错误: {e:?}"))?;
    let text = text_value.as_string().unwrap_or_default();
    serde_json::from_str::<Value>(&text).map_err(|_| {
        if text.is_empty() {
            format!("接口返回空响应 (HTTP {})", response.status())
        } else {
            text.chars().take(200).collect::<String>()
        }
    })
}

async fn fetch_url(url: &str) -> Result<Value, String> {
    let window = web_sys::window().ok_or_else(|| "无窗口对象".to_string())?;
    let promise = window.fetch_with_str(url);
    let value = JsFuture::from(promise)
        .await
        .map_err(|e| format!("网络错误: {e:?}"))?;
    read_response(value).await
}

pub async fn api(path: &str, params: &[(&str, String)]) -> Result<Value, String> {
    let query = build_query(params);
    let url = if query.is_empty() {
        format!("/api{path}")
    } else {
        format!("/api{path}?{query}")
    };
    fetch_url(&url).await
}

pub async fn api_post(path: &str, params: &[(&str, String)]) -> Result<Value, String> {
    let window = web_sys::window().ok_or_else(|| "无窗口对象".to_string())?;
    let opts = RequestInit::new();
    opts.set_method("POST");
    let headers = Headers::new().map_err(|e| format!("{e:?}"))?;
    headers
        .set("Content-Type", "application/x-www-form-urlencoded")
        .map_err(|e| format!("{e:?}"))?;
    opts.set_headers(&headers);
    opts.set_body(&JsValue::from_str(&build_query(params)));
    let request = Request::new_with_str_and_init(&format!("/api{path}"), &opts)
        .map_err(|e| format!("{e:?}"))?;
    let promise = window.fetch_with_request(&request);
    let value = JsFuture::from(promise)
        .await
        .map_err(|e| format!("网络错误: {e:?}"))?;
    read_response(value).await
}

pub fn code_of(value: &Value) -> i64 {
    value
        .get("code")
        .and_then(|c| {
            c.as_i64()
                .or_else(|| c.as_str().and_then(|s| s.parse().ok()))
        })
        .unwrap_or(0)
}

pub fn msg_of(value: &Value) -> String {
    value
        .get("msg")
        .or_else(|| value.get("message"))
        .and_then(|m| m.as_str())
        .unwrap_or("请求失败")
        .to_string()
}

/// Check a business `code` field, returning the payload or a readable error.
pub fn ensure_ok(value: Value) -> Result<Value, String> {
    let code = code_of(&value);
    if code == 200 || code == 0 {
        Ok(value)
    } else if code == 301 {
        Err("需要登录".to_string())
    } else {
        Err(format!("{} ({})", msg_of(&value), code))
    }
}

pub fn parse<T: DeserializeOwned>(value: Value) -> Result<T, String> {
    serde_json::from_value(value).map_err(|e| format!("数据解析失败: {e}"))
}

async fn api_ok(path: &str, params: &[(&str, String)]) -> Result<Value, String> {
    ensure_ok(api(path, params).await?)
}

// ---------- account ----------

pub async fn fetch_account() -> Result<Option<UserProfile>, String> {
    let value = api_ok("/user/account", &[]).await?;
    let profile = value.get("profile").cloned().unwrap_or(Value::Null);
    if profile.is_null() {
        return Ok(None);
    }
    Ok(Some(parse(profile)?))
}

pub async fn logout() -> Result<(), String> {
    api("/logout", &[]).await?;
    clear_cookie("MUSIC_U");
    let _ = clear_cookie("__csrf");
    Ok(())
}

fn set_document_cookie(value: &str) {
    if let Some(window) = web_sys::window() {
        if let Some(document) = window.document() {
            let _ = js_sys::Reflect::set(
                &document,
                &JsValue::from_str("cookie"),
                &JsValue::from_str(value),
            );
        }
    }
}

fn set_cookie_pair(key: &str, value: &str) {
    set_document_cookie(&format!("{key}={value}; path=/"));
}

fn clear_cookie(key: &str) {
    set_document_cookie(&format!("{key}=; path=/; max-age=0"));
}

/// Persist cookies returned in the response body (`body.cookie`).
pub fn sync_cookies_from_body(value: &Value) {
    if let Some(cookie) = value.get("cookie").and_then(|c| c.as_str()) {
        for pair in cookie.split(';') {
            let pair = pair.trim();
            if let Some(eq) = pair.find('=') {
                let k = pair[..eq].trim();
                let v = pair[eq + 1..].trim();
                if k == "MUSIC_U" || k == "__csrf" {
                    set_cookie_pair(k, v);
                }
            }
        }
    }
}

pub async fn login_cellphone(
    phone: &str,
    password: &str,
    countrycode: &str,
) -> Result<Value, String> {
    let v = api_post(
        "/login/cellphone",
        &[
            ("phone", phone.to_string()),
            ("password", password.to_string()),
            ("countrycode", countrycode.to_string()),
        ],
    )
    .await?;
    let code = code_of(&v);
    if code == 200 {
        sync_cookies_from_body(&v);
        Ok(v)
    } else {
        Err(msg_of(&v))
    }
}

pub async fn login_email(email: &str, password: &str) -> Result<Value, String> {
    let v = api_post(
        "/login",
        &[
            ("email", email.to_string()),
            ("password", password.to_string()),
        ],
    )
    .await?;
    let code = code_of(&v);
    if code == 200 {
        sync_cookies_from_body(&v);
        Ok(v)
    } else {
        Err(msg_of(&v))
    }
}

pub async fn qr_key() -> Result<String, String> {
    let v = api_ok("/login/qr/key", &[("timestamp", now_ms().to_string())]).await?;
    v.get("data")
        .and_then(|d| d.get("unikey"))
        .and_then(|k| k.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| "获取二维码 key 失败".to_string())
}

pub async fn qr_create(key: &str) -> Result<(String, String), String> {
    let v = api_ok(
        "/login/qr/create",
        &[("key", key.to_string()), ("qrimg", "true".to_string())],
    )
    .await?;
    let data = v.get("data").cloned().unwrap_or(Value::Null);
    let url = data
        .get("qrurl")
        .and_then(|u| u.as_str())
        .unwrap_or("")
        .to_string();
    let img = data
        .get("qrimg")
        .and_then(|u| u.as_str())
        .unwrap_or("")
        .to_string();
    Ok((url, img))
}

pub async fn qr_check(key: &str) -> Result<Value, String> {
    api(
        "/login/qr/check",
        &[
            ("key", key.to_string()),
            ("timestamp", now_ms().to_string()),
        ],
    )
    .await
}

// ---------- discovery ----------

pub async fn fetch_personalized(limit: u32) -> Result<Vec<Playlist>, String> {
    let v = api_ok("/personalized", &[("limit", limit.to_string())]).await?;
    let arr = v
        .get("result")
        .or_else(|| v.get("data"))
        .and_then(|r| r.as_array())
        .cloned()
        .unwrap_or_default();
    parse(Value::Array(arr))
}

pub async fn fetch_toplist() -> Result<Vec<Playlist>, String> {
    let v = api_ok("/toplist", &[]).await?;
    let arr = v
        .get("list")
        .and_then(|r| r.as_array())
        .cloned()
        .unwrap_or_default();
    parse(Value::Array(arr))
}

pub async fn fetch_new_albums(area: &str, limit: u32) -> Result<Vec<Album>, String> {
    let v = api_ok(
        "/album/new",
        &[("area", area.to_string()), ("limit", limit.to_string())],
    )
    .await?;
    let arr = v
        .get("albums")
        .and_then(|r| r.as_array())
        .cloned()
        .unwrap_or_default();
    parse(Value::Array(arr))
}

pub async fn fetch_new_songs(area: &str) -> Result<Vec<Track>, String> {
    let v = api_ok("/top/song", &[("type", area.to_string())]).await?;
    let arr = v
        .get("data")
        .and_then(|r| r.as_array())
        .cloned()
        .unwrap_or_default();
    parse(Value::Array(arr))
}

pub async fn fetch_daily_songs() -> Result<Vec<Track>, String> {
    let v = api_ok("/recommend/songs", &[]).await?;
    let arr = v
        .get("data")
        .and_then(|d| d.get("dailySongs"))
        .and_then(|r| r.as_array())
        .cloned()
        .unwrap_or_default();
    parse(Value::Array(arr))
}

pub async fn fetch_personal_fm() -> Result<Vec<Track>, String> {
    let v = api_ok("/personal_fm", &[]).await?;
    let arr = v
        .get("data")
        .and_then(|r| r.as_array())
        .cloned()
        .unwrap_or_default();
    parse(Value::Array(arr))
}

// ---------- playlist / album / artist ----------

pub async fn fetch_playlist(id: i64) -> Result<Playlist, String> {
    let v = api_ok("/playlist/detail", &[("id", id.to_string())]).await?;
    let playlist = v
        .get("playlist")
        .cloned()
        .ok_or_else(|| "歌单不存在".to_string())?;
    parse(playlist)
}

pub async fn fetch_album(id: i64) -> Result<Album, String> {
    let v = api_ok("/album", &[("id", id.to_string())]).await?;
    let mut album: Album = parse(v.get("album").cloned().unwrap_or(Value::Null))?;
    if let Some(songs) = v.get("songs").cloned() {
        album.songs = parse(songs)?;
    }
    Ok(album)
}

pub async fn fetch_artist(id: i64) -> Result<(ArtistRef, Vec<Track>), String> {
    let v = api_ok("/artists", &[("id", id.to_string())]).await?;
    let artist: ArtistRef = parse(v.get("artist").cloned().unwrap_or(Value::Null))?;
    let songs: Vec<Track> = parse(
        v.get("hotSongs")
            .cloned()
            .unwrap_or_else(|| Value::Array(vec![])),
    )?;
    Ok((artist, songs))
}

pub async fn fetch_artist_albums(id: i64, limit: u32) -> Result<Vec<Album>, String> {
    let v = api_ok(
        "/artist/album",
        &[("id", id.to_string()), ("limit", limit.to_string())],
    )
    .await?;
    let arr = v
        .get("hotAlbums")
        .and_then(|r| r.as_array())
        .cloned()
        .unwrap_or_default();
    parse(Value::Array(arr))
}

pub async fn search(keywords: &str, kind: u32, limit: u32) -> Result<Value, String> {
    api_ok(
        "/search",
        &[
            ("keywords", keywords.to_string()),
            ("type", kind.to_string()),
            ("limit", limit.to_string()),
        ],
    )
    .await
}

// ---------- tracks ----------

pub async fn fetch_song_url(id: i64, br: &str) -> Result<String, String> {
    let v = api_ok(
        "/song/url",
        &[("id", id.to_string()), ("br", br.to_string())],
    )
    .await?;
    v.get("data")
        .and_then(|d| d.get(0))
        .and_then(|song| song.get("url"))
        .and_then(|u| u.as_str())
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "该歌曲暂无可用音源（可能需要登录或受版权限制）".to_string())
}

pub async fn fetch_songs_detail(ids: &[i64]) -> Result<Vec<Track>, String> {
    let joined = ids
        .iter()
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let v = api_ok("/song/detail", &[("ids", joined)]).await?;
    let arr = v
        .get("songs")
        .and_then(|s| s.as_array())
        .cloned()
        .unwrap_or_default();
    let mut tracks: Vec<Track> = parse(Value::Array(arr))?;
    // Prefer richer fields already present in the detail response.
    for track in &mut tracks {
        if track.name.is_empty() {
            track.name = "未知歌曲".to_string();
        }
    }
    Ok(tracks)
}

pub async fn fetch_lyric(id: i64) -> Result<String, String> {
    let v = api_ok("/lyric", &[("id", id.to_string())]).await?;
    let payload: LyricPayload = parse(v)?;
    Ok(payload.lrc.map(|l| l.lyric).unwrap_or_default())
}

pub async fn like_song(id: i64, like: bool) -> Result<(), String> {
    api_ok(
        "/like",
        &[
            ("id", id.to_string()),
            ("like", like.to_string()),
            ("timestamp", now_ms().to_string()),
        ],
    )
    .await?;
    Ok(())
}

pub async fn fetch_likelist(uid: i64) -> Result<Vec<i64>, String> {
    let v = api_ok(
        "/likelist",
        &[
            ("uid", uid.to_string()),
            ("timestamp", now_ms().to_string()),
        ],
    )
    .await?;
    Ok(v.get("ids")
        .and_then(|i| i.as_array())
        .map(|arr| arr.iter().filter_map(|x| x.as_i64()).collect())
        .unwrap_or_default())
}

// ---------- library ----------

pub async fn fetch_user_playlists(uid: i64) -> Result<Vec<Playlist>, String> {
    let v = api_ok(
        "/user/playlist",
        &[
            ("uid", uid.to_string()),
            ("limit", "100".to_string()),
            ("offset", "0".to_string()),
        ],
    )
    .await?;
    let arr = v
        .get("playlist")
        .and_then(|p| p.as_array())
        .cloned()
        .unwrap_or_default();
    parse(Value::Array(arr))
}

pub async fn fetch_album_sublist() -> Result<Vec<Album>, String> {
    let v = api_ok("/album/sublist", &[("limit", "50".to_string())]).await?;
    let arr = v
        .get("data")
        .and_then(|d| d.as_array())
        .cloned()
        .unwrap_or_default();
    parse(Value::Array(arr))
}

pub async fn fetch_artist_sublist() -> Result<Vec<ArtistRef>, String> {
    let v = api_ok("/artist/sublist", &[("limit", "50".to_string())]).await?;
    let arr = v
        .get("data")
        .and_then(|d| d.as_array())
        .cloned()
        .unwrap_or_default();
    parse(Value::Array(arr))
}

pub async fn fetch_cloud() -> Result<Vec<Track>, String> {
    let v = api_ok("/user/cloud", &[("limit", "200".to_string())]).await?;
    let arr = v
        .get("data")
        .and_then(|d| d.as_array())
        .cloned()
        .unwrap_or_default();
    parse(Value::Array(arr))
}

pub fn now_ms() -> u64 {
    js_sys::Date::now() as u64
}
