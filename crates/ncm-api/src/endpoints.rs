//! Endpoint handlers ported from `module/*.js`.

use crate::client::{ApiResult, CL_DOMAIN, CryptoKind, NcmClient, NcmResponse, RequestOptions};
use crate::params::Params;
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use md5::{Digest, Md5};
use qrcode::QrCode;
use serde_json::{Map, Value, json};

fn md5_hex(input: &str) -> String {
    let mut h = Md5::new();
    h.update(input.as_bytes());
    hex::encode(h.finalize())
}

fn str_val(s: impl Into<String>) -> Value {
    Value::String(s.into())
}

fn num_val(n: i64) -> Value {
    Value::Number(n.into())
}

fn insert_if_some(map: &mut Map<String, Value>, key: &str, value: Option<String>) {
    if let Some(v) = value
        && !v.is_empty()
    {
        map.insert(key.to_string(), str_val(v));
    }
}

async fn forward(
    client: &NcmClient,
    params: &Params,
    crypto: Option<CryptoKind>,
    uri: impl AsRef<str>,
    data: Value,
) -> ApiResult {
    let options = client.options_from_params(params, crypto);
    client.send(uri.as_ref(), data, options).await
}

fn rename_avatar_key(body: Value) -> Value {
    match serde_json::to_string(&body) {
        Ok(text) => {
            let replaced = text.replace("avatarImgId_str", "avatarImgIdStr");
            serde_json::from_str(&replaced).unwrap_or(body)
        }
        Err(_) => body,
    }
}

fn attach_cookie_string(mut resp: NcmResponse) -> NcmResponse {
    let cookie = resp.cookies.join(";");
    if let Some(obj) = resp.body.as_object_mut() {
        obj.insert("cookie".to_string(), str_val(cookie));
    }
    resp
}

