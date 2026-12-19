use axum::{Router, extract::State, http::HeaderMap, routing::post};
use ncm_api::{NcmClient, Params, endpoints::dispatch};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type MockState = (Arc<Mutex<Vec<Captured>>>, Arc<String>, Arc<Option<String>>);

#[derive(Clone, Default)]
struct Captured {
    path: String,
    form: String,
    #[allow(dead_code)]
    headers: Vec<(String, String)>,
}

async fn start_mock(
    body: String,
    set_cookie: Option<String>,
) -> (String, Arc<Mutex<Vec<Captured>>>) {
    let captured: Arc<Mutex<Vec<Captured>>> = Arc::new(Mutex::new(Vec::new()));
    let state: MockState = (captured.clone(), Arc::new(body), Arc::new(set_cookie));
    let app = Router::new()
        .route("/{*path}", post(handler))
        .with_state(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (format!("http://{addr}"), captured)
}

async fn handler(
    State((captured, body, set_cookie)): State<MockState>,
    axum::extract::OriginalUri(uri): axum::extract::OriginalUri,
    headers: HeaderMap,
    form: String,
) -> axum::response::Response {
    captured.lock().unwrap().push(Captured {
        path: uri.path().to_string(),
        form,
        headers: headers
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_str().unwrap_or("").to_string()))
            .collect(),
    });
    let mut builder = axum::response::Response::builder()
        .status(200)
        .header("content-type", "application/json; charset=utf-8");
    if let Some(cookie) = set_cookie.as_ref() {
        builder = builder.header("set-cookie", cookie.clone());
    }
    builder
        .body(axum::body::Body::from(body.as_ref().clone()))
        .unwrap()
}

fn temp_dir() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("ncm-test-{}", rand_suffix()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn rand_suffix() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos()
}

fn params(pairs: &[(&str, &str)]) -> Params {
    Params::from_pairs(pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())))
}

#[tokio::test]
async fn weapi_search_hits_expected_upstream() {
    let (base, captured) = start_mock(
        json!({"code": 200, "result": {"songs": [{"id": 1, "name": "晴天"}]}}).to_string(),
        Some("MUSIC_U=abc; Domain=.music.163.com; Path=/".to_string()),
    )
    .await;
    let client = NcmClient::new(temp_dir(), true).unwrap();
    let p = params(&[
        ("keywords", "晴天"),
        ("type", "1"),
        ("limit", "10"),
        ("domain", &base),
    ]);
    let result = dispatch(&client, "/search", &p).await.unwrap();
    let resp = result.unwrap();
    assert_eq!(resp.body["result"]["songs"][0]["name"], "晴天");
    let cap = captured.lock().unwrap();
    assert_eq!(cap.len(), 1);
    assert_eq!(cap[0].path, "/eapi/search/get");
    assert!(cap[0].form.starts_with("params="));
    // Set-Cookie Domain is stripped.
    assert_eq!(resp.cookies, vec!["MUSIC_U=abc; Path=/"]);
}

#[tokio::test]
async fn weapi_crypto_module_uses_weapi_path() {
    let (base, captured) =
        start_mock(json!({"code": 200, "message": "ok"}).to_string(), None).await;
    let client = NcmClient::new(temp_dir(), true).unwrap();
    let p = params(&[("id", "123"), ("domain", &base)]);
    let result = dispatch(&client, "/album", &p).await.unwrap();
    assert!(result.is_ok());
    let cap = captured.lock().unwrap();
    assert_eq!(cap[0].path, "/weapi/v1/album/123");
    assert!(cap[0].form.contains("params="));
    assert!(cap[0].form.contains("encSecKey="));
}

#[tokio::test]
async fn error_code_maps_to_status() {
    let (base, _) = start_mock(json!({"code": 301, "msg": "需要登录"}).to_string(), None).await;
    let client = NcmClient::new(temp_dir(), true).unwrap();
    let p = params(&[("uid", "1"), ("domain", &base)]);
    let result = dispatch(&client, "/likelist", &p).await.unwrap();
    let err = result.unwrap_err();
    assert_eq!(err.status, 301);
    assert_eq!(err.body["msg"], "需要登录");
}

#[tokio::test]
async fn special_status_codes_are_200() {
    let (base, _) = start_mock(json!({"code": 502, "msg": "bad"}).to_string(), None).await;
    let client = NcmClient::new(temp_dir(), true).unwrap();
    let p = params(&[("id", "1"), ("domain", &base)]);
    let result = dispatch(&client, "/album/detail/dynamic", &p)
        .await
        .unwrap();
    // 502 is in SPECIAL_STATUS_CODES -> HTTP 200 in Node logic.
    assert!(result.is_ok());
}

#[tokio::test]
async fn song_url_sorts_by_requested_ids() {
    let (base, _) = start_mock(
        json!({"code": 200, "data": [{"id": 2, "url": "b"}, {"id": 1, "url": "a"}]}).to_string(),
        None,
    )
    .await;
    let client = NcmClient::new(temp_dir(), true).unwrap();
    let p = params(&[("id", "1,2"), ("domain", &base)]);
    let result = dispatch(&client, "/song/url", &p).await.unwrap().unwrap();
    assert_eq!(result.body["data"][0]["id"], 1);
    assert_eq!(result.body["data"][1]["id"], 2);
}

