//! Audio playback controller, queue management and lyrics fetching.
//! Mirrors YesPlayMusic's Player semantics (repeat off/on/one, shuffle,
//! reversed mode, play-next queue, personal FM, playlist sources).

use crate::store::{AppCtx, PlaylistSource, RepeatMode};
use crate::{api, cache, util};
use gloo_timers::future::TimeoutFuture;
use leptos::prelude::*;
use leptos::task::spawn_local;
use shared::Track;
use std::cell::{Cell, RefCell};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::HtmlAudioElement;

thread_local! {
    static AUDIO: RefCell<Option<HtmlAudioElement>> = const { RefCell::new(None) };
    static GENERATION: Cell<u64> = const { Cell::new(0) };
    static KEEPALIVE: RefCell<Vec<Box<dyn std::any::Any>>> = const { RefCell::new(Vec::new()) };
    static FM_LOADING: Cell<bool> = const { Cell::new(false) };
}

pub fn audio() -> Option<HtmlAudioElement> {
    AUDIO.with(|a| a.borrow().clone())
}

fn next_generation() -> u64 {
    GENERATION.with(|g| {
        let next = g.get().wrapping_add(1);
        g.set(next);
        next
    })
}

fn is_current_generation(generation: u64) -> bool {
    GENERATION.with(|g| g.get() == generation)
}

/// Create the shared `<audio>` element and attach ended/error listeners.
pub fn init_audio(ctx: &AppCtx) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let Some(document) = window.document() else {
        return;
    };
    let Ok(element) = document.create_element("audio") else {
        return;
    };
    let Ok(player_el) = element.dyn_into::<HtmlAudioElement>() else {
        return;
    };
    player_el.set_preload("auto");
    AUDIO.with(|a| *a.borrow_mut() = Some(player_el.clone()));

    // ended -> advance queue
    {
        let ctx = ctx.clone();
        let ended = Closure::<dyn FnMut()>::new(move || {
            let state = ctx.player.get_untracked();
            if state.is_personal_fm {
                play_next_fm(&ctx);
            } else if state.repeat_mode == RepeatMode::One {
                if let Some(a) = audio() {
                    a.set_current_time(0.0);
                    resume(&ctx);
                }
            } else {
                play_next(&ctx, false);
            }
        });
        player_el.set_onended(Some(ended.as_ref().unchecked_ref()));
        KEEPALIVE.with(|k| k.borrow_mut().push(Box::new(ended)));
    }
    // error -> report once
    {
        let ctx = ctx.clone();
        let error_cb = Closure::<dyn FnMut()>::new(move || {
            let state = ctx.player.get_untracked();
            if state.loading {
                return;
            }
            ctx.player.update(|p| {
                p.playing = false;
                p.loading = false;
            });
            ctx.toast("音频加载失败，可能受版权或网络限制");
        });
        player_el.set_onerror(Some(error_cb.as_ref().unchecked_ref()));
        KEEPALIVE.with(|k| k.borrow_mut().push(Box::new(error_cb)));
    }
    // timeupdate -> keep progress in sync (in addition to the ticker)
    {
        let ctx = ctx.clone();
        let tick = Closure::<dyn FnMut()>::new(move || {
            if let Some(a) = audio() {
                let time = a.current_time();
                let duration = a.duration();
                ctx.player.update(|p| {
                    if p.current.is_some() {
                        p.time = if time.is_finite() { time } else { 0.0 };
                        if duration.is_finite() && duration > 0.0 {
                            p.duration = duration;
                        }
                    }
                });
            }
        });
        player_el.set_ontimeupdate(Some(tick.as_ref().unchecked_ref()));
        KEEPALIVE.with(|k| k.borrow_mut().push(Box::new(tick)));
    }
    let settings = ctx.settings.get_untracked();
    player_el.set_volume(settings.volume.clamp(0.0, 1.0));
    init_media_session(ctx);
}

fn media_session() -> Option<JsValue> {
    let navigator = web_sys::window()?.navigator();
    let session = js_sys::Reflect::get(&navigator, &JsValue::from_str("mediaSession")).ok()?;
    if session.is_undefined() || session.is_null() {
        return None;
    }
    Some(session)
}

#[derive(Clone, Copy)]
enum MediaAction {
    Play,
    Pause,
    Stop,
    Prev,
    Next,
    SeekTo,
    SeekBackward,
    SeekForward,
}