/// Dispatch a route (path after the `/api` prefix) to its handler.
/// Returns `None` when the route is not implemented yet.
pub async fn dispatch(client: &NcmClient, route: &str, params: &Params) -> Option<ApiResult> {
    let result = match route {
        // ---- album ----
        "/album" => {
            let id = match params.req("id") {
                Ok(v) => v,
                Err(e) => return Some(Err(NcmResponse::error(400, 400, e))),
            };
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                format!("/api/v1/album/{id}"),
                json!({}),
            )
            .await
        }
        "/album/detail/dynamic" => {
            let mut data = Map::new();
            insert_if_some(&mut data, "id", params.opt("id"));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/album/detail/dynamic",
                Value::Object(data),
            )
            .await
        }
        "/album/new" => {
            let mut data = Map::new();
            data.insert("limit".into(), str_val(params.str_or("limit", "30")));
            data.insert("offset".into(), str_val(params.str_or("offset", "0")));
            data.insert("total".into(), Value::Bool(true));
            data.insert("area".into(), str_val(params.str_or("area", "ALL")));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/album/new",
                Value::Object(data),
            )
            .await
        }
        "/album/sub" => {
            let t = if params.opt("t").as_deref() == Some("1") {
                "sub"
            } else {
                "unsub"
            };
            let mut data = Map::new();
            insert_if_some(&mut data, "id", params.opt("id"));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                format!("/api/album/{t}"),
                Value::Object(data),
            )
            .await
        }
        "/album/sublist" => {
            let mut data = Map::new();
            data.insert("limit".into(), str_val(params.str_or("limit", "25")));
            data.insert("offset".into(), str_val(params.str_or("offset", "0")));
            data.insert("total".into(), Value::Bool(true));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/album/sublist",
                Value::Object(data),
            )
            .await
        }
        // ---- artist ----
        "/artist/album" => {
            let id = match params.req("id") {
                Ok(v) => v,
                Err(e) => return Some(Err(NcmResponse::error(400, 400, e))),
            };
            let mut data = Map::new();
            data.insert("limit".into(), str_val(params.str_or("limit", "30")));
            data.insert("offset".into(), str_val(params.str_or("offset", "0")));
            data.insert("total".into(), Value::Bool(true));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                format!("/api/artist/albums/{id}"),
                Value::Object(data),
            )
            .await
        }
        "/artist/mv" => {
            let mut data = Map::new();
            insert_if_some(&mut data, "artistId", params.opt("id"));
            insert_if_some(&mut data, "limit", params.opt("limit"));
            insert_if_some(&mut data, "offset", params.opt("offset"));
            data.insert("total".into(), Value::Bool(true));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/artist/mvs",
                Value::Object(data),
            )
            .await
        }
        "/artists" => {
            let id = match params.req("id") {
                Ok(v) => v,
                Err(e) => return Some(Err(NcmResponse::error(400, 400, e))),
            };
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                format!("/api/v1/artist/{id}"),
                json!({}),
            )
            .await
        }
        "/artist/sub" => {
            let t = if params.opt("t").as_deref() == Some("1") {
                "sub"
            } else {
                "unsub"
            };
            let id = match params.req("id") {
                Ok(v) => v,
                Err(e) => return Some(Err(NcmResponse::error(400, 400, e))),
            };
            let mut data = Map::new();
            data.insert("artistId".into(), str_val(id.clone()));
            data.insert("artistIds".into(), str_val(format!("[{id}]")));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                format!("/api/artist/{t}"),
                Value::Object(data),
            )
            .await
        }
        "/artist/sublist" => {
            let mut data = Map::new();
            data.insert("limit".into(), str_val(params.str_or("limit", "25")));
            data.insert("offset".into(), str_val(params.str_or("offset", "0")));
            data.insert("total".into(), Value::Bool(true));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/artist/sublist",
                Value::Object(data),
            )
            .await
        }
        // ---- auth / account ----
        "/daily_signin" => {
            let mut data = Map::new();
            data.insert("type".into(), str_val(params.str_or("type", "0")));
            forward(
                client,
                params,
                None,
                "/api/point/dailyTask",
                Value::Object(data),
            )
            .await
        }
        "/fm_trash" => {
            let mut data = Map::new();
            insert_if_some(&mut data, "songId", params.opt("id"));
            data.insert("alg".into(), str_val("RT"));
            data.insert("time".into(), str_val(params.str_or("time", "25")));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/radio/trash/add",
                Value::Object(data),
            )
            .await
        }
        "/like" => {
            let mut data = Map::new();
            data.insert("alg".into(), str_val("itembased"));
            insert_if_some(&mut data, "trackId", params.opt("id"));
            data.insert(
                "like".into(),
                Value::Bool(params.opt("like").as_deref() != Some("false")),
            );
            data.insert("time".into(), str_val("3"));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/radio/like",
                Value::Object(data),
            )
            .await
        }
        "/likelist" => {
            let mut data = Map::new();
            insert_if_some(&mut data, "uid", params.opt("uid"));
            forward(
                client,
                params,
                None,
                "/api/song/like/get",
                Value::Object(data),
            )
            .await
        }
        "/login" => {
            let mut data = Map::new();
            data.insert("type".into(), str_val("0"));
            data.insert("https".into(), str_val("true"));
            insert_if_some(&mut data, "username", params.opt("email"));
            let password = params
                .opt("md5_password")
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| md5_hex(&params.opt("password").unwrap_or_default()));
            data.insert("password".into(), str_val(password));
            data.insert("rememberLogin".into(), str_val("true"));
            match forward(client, params, None, "/api/w/login", Value::Object(data)).await {
                Ok(mut resp) => {
                    if resp.body.get("code").and_then(|v| v.as_i64()) == Some(502) {
                        Ok(NcmResponse::ok(json!({
                            "msg": "账号或密码错误",
                            "code": 502,
                            "message": "账号或密码错误"
                        })))
                    } else {
                        resp.body = rename_avatar_key(resp.body);
                        Ok(attach_cookie_string(resp))
                    }
                }
                Err(resp) => {
                    if resp.body.get("code").and_then(|v| v.as_i64()) == Some(502) {
                        Ok(NcmResponse::ok(json!({
                            "msg": "账号或密码错误",
                            "code": 502,
                            "message": "账号或密码错误"
                        })))
                    } else {
                        Err(resp)
                    }
                }
            }
        }
        "/login/cellphone" => {
            let mut data = Map::new();
            data.insert("type".into(), str_val("1"));
            data.insert("https".into(), str_val("true"));
            insert_if_some(&mut data, "phone", params.opt("phone"));
            data.insert(
                "countrycode".into(),
                str_val(params.str_or("countrycode", "86")),
            );
            if let Some(captcha) = params.opt("captcha").filter(|s| !s.is_empty()) {
                data.insert("captcha".into(), str_val(captcha.clone()));
                data.insert("captcha".into(), str_val(captcha));
            } else {
                let password = params
                    .opt("md5_password")
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| md5_hex(&params.opt("password").unwrap_or_default()));
                data.insert("password".into(), str_val(password));
            }
            data.insert("remember".into(), str_val("true"));
            data.insert("secureCaptcha".into(), str_val(params.str_or("sca", "")));
            match forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/w/login/cellphone",
                Value::Object(data),
            )
            .await
            {
                Ok(mut resp) => {
                    resp.body = rename_avatar_key(resp.body);
                    Ok(attach_cookie_string(resp))
                }
                Err(resp) => Err(resp),
            }
        }
        "/login/refresh" => {
            match forward(client, params, None, "/api/login/token/refresh", json!({})).await {
                Ok(resp) => Ok(attach_cookie_string(resp)),
                Err(e) => Err(e),
            }
        }
        "/login/qr/key" => {
            let data = json!({"type": 3});
            match forward(client, params, None, "/api/login/qrcode/unikey", data).await {
                Ok(resp) => Ok(NcmResponse {
                    status: 200,
                    body: json!({"data": resp.body, "code": 200}),
                    cookies: resp.cookies,
                    redirect_url: None,
                }),
                Err(resp) => Ok(NcmResponse {
                    status: 200,
                    body: json!({"data": resp.body, "code": 200}),
                    cookies: resp.cookies,
                    redirect_url: None,
                }),
            }
        }
        "/login/qr/create" => qr_create(params),
        "/login/qr/check" => {
            let mut data = Map::new();
            insert_if_some(&mut data, "key", params.opt("key"));
            data.insert("type".into(), num_val(3));
            let options = client.options_from_params(params, None);
            match client
                .send(
                    "/api/login/qrcode/client/login",
                    Value::Object(data),
                    options,
                )
                .await
            {
                Ok(resp) | Err(resp) => {
                    let mut body = resp.body.clone();
                    if let Some(obj) = body.as_object_mut() {
                        obj.insert("cookie".into(), str_val(resp.cookies.join(";")));
                    }
                    Ok(NcmResponse {
                        status: 200,
                        body,
                        cookies: resp.cookies,
                        redirect_url: None,
                    })
                }
            }
        }
        "/logout" => {
            let mut result = forward(client, params, None, "/api/logout", json!({})).await;
            // Always expire the session cookies locally even if the upstream
            // call fails. HttpOnly cookies set by upstream cannot be removed
            // by frontend JavaScript, so the server must send clearing headers.
            let clearing = [
                "MUSIC_U=; Max-Age=0; Expires=Thu, 01 Jan 1970 00:00:00 GMT; Path=/",
                "__csrf=; Max-Age=0; Expires=Thu, 01 Jan 1970 00:00:00 GMT; Path=/",
                "NMTID=; Max-Age=0; Expires=Thu, 01 Jan 1970 00:00:00 GMT; Path=/",
            ];
            match &mut result {
                Ok(resp) | Err(resp) => {
                    resp.cookies
                        .extend(clearing.iter().map(|cookie| cookie.to_string()));
                }
            }
            result
        }
        // ---- track / lyric / mv ----
        "/lyric" => {
            let mut data = Map::new();
            insert_if_some(&mut data, "id", params.opt("id"));
            data.insert("tv".into(), num_val(-1));
            data.insert("lv".into(), num_val(-1));
            data.insert("rv".into(), num_val(-1));
            data.insert("kv".into(), num_val(-1));
            data.insert("_nmclfl".into(), num_val(1));
            forward(client, params, None, "/api/song/lyric", Value::Object(data)).await
        }
        "/mv/detail" => {
            let mut data = Map::new();
            insert_if_some(
                &mut data,
                "id",
                params.opt("mvid").or_else(|| params.opt("id")),
            );
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/v1/mv/detail",
                Value::Object(data),
            )
            .await
        }
        "/mv/sub" => {
            let t = if params.opt("t").as_deref() == Some("1") {
                "sub"
            } else {
                "unsub"
            };
            let mvid = params
                .req("mvid")
                .or_else(|_| params.req("id"))
                .unwrap_or_default();
            let mut data = Map::new();
            data.insert("mvId".into(), str_val(mvid.clone()));
            data.insert("mvIds".into(), str_val(format!("[\"{mvid}\"]")));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                format!("/api/mv/{t}"),
                Value::Object(data),
            )
            .await
        }
        "/mv/sublist" => {
            let mut data = Map::new();
            data.insert("limit".into(), str_val(params.str_or("limit", "25")));
            data.insert("offset".into(), str_val(params.str_or("offset", "0")));
            data.insert("total".into(), Value::Bool(true));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/cloudvideo/allvideo/sublist",
                Value::Object(data),
            )
            .await
        }
        "/mv/url" => {
            let mut data = Map::new();
            insert_if_some(&mut data, "id", params.opt("id"));
            data.insert("r".into(), str_val(params.str_or("r", "1080")));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/song/enhance/play/mv/url",
                Value::Object(data),
            )
            .await
        }
        // ---- discovery ----
        "/personal_fm" => {
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/v1/radio/get",
                json!({}),
            )
            .await
        }
        "/personalized" => {
            let mut data = Map::new();
            data.insert("limit".into(), str_val(params.str_or("limit", "30")));
            data.insert("total".into(), Value::Bool(true));
            data.insert("n".into(), num_val(1000));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/personalized/playlist",
                Value::Object(data),
            )
            .await
        }
        "/recommend/resource" => {
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/v1/discovery/recommend/resource",
                json!({}),
            )
            .await
        }
        "/recommend/songs" => {
            let mut data = Map::new();
            insert_if_some(&mut data, "afresh", params.opt("afresh"));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/v3/discovery/recommend/songs",
                Value::Object(data),
            )
            .await
        }
        "/scrobble" => scrobble(client, params).await,
        "/search" => {
            if params.opt("type").as_deref() == Some("2000") {
                let mut data = Map::new();
                insert_if_some(&mut data, "keyword", params.opt("keywords"));
                data.insert("scene".into(), str_val("normal"));
                data.insert("limit".into(), str_val(params.str_or("limit", "30")));
                data.insert("offset".into(), str_val(params.str_or("offset", "0")));
                forward(
                    client,
                    params,
                    None,
                    "/api/search/voice/get",
                    Value::Object(data),
                )
                .await
            } else {
                let mut data = Map::new();
                insert_if_some(&mut data, "s", params.opt("keywords"));
                data.insert("type".into(), str_val(params.str_or("type", "1")));
                data.insert("limit".into(), str_val(params.str_or("limit", "30")));
                data.insert("offset".into(), str_val(params.str_or("offset", "0")));
                forward(client, params, None, "/api/search/get", Value::Object(data)).await
            }
        }
        "/simi/artist" => {
            let mut data = Map::new();
            insert_if_some(&mut data, "artistid", params.opt("id"));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/discovery/simiArtist",
                Value::Object(data),
            )
            .await
        }
        "/simi/mv" => {
            let mut data = Map::new();
            insert_if_some(
                &mut data,
                "mvid",
                params.opt("mvid").or_else(|| params.opt("id")),
            );
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/discovery/simiMV",
                Value::Object(data),
            )
            .await
        }
        "/song/detail" => {
            let ids = params.opt("ids").unwrap_or_default();
            let parts: Vec<String> = ids
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .map(|id| format!("{{\"id\":{id}}}"))
                .collect();
            let mut data = Map::new();
            data.insert("c".into(), str_val(format!("[{}]", parts.join(","))));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/v3/song/detail",
                Value::Object(data),
            )
            .await
        }
        "/song/url" => song_url(client, params).await,
        "/toplist" => forward(client, params, None, "/api/toplist", json!({})).await,
        "/toplist/artist" => {
            let mut data = Map::new();
            data.insert("type".into(), str_val(params.str_or("type", "1")));
            data.insert("limit".into(), num_val(100));
            data.insert("offset".into(), num_val(0));
            data.insert("total".into(), Value::Bool(true));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/toplist/artist",
                Value::Object(data),
            )
            .await
        }
        "/top/playlist" => {
            let mut data = Map::new();
            data.insert("cat".into(), str_val(params.str_or("cat", "全部")));
            data.insert("order".into(), str_val(params.str_or("order", "hot")));
            data.insert("limit".into(), str_val(params.str_or("limit", "50")));
            data.insert("offset".into(), str_val(params.str_or("offset", "0")));
            data.insert("total".into(), Value::Bool(true));
            match forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/playlist/list",
                Value::Object(data),
            )
            .await
            {
                Ok(mut resp) => {
                    resp.body = rename_avatar_key(resp.body);
                    Ok(resp)
                }
                Err(resp) => Err(resp),
            }
        }
        "/top/playlist/highquality" => {
            let mut data = Map::new();
            data.insert("cat".into(), str_val(params.str_or("cat", "全部")));
            data.insert("limit".into(), str_val(params.str_or("limit", "50")));
            data.insert("lasttime".into(), str_val(params.str_or("before", "0")));
            data.insert("total".into(), Value::Bool(true));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/playlist/highquality/list",
                Value::Object(data),
            )
            .await
        }
        "/top/song" => {
            let mut data = Map::new();
            data.insert("areaId".into(), str_val(params.str_or("type", "0")));
            data.insert("total".into(), Value::Bool(true));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/v1/discovery/new/songs",
                Value::Object(data),
            )
            .await
        }
        // ---- playlist ----
        "/playlist/catlist" => {
            forward(
                client,
                params,
                Some(CryptoKind::Eapi),
                "/api/playlist/catalogue",
                json!({}),
            )
            .await
        }
        "/playlist/create" => {
            let mut data = Map::new();
            insert_if_some(&mut data, "name", params.opt("name"));
            data.insert("privacy".into(), str_val(params.str_or("privacy", "0")));
            data.insert("type".into(), str_val(params.str_or("type", "NORMAL")));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/playlist/create",
                Value::Object(data),
            )
            .await
        }
        "/playlist/delete" => {
            let id = match params.req("id") {
                Ok(v) => v,
                Err(e) => return Some(Err(NcmResponse::error(400, 400, e))),
            };
            let mut data = Map::new();
            data.insert("ids".into(), str_val(format!("[{id}]")));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/playlist/remove",
                Value::Object(data),
            )
            .await
        }
        "/playlist/detail" => {
            let mut data = Map::new();
            insert_if_some(&mut data, "id", params.opt("id"));
            data.insert("n".into(), num_val(100000));
            data.insert("s".into(), str_val(params.str_or("s", "8")));
            forward(
                client,
                params,
                None,
                "/api/v6/playlist/detail",
                Value::Object(data),
            )
            .await
        }
        "/playlist/subscribe" => {
            let subscribe = params.opt("t").as_deref() == Some("1");
            let path = if subscribe {
                "subscribe"
            } else {
                "unsubscribe"
            };
            let mut data = Map::new();
            insert_if_some(&mut data, "id", params.opt("id"));
            forward(
                client,
                params,
                Some(CryptoKind::Eapi),
                format!("/api/playlist/{path}"),
                Value::Object(data),
            )
            .await
        }
        "/playlist/tracks" => playlist_tracks(client, params).await,
        "/playmode/intelligence/list" => {
            let mut data = Map::new();
            insert_if_some(&mut data, "songId", params.opt("id"));
            data.insert("type".into(), str_val("fromPlayOne"));
            insert_if_some(&mut data, "playlistId", params.opt("pid"));
            let start = params.opt("sid").or_else(|| params.opt("id"));
            insert_if_some(&mut data, "startMusicId", start);
            data.insert("count".into(), str_val(params.str_or("count", "1")));
            forward(
                client,
                params,
                None,
                "/api/playmode/intelligence/list",
                Value::Object(data),
            )
            .await
        }
        // ---- user ----
        "/user/account" => {
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/nuser/account/get",
                json!({}),
            )
            .await
        }
        "/user/cloud" => {
            let mut data = Map::new();
            data.insert("limit".into(), str_val(params.str_or("limit", "30")));
            data.insert("offset".into(), str_val(params.str_or("offset", "0")));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/v1/cloud/get",
                Value::Object(data),
            )
            .await
        }
        "/user/cloud/del" => {
            let mut data = Map::new();
            if let Some(id) = params.opt("id") {
                data.insert("songIds".into(), json!([id]));
            }
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/cloud/del",
                Value::Object(data),
            )
            .await
        }
        "/user/cloud/detail" => {
            let ids: Vec<String> = params
                .opt("id")
                .unwrap_or_default()
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect::<String>()
                .split(',')
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .collect();
            let mut data = Map::new();
            data.insert("songIds".into(), json!(ids));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/v1/cloud/get/byids",
                Value::Object(data),
            )
            .await
        }
        "/user/detail" => {
            let uid = match params.req("uid").or_else(|_| params.req("id")) {
                Ok(v) => v,
                Err(e) => return Some(Err(NcmResponse::error(400, 400, e))),
            };
            match forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                format!("/api/v1/user/detail/{uid}"),
                json!({}),
            )
            .await
            {
                Ok(mut resp) => {
                    resp.body = rename_avatar_key(resp.body);
                    Ok(resp)
                }
                Err(resp) => Err(resp),
            }
        }
        "/user/playlist" => {
            let mut data = Map::new();
            insert_if_some(&mut data, "uid", params.opt("uid"));
            data.insert("limit".into(), str_val(params.str_or("limit", "30")));
            data.insert("offset".into(), str_val(params.str_or("offset", "0")));
            data.insert("includeVideo".into(), Value::Bool(true));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/user/playlist",
                Value::Object(data),
            )
            .await
        }
        "/user/record" => {
            let mut data = Map::new();
            insert_if_some(&mut data, "uid", params.opt("uid"));
            data.insert("type".into(), str_val(params.str_or("type", "0")));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/v1/play/record",
                Value::Object(data),
            )
            .await
        }

        // ---- common public endpoints (phase 5) ----
        "/banner" => {
            let kind = params.str_or("type", "0");
            let client_type = match kind.as_str() {
                "1" => "android",
                "2" => "iphone",
                "3" => "ipad",
                _ => "pc",
            };
            forward(
                client,
                params,
                None,
                "/api/v2/banner/get",
                json!({"clientType": client_type}),
            )
            .await
        }
        "/cloudsearch" => {
            let mut data = Map::new();
            insert_if_some(&mut data, "s", params.opt("keywords"));
            data.insert("type".into(), str_val(params.str_or("type", "1")));
            data.insert("limit".into(), str_val(params.str_or("limit", "30")));
            data.insert("offset".into(), str_val(params.str_or("offset", "0")));
            data.insert("total".into(), Value::Bool(true));
            forward(
                client,
                params,
                None,
                "/api/cloudsearch/pc",
                Value::Object(data),
            )
            .await
        }
        "/search/hot" => {
            forward(
                client,
                params,
                None,
                "/api/search/hot",
                json!({"type": 1111}),
            )
            .await
        }
        "/search/suggest" => {
            let mut data = Map::new();
            insert_if_some(
                &mut data,
                "s",
                params.opt("keywords").or_else(|| params.opt("s")),
            );
            let kind = if params.opt("type").as_deref() == Some("mobile") {
                "keyword"
            } else {
                "web"
            };
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                format!("/api/search/suggest/{kind}"),
                Value::Object(data),
            )
            .await
        }
        "/comment/music" => {
            let id = match params.req("id") {
                Ok(v) => v,
                Err(e) => return Some(Err(NcmResponse::error(400, 400, e))),
            };
            let mut data = Map::new();
            data.insert("rid".into(), str_val(id.clone()));
            data.insert("limit".into(), str_val(params.str_or("limit", "20")));
            data.insert("offset".into(), str_val(params.str_or("offset", "0")));
            data.insert("beforeTime".into(), str_val(params.str_or("before", "0")));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                format!("/api/v1/resource/comments/R_SO_4_{id}"),
                Value::Object(data),
            )
            .await
        }
        "/comment/album" => {
            let id = match params.req("id") {
                Ok(v) => v,
                Err(e) => return Some(Err(NcmResponse::error(400, 400, e))),
            };
            let mut data = Map::new();
            data.insert("rid".into(), str_val(id.clone()));
            data.insert("limit".into(), str_val(params.str_or("limit", "20")));
            data.insert("offset".into(), str_val(params.str_or("offset", "0")));
            data.insert("beforeTime".into(), str_val(params.str_or("before", "0")));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                format!("/api/v1/resource/comments/R_AL_3_{id}"),
                Value::Object(data),
            )
            .await
        }
        "/comment/playlist" => {
            let id = match params.req("id") {
                Ok(v) => v,
                Err(e) => return Some(Err(NcmResponse::error(400, 400, e))),
            };
            let mut data = Map::new();
            data.insert("rid".into(), str_val(id.clone()));
            data.insert("limit".into(), str_val(params.str_or("limit", "20")));
            data.insert("offset".into(), str_val(params.str_or("offset", "0")));
            data.insert("beforeTime".into(), str_val(params.str_or("before", "0")));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                format!("/api/v1/resource/comments/A_PL_0_{id}"),
                Value::Object(data),
            )
            .await
        }
        "/comment/hot" => {
            let id = match params.req("id") {
                Ok(v) => v,
                Err(e) => return Some(Err(NcmResponse::error(400, 400, e))),
            };
            let prefix = resource_prefix(&params.str_or("type", "0"));
            let mut data = Map::new();
            data.insert("rid".into(), str_val(id.clone()));
            data.insert("limit".into(), str_val(params.str_or("limit", "20")));
            data.insert("offset".into(), str_val(params.str_or("offset", "0")));
            data.insert("beforeTime".into(), str_val(params.str_or("before", "0")));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                format!("/api/v1/resource/hotcomments/{prefix}{id}"),
                Value::Object(data),
            )
            .await
        }
        "/comment/like" => {
            let action = if params.opt("t").as_deref() == Some("1") {
                "like"
            } else {
                "unlike"
            };
            let id = params.req("id").unwrap_or_default();
            let prefix = resource_prefix(&params.str_or("type", "0"));
            let mut data = Map::new();
            data.insert("threadId".into(), str_val(format!("{prefix}{id}")));
            insert_if_some(&mut data, "commentId", params.opt("cid"));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                format!("/api/v1/comment/{action}"),
                Value::Object(data),
            )
            .await
        }
        "/artist/detail" => {
            let mut data = Map::new();
            insert_if_some(&mut data, "id", params.opt("id"));
            forward(
                client,
                params,
                None,
                "/api/artist/head/info/get",
                Value::Object(data),
            )
            .await
        }
        "/playlist/track/all" => playlist_track_all(client, params).await,
        "/personalized/newsong" => {
            let mut data = Map::new();
            data.insert("type".into(), str_val("recommend"));
            data.insert("limit".into(), str_val(params.str_or("limit", "10")));
            data.insert("areaId".into(), str_val(params.str_or("areaId", "0")));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/personalized/newsong",
                Value::Object(data),
            )
            .await
        }
        "/toplist/detail" => {
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/toplist/detail",
                json!({}),
            )
            .await
        }
        "/simi/song" => {
            let mut data = Map::new();
            insert_if_some(&mut data, "songid", params.opt("id"));
            data.insert("limit".into(), str_val(params.str_or("limit", "50")));
            data.insert("offset".into(), str_val(params.str_or("offset", "0")));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/v1/discovery/simiSong",
                Value::Object(data),
            )
            .await
        }
        "/simi/playlist" => {
            let mut data = Map::new();
            insert_if_some(&mut data, "songid", params.opt("id"));
            data.insert("limit".into(), str_val(params.str_or("limit", "50")));
            data.insert("offset".into(), str_val(params.str_or("offset", "0")));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/discovery/simiPlaylist",
                Value::Object(data),
            )
            .await
        }
        "/user/subcount" => {
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/subcount",
                json!({}),
            )
            .await
        }
        "/user/level" => {
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/user/level",
                json!({}),
            )
            .await
        }
        "/user/follows" => {
            let uid = match params.req("uid") {
                Ok(v) => v,
                Err(e) => return Some(Err(NcmResponse::error(400, 400, e))),
            };
            let mut data = Map::new();
            data.insert("offset".into(), str_val(params.str_or("offset", "0")));
            data.insert("limit".into(), str_val(params.str_or("limit", "30")));
            data.insert("order".into(), Value::Bool(true));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                format!("/api/user/getfollows/{uid}"),
                Value::Object(data),
            )
            .await
        }
        "/user/followeds" => {
            let uid = match params.req("uid") {
                Ok(v) => v,
                Err(e) => return Some(Err(NcmResponse::error(400, 400, e))),
            };
            let mut data = Map::new();
            data.insert("userId".into(), str_val(uid.clone()));
            data.insert("time".into(), str_val("0"));
            data.insert("limit".into(), str_val(params.str_or("limit", "20")));
            data.insert("offset".into(), str_val(params.str_or("offset", "0")));
            data.insert("getcounts".into(), str_val("true"));
            forward(
                client,
                params,
                None,
                format!("/api/user/getfolloweds/{uid}"),
                Value::Object(data),
            )
            .await
        }
        "/check/music" => check_music(client, params).await,
        "/top/artists" => {
            let mut data = Map::new();
            data.insert("limit".into(), str_val(params.str_or("limit", "50")));
            data.insert("offset".into(), str_val(params.str_or("offset", "0")));
            data.insert("total".into(), Value::Bool(true));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/artist/top",
                Value::Object(data),
            )
            .await
        }
        "/top/mv" => {
            let mut data = Map::new();
            data.insert("area".into(), str_val(params.str_or("area", "")));
            data.insert("limit".into(), str_val(params.str_or("limit", "30")));
            data.insert("offset".into(), str_val(params.str_or("offset", "0")));
            data.insert("total".into(), Value::Bool(true));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/mv/toplist",
                Value::Object(data),
            )
            .await
        }
        "/top/album" => {
            let (year, month) = current_year_month();
            let mut data = Map::new();
            data.insert("area".into(), str_val(params.str_or("area", "ALL")));
            data.insert("limit".into(), str_val(params.str_or("limit", "50")));
            data.insert("offset".into(), str_val(params.str_or("offset", "0")));
            data.insert("type".into(), str_val(params.str_or("type", "new")));
            data.insert(
                "year".into(),
                str_val(params.str_or("year", &year.to_string())),
            );
            data.insert(
                "month".into(),
                str_val(params.str_or("month", &month.to_string())),
            );
            data.insert("total".into(), Value::Bool(false));
            data.insert("rcmd".into(), Value::Bool(true));
            forward(
                client,
                params,
                Some(CryptoKind::Weapi),
                "/api/discovery/new/albums/area",
                Value::Object(data),
            )
            .await
        }
        "/mv/first" => {
            let mut data = Map::new();
            data.insert("area".into(), str_val(params.str_or("area", "")));
            data.insert("limit".into(), str_val(params.str_or("limit", "30")));
            data.insert("total".into(), Value::Bool(true));
            forward(client, params, None, "/api/mv/first", Value::Object(data)).await
        }
        "/mv/exclusive/rcmd" => {
            let mut data = Map::new();
            data.insert("offset".into(), str_val(params.str_or("offset", "0")));
            data.insert("limit".into(), str_val(params.str_or("limit", "30")));
            forward(
                client,
                params,
                None,
                "/api/mv/exclusive/rcmd",
                Value::Object(data),
            )
            .await
        }
        "/song/url/v1" => song_url_v1(client, params).await,
        _ => return None,
    };
    Some(result)
}

