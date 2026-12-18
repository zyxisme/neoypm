//! Audio playback controller, queue management and lyrics fetching.

use crate::store::{AppCtx, PlayMode};
use crate::{api, util};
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
}

pub fn audio() -> Option<HtmlAudioElement> {
    AUDIO.with(|a| a.borrow().clone())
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
            play_next(&ctx, false);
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
    // restore volume
    let settings = ctx.settings.get_untracked();
    player_el.set_volume(settings.volume.clamp(0.0, 1.0));
}

fn save_player_state(ctx: &AppCtx) {
    let state = ctx.player.get_untracked();
    let value = serde_json::json!({
        "current": state.current,
        "queue": state.queue,
        "index": state.index,
        "mode": state.mode,
        "time": state.time,
    });
    util::storage_set_json("neoypm.player", &value);
}

/// Play a queue starting at `index`.
pub fn play_track(ctx: &AppCtx, queue: Vec<Track>, index: usize) {
    let Some(track) = queue.get(index).cloned() else {
        return;
    };
    let generation = GENERATION.with(|g| {
        let next = g.get().wrapping_add(1);
        g.set(next);
        next
    });
    ctx.player.update(|p| {
        p.current = Some(track.clone());
        p.queue = queue.clone();
        p.index = index;
        p.playing = false;
        p.loading = true;
        p.time = 0.0;
        p.duration = track.duration_ms() as f64 / 1000.0;
        p.show_lyrics = false;
    });
    ctx.lyrics.set(Vec::new());
    save_player_state(ctx);
    update_media_session(&track, false);

    let ctx = ctx.clone();
    spawn_local(async move {
        let quality = ctx.settings.get_untracked().quality;
        let br = util::quality_br(&quality);
        let id = track.id;

        // Fetch URL and lyric concurrently-ish (lyric is best effort).
        let lctx = ctx.clone();
        spawn_local(async move {
            if let Ok(text) = api::fetch_lyric(id).await {
                if GENERATION.with(|g| g.get()) == generation {
                    lctx.lyrics.set(util::parse_lrc(&text));
                }
            }
        });

        match api::fetch_song_url(id, br).await {
            Ok(url) => {
                if GENERATION.with(|g| g.get()) != generation {
                    return;
                }
                if let Some(a) = audio() {
                    a.set_src(&url);
                    a.set_volume(ctx.settings.get_untracked().volume.clamp(0.0, 1.0));
                    a.load();
                    let promise = a.play();
                    match promise {
                        Ok(p) => {
                            let ctx2 = ctx.clone();
                            spawn_local(async move {
                                match JsFuture::from(p).await {
                                    Ok(_) => {
                                        if GENERATION.with(|g| g.get()) == generation {
                                            ctx2.player.update(|pl| {
                                                pl.playing = true;
                                                pl.loading = false;
                                            });
                                            update_media_session(
                                                ctx2.player
                                                    .get_untracked()
                                                    .current
                                                    .as_ref()
                                                    .unwrap(),
                                                true,
                                            );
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
                }
            }
            Err(message) => {
                if GENERATION.with(|g| g.get()) != generation {
                    return;
                }
                ctx.player.update(|p| {
                    p.playing = false;
                    p.loading = false;
                });
                ctx.toast(message);
                // Advance automatically after a short delay so a broken track
                // doesn't stall the whole queue.
                let ctx2 = ctx.clone();
                spawn_local(async move {
                    TimeoutFuture::new(1500).await;
                    if GENERATION.with(|g| g.get()) == generation {
                        play_next(&ctx2, false);
                    }
                });
            }
        }
    });
}

fn update_media_session(track: &Track, playing: bool) {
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
    let cover = track.cover(512);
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
    set(&metadata, "artwork", &artwork);
    let _ = js_sys::Reflect::set(&session, &JsValue::from_str("metadata"), &metadata);
    let state = if playing { "playing" } else { "paused" };
    let _ = js_sys::Reflect::set(
        &session,
        &JsValue::from_str("playbackState"),
        &JsValue::from_str(state),
    );
}

pub fn pause(ctx: &AppCtx) {
    if let Some(a) = audio() {
        let _ = a.pause();
    }
    ctx.player.update(|p| p.playing = false);
    if let Some(track) = ctx.player.get_untracked().current {
        update_media_session(&track, false);
    }
}

pub fn resume(ctx: &AppCtx) {
    if let Some(a) = audio() {
        let _ = a.set_volume(ctx.settings.get_untracked().volume);
        match a.play() {
            Ok(promise) => {
                let ctx = ctx.clone();
                spawn_local(async move {
                    if JsFuture::from(promise).await.is_ok() {
                        ctx.player.update(|p| p.playing = true);
                        if let Some(track) = ctx.player.get_untracked().current {
                            update_media_session(&track, true);
                        }
                    }
                });
            }
            Err(_) => ctx.toast("播放失败"),
        }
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

pub fn play_next(ctx: &AppCtx, user_initiated: bool) {
    let state = ctx.player.get_untracked();
    let len = state.queue.len();
    if len == 0 {
        return;
    }
    if state.mode == PlayMode::Single && !user_initiated {
        if let Some(a) = audio() {
            a.set_current_time(0.0);
            resume(ctx);
        }
        return;
    }
    let next = match state.mode {
        PlayMode::Shuffle => {
            if len <= 1 {
                0
            } else {
                let mut candidate = (js_sys::Math::random() * len as f64) as usize % len;
                if candidate == state.index {
                    candidate = (candidate + 1) % len;
                }
                candidate
            }
        }
        PlayMode::Loop => (state.index + 1) % len,
        PlayMode::Single | PlayMode::Order => {
            if state.index + 1 < len {
                state.index + 1
            } else {
                if user_initiated {
                    return;
                }
                // End of queue: stop unless looping.
                if let Some(a) = audio() {
                    let _ = a.pause();
                }
                ctx.player.update(|p| p.playing = false);
                return;
            }
        }
    };
    play_track(ctx, state.queue, next);
}

pub fn play_prev(ctx: &AppCtx) {
    let state = ctx.player.get_untracked();
    if state.queue.is_empty() {
        return;
    }
    if let Some(a) = audio() {
        if a.current_time() > 3.0 {
            a.set_current_time(0.0);
            return;
        }
    }
    let prev = if state.index == 0 {
        state.queue.len() - 1
    } else {
        state.index - 1
    };
    play_track(ctx, state.queue, prev);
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
    });
    ctx.settings.update(|s| {
        s.volume = v;
        s.save();
    });
}

pub fn toggle_mute(ctx: &AppCtx) {
    let state = ctx.player.get_untracked();
    let muted = !state.muted;
    if let Some(a) = audio() {
        a.set_muted(muted);
    }
    ctx.player.update(|p| p.muted = muted);
}

pub fn cycle_mode(ctx: &AppCtx) {
    let next = ctx.player.get_untracked().mode.next();
    ctx.player.update(|p| p.mode = next);
    save_player_state(ctx);
    ctx.toast(format!("播放模式：{}", next.label()));
}

pub fn toggle_queue(ctx: &AppCtx) {
    ctx.player.update(|p| p.show_queue = !p.show_queue);
}

pub fn toggle_lyrics(ctx: &AppCtx) {
    ctx.player.update(|p| p.show_lyrics = !p.show_lyrics);
}

pub fn toggle_like(ctx: &AppCtx, id: i64) {
    let was_liked = ctx.is_liked(id);
    ctx.liked.update(|list| {
        if was_liked {
            list.retain(|x| *x != id);
        } else {
            list.push(id);
        }
    });
    let ctx2 = ctx.clone();
    spawn_local(async move {
        if let Err(e) = api::like_song(id, !was_liked).await {
            ctx2.liked.update(|list| {
                if was_liked {
                    list.push(id);
                } else {
                    list.retain(|x| *x != id);
                }
            });
            ctx2.toast(format!("操作失败：{e}"));
        } else {
            ctx2.toast(if was_liked {
                "已取消喜欢"
            } else {
                "已添加到我喜欢的音乐"
            });
        }
    });
}

/// Fetch `/personal_fm` and start playing it.
pub fn play_personal_fm(ctx: &AppCtx) {
    let ctx = ctx.clone();
    spawn_local(async move {
        match api::fetch_personal_fm().await {
            Ok(tracks) if !tracks.is_empty() => {
                ctx.toast("私人 FM 开始播放");
                play_track(&ctx, tracks, 0);
            }
            Ok(_) => ctx.toast("私人 FM 暂无歌曲"),
            Err(e) => ctx.toast(format!("获取私人 FM 失败：{e}")),
        }
    });
}

pub fn restore_player(ctx: &AppCtx) {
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
            let mode: PlayMode = value
                .get("mode")
                .cloned()
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or_default();
            if current.is_some() {
                ctx.player.update(|p| {
                    p.current = current;
                    p.queue = queue;
                    p.index = index;
                    p.mode = mode;
                });
            }
        }
    }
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