/// Register OS media-key handlers (upstream `_initMediaSession`).
fn init_media_session(ctx: &AppCtx) {
    let Some(session) = media_session() else {
        return;
    };
    let Ok(set_handler) = js_sys::Reflect::get(&session, &JsValue::from_str("setActionHandler"))
        .and_then(|f| f.dyn_into::<js_sys::Function>())
    else {
        return;
    };
    let register = |action: &str, kind: MediaAction, ctx: AppCtx| {
        let cb = Closure::<dyn FnMut(JsValue)>::new(move |details: JsValue| match kind {
            MediaAction::Play => resume(&ctx),
            MediaAction::Pause | MediaAction::Stop => pause(&ctx),
            MediaAction::Prev => play_prev(&ctx),
            MediaAction::Next => play_next(&ctx, true),
            MediaAction::SeekTo => {
                let t = js_sys::Reflect::get(&details, &JsValue::from_str("seekTime"))
                    .ok()
                    .and_then(|v| v.as_f64());
                if let Some(t) = t {
                    seek(&ctx, t);
                }
            }
            MediaAction::SeekBackward => {
                let offset = js_sys::Reflect::get(&details, &JsValue::from_str("seekOffset"))
                    .ok()
                    .and_then(|v| v.as_f64())
                    .unwrap_or(10.0);
                let now = ctx.player.get_untracked().time;
                seek(&ctx, now - offset);
            }
            MediaAction::SeekForward => {
                let offset = js_sys::Reflect::get(&details, &JsValue::from_str("seekOffset"))
                    .ok()
                    .and_then(|v| v.as_f64())
                    .unwrap_or(10.0);
                let now = ctx.player.get_untracked().time;
                seek(&ctx, now + offset);
            }
        });
        let cb_js: &JsValue = cb.as_ref().unchecked_ref();
        let args = js_sys::Array::of2(&JsValue::from_str(action), cb_js);
        let _ = js_sys::Reflect::apply(&set_handler, &session, &args);
        cb.forget();
    };
    register("play", MediaAction::Play, ctx.clone());
    register("pause", MediaAction::Pause, ctx.clone());
    register("stop", MediaAction::Stop, ctx.clone());
    register("previoustrack", MediaAction::Prev, ctx.clone());
    register("nexttrack", MediaAction::Next, ctx.clone());
    register("seekto", MediaAction::SeekTo, ctx.clone());
    register("seekbackward", MediaAction::SeekBackward, ctx.clone());
    register("seekforward", MediaAction::SeekForward, ctx.clone());
}

fn update_media_session(ctx: &AppCtx, track: &Track, playing: bool) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let navigator = window.navigator();
    let session = js_sys::Reflect::get(&navigator, &JsValue::from_str("mediaSession"))
        .ok()
        .filter(|v| !v.is_undefined() && !v.is_null());
    let Some(session) = session else { return };
    let metadata = js_sys::Object::new();
    let set = |obj: &js_sys::Object, key: &str, value: &JsValue| {
        let _ = js_sys::Reflect::set(obj, &JsValue::from_str(key), value);
    };
    let cover = track.cover_or_default(512);
    let artwork_item = js_sys::Object::new();
    set(&artwork_item, "src", &JsValue::from_str(&cover));
    let artwork = js_sys::Array::of1(&artwork_item);
    set(&metadata, "title", &JsValue::from_str(&track.name));
    set(
        &metadata,
        "artist",
        &JsValue::from_str(&track.artist_names()),
    );
    set(&metadata, "album", &JsValue::from_str(&track.album_name()));
    let duration = track.duration_ms() as f64 / 1000.0;
    if duration > 0.0 {
        set(&metadata, "length", &JsValue::from_f64(duration));
    }
    set(&metadata, "artwork", &artwork);
    let _ = js_sys::Reflect::set(&session, &JsValue::from_str("metadata"), &metadata);
    let state = if playing { "playing" } else { "paused" };
    let _ = js_sys::Reflect::set(
        &session,
        &JsValue::from_str("playbackState"),
        &JsValue::from_str(state),
    );
    let player_state = ctx.player.get_untracked();
    let actual_duration = if player_state.duration > 0.0 {
        player_state.duration
    } else {
        duration
    };
    if actual_duration > 0.0 {
        let pos = js_sys::Object::new();
        set(&pos, "duration", &JsValue::from_f64(actual_duration));
        set(&pos, "playbackRate", &JsValue::from_f64(1.0));
        set(
            &pos,
            "position",
            &JsValue::from_f64(player_state.time.clamp(0.0, actual_duration)),
        );
        if let Ok(func) = js_sys::Reflect::get(&session, &JsValue::from_str("setPositionState"))
            && func.is_function()
        {
            if let Ok(func) = func.dyn_into::<js_sys::Function>() {
                let _ = js_sys::Reflect::apply(
                    &func,
                    &session,
                    &js_sys::Array::of1(&JsValue::from(pos)),
                );
            }
        }
    }
}

pub fn restore_player(ctx: &AppCtx) {
    let mut restored = false;
    if let Some(raw) = util::storage_get("player") {
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(&raw) {
            if value.get("current").map(|c| !c.is_null()).unwrap_or(false) {
                if let Ok(mut ui) = serde_json::from_value::<crate::store::PlayerUi>(value) {
                    ui.playing = false;
                    ui.loading = false;
                    ctx.player.update(|p| *p = ui);
                    restored = true;
                }
            }
        }
    }
    // Migrate the earlier NeoYPM player schema (queue of Track objects).
    if !restored {
        if let Some(raw) = util::storage_get("neoypm.player") {
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(&raw) {
                let current: Option<Track> = value
                    .get("current")
                    .cloned()
                    .and_then(|v| serde_json::from_value(v).ok());
                let queue: Vec<Track> = value
                    .get("queue")
                    .cloned()
                    .and_then(|v| serde_json::from_value(v).ok())
                    .unwrap_or_default();
                let index = value.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                if current.is_some() {
                    let ids: Vec<i64> = queue.iter().map(|t| t.id).collect();
                    let time = value.get("time").and_then(|v| v.as_f64()).unwrap_or(0.0);
                    ctx.player.update(|p| {
                        p.current = current;
                        p.list = ids;
                        p.index = index;
                        p.time = time;
                        p.enabled = true;
                    });
                    restored = true;
                }
            }
        }
    }
    if restored {
        let settings = ctx.settings.get_untracked();
        ctx.player.update(|p| {
            p.volume = settings.volume;
            p.enabled = true;
        });
        util::set_document_title("YesPlayMusic");
    }
}