fn qr_create(params: &Params) -> ApiResult {
    let key = match params.req("key") {
        Ok(v) => v,
        Err(e) => return Err(NcmResponse::error(400, 400, e)),
    };
    let platform = params.str_or("platform", "pc");
    let mut url = format!("https://music.163.com/login?codekey={key}");
    if platform == "web" {
        let cookie = params.opt("cookie").unwrap_or_default();
        let device_id = crate::cookie::cookie_to_json(&cookie)
            .get("sDeviceId")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("unknown-{}", rand::random::<u32>() % 1_000_000));
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        url.push_str(&format!("&chainId=v1_{device_id}_web_login_{ts}"));
    }
    let qrimg = if params.flag("qrimg") {
        match QrCode::new(url.as_bytes()) {
            Ok(code) => {
                let image = code
                    .render::<image::Luma<u8>>()
                    .min_dimensions(200, 200)
                    .build();
                let mut buf = std::io::Cursor::new(Vec::new());
                match image.write_to(&mut buf, image::ImageFormat::Png) {
                    Ok(()) => format!("data:image/png;base64,{}", B64.encode(buf.into_inner())),
                    Err(_) => String::new(),
                }
            }
            Err(_) => String::new(),
        }
    } else {
        String::new()
    };
    Ok(NcmResponse::ok(json!({
        "code": 200,
        "data": {"qrurl": url, "qrimg": qrimg}
    })))
}

