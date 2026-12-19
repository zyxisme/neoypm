use axum::{
    Router,
    body::Body,
    extract::{OriginalUri, State},
    http::{HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{any, get},
};
use clap::Parser;
use rust_embed::RustEmbed;
use serde_json::{Map, Value, json};
use std::net::SocketAddr;
use std::sync::Arc;

mod tls;

#[derive(RustEmbed)]
#[folder = "$CARGO_MANIFEST_DIR/../web/dist"]
struct Assets;

/// Version embedded at compile time from NEOYPM_VERSION or the git tag.
const VERSION: &str = env!("NEOYPM_VERSION");

#[derive(Parser, Debug, Clone)]
#[command(
    name = "neoypm",
    version = VERSION,
    about = "NeoYPM + NetEase Cloud Music API (Rust)"
)]
struct Args {
    /// Listen port
    #[arg(short = 'p', long, env = "NEOYPM_PORT", default_value_t = 3000)]
    port: u16,
    /// Listen host
    #[arg(long, env = "NEOYPM_HOST", default_value = "0.0.0.0")]
    host: String,
    /// Directory for anonymous_token / device_id state
    #[arg(long, env = "NEOYPM_DATA_DIR", default_value = "./data")]
    data_dir: String,
    /// Allow clients to override upstream domain/proxy via query params (unsafe)
    #[arg(long, env = "NEOYPM_ALLOW_CLIENT_OVERRIDES", action = clap::ArgAction::SetTrue)]
    allow_client_overrides: bool,
    /// Serve frontend from this directory instead of embedded assets (dev only)
    #[arg(long, env = "NEOYPM_DIST_DIR")]
    dist_dir: Option<String>,
    /// Skip fetching the anonymous token on startup
    #[arg(long, env = "NEOYPM_NO_BOOTSTRAP", action = clap::ArgAction::SetTrue)]
    no_bootstrap: bool,
    /// TLS certificate chain file in PEM format (enables native HTTPS)
    #[arg(long, env = "NEOYPM_TLS_CERT")]
    tls_cert: Option<String>,
    /// TLS private key file in PEM format (required with --tls-cert)
    #[arg(long, env = "NEOYPM_TLS_KEY")]
    tls_key: Option<String>,
}

#[derive(Clone)]
struct AppState {
    client: Arc<ncm_api::NcmClient>,
    dist_dir: Option<Arc<std::path::PathBuf>>,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,reqwest=warn".into()),
        )
        .init();
    let args = Args::parse();
    let tls_config = match (&args.tls_cert, &args.tls_key) {
        (Some(cert), Some(key)) => Some(tls::load_server_config(
            std::path::Path::new(cert),
            std::path::Path::new(key),
        )?),
        (None, None) => None,
        _ => anyhow::bail!("--tls-cert 与 --tls-key 必须同时提供"),
    };
    let client = ncm_api::NcmClient::new(&args.data_dir, args.allow_client_overrides)?;
    if args.allow_client_overrides {
        tracing::warn!("--allow-client-overrides 已启用：客户端可通过 domain/proxy 指定上游");
    }
    if !args.no_bootstrap {
        match tokio::time::timeout(
            std::time::Duration::from_secs(10),
            client.bootstrap_anonymous_token(),
        )
        .await
        {
            Ok(()) => {}
            Err(_) => tracing::warn!("匿名 token 初始化超时，将在后台继续"),
        }
    }
    let state = AppState {
        client: Arc::new(client),
        dist_dir: args.dist_dir.map(|d| Arc::new(std::path::PathBuf::from(d))),
    };

    let app = build_router(state);

    let addr: SocketAddr = format!("{}:{}", args.host, args.port).parse()?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    let scheme = if tls_config.is_some() {
        "https"
    } else {
        "http"
    };
    tracing::info!("NeoYPM 已启动: {scheme}://{addr}");
    if let Some(config) = tls_config {
        let listener = tls::TlsListener::new(listener, config);
        axum::serve(listener, app)
            .with_graceful_shutdown(shutdown_signal())
            .await?;
    } else {
        axum::serve(listener, app)
            .with_graceful_shutdown(shutdown_signal())
            .await?;
    }
    Ok(())
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}

fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/api/health", get(health))
        .route("/api/{*path}", any(api_entry))
        .route("/api", any(api_root))
        .route("/{*path}", get(spa_entry))
        .route("/", get(spa_entry))
        .with_state(state)
}

async fn health() -> impl IntoResponse {
    axum::Json(json!({
        "status": "ok",
        "service": "neoypm",
        "version": VERSION,
        "endpoints": ncm_api::SUPPORTED_ROUTES.len(),
    }))
}

fn parse_urlencoded(raw: &str) -> Map<String, Value> {
    let mut map = Map::new();
    for (k, v) in url::form_urlencoded::parse(raw.as_bytes()) {
        map.insert(k.into_owned(), Value::String(v.into_owned()));
    }
    map
}

fn json_scalar_to_string(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        Value::Bool(b) => Some(b.to_string()),
        Value::Number(n) => Some(n.to_string()),
        other => Some(other.to_string()),
    }
}