fn save_player_state(ctx: &AppCtx) {
    let state = ctx.player.get_untracked();
    if let Ok(value) = serde_json::to_value(state) {
        util::storage_set_json("player", &value);
    }
}

/// Start playing an already-resolved track.
pub fn start_track(ctx: &AppCtx, track: Track, autoplay: bool) {
    // Report the previous track's listening time (NetEase play history).
    let prev_state = ctx.player.get_untracked();
    if let Some(prev) = prev_state.current {
        if prev.id != track.id && prev_state.time >= 1.0 {
            let source_id = prev_state.playlist_source.id;
            let time = prev_state.time as u64;
            let prev_id = prev.id;
            spawn_local(async move {
                let _ = api::scrobble(prev_id, source_id, time).await;
            });
        }
    }
    let generation = next_generation();
    ctx.player.update(|p| {
        p.current = Some(track.clone());
        p.playing = false;
        p.loading = true;
        p.time = 0.0;
        p.duration = track.duration_ms() as f64 / 1000.0;
        p.enabled = true;
        p.muted = false;
    });
    ctx.lyrics.set(crate::store::LyricState::default());
    save_player_state(ctx);
    update_media_session(ctx, &track, false);
    if autoplay {
        util::set_document_title(&format!(
            "{} · {} - YesPlayMusic",
            track.name,
            track.artist_names()
        ));
    } else {
        util::set_document_title("YesPlayMusic");
    }

    let ctx = ctx.clone();
    spawn_local(async move {
        let id = track.id;

        // Prefer the local download cache; fall back to the network.
        let cached_audio = if ctx.settings.get_untracked().cache_enabled {
            cache::get_audio(id).await.unwrap_or(None)
        } else {
            None
        };
        let has_cached_lyric = cached_audio.is_some();

        // Fetch lyric in parallel (best effort); downloaded songs read the
        // lyric that was stored alongside the audio.
        let lctx = ctx.clone();
        spawn_local(async move {
            let state = if has_cached_lyric {
                crate::downloads::lyric_from_download(id).await
            } else {
                api::fetch_lyric_full(id)
                    .await
                    .map(crate::downloads::lyric_state)
            };
            if let Ok(state) = state {
                if is_current_generation(generation) {
                    lctx.lyrics.set(state);
                }
            }
        });

        if let Some(bytes) = cached_audio {
            // Offline playback from the IndexedDB download cache.
            if !is_current_generation(generation) {
                return;
            }
            // Label the blob with the real container type (MP3 / FLAC / …)
            // from the download record; legacy records fall back to MP3.
            let format = cache::get_meta(id)
                .await
                .ok()
                .flatten()
                .map(|m| m.format)
                .unwrap_or_else(|| "MP3".to_string());
            let Some(object_url) = crate::downloads::audio_object_url_for(&bytes, &format) else {
                ctx.player.update(|p| {
                    p.playing = false;
                    p.loading = false;
                });
                ctx.toast("本地缓存读取失败");
                return;
            };
            if let Some(a) = audio() {
                a.set_src(&object_url);
                a.set_volume(ctx.settings.get_untracked().volume.clamp(0.0, 1.0));
                a.set_muted(false);
                a.load();
                if autoplay {
                    let promise = a.play();
                    match promise {
                        Ok(p) => {
                            let ctx2 = ctx.clone();
                            spawn_local(async move {
                                match JsFuture::from(p).await {
                                    Ok(_) => {
                                        if is_current_generation(generation) {
                                            ctx2.player.update(|pl| {
                                                pl.playing = true;
                                                pl.loading = false;
                                            });
                                            if let Some(t) = ctx2.player.get_untracked().current {
                                                update_media_session(&ctx2, &t, true);
                                            }
                                        }
                                    }
                                    Err(_) => {
                                        ctx2.player.update(|pl| {
                                            pl.playing = false;
                                            pl.loading = false;
                                        });
                                    }
                                }
                            });
                        }
                        Err(_) => {
                            ctx.player.update(|pl| {
                                pl.playing = false;
                                pl.loading = false;
                            });
                            ctx.toast("无法开始播放，请检查音源");
                        }
                    }
                } else {
                    ctx.player.update(|pl| pl.loading = false);
                }
            }
            return;
        }

        let br = ctx.settings.get_untracked().quality_br().to_string();
        match api::fetch_song_url(id, &br).await {
            Ok(url) => {
                if !is_current_generation(generation) {
                    return;
                }
                if let Some(a) = audio() {
                    a.set_src(&url);
                    a.set_volume(ctx.settings.get_untracked().volume.clamp(0.0, 1.0));
                    a.set_muted(false);
                    a.load();
                    if autoplay {
                        let promise = a.play();
                        match promise {
                            Ok(p) => {
                                let ctx2 = ctx.clone();
                                spawn_local(async move {
                                    match JsFuture::from(p).await {
                                        Ok(_) => {
                                            if is_current_generation(generation) {
                                                ctx2.player.update(|pl| {
                                                    pl.playing = true;
                                                    pl.loading = false;
                                                });
                                                if let Some(t) = ctx2.player.get_untracked().current
                                                {
                                                    update_media_session(&ctx2, &t, true);
                                                }
                                            }
                                        }
                                        Err(_) => {
                                            ctx2.player.update(|pl| {
                                                pl.playing = false;
                                                pl.loading = false;
                                            });
                                        }
                                    }
                                });
                            }
                            Err(_) => {
                                ctx.player.update(|pl| {
                                    pl.playing = false;
                                    pl.loading = false;
                                });
                                ctx.toast("无法开始播放，请检查音源");
                            }
                        }
                    } else {
                        ctx.player.update(|pl| pl.loading = false);
                    }
                }
            }
            Err(message) => {
                if !is_current_generation(generation) {
                    return;
                }
                ctx.player.update(|p| {
                    p.playing = false;
                    p.loading = false;
                });
                ctx.toast(format!("无法播放 {}：{message}", track.name));
                // Automatically advance so a broken track doesn't stall the queue.
                let ctx2 = ctx.clone();
                spawn_local(async move {
                    TimeoutFuture::new(1200).await;
                    if is_current_generation(generation) {
                        if ctx2.player.get_untracked().is_personal_fm {
                            play_next_fm(&ctx2);
                        } else {
                            play_next(&ctx2, false);
                        }
                    }
                });
            }
        }
    });
}