async fn song_url(client: &NcmClient, params: &Params) -> ApiResult {
    let id = match params.req("id") {
        Ok(v) => v,
        Err(e) => return Err(NcmResponse::error(400, 400, e)),
    };
    let ids: Vec<String> = id.split(',').map(|s| s.to_string()).collect();
    let br = params.str_or("br", "999000");
    let mut data = Map::new();
    data.insert(
        "ids".into(),
        str_val(format!(
            "[{}]",
            ids.iter()
                .map(|i| format!("\"{i}\""))
                .collect::<Vec<_>>()
                .join(",")
        )),
    );
    data.insert("br".into(), str_val(br));
    let options = client.options_from_params(params, None);
    match client
        .send("/api/song/enhance/player/url", Value::Object(data), options)
        .await
    {
        Ok(resp) | Err(resp) => {
            let mut result = resp
                .body
                .get("data")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            result.sort_by_key(|item| {
                let item_id = item
                    .get("id")
                    .map(|v| match v {
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    })
                    .unwrap_or_default();
                ids.iter().position(|i| i == &item_id).unwrap_or(usize::MAX)
            });
            Ok(NcmResponse {
                status: 200,
                body: json!({"code": 200, "data": result}),
                cookies: resp.cookies,
                redirect_url: None,
            })
        }
    }
}

