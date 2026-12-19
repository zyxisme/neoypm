//! Browser fetch wrapper + typed NetEase API calls.
//! All requests are same-origin against `/api/*` served by the embedded server.

use md5::{Digest, Md5};
use serde::de::DeserializeOwned;
use serde_json::Value;
use shared::{
    Album, ArtistRef, CloudTrack, LyricPayload, Mv, PlayRecordItem, Playlist, Track, UserProfile,
};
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
    if code == 200 || code == 0 || code == 800 || code == 801 || code == 802 || code == 803 {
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

async fn api_post_ok(path: &str, params: &[(&str, String)]) -> Result<Value, String> {
    ensure_ok(api_post(path, params).await?)
}

// ---------- account ----------

pub async fn fetch_account() -> Result<Option<UserProfile>, String> {
    let value = api_ok("/user/account", &[("timestamp", now_ms().to_string())]).await?;
    let profile = value.get("profile").cloned().unwrap_or(Value::Null);
    if profile.is_null() {
        return Ok(None);
    }
    Ok(Some(parse(profile)?))
}

pub async fn logout() -> Result<(), String> {
    // Mirror upstream YesPlayMusic `doLogout`: the local session must be
    // cleared even when the API call fails.
    let result = api("/logout", &[("timestamp", now_ms().to_string())]).await;
    clear_cookie("MUSIC_U");
    clear_cookie("__csrf");
    clear_cookie("NMTID");
    result.map(|_| ())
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

fn clear_cookie(key: &str) {
    set_document_cookie(&format!("{key}=; path=/; max-age=0"));
}

/// Persist cookies returned in the response body (`body.cookie`).
///
/// `body.cookie` is the upstream's Set-Cookie headers joined with `;`, so it
/// contains both actual cookies and attributes such as `Path=/`, `Max-Age`
/// and `HTTPOnly`. Mirror the original YesPlayMusic `setCookies` and persist
/// every real cookie pair, skipping request-inappropriate attributes while
/// keeping `Max-Age` / `Expires` so a Secure cookie rejected on plain HTTP
/// still survives a browser restart.
pub fn sync_cookies_from_body(value: &Value) {
    struct Cookie {
        key: String,
        value: String,
        attrs: Vec<String>,
    }

    fn is_attr(key: &str) -> bool {
        matches!(
            key.to_ascii_lowercase().as_str(),
            "path"
                | "domain"
                | "expires"
                | "max-age"
                | "httponly"
                | "secure"
                | "samesite"
                | "priority"
        )
    }

    let Some(cookie) = value.get("cookie").and_then(|c| c.as_str()) else {
        return;
    };
    let mut parsed: Vec<Cookie> = Vec::new();
    for pair in cookie.split(';') {
        let pair = pair.trim();
        let Some(eq) = pair.find('=') else {
            continue;
        };
        let key = pair[..eq].trim();
        let val = pair[eq + 1..].trim();
        if key.is_empty() || val.is_empty() {
            continue;
        }
        let lower = key.to_ascii_lowercase();
        if is_attr(key) {
            if (lower == "max-age" || lower == "expires")
                && let Some(last) = parsed.last_mut()
            {
                last.attrs.push(format!("{lower}={val}"));
            }
            continue;
        }
        parsed.push(Cookie {
            key: key.to_string(),
            value: val.to_string(),
            attrs: Vec::new(),
        });
    }
    for cookie in parsed {
        let mut s = format!("{}={}; path=/", cookie.key, cookie.value);
        for attr in cookie.attrs {
            s.push_str("; ");
            s.push_str(&attr);
        }
        set_document_cookie(&s);
    }
}

fn md5_hex(input: &str) -> String {
    let mut hasher = Md5::new();
    hasher.update(input.as_bytes());
    hex_encode(&hasher.finalize())
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

/**
 * Outcome of a successful login whose cookies have already been persisted:
 * the profile NetEase returned alongside it, when present.
 */
pub struct LoginSuccess {
    pub profile: Option<UserProfile>,
}

/// Extract the profile from a login/account response body. NetEase returns it
/// under `profile`; tolerate an empty object the same way as a missing one.
pub fn profile_from_account_body(value: &Value) -> Option<UserProfile> {
    let profile = value.get("profile")?;
    if !profile.is_object() {
        return None;
    }
    parse(profile.clone())
        .ok()
        .filter(|p: &UserProfile| p.user_id != 0)
}

pub async fn login_cellphone(
    phone: &str,
    password: &str,
    countrycode: &str,
) -> Result<LoginSuccess, String> {
    let v = api_post(
        "/login/cellphone",
        &[
            ("phone", phone.to_string()),
            ("password", "fakePassword".to_string()),
            ("md5_password", md5_hex(password)),
            ("countrycode", countrycode.to_string()),
            ("timestamp", now_ms().to_string()),
        ],
    )
    .await?;
    let code = code_of(&v);
    if code == 200 {
        let profile = profile_from_account_body(&v);
        sync_cookies_from_body(&v);
        Ok(LoginSuccess { profile })
    } else {
        Err(msg_of(&v))
    }
}

pub async fn login_email(email: &str, password: &str) -> Result<LoginSuccess, String> {
    let v = api_post(
        "/login",
        &[
            ("email", email.to_string()),
            ("password", "fakePassword".to_string()),
            ("md5_password", md5_hex(password)),
            ("timestamp", now_ms().to_string()),
        ],
    )
    .await?;
    let code = code_of(&v);
    if code == 200 {
        let profile = profile_from_account_body(&v);
        sync_cookies_from_body(&v);
        Ok(LoginSuccess { profile })
    } else {
        Err(msg_of(&v))
    }
}

/// Establish the logged-in state after a successful login. Ask
/// `/user/account` first, exactly like the original YesPlayMusic
/// `handleLoginResponse` -> `fetchUserProfile` flow, so we only report success
/// when the stored cookies actually authenticate the session. If that call
/// fails transiently, fall back to the profile returned by the login endpoint
/// instead of throwing away a valid session.
pub async fn establish_login(success: LoginSuccess) -> Result<UserProfile, String> {
    match fetch_account().await {
        Ok(Some(profile)) => Ok(profile),
        Ok(None) => match success.profile {
            Some(profile) => Ok(profile),
            None => Err("登录状态获取失败，请重试".to_string()),
        },
        Err(e) => match success.profile {
            Some(profile) => Ok(profile),
            None => Err(format!("登录状态获取失败：{e}")),
        },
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

pub async fn search_users(keywords: &str, limit: u32) -> Result<Vec<UserProfile>, String> {
    let v = api_ok(
        "/search",
        &[
            ("keywords", keywords.to_string()),
            ("limit", limit.to_string()),
            ("type", "1002".to_string()),
        ],
    )
    .await?;
    let arr = v
        .get("result")
        .and_then(|r| r.get("userprofiles"))
        .cloned()
        .unwrap_or_else(|| Value::Array(Vec::new()));
    parse(arr)
}

// ---------- discovery / home ----------

pub async fn fetch_personalized(limit: u32) -> Result<Vec<Playlist>, String> {
    let v = api_ok("/personalized", &[("limit", limit.to_string())]).await?;
    let arr = v
        .get("result")
        .or_else(|| v.get("data"))
        .cloned()
        .unwrap_or_else(|| Value::Array(Vec::new()));
    parse(arr)
}

/// Upstream `replaceRecommendResult`: special editorial playlists come back
/// with placeholder names/covers from the recommendation endpoint; fetch the
/// real detail so the cards match the playlist page.
pub async fn enrich_special_playlists(list: &mut Vec<Playlist>) {
    const SPECIAL: [i64; 4] = [3136952023, 2829883282, 2829816518, 2829896389];
    let ids: Vec<i64> = list
        .iter()
        .filter(|p| SPECIAL.contains(&p.id))
        .map(|p| p.id)
        .collect();
    for id in ids {
        if let Ok(detail) = fetch_playlist(id).await {
            if let Some(item) = list.iter_mut().find(|p| p.id == id) {
                if !detail.name.is_empty() {
                    item.name = detail.name;
                }
                if detail.cover_img_url.is_some() {
                    item.cover_img_url = detail.cover_img_url;
                }
                if detail.pic_url.is_some() {
                    item.pic_url = detail.pic_url;
                }
                if detail.cover_url.is_some() {
                    item.cover_url = detail.cover_url;
                }
            }
        }
    }
}

pub async fn fetch_daily_recommend_playlists() -> Result<Vec<Playlist>, String> {
    let v = api_ok("/recommend/resource", &[]).await?;
    let arr = v
        .get("recommend")
        .cloned()
        .unwrap_or_else(|| Value::Array(Vec::new()));
    parse(arr)
}

pub async fn fetch_toplist() -> Result<Vec<Playlist>, String> {
    let v = api_ok("/toplist", &[]).await?;
    let arr = v
        .get("list")
        .cloned()
        .unwrap_or_else(|| Value::Array(Vec::new()));
    parse(arr)
}

pub async fn fetch_top_playlists(
    cat: &str,
    offset: u32,
    limit: u32,
) -> Result<(Vec<Playlist>, bool), String> {
    let v = api_ok(
        "/top/playlist",
        &[
            ("cat", cat.to_string()),
            ("order", "hot".to_string()),
            ("offset", offset.to_string()),
            ("limit", limit.to_string()),
        ],
    )
    .await?;
    let list = parse::<Vec<Playlist>>(
        v.get("playlists")
            .cloned()
            .unwrap_or_else(|| Value::Array(Vec::new())),
    )?;
    let more = v.get("more").and_then(|m| m.as_bool()).unwrap_or(false);
    Ok((list, more))
}

pub async fn fetch_high_quality_playlists(
    before: i64,
    limit: u32,
) -> Result<(Vec<Playlist>, bool), String> {
    let v = api_ok(
        "/top/playlist/highquality",
        &[
            ("cat", "全部".to_string()),
            ("before", before.to_string()),
            ("limit", limit.to_string()),
        ],
    )
    .await?;
    let list = parse::<Vec<Playlist>>(
        v.get("playlists")
            .cloned()
            .unwrap_or_else(|| Value::Array(Vec::new())),
    )?;
    let more = v.get("more").and_then(|m| m.as_bool()).unwrap_or(false);
    Ok((list, more))
}

pub async fn fetch_artist_toplist(area: &str) -> Result<Vec<ArtistRef>, String> {
    let mut params = Vec::new();
    if !area.is_empty() && area != "all" {
        let kind = match area {
            "zh" => "1",
            "ea" => "2",
            "kr" => "3",
            "jp" => "4",
            _ => "1",
        };
        params.push(("type", kind.to_string()));
    }
    let v = api_ok("/toplist/artist", &params).await?;
    let arr = v
        .get("list")
        .and_then(|l| l.get("artists"))
        .cloned()
        .unwrap_or_else(|| Value::Array(Vec::new()));
    parse(arr)
}

pub async fn fetch_new_albums(area: &str, limit: u32) -> Result<Vec<Album>, String> {
    let v = api_ok(
        "/album/new",
        &[("area", area.to_string()), ("limit", limit.to_string())],
    )
    .await?;
    let arr = v
        .get("albums")
        .cloned()
        .unwrap_or_else(|| Value::Array(Vec::new()));
    parse(arr)
}

pub async fn fetch_daily_songs() -> Result<Vec<Track>, String> {
    let v = api_ok("/recommend/songs", &[("timestamp", now_ms().to_string())]).await?;
    let data = v.get("data").cloned().unwrap_or(Value::Null);
    let arr = data
        .get("dailySongs")
        .cloned()
        .unwrap_or_else(|| Value::Array(Vec::new()));
    let mut tracks = parse::<Vec<Track>>(arr)?;
    if let Some(privileges) = data.get("privileges").and_then(|p| p.as_array()) {
        apply_privileges(&mut tracks, privileges);
    }
    Ok(tracks)
}

pub async fn fetch_personal_fm() -> Result<Vec<Track>, String> {
    let v = api_ok("/personal_fm", &[("timestamp", now_ms().to_string())]).await?;
    let arr = v
        .get("data")
        .cloned()
        .unwrap_or_else(|| Value::Array(Vec::new()));
    parse(arr)
}

pub async fn fm_trash(id: i64) -> Result<(), String> {
    api_post_ok(
        "/fm_trash",
        &[("id", id.to_string()), ("timestamp", now_ms().to_string())],
    )
    .await?;
    Ok(())
}

// ---------- playlist / album / artist ----------

pub async fn fetch_playlist(id: i64) -> Result<Playlist, String> {
    let v = api_ok(
        "/playlist/detail",
        &[("id", id.to_string()), ("timestamp", now_ms().to_string())],
    )
    .await?;
    let playlist = v
        .get("playlist")
        .cloned()
        .ok_or_else(|| "歌单不存在".to_string())?;
    let mut playlist: Playlist = parse(playlist)?;
    if let Some(privileges) = v.get("privileges").and_then(|p| p.as_array()) {
        apply_privileges(&mut playlist.tracks, privileges);
    }
    Ok(playlist)
}

pub async fn subscribe_playlist(id: i64, subscribe: bool) -> Result<(), String> {
    api_post_ok(
        "/playlist/subscribe",
        &[
            ("id", id.to_string()),
            ("t", if subscribe { "1" } else { "2" }.to_string()),
            ("timestamp", now_ms().to_string()),
        ],
    )
    .await?;
    Ok(())
}

pub async fn delete_playlist(id: i64) -> Result<(), String> {
    api_post_ok(
        "/playlist/delete",
        &[("id", id.to_string()), ("timestamp", now_ms().to_string())],
    )
    .await?;
    Ok(())
}

pub async fn create_playlist(name: &str, private: bool) -> Result<i64, String> {
    let v = api_post_ok(
        "/playlist/create",
        &[
            ("name", name.to_string()),
            ("privacy", if private { "10" } else { "0" }.to_string()),
            ("type", "NORMAL".to_string()),
            ("timestamp", now_ms().to_string()),
        ],
    )
    .await?;
    Ok(v.get("id")
        .and_then(|i| i.as_i64())
        .or_else(|| {
            v.get("playlist")
                .and_then(|p| p.get("id"))
                .and_then(|i| i.as_i64())
        })
        .unwrap_or(0))
}

pub async fn playlist_tracks_op(op: &str, pid: i64, track_id: i64) -> Result<(), String> {
    api_post_ok(
        "/playlist/tracks",
        &[
            ("op", op.to_string()),
            ("pid", pid.to_string()),
            ("tracks", track_id.to_string()),
            ("timestamp", now_ms().to_string()),
        ],
    )
    .await?;
    Ok(())
}

pub async fn fetch_album(id: i64) -> Result<Album, String> {
    let v = api_ok("/album", &[("id", id.to_string())]).await?;
    let mut album: Album = parse(v.get("album").cloned().unwrap_or(Value::Null))?;
    if let Some(songs) = v.get("songs").cloned() {
        let mut parsed: Vec<Track> = parse(songs)?;
        if let Some(privileges) = v.get("privileges").and_then(|p| p.as_array()) {
            apply_privileges(&mut parsed, privileges);
        }
        album.songs = parsed;
    }
    Ok(album)
}

pub async fn fetch_album_subscribed(id: i64) -> Result<bool, String> {
    let v = api_ok(
        "/album/detail/dynamic",
        &[("id", id.to_string()), ("timestamp", now_ms().to_string())],
    )
    .await?;
    Ok(v.get("isSub").and_then(|b| b.as_bool()).unwrap_or(false))
}

pub async fn like_album(id: i64, like: bool) -> Result<(), String> {
    api_post_ok(
        "/album/sub",
        &[
            ("id", id.to_string()),
            ("t", if like { "1" } else { "0" }.to_string()),
            ("timestamp", now_ms().to_string()),
        ],
    )
    .await?;
    Ok(())
}

pub async fn fetch_artist(id: i64) -> Result<(ArtistRef, Vec<Track>), String> {
    let v = api_ok(
        "/artists",
        &[("id", id.to_string()), ("timestamp", now_ms().to_string())],
    )
    .await?;
    let artist: ArtistRef = parse(v.get("artist").cloned().unwrap_or(Value::Null))?;
    let mut songs: Vec<Track> = parse(
        v.get("hotSongs")
            .cloned()
            .unwrap_or_else(|| Value::Array(vec![])),
    )?;
    if let Some(privileges) = v.get("privileges").and_then(|p| p.as_array()) {
        apply_privileges(&mut songs, privileges);
    }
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
        .cloned()
        .unwrap_or_else(|| Value::Array(Vec::new()));
    parse(arr)
}

pub async fn fetch_artist_mvs(id: i64, offset: u32, limit: u32) -> Result<(Vec<Mv>, bool), String> {
    let v = api_ok(
        "/artist/mv",
        &[
            ("id", id.to_string()),
            ("offset", offset.to_string()),
            ("limit", limit.to_string()),
        ],
    )
    .await?;
    let list = parse::<Vec<Mv>>(
        v.get("mvs")
            .cloned()
            .unwrap_or_else(|| Value::Array(Vec::new())),
    )?;
    let has_more = v.get("hasMore").and_then(|m| m.as_bool()).unwrap_or(false);
    Ok((list, has_more))
}

pub async fn follow_artist(id: i64, follow: bool) -> Result<(), String> {
    api_post_ok(
        "/artist/sub",
        &[
            ("id", id.to_string()),
            ("t", if follow { "1" } else { "0" }.to_string()),
            ("timestamp", now_ms().to_string()),
        ],
    )
    .await?;
    Ok(())
}

pub async fn fetch_similar_artists(id: i64) -> Result<Vec<ArtistRef>, String> {
    let v = api_post_ok(
        "/simi/artist",
        &[("id", id.to_string()), ("timestamp", now_ms().to_string())],
    )
    .await?;
    let arr = v
        .get("artists")
        .cloned()
        .unwrap_or_else(|| Value::Array(Vec::new()));
    parse(arr)
}

// ---------- search ----------

pub async fn search(keywords: &str, kind: u32, limit: u32, offset: u32) -> Result<Value, String> {
    api_ok(
        "/search",
        &[
            ("keywords", keywords.to_string()),
            ("type", kind.to_string()),
            ("limit", limit.to_string()),
            ("offset", offset.to_string()),
        ],
    )
    .await
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SearchKind {
    Tracks,
    Albums,
    Artists,
    Playlists,
    MusicVideos,
}

impl SearchKind {
    pub fn from_slug(slug: &str) -> Option<Self> {
        match slug {
            "tracks" => Some(Self::Tracks),
            "albums" => Some(Self::Albums),
            "artists" => Some(Self::Artists),
            "playlists" => Some(Self::Playlists),
            "music-videos" => Some(Self::MusicVideos),
            _ => None,
        }
    }
}

pub async fn search_tracks(
    keywords: &str,
    limit: u32,
    offset: u32,
) -> Result<(Vec<Track>, bool), String> {
    let v = search(keywords, 1, limit, offset).await?;
    let result = v.get("result").cloned().unwrap_or(Value::Null);
    let arr = result
        .get("songs")
        .cloned()
        .unwrap_or_else(|| Value::Array(Vec::new()));
    let mut tracks: Vec<Track> = parse(arr)?;
    if let Some(privileges) = result.get("privileges").and_then(|p| p.as_array()) {
        apply_privileges(&mut tracks, privileges);
    }
    let has_more = result
        .get("songCount")
        .and_then(|c| c.as_i64())
        .map(|c| c > (offset as i64 + tracks.len() as i64))
        .unwrap_or(!tracks.is_empty());
    Ok((tracks, has_more))
}

pub async fn search_albums(
    keywords: &str,
    limit: u32,
    offset: u32,
) -> Result<(Vec<Album>, bool), String> {
    let v = search(keywords, 10, limit, offset).await?;
    let result = v.get("result").cloned().unwrap_or(Value::Null);
    let albums: Vec<Album> = parse(
        result
            .get("albums")
            .cloned()
            .unwrap_or_else(|| Value::Array(Vec::new())),
    )?;
    let has_more = result
        .get("albumCount")
        .and_then(|c| c.as_i64())
        .map(|c| c > (offset as i64 + albums.len() as i64))
        .unwrap_or(!albums.is_empty());
    Ok((albums, has_more))
}

pub async fn search_artists(
    keywords: &str,
    limit: u32,
    offset: u32,
) -> Result<(Vec<ArtistRef>, bool), String> {
    let v = search(keywords, 100, limit, offset).await?;
    let result = v.get("result").cloned().unwrap_or(Value::Null);
    let artists: Vec<ArtistRef> = parse(
        result
            .get("artists")
            .cloned()
            .unwrap_or_else(|| Value::Array(Vec::new())),
    )?;
    let has_more = result
        .get("artistCount")
        .and_then(|c| c.as_i64())
        .map(|c| c > (offset as i64 + artists.len() as i64))
        .unwrap_or(!artists.is_empty());
    Ok((artists, has_more))
}

pub async fn search_playlists(
    keywords: &str,
    limit: u32,
    offset: u32,
) -> Result<(Vec<Playlist>, bool), String> {
    let v = search(keywords, 1000, limit, offset).await?;
    let result = v.get("result").cloned().unwrap_or(Value::Null);
    let playlists: Vec<Playlist> = parse(
        result
            .get("playlists")
            .cloned()
            .unwrap_or_else(|| Value::Array(Vec::new())),
    )?;
    let has_more = result
        .get("playlistCount")
        .and_then(|c| c.as_i64())
        .map(|c| c > (offset as i64 + playlists.len() as i64))
        .unwrap_or(!playlists.is_empty());
    Ok((playlists, has_more))
}

pub async fn search_mvs(
    keywords: &str,
    limit: u32,
    offset: u32,
) -> Result<(Vec<Mv>, bool), String> {
    let v = search(keywords, 1004, limit, offset).await?;
    let result = v.get("result").cloned().unwrap_or(Value::Null);
    let mvs: Vec<Mv> = parse(
        result
            .get("mvs")
            .cloned()
            .unwrap_or_else(|| Value::Array(Vec::new())),
    )?;
    let has_more = result
        .get("mvCount")
        .and_then(|c| c.as_i64())
        .map(|c| c > (offset as i64 + mvs.len() as i64))
        .unwrap_or(!mvs.is_empty());
    Ok((mvs, has_more))
}

// ---------- tracks / lyrics / mv ----------

pub async fn fetch_song_url(id: i64, br: &str) -> Result<String, String> {
    fetch_song_url_value(id, br)
        .await?
        .get("url")
        .and_then(|u| u.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .ok_or_else(|| "该歌曲暂无可用音源（可能需要登录或受版权限制）".to_string())
}

/// Raw `/song/url` data entry, used by the download cache for bitrate/format info.
pub async fn fetch_song_url_value(id: i64, br: &str) -> Result<Value, String> {
    let v = api_ok(
        "/song/url",
        &[("id", id.to_string()), ("br", br.to_string())],
    )
    .await?;
    v.get("data")
        .and_then(|d| d.get(0))
        .cloned()
        .ok_or_else(|| "该歌曲暂无可用音源（可能需要登录或受版权限制）".to_string())
}

pub async fn fetch_songs_detail(ids: &[i64]) -> Result<Vec<Track>, String> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let joined = ids
        .iter()
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let v = api_ok("/song/detail", &[("ids", joined)]).await?;
    let arr = v
        .get("songs")
        .cloned()
        .unwrap_or_else(|| Value::Array(Vec::new()));
    let mut tracks: Vec<Track> = parse(arr)?;
    if let Some(privileges) = v.get("privileges").and_then(|p| p.as_array()) {
        apply_privileges(&mut tracks, privileges);
    }
    for track in &mut tracks {
        if track.name.is_empty() {
            track.name = "未知歌曲".to_string();
        }
    }
    Ok(tracks)
}

fn apply_privileges(tracks: &mut [Track], privileges: &[Value]) {
    for track in tracks.iter_mut() {
        if let Some(p) = privileges
            .iter()
            .find(|p| p.get("id").and_then(|i| i.as_i64()) == Some(track.id))
        {
            if let Ok(priv_obj) = serde_json::from_value::<shared::Privilege>(p.clone()) {
                track.privilege = Some(priv_obj);
            }
        }
    }
}

pub async fn fetch_lyric_full(id: i64) -> Result<LyricPayload, String> {
    let v = api_ok("/lyric", &[("id", id.to_string())]).await?;
    parse(v)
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

pub async fn fetch_liked_songs_with_details(
    ids: &[i64],
    limit: usize,
) -> Result<Vec<Track>, String> {
    let mut result = Vec::new();
    for chunk in ids.iter().take(limit).collect::<Vec<_>>().chunks(300) {
        let part: Vec<i64> = chunk.iter().map(|id| **id).collect();
        result.extend(fetch_songs_detail(&part).await?);
    }
    Ok(result)
}

pub async fn scrobble(id: i64, source_id: i64, time: u64) -> Result<(), String> {
    api_ok(
        "/scrobble",
        &[
            ("id", id.to_string()),
            ("sourceid", source_id.to_string()),
            ("time", time.to_string()),
            ("timestamp", now_ms().to_string()),
        ],
    )
    .await?;
    Ok(())
}

pub async fn fetch_mv_detail(id: i64) -> Result<Mv, String> {
    let v = api_ok(
        "/mv/detail",
        &[
            ("mvid", id.to_string()),
            ("timestamp", now_ms().to_string()),
        ],
    )
    .await?;
    parse(v.get("data").cloned().unwrap_or(Value::Null))
}

pub async fn fetch_mv_url(id: i64, r: u32) -> Result<String, String> {
    let v = api_ok("/mv/url", &[("id", id.to_string()), ("r", r.to_string())]).await?;
    Ok(v.get("data")
        .and_then(|d| d.get("url"))
        .and_then(|u| u.as_str())
        .unwrap_or("")
        .replace("http://", "https://"))
}

pub async fn fetch_similar_mvs(id: i64) -> Result<Vec<Mv>, String> {
    let v = api_ok(
        "/simi/mv",
        &[
            ("mvid", id.to_string()),
            ("timestamp", now_ms().to_string()),
        ],
    )
    .await?;
    let arr = v
        .get("mvs")
        .cloned()
        .unwrap_or_else(|| Value::Array(Vec::new()));
    parse(arr)
}

pub async fn like_mv(id: i64, like: bool) -> Result<(), String> {
    api_post_ok(
        "/mv/sub",
        &[
            ("mvid", id.to_string()),
            ("t", if like { "1" } else { "0" }.to_string()),
            ("timestamp", now_ms().to_string()),
        ],
    )
    .await?;
    Ok(())
}

// ---------- library ----------

pub async fn fetch_user_playlists(uid: i64) -> Result<Vec<Playlist>, String> {
    let v = api_ok(
        "/user/playlist",
        &[
            ("uid", uid.to_string()),
            ("limit", "100".to_string()),
            ("offset", "0".to_string()),
            ("timestamp", now_ms().to_string()),
        ],
    )
    .await?;
    let arr = v
        .get("playlist")
        .cloned()
        .unwrap_or_else(|| Value::Array(Vec::new()));
    parse(arr)
}

pub async fn fetch_album_sublist() -> Result<Vec<Album>, String> {
    let v = api_ok(
        "/album/sublist",
        &[
            ("limit", "50".to_string()),
            ("timestamp", now_ms().to_string()),
        ],
    )
    .await?;
    let arr = v
        .get("data")
        .cloned()
        .unwrap_or_else(|| Value::Array(Vec::new()));
    parse(arr)
}

pub async fn fetch_artist_sublist() -> Result<Vec<ArtistRef>, String> {
    let v = api_ok(
        "/artist/sublist",
        &[
            ("limit", "50".to_string()),
            ("timestamp", now_ms().to_string()),
        ],
    )
    .await?;
    let arr = v
        .get("data")
        .cloned()
        .unwrap_or_else(|| Value::Array(Vec::new()));
    parse(arr)
}

pub async fn fetch_mv_sublist() -> Result<Vec<Mv>, String> {
    let v = api_ok(
        "/mv/sublist",
        &[
            ("limit", "50".to_string()),
            ("timestamp", now_ms().to_string()),
        ],
    )
    .await?;
    let arr = v
        .get("data")
        .cloned()
        .unwrap_or_else(|| Value::Array(Vec::new()));
    parse(arr)
}

pub async fn fetch_cloud() -> Result<Vec<CloudTrack>, String> {
    let v = api_ok(
        "/user/cloud",
        &[
            ("limit", "200".to_string()),
            ("timestamp", now_ms().to_string()),
        ],
    )
    .await?;
    let arr = v
        .get("data")
        .cloned()
        .unwrap_or_else(|| Value::Array(Vec::new()));
    parse(arr)
}

pub async fn delete_cloud(id: i64) -> Result<(), String> {
    api_ok(
        "/user/cloud/del",
        &[("id", id.to_string()), ("timestamp", now_ms().to_string())],
    )
    .await?;
    Ok(())
}

pub async fn fetch_play_history(uid: i64, week: bool) -> Result<Vec<PlayRecordItem>, String> {
    let v = api_ok(
        "/user/record",
        &[
            ("uid", uid.to_string()),
            ("type", if week { "1" } else { "0" }.to_string()),
            ("timestamp", now_ms().to_string()),
        ],
    )
    .await?;
    let key = if week { "weekData" } else { "allData" };
    let arr = v
        .get(key)
        .cloned()
        .unwrap_or_else(|| Value::Array(Vec::new()));
    parse(arr)
}

pub async fn upload_cloud_song() -> Result<(), String> {
    // The Rust API server intentionally does not implement multipart cloud upload.
    api_post("/cloud", &[])
        .await
        .and_then(ensure_ok)
        .map(|_| ())
}

pub fn now_ms() -> u64 {
    js_sys::Date::now() as u64
}