fn prepare_list(player: &mut crate::store::PlayerUi, ids: Vec<i64>, start_id: i64) {
    player.list = ids;
    let start_index = player
        .list
        .iter()
        .position(|id| *id == start_id)
        .unwrap_or(0);
    player.index = start_index;
    if player.shuffle {
        let current_id = player.list.get(start_index).copied().unwrap_or(start_id);
        let mut rest: Vec<i64> = player
            .list
            .iter()
            .copied()
            .filter(|id| *id != current_id)
            .collect();
        shuffle_vec(&mut rest);
        player.shuffled_list = Vec::with_capacity(player.list.len());
        player.shuffled_list.push(current_id);
        player.shuffled_list.extend(rest);
        player.shuffled_index = 0;
    } else {
        player.shuffled_list.clear();
        player.shuffled_index = 0;
    }
}

fn shuffle_vec(items: &mut [i64]) {
    let len = items.len();
    if len <= 1 {
        return;
    }
    for i in (1..len).rev() {
        let j = (js_sys::Math::random() * (i as f64 + 1.0)) as usize;
        let j = j.min(i);
        items.swap(i, j);
    }
}

/// Play a list of loaded tracks starting at `index`.
pub fn play_tracks(ctx: &AppCtx, tracks: Vec<Track>, index: usize, source: PlaylistSource) {
    let Some(track) = tracks.get(index).cloned() else {
        return;
    };
    let ids: Vec<i64> = tracks.iter().map(|t| t.id).collect();
    let start_id = track.id;
    ctx.player.update(|p| {
        p.is_personal_fm = false;
        p.playlist_source = source;
        prepare_list(p, ids, start_id);
        p.index = index;
        if p.shuffle {
            if let Some(pos) = p.shuffled_list.iter().position(|id| *id == start_id) {
                p.shuffled_index = pos;
            }
        }
    });
    start_track(ctx, track, true);
}

/// Play a raw list of track IDs (e.g. from playlist.trackIds) starting at `start_id`.
pub fn play_ids(ctx: &AppCtx, ids: Vec<i64>, start_id: Option<i64>, source: PlaylistSource) {
    if ids.is_empty() {
        return;
    }
    let start = start_id.filter(|id| ids.contains(id)).unwrap_or(ids[0]);
    ctx.player.update(|p| {
        p.is_personal_fm = false;
        p.playlist_source = source;
        prepare_list(p, ids, start);
    });
    play_current_from_list(ctx);
}

/// Play the track at the current active queue position (fetching details if needed).
fn play_current_from_list(ctx: &AppCtx) {
    let state = ctx.player.get_untracked();
    let list = state.active_list().to_vec();
    let idx = state.active_index();
    let Some(&id) = list.get(idx) else {
        return;
    };
    let existing = state.current.clone().filter(|t| t.id == id);
    if let Some(track) = existing {
        start_track(ctx, track, true);
        return;
    }
    let ctx2 = ctx.clone();
    spawn_local(async move {
        // Songs that were downloaded carry their track record in IndexedDB,
        // so the queue keeps advancing with no network at all.
        if let Ok(Some(meta)) = cache::get_meta(id).await
            && meta.track.id != 0
        {
            let still_same = {
                let p = ctx2.player.get_untracked();
                p.active_list().get(p.active_index()).copied() == Some(id)
            };
            if still_same {
                start_track(&ctx2, meta.track, true);
            }
            return;
        }
        match api::fetch_songs_detail(&[id]).await {
            Ok(mut tracks) if !tracks.is_empty() => {
                let track = tracks.remove(0);
                let still_same = {
                    let p = ctx2.player.get_untracked();
                    p.active_list().get(p.active_index()).copied() == Some(id)
                };
                if still_same {
                    start_track(&ctx2, track, true);
                }
            }
            Ok(_) => ctx2.toast("歌曲不存在"),
            Err(e) => ctx2.toast(format!("获取歌曲详情失败：{e}")),
        }
    });
}