async fn playlist_tracks(client: &NcmClient, params: &Params) -> ApiResult {
    let tracks: Vec<String> = params
        .opt("tracks")
        .unwrap_or_default()
        .split(',')
        .map(|s| s.to_string())
        .collect();
    let build = |track_ids: Vec<String>| {
        let mut data = Map::new();
        insert_if_some(&mut data, "op", params.opt("op"));
        insert_if_some(&mut data, "pid", params.opt("pid"));
        data.insert(
            "trackIds".into(),
            str_val(serde_json::to_string(&track_ids).unwrap_or_else(|_| "[]".into())),
        );
        data.insert("imme".into(), str_val("true"));
        Value::Object(data)
    };
    let options = client.options_from_params(params, None);
    match client
        .send(
            "/api/playlist/manipulate/tracks",
            build(tracks.clone()),
            options,
        )
        .await
    {
        Ok(resp) => Ok(NcmResponse {
            status: 200,
            body: resp.body,
            cookies: resp.cookies,
            redirect_url: None,
        }),
        Err(resp) => {
            if resp.body.get("code").and_then(|v| v.as_i64()) == Some(512) {
                let mut doubled = tracks.clone();
                doubled.extend(tracks);
                let options = client.options_from_params(params, None);
                client
                    .send("/api/playlist/manipulate/tracks", build(doubled), options)
                    .await
            } else {
                Ok(NcmResponse {
                    status: 200,
                    body: resp.body,
                    cookies: resp.cookies,
                    redirect_url: None,
                })
            }
        }
    }
}