#[tokio::test]
async fn login_hashes_password_with_md5() {
    let (base, captured) = start_mock(
        json!({"code": 200, "profile": {"userId": 1}}).to_string(),
        None,
    )
    .await;
    let client = NcmClient::new(temp_dir(), true).unwrap();
    let p = params(&[
        ("email", "a@b.c"),
        ("password", "secret"),
        ("domain", &base),
    ]);
    let result = dispatch(&client, "/login", &p).await.unwrap().unwrap();
    assert!(result.body["cookie"].is_string());
    let cap = captured.lock().unwrap();
    assert_eq!(cap[0].path, "/eapi/w/login");
}

#[tokio::test]
async fn cellphone_login_returns_session_cookies() {
    let (base, captured) = start_mock(
        json!({"code": 200, "profile": {"userId": 1, "nickname": "u"}}).to_string(),
        Some("MUSIC_U=session; Domain=.music.163.com; Path=/; HTTPOnly".to_string()),
    )
    .await;
    let client = NcmClient::new(temp_dir(), true).unwrap();
    let p = params(&[
        ("phone", "13800138000"),
        ("md5_password", "5ebe2294ecd0e0f08eab7690d2a6ee69"),
        ("countrycode", "86"),
        ("domain", &base),
    ]);
    let resp = dispatch(&client, "/login/cellphone", &p)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(resp.cookies, vec!["MUSIC_U=session; Path=/; HTTPOnly"]);
    let body_cookie = resp.body["cookie"].as_str().unwrap();
    assert!(body_cookie.contains("MUSIC_U=session"), "{body_cookie}");
    let cap = captured.lock().unwrap();
    assert_eq!(cap[0].path, "/weapi/w/login/cellphone");
}

#[test]
fn qr_create_returns_data_url() {
    let client = NcmClient::new(temp_dir(), true).unwrap();
    let p = params(&[("key", "abc"), ("qrimg", "true")]);
    let result = tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(dispatch(&client, "/login/qr/create", &p))
        .unwrap()
        .unwrap();
    let data = &result.body["data"];
    assert_eq!(data["qrurl"], "https://music.163.com/login?codekey=abc");
    assert!(
        data["qrimg"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,")
    );
}

#[tokio::test]
async fn eapi_encrypted_response_is_decrypted() {
    // Fixture generated from Node's util/crypto.js behaviour (see ncm-crypto).
    let golden: Value =
        serde_json::from_str(include_str!("../../ncm-crypto/tests/fixtures/golden.json")).unwrap();
    let hex = golden["eapiResp"]["hex"].as_str().unwrap().to_string();
    let (base, _) = start_mock(hex, None).await;
    let client = NcmClient::new(temp_dir(), true).unwrap();
    let p = params(&[("e_r", "true"), ("domain", &base), ("uid", "1")]);
    // /likelist uses eapi and respects e_r.
    let result = dispatch(&client, "/likelist", &p).await.unwrap().unwrap();
    assert_eq!(result.body["code"], 200);
    assert_eq!(result.body["result"]["songs"][0]["name"], "七里香");
}

#[tokio::test]
async fn weapi_requests_forward_login_cookies_upstream() {
    // Regression: `/user/account` and the password logins are weapi. The
    // browser's `MUSIC_U` used to be dropped for weapi, so NetEase saw every
    // request as anonymous and the app logged the user straight back out.
    let (base, captured) = start_mock(json!({"code": 200}).to_string(), None).await;
    let client = NcmClient::new(temp_dir(), true).unwrap();
    let p = params(&[
        ("timestamp", "1"),
        ("domain", &base),
        ("cookie", "MUSIC_U=abc; __csrf=xyz"),
    ]);
    dispatch(&client, "/user/account", &p)
        .await
        .unwrap()
        .unwrap();
    let cap = captured.lock().unwrap();
    assert_eq!(cap[0].path, "/weapi/nuser/account/get");
    let cookie_header = cap[0]
        .headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("cookie"))
        .map(|(_, v)| v.clone())
        .expect("weapi request must carry a Cookie header");
    assert!(cookie_header.contains("MUSIC_U=abc"), "{cookie_header}");
    assert!(cookie_header.contains("__csrf=xyz"), "{cookie_header}");
}

#[tokio::test]
async fn eapi_probe_captures_nmtid_and_reuses_it() {
    let (base, captured) = start_mock(
        json!({"code": 200}).to_string(),
        Some("NMTID=00OCAPTURED; Max-Age=1; Path=/".to_string()),
    )
    .await;
    let client = NcmClient::new(temp_dir(), true).unwrap();
    let p = params(&[("uid", "1"), ("domain", &base)]);
    dispatch(&client, "/likelist", &p).await.unwrap().unwrap();
    dispatch(&client, "/likelist", &p).await.unwrap().unwrap();
    let cap = captured.lock().unwrap();
    assert_eq!(cap.len(), 2);
    let cookie_header = |i: usize| {
        cap[i]
            .headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("cookie"))
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    // First request is the probe: it must go out without any NMTID so NetEase
    // issues one. The second request reuses the server-issued value.
    assert!(
        !cookie_header(0).contains("NMTID="),
        "probe must not send a fabricated NMTID: {}",
        cookie_header(0)
    );
    assert!(
        cookie_header(1).contains("NMTID=00OCAPTURED"),
        "{}",
        cookie_header(1)
    );
    // The captured value is preferred over a freshly generated one.
    assert_eq!(client.nmtid_value(), "00OCAPTURED");
}

#[test]
fn supported_routes_are_stable() {
    assert_eq!(ncm_api::SUPPORTED_ROUTES.len(), 81);
}
