//! HTTP transport and request signing, ported from `util/request.js`.

use crate::cookie::{
    CookieMap, clean_set_cookie, cookie_obj_to_string, cookie_to_json, has_cookie,
};
use crate::params::Params;
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use md5::{Digest, Md5};
use rand::Rng;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::sync::RwLock;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub const DOMAIN: &str = "https://music.163.com";
pub const API_DOMAIN: &str = "https://interface.music.163.com";
pub const EAPI_DOMAIN: &str = "https://interfacepc.music.163.com";
pub const CL_DOMAIN: &str = "https://clientlog.music.163.com";
const ENCRYPT_RESPONSE: bool = false;
const SPECIAL_STATUS_CODES: [u64; 8] = [201, 302, 400, 502, 800, 801, 802, 803];

const UA_WEAPI: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36 Edg/124.0.0.0";
const UA_API_IPHONE: &str = "NeteaseMusic 9.0.90/5038 (iPhone; iOS 16.2; zh_CN)";
const UA_OSX: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CryptoKind {
    Weapi,
    Linuxapi,
    Eapi,
    Api,
}

impl CryptoKind {
    pub fn parse(value: Option<&str>) -> Option<Self> {
        match value? {
            "weapi" => Some(Self::Weapi),
            "linuxapi" => Some(Self::Linuxapi),
            "eapi" => Some(Self::Eapi),
            "api" => Some(Self::Api),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct NcmResponse {
    pub status: u16,
    pub body: Value,
    pub cookies: Vec<String>,
    pub redirect_url: Option<String>,
}

impl NcmResponse {
    pub fn ok(body: Value) -> Self {
        Self {
            status: 200,
            body,
            cookies: Vec::new(),
            redirect_url: None,
        }
    }

    pub fn error(status: u16, code: i64, msg: impl Into<String>) -> Self {
        Self {
            status,
            body: serde_json::json!({"code": code, "msg": msg.into()}),
            cookies: Vec::new(),
            redirect_url: None,
        }
    }
}

/// Mirrors Node's `{status, body, cookie}` rejection object.
pub type ApiResult = Result<NcmResponse, NcmResponse>;

#[derive(Debug, Clone, Default)]
pub struct RequestOptions {
    pub crypto: Option<CryptoKind>,
    pub cookie: Option<String>,
    pub incoming_cookie: Option<String>,
    pub env_cookie: Option<String>,
    pub ua: Option<String>,
    pub proxy: Option<String>,
    pub real_ip: Option<String>,
    pub random_cn_ip: bool,
    pub e_r: Option<bool>,
    pub domain: Option<String>,
    pub check_token: Option<String>,
    pub timeout_ms: Option<u64>,
}

pub struct NcmClient {
    pub http: reqwest::Client,
    pub device_id: String,
    pub wnmcid: String,
    pub cn_ip: String,
    pub allow_client_overrides: bool,
    pub env_cookie: Option<String>,
    anonymous_token: RwLock<String>,
    nmtid: RwLock<String>,
    /// Mirrors Node's `NMTID_RETRIES_LEFT`: only probe for a server-issued
    /// NMTID while the global value is still unknown.
    nmtid_retries_left: AtomicU8,
    state_dir: PathBuf,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn random_hex(bytes: usize) -> String {
    let mut rng = rand::thread_rng();
    (0..bytes)
        .map(|_| format!("{:02x}", rng.gen_range(0..=255u8)))
        .collect()
}

fn random_base62(len: usize) -> String {
    const CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    let mut rng = rand::thread_rng();
    (0..len)
        .map(|_| CHARS[rng.gen_range(0..CHARS.len())] as char)
        .collect()
}

/// 52 uppercase hex characters, same shape as Node `generateDeviceId()`.
pub fn generate_device_id() -> String {
    const HEX: &[u8] = b"0123456789ABCDEF";
    let mut rng = rand::thread_rng();
    (0..52)
        .map(|_| HEX[rng.gen_range(0..HEX.len())] as char)
        .collect()
}

/// Port of `cloudmusic_dll_encode_id` (XOR with fixed key, then MD5 base64).
fn cloudmusic_dll_encode_id(some_id: &str) -> String {
    const ID_XOR_KEY_1: &[u8] = b"3go8&$8*3*3h0k(2)2";
    let xored: Vec<u8> = some_id
        .as_bytes()
        .iter()
        .enumerate()
        .map(|(i, b)| b ^ ID_XOR_KEY_1[i % ID_XOR_KEY_1.len()])
        .collect();
    let mut h = Md5::new();
    h.update(&xored);
    B64.encode(h.finalize())
}

fn random_cn_ip() -> String {
    let mut rng = rand::thread_rng();
    format!(
        "116.{}.{}.{}",
        rng.gen_range(25..=94),
        rng.gen_range(1..=255),
        rng.gen_range(1..=255)
    )
}

/// Minimal percent-decoding for query values that arrive pre-encoded.
pub fn encode_form_value(value: &str) -> String {
    // application/x-www-form-urlencoded encoding (space -> '+')
    let mut out = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'*' => {
                out.push(*byte as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn flatten_form(data: &Value) -> Vec<(String, String)> {
    match data {
        Value::Object(map) => map
            .iter()
            .filter_map(|(k, v)| match v {
                Value::Null => None,
                Value::String(s) => Some((k.clone(), s.clone())),
                Value::Bool(b) => Some((k.clone(), b.to_string())),
                Value::Number(n) => Some((k.clone(), n.to_string())),
                other => Some((k.clone(), other.to_string())),
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn encode_form(pairs: &[(String, String)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", encode_form_value(k), encode_form_value(v)))
        .collect::<Vec<_>>()
        .join("&")
}

impl NcmClient {
    pub fn new(
        state_dir: impl Into<PathBuf>,
        allow_client_overrides: bool,
    ) -> anyhow::Result<Self> {
        let state_dir = state_dir.into();
        let _ = std::fs::create_dir_all(&state_dir);
        let device_id = std::fs::read_to_string(state_dir.join("device_id"))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                let id = generate_device_id();
                let _ = std::fs::write(state_dir.join("device_id"), &id);
                id
            });
        let anonymous_token = std::fs::read_to_string(state_dir.join("anonymous_token"))
            .unwrap_or_default()
            .trim()
            .to_string();
        let wnmcid = format!("{}.{}.01.0", random_base62(6), now_ms());
        let env_cookie = std::env::var("NETEASE_COOKIE")
            .ok()
            .filter(|s| !s.trim().is_empty());
        let http = reqwest::Client::builder()
            .user_agent(UA_API_IPHONE)
            .pool_max_idle_per_host(8)
            .connect_timeout(std::time::Duration::from_secs(10))
            .build()?;
        Ok(Self {
            http,
            device_id,
            wnmcid,
            cn_ip: random_cn_ip(),
            allow_client_overrides,
            env_cookie,
            anonymous_token: RwLock::new(anonymous_token),
            nmtid: RwLock::new(String::new()),
            nmtid_retries_left: AtomicU8::new(3),
            state_dir,
        })
    }

    pub fn state_dir(&self) -> &Path {
        &self.state_dir
    }

    pub fn anonymous_token(&self) -> String {
        self.anonymous_token.read().unwrap().clone()
    }

    /// The `NMTID` captured from the upstream, empty until one was issued.
    pub fn nmtid_value(&self) -> String {
        self.nmtid.read().map(|g| g.clone()).unwrap_or_default()
    }

    fn set_anonymous_token(&self, token: String) {
        if token.is_empty() {
            return;
        }
        if let Ok(mut guard) = self.anonymous_token.write() {
            *guard = token.clone();
        }
        let _ = std::fs::write(self.state_dir.join("anonymous_token"), token);
    }

    /// Build request options from query params, mirroring `createOption()`.
    pub fn options_from_params(
        &self,
        params: &Params,
        crypto: Option<CryptoKind>,
    ) -> RequestOptions {
        let query_crypto = CryptoKind::parse(params.opt("crypto").as_deref());
        let (proxy, domain) = if self.allow_client_overrides {
            (params.opt("proxy"), params.opt("domain"))
        } else {
            (None, None)
        };
        let timeout_ms = params
            .opt("timeout")
            .and_then(|v| v.parse::<u64>().ok())
            .filter(|v| *v > 0);
        RequestOptions {
            crypto: query_crypto.or(crypto),
            cookie: params.opt("cookie"),
            incoming_cookie: params.opt("__incoming_cookie"),
            env_cookie: self.env_cookie.clone(),
            ua: params.opt("ua"),
            proxy,
            real_ip: params.opt("realIP"),
            random_cn_ip: self.allow_client_overrides && params.flag("randomCNIP"),
            e_r: params.opt("e_r").map(|v| v == "true" || v == "1"),
            domain,
            check_token: params.opt("checkToken"),
            timeout_ms,
        }
    }

    pub fn options(&self, crypto: Option<CryptoKind>) -> RequestOptions {
        RequestOptions {
            crypto,
            env_cookie: self.env_cookie.clone(),
            ..Default::default()
        }
    }

    fn process_cookie_object(&self, cookie: CookieMap, crypto: CryptoKind) -> CookieMap {
        let mut result = cookie;
        let nuid = random_hex(32);
        let now = now_ms().to_string();
        let set_default = |map: &mut CookieMap, key: &str, value: String| {
            if map
                .get(key)
                .map(|v| v.as_str().unwrap_or("").is_empty())
                .unwrap_or(true)
                && !map.contains_key(key)
            {
                map.insert(key.to_string(), Value::String(value));
            }
        };
        // Node overrides a fixed set while keeping user-provided fields first.
        let existing = |map: &CookieMap, key: &str| -> Option<String> {
            map.get(key).and_then(|v| v.as_str()).map(|s| s.to_string())
        };
        let os = existing(&result, "os").unwrap_or_else(|| "pc".to_string());
        let (osver, appver, channel) = match os.as_str() {
            "linux" => ("Deepin 20.9", "1.2.1.0428", "netease"),
            "android" => ("14", "8.20.20.231215173437", "xiaomi"),
            "iphone" | "iPhone OS" => ("16.2", "9.0.90", "distribution"),
            "osx" => ("15.5", "3.1.10.5100", "netease"),
            _ => (
                "Microsoft-Windows-10-Professional-build-19045-64bit",
                "3.1.17.204416",
                "netease",
            ),
        };
        let _ = &set_default;

        let _ntes_nuid = existing(&result, "_ntes_nuid").unwrap_or(nuid);
        let _ntes_nnid = existing(&result, "_ntes_nnid").unwrap_or(format!("{_ntes_nuid},{now}"));
        let fields: [(&str, String); 8] = [
            ("__remember_me", "true".to_string()),
            ("ntes_kaola_ad", "1".to_string()),
            ("_ntes_nuid", _ntes_nuid),
            ("_ntes_nnid", _ntes_nnid),
            (
                "WNMCID",
                existing(&result, "WNMCID").unwrap_or_else(|| self.wnmcid.clone()),
            ),
            (
                "WEVNSM",
                existing(&result, "WEVNSM").unwrap_or_else(|| "1.0.0".to_string()),
            ),
            (
                "osver",
                existing(&result, "osver").unwrap_or_else(|| osver.to_string()),
            ),
            (
                "deviceId",
                existing(&result, "deviceId").unwrap_or_else(|| self.device_id.clone()),
            ),
        ];
        for (k, v) in fields {
            result.insert(k.to_string(), Value::String(v));
        }
        result.insert(
            "os".to_string(),
            Value::String(existing(&result, "os").unwrap_or_else(|| os.clone())),
        );
        result.insert(
            "channel".to_string(),
            Value::String(existing(&result, "channel").unwrap_or_else(|| channel.to_string())),
        );
        result.insert(
            "appver".to_string(),
            Value::String(existing(&result, "appver").unwrap_or_else(|| appver.to_string())),
        );

        // NMTID: keep caller value, else the server-captured value. When it
        // is still unknown, an eapi request must go out *without* NMTID so
        // NetEase issues one in Set-Cookie (mirrors Node's request.js probe).
        let caller_nmtid = existing(&result, "NMTID").filter(|s| !s.is_empty());
        if let Some(value) = caller_nmtid {
            result.insert("NMTID".to_string(), Value::String(value));
        } else {
            let global = self.nmtid.read().unwrap().clone();
            if !global.is_empty() {
                result.insert("NMTID".to_string(), Value::String(global));
            } else if self.nmtid_retries_left.load(Ordering::Relaxed) == 0
                || crypto != CryptoKind::Eapi
            {
                result.insert(
                    "NMTID".to_string(),
                    Value::String(format!("00O{}", random_hex(19))),
                );
            } else {
                result.remove("NMTID");
            }
        }

        let has_music_u = result.contains_key("MUSIC_U");
        if !has_music_u {
            let anon = self.anonymous_token();
            let music_a = existing(&result, "MUSIC_A")
                .filter(|s| !s.is_empty())
                .unwrap_or(anon);
            if !music_a.is_empty() {
                result.insert("MUSIC_A".to_string(), Value::String(music_a));
            }
        }
        result
    }

    fn resolve_cookie(&self, options: &RequestOptions) -> CookieMap {
        if let Some(raw) = options.cookie.as_deref().filter(|s| !s.trim().is_empty()) {
            return cookie_to_json(raw);
        }
        if let Some(raw) = options
            .incoming_cookie
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            return cookie_to_json(raw);
        }
        if let Some(raw) = options
            .env_cookie
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            return cookie_to_json(raw);
        }
        CookieMap::new()
    }

    /// Send an upstream request with the selected crypto scheme.
    pub async fn send(&self, uri: &str, data: Value, options: RequestOptions) -> ApiResult {
        let crypto = options.crypto.unwrap_or(CryptoKind::Eapi);
        let caller_cookie = self.resolve_cookie(&options);
        let cookie = if has_cookie(&caller_cookie) || !caller_cookie.is_empty() {
            self.process_cookie_object(caller_cookie, crypto)
        } else {
            self.process_cookie_object(CookieMap::new(), crypto)
        };
        // Upstream only probes for a server-issued NMTID when the outgoing
        // eapi request did not carry one.
        let sent_nmtid = cookie.contains_key("NMTID");
        let csrf = cookie
            .get("__csrf")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let referer_domain = options.domain.clone().unwrap_or_else(|| DOMAIN.to_string());

        let mut headers: Vec<(String, String)> = Vec::new();
        if let Some(ip) = options.real_ip.as_deref().filter(|s| !s.is_empty()) {
            headers.push(("X-Real-IP".into(), ip.into()));
            headers.push(("X-Forwarded-For".into(), ip.into()));
        }
        // Upstream `request.js` sends the processed cookie map as a `Cookie`
        // header for *every* crypto scheme, weapi included. Without it a weapi
        // call (login, `/user/account`, ...) reaches NetEase anonymously even
        // when the browser holds a valid `MUSIC_U`.
        headers.push(("Cookie".into(), cookie_obj_to_string(&cookie)));

        let mut data_map: Map<String, Value> = match data {
            Value::Object(m) => m,
            _ => Map::new(),
        };
        let e_r = options
            .e_r
            .or_else(|| data_map.get("e_r").and_then(|v| v.as_bool()))
            .unwrap_or(ENCRYPT_RESPONSE);
        data_map.insert("e_r".to_string(), Value::Bool(e_r));

        let (url, form_pairs, use_e_r): (String, Vec<(String, String)>, bool) = match crypto {
            CryptoKind::Weapi => {
                headers.push(("Referer".into(), referer_domain.clone()));
                headers.push((
                    "User-Agent".into(),
                    options.ua.clone().unwrap_or_else(|| UA_WEAPI.to_string()),
                ));
                if let Some(token) = options.check_token.as_deref() {
                    headers.push(("X-antiCheatToken".into(), token.to_string()));
                }
                data_map.insert("csrf_token".to_string(), Value::String(csrf));
                let (params, enc_sec_key) = ncm_crypto::weapi(&Value::Object(data_map));
                let path = uri.strip_prefix("/api").unwrap_or(uri);
                let url = format!("{}{}/weapi{}", referer_domain_for_weapi(&options), "", path);
                (
                    url,
                    vec![("params".into(), params), ("encSecKey".into(), enc_sec_key)],
                    e_r,
                )
            }
            CryptoKind::Linuxapi => {
                headers.push((
                    "User-Agent".into(),
                    options
                        .ua
                        .clone()
                        .unwrap_or_else(|| "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/60.0.3112.90 Safari/537.36".to_string()),
                ));
                let target = format!("{}{}", referer_domain, uri);
                let payload = serde_json::json!({
                    "method": "POST",
                    "url": target,
                    "params": Value::Object(data_map),
                });
                let eparams = ncm_crypto::linuxapi(&payload);
                (
                    format!("{referer_domain}/api/linux/forward"),
                    vec![("eparams".into(), eparams)],
                    false,
                )
            }
            CryptoKind::Eapi | CryptoKind::Api => {
                let header =
                    build_eapi_header(&cookie, &csrf, crypto == CryptoKind::Eapi, &data_map);
                // eapi/api replace the generic header with the reduced eapi header set.
                headers.retain(|(k, _)| k != "Cookie");
                headers.push(("Cookie".into(), cookie_obj_to_string(&header)));
                let ua = options.ua.clone().unwrap_or_else(|| {
                    let os = cookie.get("os").and_then(|v| v.as_str()).unwrap_or("pc");
                    if os == "osx" {
                        UA_OSX.to_string()
                    } else {
                        UA_API_IPHONE.to_string()
                    }
                });
                headers.push(("User-Agent".into(), ua));
                if crypto == CryptoKind::Eapi {
                    data_map.insert("header".to_string(), Value::Object(header));
                    let params = ncm_crypto::eapi(uri, &Value::Object(data_map));
                    let path = uri.strip_prefix("/api").unwrap_or(uri);
                    let domain = options
                        .domain
                        .clone()
                        .unwrap_or_else(|| EAPI_DOMAIN.to_string());
                    (
                        format!("{domain}/eapi{path}"),
                        vec![("params".into(), params)],
                        e_r,
                    )
                } else {
                    let domain = options
                        .domain
                        .clone()
                        .unwrap_or_else(|| API_DOMAIN.to_string());
                    let pairs = flatten_form(&Value::Object(data_map));
                    (format!("{domain}{uri}"), pairs, false)
                }
            }
        };

        let body = encode_form(&form_pairs);
        let mut builder = self
            .http
            .post(&url)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(body);
        for (k, v) in &headers {
            builder = builder.header(k, v);
        }
        if let Some(ms) = options.timeout_ms {
            builder = builder.timeout(std::time::Duration::from_millis(ms));
        }
        if self.allow_client_overrides
            && let Some(proxy) = options.proxy.as_deref().filter(|s| !s.is_empty())
        {
            if proxy.contains("pac") {
                return Err(NcmResponse::error(502, 502, "PAC 代理暂不支持"));
            }
            match reqwest::Proxy::all(proxy) {
                Ok(p) => {
                    if let Ok(client) = reqwest::Client::builder().proxy(p).build() {
                        return self
                            .send_with_client(
                                client, url, form_pairs, headers, options, crypto, e_r, sent_nmtid,
                            )
                            .await;
                    }
                }
                Err(e) => {
                    return Err(NcmResponse::error(
                        502,
                        502,
                        format!("代理URL解析失败: {e}"),
                    ));
                }
            }
        }

        let response = match builder.send().await {
            Ok(r) => r,
            Err(e) => return Err(NcmResponse::error(502, 502, e.to_string())),
        };
        let upstream_status = response.status().as_u16();
        let raw_cookies: Vec<String> = response
            .headers()
            .get_all("set-cookie")
            .iter()
            .filter_map(|v| v.to_str().ok().map(clean_set_cookie))
            .collect();
        let bytes = match response.bytes().await {
            Ok(b) => b,
            Err(e) => return Err(NcmResponse::error(502, 502, e.to_string())),
        };
        self.capture_nmtid(&raw_cookies, crypto, sent_nmtid);
        self.finish_response(bytes.to_vec(), upstream_status, raw_cookies, use_e_r)
    }

    /// Upstream captures the `NMTID` issued to a request that went out without
    /// one and reuses it for every later request, so NetEase sees a stable
    /// session instead of a fresh random id per call.
    fn capture_nmtid(&self, clean_cookies: &[String], crypto: CryptoKind, sent_nmtid: bool) {
        if crypto != CryptoKind::Eapi
            || sent_nmtid
            || self.nmtid.read().map(|g| !g.is_empty()).unwrap_or(true)
        {
            return;
        }
        let previous =
            self.nmtid_retries_left
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |left| {
                    left.checked_sub(1)
                });
        if previous.is_err() {
            return;
        }
        for raw in clean_cookies {
            let value = raw
                .split(';')
                .map(str::trim)
                .find_map(|pair| pair.strip_prefix("NMTID="))
                .filter(|v| !v.is_empty());
            if let Some(value) = value {
                if let Ok(mut guard) = self.nmtid.write() {
                    *guard = value.to_string();
                }
                return;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn send_with_client(
        &self,
        client: reqwest::Client,
        url: String,
        form_pairs: Vec<(String, String)>,
        headers: Vec<(String, String)>,
        options: RequestOptions,
        crypto: CryptoKind,
        use_e_r: bool,
        sent_nmtid: bool,
    ) -> ApiResult {
        let body = encode_form(&form_pairs);
        let mut builder = client
            .post(&url)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(body);
        for (k, v) in &headers {
            builder = builder.header(k, v);
        }
        if let Some(ms) = options.timeout_ms {
            builder = builder.timeout(std::time::Duration::from_millis(ms));
        }
        let response = match builder.send().await {
            Ok(r) => r,
            Err(e) => return Err(NcmResponse::error(502, 502, e.to_string())),
        };
        let upstream_status = response.status().as_u16();
        let raw_cookies: Vec<String> = response
            .headers()
            .get_all("set-cookie")
            .iter()
            .filter_map(|v| v.to_str().ok().map(clean_set_cookie))
            .collect();
        let bytes = match response.bytes().await {
            Ok(b) => b,
            Err(e) => return Err(NcmResponse::error(502, 502, e.to_string())),
        };
        self.capture_nmtid(&raw_cookies, crypto, sent_nmtid);
        self.finish_response(bytes.to_vec(), upstream_status, raw_cookies, use_e_r)
    }

    fn finish_response(
        &self,
        bytes: Vec<u8>,
        upstream_status: u16,
        clean_cookies: Vec<String>,
        use_e_r: bool,
    ) -> ApiResult {
        let mut body = if use_e_r {
            let text = String::from_utf8_lossy(&bytes);
            match ncm_crypto::eapi_res_decrypt(text.trim(), false) {
                Ok(v) => v,
                Err(_) => {
                    return Err(NcmResponse {
                        status: upstream_status.max(400),
                        body: Value::String(String::from_utf8_lossy(&bytes).to_string()),
                        cookies: clean_cookies,
                        redirect_url: None,
                    });
                }
            }
        } else {
            match serde_json::from_slice::<Value>(&bytes) {
                Ok(v) => v,
                Err(_) => {
                    // Node falls back to the raw body with the upstream status.
                    let text = String::from_utf8_lossy(&bytes).to_string();
                    let status = if (100..600).contains(&upstream_status) {
                        upstream_status
                    } else {
                        400
                    };
                    return if status == 200 {
                        Ok(NcmResponse {
                            status,
                            body: Value::String(text),
                            cookies: clean_cookies,
                            redirect_url: None,
                        })
                    } else {
                        Err(NcmResponse {
                            status,
                            body: Value::String(text),
                            cookies: clean_cookies,
                            redirect_url: None,
                        })
                    };
                }
            }
        };

        let code = body.get("code").and_then(|v| {
            v.as_i64()
                .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        });
        if let Some(code) = code
            && let Some(obj) = body.as_object_mut()
        {
            obj.insert("code".to_string(), Value::from(code));
        }
        let mut status = code.map(|c| c as u16).unwrap_or(upstream_status);
        if let Some(c) = code
            && SPECIAL_STATUS_CODES.contains(&(c as u64))
        {
            status = 200;
        }
        if !(100..600).contains(&status) {
            status = 400;
        }
        let resp = NcmResponse {
            status,
            body,
            cookies: clean_cookies,
            redirect_url: None,
        };
        if status == 200 { Ok(resp) } else { Err(resp) }
    }

    /// Register an anonymous account (MUSIC_A token). The reference API
    /// refreshes this token on every start; keep the previous token if the
    /// refresh fails, but do not keep serving a potentially expired one forever.
    pub async fn bootstrap_anonymous_token(&self) {
        let device_id = generate_device_id();
        let encoded_id = B64.encode(format!(
            "{device_id} {}",
            cloudmusic_dll_encode_id(&device_id)
        ));
        let data = serde_json::json!({"username": encoded_id});
        let options = RequestOptions {
            crypto: Some(CryptoKind::Weapi),
            env_cookie: None,
            ..Default::default()
        };
        match self.send("/api/register/anonimous", data, options).await {
            Ok(resp) | Err(resp) => {
                let cookie_str = resp
                    .body
                    .get("cookie")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let mut map = cookie_to_json(&cookie_str);
                if !map.contains_key("MUSIC_A") && !resp.cookies.is_empty() {
                    let from_headers = cookie_to_json(&resp.cookies.join("; "));
                    if from_headers.contains_key("MUSIC_A") {
                        map = from_headers;
                    }
                }
                if let Some(music_a) = map.get("MUSIC_A").and_then(|v| v.as_str()) {
                    self.set_anonymous_token(music_a.to_string());
                    tracing::info!("匿名 token 已获取");
                } else if self.anonymous_token().is_empty() {
                    tracing::info!("未获取到匿名 token，将以无状态匿名模式运行");
                } else {
                    tracing::warn!("刷新匿名 token 失败，继续使用已有 token");
                }
            }
        }
    }
}

fn referer_domain_for_weapi(options: &RequestOptions) -> String {
    options.domain.clone().unwrap_or_else(|| DOMAIN.to_string())
}

fn build_eapi_header(
    cookie: &CookieMap,
    csrf: &str,
    with_nmtid: bool,
    _data: &Map<String, Value>,
) -> Map<String, Value> {
    let get = |k: &str, default: &str| -> String {
        cookie
            .get(k)
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(default)
            .to_string()
    };
    let mut header = Map::new();
    header.insert("osver".into(), Value::String(get("osver", "16.2")));
    header.insert("deviceId".into(), Value::String(get("deviceId", "")));
    header.insert("os".into(), Value::String(get("os", "pc")));
    header.insert("appver".into(), Value::String(get("appver", "9.0.90")));
    header.insert(
        "versioncode".into(),
        Value::String(get("versioncode", "140")),
    );
    header.insert("mobilename".into(), Value::String(get("mobilename", "")));
    header.insert(
        "buildver".into(),
        Value::String(get("buildver", &now_ms().to_string()[..10])),
    );
    header.insert(
        "resolution".into(),
        Value::String(get("resolution", "1920x1080")),
    );
    header.insert("__csrf".into(), Value::String(csrf.to_string()));
    header.insert("channel".into(), Value::String(get("channel", "netease")));
    header.insert(
        "requestId".into(),
        Value::String(format!(
            "{}_{:04}",
            now_ms(),
            rand::thread_rng().gen_range(0..1000)
        )),
    );
    if let Some(v) = cookie.get("MUSIC_U") {
        header.insert("MUSIC_U".into(), v.clone());
    }
    if let Some(v) = cookie.get("MUSIC_A") {
        header.insert("MUSIC_A".into(), v.clone());
    }
    if with_nmtid && let Some(v) = cookie.get("NMTID") {
        header.insert("NMTID".into(), v.clone());
    }
    header
}