pub fn play_playlist(ctx: &AppCtx, id: i64, track_id: Option<i64>, liked_path: bool) {
    let ctx = ctx.clone();
    spawn_local(async move {
        match api::fetch_playlist(id).await {
            Ok(playlist) => {
                let ids: Vec<i64> = if !playlist.track_ids.is_empty() {
                    playlist.track_ids.iter().map(|t| t.id).collect()
                } else {
                    playlist.tracks.iter().map(|t| t.id).collect()
                };
                let source = PlaylistSource {
                    kind: "playlist".to_string(),
                    id: playlist.id,
                    path: if liked_path {
                        "/library/liked-songs".to_string()
                    } else {
                        format!("/playlist/{}", playlist.id)
                    },
                };
                if let Some(tid) = track_id {
                    if !ids.contains(&tid) {
                        play_tracks(&ctx, playlist.tracks.clone(), 0, source);
                        return;
                    }
                    play_ids(&ctx, ids, Some(tid), source);
                } else {
                    play_ids(&ctx, ids, None, source);
                }
            }
            Err(e) => ctx.toast(format!("播放歌单失败：{e}")),
        }
    });
}

pub fn play_album(ctx: &AppCtx, id: i64, track_id: Option<i64>) {
    let ctx = ctx.clone();
    spawn_local(async move {
        match api::fetch_album(id).await {
            Ok(album) => {
                let ids: Vec<i64> = album.songs.iter().map(|t| t.id).collect();
                let source = PlaylistSource {
                    kind: "album".to_string(),
                    id: album.id,
                    path: format!("/album/{}", album.id),
                };
                if let Some(tid) = track_id {
                    play_ids(&ctx, ids, Some(tid), source);
                } else {
                    play_ids(&ctx, ids, None, source);
                }
            }
            Err(e) => ctx.toast(format!("播放专辑失败：{e}")),
        }
    });
}

pub fn play_artist(ctx: &AppCtx, id: i64, track_id: Option<i64>) {
    let ctx = ctx.clone();
    spawn_local(async move {
        match api::fetch_artist(id).await {
            Ok((artist, songs)) => {
                let ids: Vec<i64> = songs.iter().map(|t| t.id).collect();
                let source = PlaylistSource {
                    kind: "artist".to_string(),
                    id: artist.id,
                    path: format!("/artist/{}", artist.id),
                };
                if let Some(tid) = track_id {
                    play_ids(&ctx, ids, Some(tid), source);
                } else {
                    play_ids(&ctx, ids, None, source);
                }
            }
            Err(e) => ctx.toast(format!("播放歌手歌曲失败：{e}")),
        }
    });
}

pub fn play_daily(ctx: &AppCtx) {
    let tracks = ctx.daily_tracks.get_untracked();
    if tracks.is_empty() {
        let ctx2 = ctx.clone();
        spawn_local(async move {
            if let Ok(list) = api::fetch_daily_songs().await {
                ctx2.daily_tracks.set(list.clone());
                play_tracks(
                    &ctx2,
                    list,
                    0,
                    PlaylistSource {
                        kind: "url".to_string(),
                        id: 0,
                        path: "/daily/songs".to_string(),
                    },
                );
            }
        });
        return;
    }
    play_tracks(
        ctx,
        tracks,
        0,
        PlaylistSource {
            kind: "url".to_string(),
            id: 0,
            path: "/daily/songs".to_string(),
        },
    );
}

pub fn play_intelligence_list(ctx: &AppCtx, playlist_id: i64) {
    if !ctx.is_account_logged_in() {
        ctx.toast("此操作需要登录网易云帐号");
        return;
    }
    let ctx = ctx.clone();
    spawn_local(async move {
        match api::fetch_playlist(playlist_id).await {
            Ok(playlist) => {
                let ids: Vec<i64> = playlist.track_ids.iter().map(|t| t.id).collect();
                if ids.is_empty() {
                    ctx.toast("歌单为空");
                    return;
                }
                let pick = ids[(js_sys::Math::random() * ids.len() as f64) as usize % ids.len()];
                let result = api::api(
                    "/playmode/intelligence/list",
                    &[("id", pick.to_string()), ("pid", playlist_id.to_string())],
                )
                .await;
                if let Ok(v) = result {
                    let list = v
                        .get("data")
                        .cloned()
                        .unwrap_or_else(|| serde_json::Value::Array(Vec::new()));
                    if let Ok(tracks) = serde_json::from_value::<Vec<Track>>(list) {
                        if let Some(first) = tracks.first() {
                            let start = first.id;
                            let ids: Vec<i64> = tracks.iter().map(|t| t.id).collect();
                            play_ids(
                                &ctx,
                                ids,
                                Some(start),
                                PlaylistSource {
                                    kind: "playlist".to_string(),
                                    id: playlist_id,
                                    path: format!("/playlist/{playlist_id}"),
                                },
                            );
                            return;
                        }
                    }
                }
                ctx.toast("获取心动模式失败");
            }
            Err(e) => ctx.toast(format!("获取歌单失败：{e}")),
        }
    });
}