async fn scrobble(client: &NcmClient, params: &Params) -> ApiResult {
    // Inject os=osx into the effective cookie, mirroring the Node module.
    let base_cookie = params
        .opt("cookie")
        .filter(|s| !s.is_empty())
        .or_else(|| params.opt("__incoming_cookie").filter(|s| !s.is_empty()))
        .or_else(|| client.env_cookie.clone())
        .unwrap_or_default();
    let mut map = crate::cookie::cookie_to_json(&base_cookie);
    map.insert("os".into(), Value::String("osx".into()));
    let cookie_string = map
        .iter()
        .map(|(k, v)| format!("{k}={}", v.as_str().unwrap_or("")))
        .collect::<Vec<_>>()
        .join("; ");

    let source_id = params
        .opt("sourceid")
        .or_else(|| params.opt("id"))
        .unwrap_or_default();
    let id = params.opt("id").unwrap_or_default();
    let startplay = json!({
        "logs": serde_json::to_string(&json!([{
            "action": "startplay",
            "json": {
                "id": id,
                "type": "song",
                "mainsite": "1",
                "mainsiteWeb": "1",
                "content": format!("id={source_id}")
            }
        }])).unwrap()
    });
    let play = json!({
        "logs": serde_json::to_string(&json!([{
            "action": "play",
            "json": {
                "download": 0,
                "end": "playend",
                "id": id,
                "sourceId": source_id,
                "time": params.str_or("time", "0"),
                "type": "song",
                "wifi": 0,
                "source": "list",
                "mainsite": "1",
                "mainsiteWeb": "1",
                "content": format!("id={source_id}")
            }
        }])).unwrap()
    });

    let make_options = |crypto| {
        let mut opts = client.options_from_params(params, Some(crypto));
        opts.cookie = Some(cookie_string.clone());
        opts.domain = Some(CL_DOMAIN.to_string());
        opts
    };
    let res1 = client
        .send(
            "/api/feedback/weblog",
            startplay,
            make_options(CryptoKind::Eapi),
        )
        .await;
    let res2 = client
        .send("/api/feedback/weblog", play, make_options(CryptoKind::Eapi))
        .await;
    let body1 = match res1 {
        Ok(r) | Err(r) => r.body,
    };
    let body2 = match res2 {
        Ok(r) | Err(r) => r.body,
    };
    Ok(NcmResponse::ok(json!({
        "code": 200,
        "data": "success",
        "details": {"startplay": body1, "play": body2}
    })))
}