async fn build_params(req: axum::extract::Request) -> ncm_api::Params {
    let mut map = Map::new();
    if let Some(query) = req.uri().query() {
        map = parse_urlencoded(query);
    }
    let headers = req.headers().clone();
    let method = req.method().clone();
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    if method != Method::GET && method != Method::HEAD {
        let body = axum::body::to_bytes(req.into_body(), 16 * 1024 * 1024)
            .await
            .unwrap_or_default();
        if content_type.contains("application/json") {
            if let Ok(Value::Object(body_map)) = serde_json::from_slice::<Value>(&body) {
                for (k, v) in body_map {
                    if let Some(s) = json_scalar_to_string(&v) {
                        map.insert(k, Value::String(s));
                    }
                }
            }
        } else {
            let text = String::from_utf8_lossy(&body);
            for (k, v) in parse_urlencoded(text.trim()) {
                map.insert(k, v);
            }
        }
    }
    // Mirror the reference server injecting the client IP: honour a reverse
    // proxy's X-Real-IP / X-Forwarded-For unless the caller passed realIP.
    let has_real_ip = map
        .get("realIP")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.trim().is_empty());
    if !has_real_ip
        && let Some(ip) = headers
            .get("x-real-ip")
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                headers
                    .get("x-forwarded-for")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.split(',').next())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            })
    {
        map.insert("realIP".to_string(), Value::String(ip.to_string()));
    }
    // Incoming Cookie header is passed separately; an explicit `cookie` param wins.
    let cookie_header = headers
        .get(header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    map.insert(
        "__incoming_cookie".to_string(),
        Value::String(cookie_header),
    );
    ncm_api::Params::new(map)
}

fn json_response(status: StatusCode, body: &Value, cookies: &[String]) -> Response {
    let mut response = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/json; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from(serde_json::to_vec(body).unwrap_or_default()))
        .unwrap();
    let hdrs = response.headers_mut();
    for cookie in cookies {
        if let Ok(val) = HeaderValue::from_str(cookie) {
            hdrs.append(header::SET_COOKIE, val);
        }
    }
    response
}

fn ncm_to_response(outcome: ncm_api::ApiResult, no_cookie: bool) -> Response {
    let (status, mut body, cookies) = match outcome {
        Ok(resp) => (resp.status, resp.body, resp.cookies),
        Err(resp) => {
            let mut body = resp.body;
            if body
                .get("code")
                .map(|c| c.as_i64() == Some(301) || c.as_str() == Some("301"))
                == Some(true)
                && let Some(obj) = body.as_object_mut()
            {
                obj.insert("msg".into(), Value::String("需要登录".into()));
            }
            (resp.status, body, resp.cookies)
        }
    };
    if let Some(code) = body.get("code").and_then(|c| c.as_i64())
        && code == 301
        && let Some(obj) = body.as_object_mut()
    {
        obj.insert("msg".into(), Value::String("需要登录".into()));
    }
    let status = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let cookies = if no_cookie { Vec::new() } else { cookies };
    json_response(status, &body, &cookies)
}

async fn api_entry(
    State(state): State<AppState>,
    OriginalUri(uri): OriginalUri,
    req: axum::extract::Request,
) -> Response {
    let path = uri.path().to_string();
    let route = path.strip_prefix("/api").unwrap_or(&path).to_string();
    let route = if route.is_empty() {
        "/".to_string()
    } else {
        route
    };
    let no_cookie = req
        .uri()
        .query()
        .map(|q| {
            url::form_urlencoded::parse(q.as_bytes()).any(|(k, v)| k == "noCookie" && v == "true")
        })
        .unwrap_or(false);
    if route == "/health" {
        return axum::Json(ncm_api::is_supported("/health")).into_response();
    }
    let params = build_params(req).await;
    match ncm_api::endpoints::dispatch(&state.client, &route, &params).await {
        Some(result) => ncm_to_response(result, no_cookie),
        None => json_response(
            StatusCode::NOT_IMPLEMENTED,
            &json!({
                "code": 501,
                "msg": format!("该接口暂未实现: {route}"),
                "supported": false,
                "route": route
            }),
            &[],
        ),
    }
}

async fn api_root() -> Response {
    json_response(
        StatusCode::NOT_FOUND,
        &json!({"code": 404, "msg": "请指定接口路径，例如 /api/search?keywords=晴天"}),
        &[],
    )
}

fn read_asset(state: &AppState, path: &str) -> Option<(Vec<u8>, String)> {
    let clean = path.trim_start_matches('/');
    let clean = if clean.is_empty() {
        "index.html"
    } else {
        clean
    };
    if let Some(dir) = &state.dist_dir {
        let file = dir.join(clean);
        if file.is_file() {
            let bytes = std::fs::read(&file).ok()?;
            let mime = mime_guess::from_path(&file)
                .first_or_octet_stream()
                .to_string();
            return Some((bytes, mime));
        }
        return None;
    }
    let asset = Assets::get(clean)?;
    let mime = mime_guess::from_path(clean)
        .first_or_octet_stream()
        .to_string();
    Some((asset.data.into_owned(), mime))
}