fn replay_current(ctx: &AppCtx) {
    if let Some(a) = audio() {
        a.set_current_time(0.0);
    }
    ctx.player.update(|p| p.time = 0.0);
    resume(ctx);
}

fn stop_playback(ctx: &AppCtx) {
    if let Some(a) = audio() {
        let _ = a.pause();
    }
    ctx.player.update(|p| {
        p.playing = false;
        p.loading = false;
    });
}

pub fn play_next(ctx: &AppCtx, user_initiated: bool) {
    let state = ctx.player.get_untracked();
    if state.is_personal_fm {
        play_next_fm(ctx);
        return;
    }
    if !state.play_next_list.is_empty() {
        let mut next_id = 0;
        ctx.player.update(|p| {
            if !p.play_next_list.is_empty() {
                next_id = p.play_next_list.remove(0);
            }
        });
        if next_id != 0 {
            let ctx2 = ctx.clone();
            spawn_local(async move {
                match api::fetch_songs_detail(&[next_id]).await {
                    Ok(mut tracks) if !tracks.is_empty() => {
                        start_track(&ctx2, tracks.remove(0), true);
                    }
                    _ => ctx2.toast("无法播放队列中的歌曲"),
                }
            });
            return;
        }
    }
    if state.repeat_mode == RepeatMode::One && !user_initiated {
        replay_current(ctx);
        return;
    }
    let list = state.active_list().to_vec();
    if list.is_empty() {
        return;
    }
    let current = state.active_index();
    let next: isize = if state.reversed {
        current as isize - 1
    } else {
        current as isize + 1
    };
    let next_idx = if next < 0 {
        if state.repeat_mode == RepeatMode::On {
            Some(list.len() - 1)
        } else {
            None
        }
    } else if next as usize >= list.len() {
        if state.repeat_mode == RepeatMode::On {
            Some(0)
        } else {
            None
        }
    } else {
        Some(next as usize)
    };
    let Some(next_idx) = next_idx else {
        stop_playback(ctx);
        return;
    };
    let next_id = list[next_idx];
    ctx.player.update(|p| {
        p.set_active_index(next_idx);
        if !p.shuffle {
            p.index = next_idx;
        } else if let Some(pos) = p.list.iter().position(|id| *id == next_id) {
            p.index = pos;
        }
    });
    play_current_from_list(ctx);
}

pub fn play_prev(ctx: &AppCtx) {
    let state = ctx.player.get_untracked();
    if state.is_personal_fm {
        return;
    }
    let list = state.active_list().to_vec();
    if list.is_empty() {
        return;
    }
    let current = state.active_index();
    let prev: isize = if state.reversed {
        current as isize + 1
    } else {
        current as isize - 1
    };
    let prev_idx = if prev < 0 {
        if state.repeat_mode == RepeatMode::On {
            Some(list.len() - 1)
        } else {
            None
        }
    } else if prev as usize >= list.len() {
        if state.repeat_mode == RepeatMode::On {
            Some(0)
        } else {
            None
        }
    } else {
        Some(prev as usize)
    };
    let Some(prev_idx) = prev_idx else {
        return;
    };
    let prev_id = list[prev_idx];
    ctx.player.update(|p| {
        p.set_active_index(prev_idx);
        if !p.shuffle {
            p.index = prev_idx;
        } else if let Some(pos) = p.list.iter().position(|id| *id == prev_id) {
            p.index = pos;
        }
    });
    play_current_from_list(ctx);
}

/// Play an item from the "play next" list (or fall back to the current queue).
pub fn play_queued_track(ctx: &AppCtx, id: i64) {
    let state = ctx.player.get_untracked();
    if state.play_next_list.contains(&id) {
        ctx.player.update(|p| {
            if let Some(pos) = p.play_next_list.iter().position(|x| *x == id) {
                p.play_next_list.remove(pos);
            }
            p.is_personal_fm = false;
        });
        let ctx2 = ctx.clone();
        spawn_local(async move {
            match api::fetch_songs_detail(&[id]).await {
                Ok(mut tracks) if !tracks.is_empty() => {
                    start_track(&ctx2, tracks.remove(0), true);
                }
                _ => ctx2.toast("无法播放队列中的歌曲"),
            }
        });
    } else {
        play_from_queue_by_id(ctx, id);
    }
}

/// Play an ID from the current queue without replacing the queue (Next page).
pub fn play_from_queue_by_id(ctx: &AppCtx, id: i64) {
    let state = ctx.player.get_untracked();
    let list = state.active_list().to_vec();
    let Some(pos) = list.iter().position(|x| *x == id) else {
        // The track is not part of the active queue: fetch and play standalone.
        play_ids(
            ctx,
            vec![id],
            Some(id),
            PlaylistSource {
                kind: "artist".to_string(),
                id: 0,
                path: String::new(),
            },
        );
        return;
    };
    ctx.player.update(|p| {
        p.set_active_index(pos);
        if !p.shuffle {
            p.index = pos;
        } else if let Some(orig) = p.list.iter().position(|x| *x == id) {
            p.index = orig;
        }
    });
    play_current_from_list(ctx);
}