fn resource_prefix(kind: &str) -> &'static str {
    match kind {
        "0" => "R_SO_4_",
        "1" => "R_MV_5_",
        "2" => "A_PL_0_",
        "3" => "R_AL_3_",
        "4" => "A_DJ_1_",
        "5" => "R_VI_62_",
        "6" => "A_EV_2_",
        "7" => "A_DR_14_",
        _ => "R_SO_4_",
    }
}

fn current_year_month() -> (i32, u32) {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    // Howard Hinnant's civil_from_days algorithm.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (year as i32, m as u32)
}

fn req_param(params: &Params, key: &str) -> Result<String, NcmResponse> {
    params.req(key).map_err(|e| NcmResponse::error(400, 400, e))
}

async fn playlist_track_all(client: &NcmClient, params: &Params) -> ApiResult {
    let id = req_param(params, "id")?;
    let mut data = Map::new();
    data.insert("id".into(), str_val(id));
    data.insert("n".into(), num_val(100000));
    data.insert("s".into(), str_val(params.str_or("s", "8")));
    let options = client.options_from_params(params, None);
    let detail = client
        .send("/api/v6/playlist/detail", Value::Object(data), options)
        .await?;
    let limit = params.int_or("limit", 1000).max(0) as usize;
    let offset = params.int_or("offset", 0).max(0) as usize;
    let track_ids = detail
        .body
        .get("playlist")
        .and_then(|p| p.get("trackIds"))
        .and_then(|t| t.as_array())
        .cloned()
        .unwrap_or_default();
    let slice = track_ids
        .iter()
        .skip(offset)
        .take(limit)
        .filter_map(|t| t.get("id").and_then(|v| v.as_i64()))
        .map(|id| format!("{{\"id\":{id}}}"))
        .collect::<Vec<_>>()
        .join(",");
    let mut ids_data = Map::new();
    ids_data.insert("c".into(), str_val(format!("[{slice}]")));
    let options = client.options_from_params(params, None);
    client
        .send("/api/v3/song/detail", Value::Object(ids_data), options)
        .await
}