async fn spa_entry(State(state): State<AppState>, OriginalUri(uri): OriginalUri) -> Response {
    let path = uri.path().to_string();
    if path.starts_with("/api") {
        return api_root().await;
    }
    // Serve existing static asset if present.
    if let Some((bytes, mime)) = read_asset(&state, &path) {
        // Only content-versioned URLs may be cached immutably. Unversioned
        // WASM must be revalidated, otherwise an upgrade can mix old WASM with
        // the new JS glue.
        let versioned = uri
            .query()
            .is_some_and(|q| q.split('&').any(|kv| kv.starts_with("v=")));
        let cache = if path.starts_with("/assets/") || (path.ends_with(".wasm") && versioned) {
            "public, max-age=31536000, immutable"
        } else {
            "no-cache"
        };
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, mime)
            .header(header::CACHE_CONTROL, cache)
            .body(Body::from(bytes))
            .unwrap();
    }
    // SPA history fallback for routes without a file extension.
    if std::path::Path::new(&path).extension().is_none()
        && let Some((bytes, _)) = read_asset(&state, "/index.html")
    {
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
            .header(header::CACHE_CONTROL, "no-cache")
            .body(Body::from(bytes))
            .unwrap();
    }
    Response::builder()
        .status(StatusCode::NOT_FOUND)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(Body::from("Not Found"))
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    fn test_state() -> AppState {
        let dir = std::env::temp_dir().join(format!(
            "neoypm-http-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let client = ncm_api::NcmClient::new(dir, false).unwrap();
        AppState {
            client: Arc::new(client),
            dist_dir: None,
        }
    }

    async fn get_json(app: Router, path: &str) -> (StatusCode, Value) {
        let response = app
            .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[tokio::test]
    async fn health_reports_supported_endpoints() {
        let (status, body) = get_json(build_router(test_state()), "/api/health").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["status"], "ok");
        assert_eq!(
            body["endpoints"].as_u64().unwrap() as usize,
            ncm_api::SUPPORTED_ROUTES.len()
        );
    }

    #[tokio::test]
    async fn unknown_api_returns_501_json() {
        let (status, body) = get_json(build_router(test_state()), "/api/does/not/exist").await;
        assert_eq!(status, StatusCode::NOT_IMPLEMENTED);
        assert_eq!(body["code"], 501);
        assert_eq!(body["supported"], false);
    }

    #[tokio::test]
    async fn spa_fallback_serves_index_html() {
        let response = build_router(test_state())
            .oneshot(
                Request::builder()
                    .uri("/playlist/12345")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert!(
            response
                .headers()
                .get(header::CONTENT_TYPE)
                .unwrap()
                .to_str()
                .unwrap()
                .contains("text/html")
        );
    }

    #[tokio::test]
    async fn static_assets_are_embedded() {
        for (path, expected) in [
            ("/styles.css", "text/css"),
            ("/neoypm.js", "javascript"),
            ("/neoypm_bg.wasm", "wasm"),
            ("/manifest.webmanifest", "manifest"),
        ] {
            let response = build_router(test_state())
                .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK, "{path}");
            let ctype = response
                .headers()
                .get(header::CONTENT_TYPE)
                .unwrap()
                .to_str()
                .unwrap()
                .to_string();
            assert!(ctype.contains(expected), "{path}: {ctype}");
        }
    }

    #[tokio::test]
    async fn qr_create_works_without_upstream() {
        let (status, body) = get_json(
            build_router(test_state()),
            "/api/login/qr/create?key=abc&qrimg=true",
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body["data"]["qrurl"],
            "https://music.163.com/login?codekey=abc"
        );
        assert!(
            body["data"]["qrimg"]
                .as_str()
                .unwrap()
                .starts_with("data:image/png;base64,")
        );
    }

    #[tokio::test]
    async fn post_json_body_params_are_accepted() {
        let request = Request::builder()
            .method("POST")
            .uri("/api/does/not/exist")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(r#"{"foo":"bar"}"#))
            .unwrap();
        let response = build_router(test_state()).oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
    }

    #[tokio::test]
    async fn real_ip_headers_are_forwarded() {
        let request = Request::builder()
            .uri("/api/search?keywords=x")
            .header("x-real-ip", "203.0.113.9")
            .body(Body::empty())
            .unwrap();
        let params = build_params(request).await;
        assert_eq!(params.opt("realIP").as_deref(), Some("203.0.113.9"));

        let request = Request::builder()
            .uri("/api/search?keywords=x")
            .header("x-forwarded-for", "198.51.100.7, 10.0.0.1")
            .body(Body::empty())
            .unwrap();
        let params = build_params(request).await;
        assert_eq!(params.opt("realIP").as_deref(), Some("198.51.100.7"));

        let request = Request::builder()
            .uri("/api/search?keywords=x&realIP=192.0.2.1")
            .header("x-real-ip", "203.0.113.9")
            .body(Body::empty())
            .unwrap();
        let params = build_params(request).await;
        assert_eq!(params.opt("realIP").as_deref(), Some("192.0.2.1"));
    }
}