pub fn pause(ctx: &AppCtx) {
    if let Some(a) = audio() {
        let _ = a.pause();
    }
    ctx.player.update(|p| p.playing = false);
    util::set_document_title("YesPlayMusic");
    if let Some(track) = ctx.player.get_untracked().current {
        update_media_session(ctx, &track, false);
    }
}

pub fn resume(ctx: &AppCtx) {
    let Some(a) = audio() else {
        return;
    };
    if a.src().is_empty() {
        if let Some(track) = ctx.player.get_untracked().current {
            start_track(ctx, track, true);
        }
        return;
    }
    let _ = a.set_volume(ctx.settings.get_untracked().volume.clamp(0.0, 1.0));
    match a.play() {
        Ok(promise) => {
            let ctx = ctx.clone();
            spawn_local(async move {
                if JsFuture::from(promise).await.is_ok() {
                    ctx.player.update(|p| {
                        p.playing = true;
                        p.enabled = true;
                    });
                    if let Some(track) = ctx.player.get_untracked().current {
                        util::set_document_title(&format!(
                            "{} · {} - YesPlayMusic",
                            track.name,
                            track.artist_names()
                        ));
                        update_media_session(&ctx, &track, true);
                    }
                }
            });
        }
        Err(_) => ctx.toast("播放失败"),
    }
}

pub fn toggle_play(ctx: &AppCtx) {
    let state = ctx.player.get_untracked();
    if state.current.is_none() {
        return;
    }
    if state.playing {
        pause(ctx);
    } else {
        resume(ctx);
    }
}

pub fn seek(ctx: &AppCtx, seconds: f64) {
    if let Some(a) = audio() {
        let clamped = seconds.max(0.0);
        a.set_current_time(clamped);
        ctx.player.update(|p| p.time = clamped);
    }
}

pub fn set_volume(ctx: &AppCtx, volume: f64) {
    let v = volume.clamp(0.0, 1.0);
    if let Some(a) = audio() {
        a.set_volume(v);
        a.set_muted(false);
    }
    ctx.player.update(|p| {
        p.volume = v;
        p.muted = false;
        if v > 0.0 {
            p.volume_before_mute = v;
        }
    });
}

pub fn toggle_mute(ctx: &AppCtx) {
    let state = ctx.player.get_untracked();
    let new_volume = if state.volume == 0.0 {
        if state.volume_before_mute > 0.0 {
            state.volume_before_mute
        } else {
            1.0
        }
    } else {
        0.0
    };
    if let Some(a) = audio() {
        a.set_volume(new_volume);
    }
    ctx.player.update(|p| {
        if new_volume == 0.0 && p.volume > 0.0 {
            p.volume_before_mute = p.volume;
        }
        p.volume = new_volume;
        p.muted = new_volume == 0.0;
    });
}

pub fn cycle_repeat(ctx: &AppCtx) {
    let next = ctx.player.get_untracked().repeat_mode.next();
    ctx.player.update(|p| p.repeat_mode = next);
}

pub fn switch_shuffle(ctx: &AppCtx) {
    ctx.player.update(|p| {
        p.shuffle = !p.shuffle;
        if p.shuffle {
            let current_id = p
                .current
                .as_ref()
                .map(|t| t.id)
                .or_else(|| p.list.get(p.index).copied())
                .unwrap_or(0);
            let mut rest: Vec<i64> = p
                .list
                .iter()
                .copied()
                .filter(|id| *id != current_id)
                .collect();
            shuffle_vec(&mut rest);
            if current_id != 0 {
                p.shuffled_list = Vec::with_capacity(p.list.len());
                p.shuffled_list.push(current_id);
                p.shuffled_list.extend(rest);
                p.shuffled_index = 0;
            } else {
                p.shuffled_list = rest;
                p.shuffled_index = 0;
            }
        } else {
            let current_id = p.current.as_ref().map(|t| t.id).unwrap_or(0);
            if let Some(pos) = p.list.iter().position(|id| *id == current_id) {
                p.index = pos;
            }
            p.shuffled_list.clear();
            p.shuffled_index = 0;
        }
    });
}

pub fn switch_reversed(ctx: &AppCtx) {
    ctx.player.update(|p| p.reversed = !p.reversed);
}

pub fn toggle_like(ctx: &AppCtx, id: i64) {
    if id == 0 {
        return;
    }
    let was_liked = ctx.is_liked(id);
    ctx.liked.update(|l| {
        if was_liked {
            l.song_ids.retain(|x| *x != id);
        } else {
            l.song_ids.push(id);
        }
    });
    let ctx2 = ctx.clone();
    spawn_local(async move {
        if let Err(e) = api::like_song(id, !was_liked).await {
            ctx2.liked.update(|l| {
                if was_liked {
                    l.song_ids.push(id);
                } else {
                    l.song_ids.retain(|x| *x != id);
                }
            });
            ctx2.toast(format!("操作失败：{e}"));
        } else {
            ctx2.toast(if was_liked {
                "已从喜欢的音乐中删除"
            } else {
                "已添加到我喜欢的音乐"
            });
            ctx2.reload_bump.update(|n| *n += 1);
        }
    });
}