async fn check_music(client: &NcmClient, params: &Params) -> ApiResult {
    let id = req_param(params, "id")?;
    let mut data = Map::new();
    data.insert(
        "ids".into(),
        str_val(format!("[{}]", id.parse::<i64>().unwrap_or(0))),
    );
    data.insert("br".into(), str_val(params.str_or("br", "999000")));
    let options = client.options_from_params(params, Some(CryptoKind::Weapi));
    let resp = client
        .send("/api/song/enhance/player/url", Value::Object(data), options)
        .await?;
    let playable = resp
        .body
        .get("data")
        .and_then(|d| d.get(0))
        .and_then(|s| s.get("code"))
        .and_then(|c| c.as_i64())
        == Some(200)
        && resp.body.get("code").and_then(|c| c.as_i64()) == Some(200);
    let body = if playable {
        json!({"code": 200, "success": true, "message": "ok"})
    } else {
        json!({"code": 200, "success": false, "message": "亲爱的,暂无版权"})
    };
    Ok(NcmResponse {
        status: 200,
        body,
        cookies: resp.cookies,
        redirect_url: None,
    })
}

async fn song_url_v1(client: &NcmClient, params: &Params) -> ApiResult {
    let id = req_param(params, "id")?;
    let level = params.str_or("level", "exhigh");
    let mut data = Map::new();
    data.insert("ids".into(), str_val(format!("[{id}]")));
    data.insert("level".into(), str_val(level.clone()));
    data.insert("encodeType".into(), str_val("flac"));
    if level == "sky" {
        data.insert(
            "immerseType".into(),
            str_val(params.str_or("immerseType", "c51")),
        );
    }
    let mut options = client.options_from_params(params, None);
    if level == "vivid" {
        data.insert("encodeType".into(), str_val("mp3"));
        let base_cookie = options
            .cookie
            .clone()
            .or_else(|| options.incoming_cookie.clone())
            .or_else(|| options.env_cookie.clone())
            .unwrap_or_default();
        options.cookie = Some(format!("{base_cookie}; os=android; appver=9.5.61"));
    }
    client
        .send(
            "/api/song/enhance/player/url/v1",
            Value::Object(data),
            options,
        )
        .await
}

#[allow(dead_code)]
fn _unused(_: RequestOptions) {}