fn ensure_fm_tracks(ctx: &AppCtx) {
    let ctx = ctx.clone();
    spawn_local(async move {
        if FM_LOADING.with(|f| f.get()) {
            return;
        }
        FM_LOADING.with(|f| f.set(true));
        if let Ok(tracks) = api::fetch_personal_fm().await {
            if !tracks.is_empty() {
                ctx.personal_fm.update(|list| {
                    for t in tracks {
                        if !list.iter().any(|x| x.id == t.id) {
                            list.push(t);
                        }
                    }
                });
            }
        }
        FM_LOADING.with(|f| f.set(false));
    });
}

/// Start (or toggle) personal FM using the FMCard's current track.
pub fn play_personal_fm(ctx: &AppCtx) {
    if ctx.personal_fm.get_untracked().is_empty() {
        let ctx2 = ctx.clone();
        spawn_local(async move {
            ensure_fm_tracks(&ctx2);
            TimeoutFuture::new(250).await;
            if !ctx2.personal_fm.get_untracked().is_empty() {
                play_personal_fm(&ctx2);
            } else {
                ctx2.toast("获取私人 FM 失败");
            }
        });
        return;
    }
    let state = ctx.player.get_untracked();
    let fm_track = ctx.personal_fm.get_untracked()[0].clone();
    if state.is_personal_fm && state.current.as_ref().map(|t| t.id) == Some(fm_track.id) {
        toggle_play(ctx);
        return;
    }
    ctx.player.update(|p| {
        p.is_personal_fm = true;
        p.playlist_source = PlaylistSource::default();
        p.repeat_mode = RepeatMode::Off;
    });
    start_track(ctx, fm_track, true);
}

pub fn play_next_fm(ctx: &AppCtx) {
    let tracks = ctx.personal_fm.get_untracked();
    let ctx = ctx.clone();
    if tracks.len() < 2 {
        ensure_fm_tracks(&ctx);
        let ctx2 = ctx.clone();
        spawn_local(async move {
            TimeoutFuture::new(350).await;
            if let Ok(fresh) = api::fetch_personal_fm().await {
                if !fresh.is_empty() {
                    ctx2.personal_fm.set(fresh);
                    if let Some(first) = ctx2.personal_fm.get_untracked().first().cloned() {
                        ctx2.player.update(|p| p.is_personal_fm = true);
                        start_track(&ctx2, first, true);
                    }
                }
            }
        });
        return;
    }
    let next = tracks[1].clone();
    let short_id = next.id;
    ctx.personal_fm.update(|list| {
        if !list.is_empty() {
            list.remove(0);
        }
    });
    // If the same track is still queued next, avoid infinite loop.
    let still_same = ctx.player.get_untracked().current.as_ref().map(|t| t.id) == Some(short_id);
    if !still_same {
        ctx.player.update(|p| p.is_personal_fm = true);
        start_track(&ctx, next, true);
    }
    ensure_fm_tracks(&ctx);
}

pub fn move_to_fm_trash(ctx: &AppCtx) {
    if let Some(track) = ctx.player.get_untracked().current {
        let id = track.id;
        spawn_local(async move {
            let _ = api::fm_trash(id).await;
        });
    }
    play_next_fm(ctx);
}

pub fn add_to_play_next(ctx: &AppCtx, id: i64) {
    if id != 0 {
        ctx.player.update(|p| p.play_next_list.push(id));
        ctx.toast("已添加到播放队列");
    }
}

pub fn play_now(ctx: &AppCtx, track: Track) {
    let state = ctx.player.get_untracked();
    if state.current.is_none() && state.list.is_empty() {
        play_tracks(
            ctx,
            vec![track],
            0,
            PlaylistSource {
                kind: "artist".to_string(),
                id: 0,
                path: String::new(),
            },
        );
        return;
    }
    ctx.player.update(|p| {
        p.is_personal_fm = false;
        p.play_next_list.push(track.id);
    });
    play_next(ctx, true);
}

pub fn remove_play_next(ctx: &AppCtx, index: usize) {
    ctx.player.update(|p| {
        if index < p.play_next_list.len() {
            p.play_next_list.remove(index);
        }
    });
}

pub fn clear_play_next(ctx: &AppCtx) {
    ctx.player.update(|p| p.play_next_list.clear());
}

/// Spawn the periodic progress sync loop.
pub fn spawn_ticker(ctx: AppCtx) {
    spawn_local(async move {
        loop {
            TimeoutFuture::new(250).await;
            if let Some(a) = audio() {
                let state = ctx.player.get_untracked();
                if state.current.is_some() {
                    let time = a.current_time();
                    let duration = a.duration();
                    if state.playing {
                        ctx.player.update(|p| {
                            p.time = if time.is_finite() { time } else { 0.0 };
                            if duration.is_finite() && duration > 0.0 {
                                p.duration = duration;
                            }
                        });
                    }
                }
            }
        }
    });
}
