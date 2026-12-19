//! Download orchestration: fetch audio + cover + lyrics + metadata and put
//! everything into the IndexedDB download cache (`cache.rs`).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};

use leptos::prelude::*;
use leptos::task::spawn_local;
use wasm_bindgen::JsCast;
use wasm_bindgen::JsValue;
use wasm_bindgen_futures::JsFuture;
use web_sys::{Request, Response};

use crate::api;
use crate::cache::{self, SongMeta};
use crate::store::AppCtx;
use serde_json::Value;

static DOWNLOAD_SEQ: AtomicU64 = AtomicU64::new(1);

/// A song currently being downloaded (or waiting to be).
#[derive(Clone, Debug, PartialEq)]
pub struct DownloadTask {
    pub id: u64,
    pub song_id: i64,
    pub name: String,
    pub artists: String,
    /// 0–100 progress; audio download dominates the range (10–95).
    pub progress: u8,
    /// False while fetching metadata / cover / lyrics.
    pub audio_started: bool,
    pub error: Option<String>,
}

impl DownloadTask {
    fn to_persisted(&self, owner: &str) -> cache::PersistedTask {
        cache::PersistedTask {
            song_id: self.song_id,
            name: self.name.clone(),
            artists: self.artists.clone(),
            progress: self.progress,
            error: self.error.clone(),
            updated_at: api::now_ms(),
            owner: owner.to_string(),
        }
    }
}

fn next_task_id() -> u64 {
    DOWNLOAD_SEQ.fetch_add(1, Ordering::Relaxed)
}

thread_local! {
    /// Identifies this tab. Persisted tasks carry it so another tab can tell
    /// whether the owner is still running.
    static TAB_ID: RefCell<String> = RefCell::new(String::new());
    /// Abort handles of running downloads, by song id.
    static RUNNING: RefCell<HashMap<i64, web_sys::AbortController>> = RefCell::new(HashMap::new());
}

fn tab_id() -> String {
    TAB_ID.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.is_empty() {
            let a = (js_sys::Math::random() * 4294967296.0).floor() as u32;
            let b = (js_sys::Math::random() * 4294967296.0).floor() as u32;
            *slot = format!("{a:08x}{b:08x}");
        }
        slot.clone()
    })
}

/// Download failure kinds the UI treats differently.
#[derive(Debug, Clone, PartialEq)]
pub enum DownloadError {
    /// The user cancelled, or the tab went away.
    Cancelled,
    /// NetEase only offers a preview clip for this song with the current
    /// account; nothing was stored.
    TrialOnly,
    Other(String),
}

impl std::fmt::Display for DownloadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cancelled => write!(f, "已取消"),
            Self::TrialOnly => write!(f, "仅能获取试听片段，无法下载完整歌曲"),
            Self::Other(message) => write!(f, "{message}"),
        }
    }
}

/// Fetch a binary resource over CORS (NetEase CDN allows `*` origins). Reads
/// the body as a stream so `on_progress` can report how many bytes have
/// arrived; the whole file is held in memory before being written to IDB.
async fn fetch_binary(
    url: &str,
    signal: Option<&web_sys::AbortSignal>,
    mut on_progress: impl FnMut(u64, Option<u64>),
) -> Result<Vec<u8>, DownloadError> {
    let window = web_sys::window().ok_or_else(|| DownloadError::Other("无窗口对象".to_string()))?;
    let init = web_sys::RequestInit::new();
    init.set_signal(signal);
    let request = Request::new_with_str_and_init(url, &init)
        .map_err(|e| DownloadError::Other(format!("{e:?}")))?;
    let response_value = match JsFuture::from(window.fetch_with_request(&request)).await {
        Ok(value) => value,
        Err(e) => return Err(fetch_error(e, signal)),
    };
    let response: Response = response_value
        .dyn_into()
        .map_err(|_| DownloadError::Other("响应转换失败".to_string()))?;
    if !response.ok() {
        return Err(DownloadError::Other(format!(
            "下载失败 (HTTP {})",
            response.status()
        )));
    }
    let total = match response.headers().get("content-length") {
        Ok(Some(v)) => v.trim().parse::<u64>().ok(),
        _ => None,
    };
    let Some(body) = response.body() else {
        return Err(DownloadError::Other("下载失败：响应没有内容".to_string()));
    };
    let reader = body.get_reader();
    let mut out: Vec<u8> = Vec::new();
    on_progress(0, total);
    loop {
        let read = reader
            .dyn_ref::<web_sys::ReadableStreamDefaultReader>()
            .map_or_else(
                || js_sys::Promise::reject(&js_sys::Error::new("无法读取下载流")),
                |r| r.read(),
            );
        let chunk = match JsFuture::from(read).await {
            Ok(chunk) => chunk,
            Err(e) => return Err(fetch_error(e, signal)),
        };
        let done = js_sys::Reflect::get(&chunk, &JsValue::from_str("done"))
            .ok()
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        if done {
            break;
        }
        let value = js_sys::Reflect::get(&chunk, &JsValue::from_str("value"))
            .map_err(|e| DownloadError::Other(format!("下载中断: {e:?}")))?;
        let bytes = js_sys::Uint8Array::new(&value);
        let start = out.len();
        out.resize(start + bytes.length() as usize, 0);
        bytes.copy_to(&mut out[start..]);
        on_progress(out.len() as u64, total);
    }
    Ok(out)
}

/// Classify a rejected fetch as a cancellation when the abort signal fired.
fn fetch_error(e: JsValue, signal: Option<&web_sys::AbortSignal>) -> DownloadError {
    if signal.is_some_and(|s| s.aborted()) {
        DownloadError::Cancelled
    } else {
        DownloadError::Other(format!("网络错误: {e:?}"))
    }
}

/// Fetch side resources (covers, avatars). Failures are not fatal to the
/// download, so they surface as `None`.
async fn fetch_optional(url: &str, signal: Option<&web_sys::AbortSignal>) -> Option<Vec<u8>> {
    if url.is_empty() {
        return None;
    }
    fetch_binary(url, signal, |_, _| {}).await.ok()
}

fn track_from_value(value: &Value) -> Option<shared::Track> {
    serde_json::from_value(value.clone()).ok()
}

fn fallback_track(id: i64, name: &str, artists: &str) -> shared::Track {
    let artist_name = artists.split('/').next().unwrap_or("").trim().to_string();
    shared::Track {
        id,
        name: name.to_string(),
        ar: if artist_name.is_empty() {
            Vec::new()
        } else {
            vec![shared::ArtistRef {
                name: artist_name,
                ..Default::default()
            }]
        },
        ..Default::default()
    }
}

/// Strip NetEase's `?param=WxH` resize suffix so the full-size image is
/// requested, and upgrade to https.
fn original_image_url(url: &str) -> String {
    let https = url.replace("http://", "https://");
    match (https.find("?param="), https.find("&param=")) {
        (Some(i), _) | (_, Some(i)) => https[..i].to_string(),
        _ => https,
    }
}

/// MIME type for playing back a stored file, by the format NetEase reported.
fn audio_mime(format: &str) -> &'static str {
    match format.to_uppercase().as_str() {
        "FLAC" => "audio/flac",
        "OGG" => "audio/ogg",
        "WAV" => "audio/wav",
        "AAC" | "M4A" => "audio/mp4",
        _ => "audio/mpeg",
    }
}

/// Look up the current track object from the player / queue state so the
/// download list can show its title immediately.
async fn lookup_meta(ctx: &AppCtx, song_id: i64) -> Option<shared::Track> {
    let player = ctx.player.get_untracked();
    if let Some(current) = player.current.clone().filter(|t| t.id == song_id) {
        return Some(current);
    }
    api::fetch_songs_detail(&[song_id])
        .await
        .ok()
        .and_then(|l| l.into_iter().next())
}

async fn has_download(song_id: i64) -> bool {
    matches!(cache::get_meta(song_id).await, Ok(Some(_)))
}

/// Update the in-memory task list and mirror the change to IndexedDB so the
/// task survives a reload. `persist == false` skips the write while progress
/// is streaming (it would hammer the database); the record is written at the
/// meaningful state changes and periodically.
fn sync_task(ctx: &AppCtx, task_id: u64, persist: bool, f: impl FnOnce(&mut DownloadTask)) {
    let owner = tab_id();
    let mut snapshot: Option<cache::PersistedTask> = None;
    ctx.download_tasks.update(|list| {
        if let Some(t) = list.iter_mut().find(|t| t.id == task_id) {
            f(t);
            if persist {
                snapshot = Some(t.to_persisted(&owner));
            }
        }
    });
    if let Some(task) = snapshot {
        leptos::task::spawn_local(async move {
            let _ = cache::put_task(&task).await;
        });
    }
}

fn remove_running(song_id: i64) {
    RUNNING.with(|map| {
        map.borrow_mut().remove(&song_id);
    });
}

/// Run one download to completion, mirroring state into `download_tasks`.
/// Returns the error instead of toasting so batch callers can aggregate.
pub async fn download_song(ctx: &AppCtx, song_id: i64) -> Result<(), DownloadError> {
    // Never redo finished downloads.
    if has_download(song_id).await {
        return Ok(());
    }
    let tasks = ctx.download_tasks;
    let task_id = next_task_id();
    let owner = tab_id();

    let abort = web_sys::AbortController::new().ok();
    RUNNING.with(|map| {
        if let Some(abort) = &abort {
            map.borrow_mut().insert(song_id, abort.clone());
        }
    });

    let track_hint = lookup_meta(ctx, song_id).await;
    let (name, artists) = track_hint
        .as_ref()
        .map(|t| (t.name.clone(), t.artist_names()))
        .unwrap_or_else(|| ("正在获取歌曲信息…".to_string(), String::new()));

    tasks.update(|list| {
        list.retain(|t| t.song_id != song_id);
        list.push(DownloadTask {
            id: task_id,
            name: name.clone(),
            artists: artists.clone(),
            song_id,
            progress: 5,
            audio_started: false,
            error: None,
        });
    });
    let initial = DownloadTask {
        id: task_id,
        song_id,
        name: name.clone(),
        artists: artists.clone(),
        progress: 5,
        audio_started: false,
        error: None,
    };
    let _ = cache::put_task(&initial.to_persisted(&owner)).await;

    let result = perform_download(
        ctx,
        song_id,
        task_id,
        &name,
        &artists,
        track_hint,
        abort.as_ref(),
        &owner,
    )
    .await;
    remove_running(song_id);
    match &result {
        Ok(()) => {
            tasks.update(|list| {
                if let Some(t) = list.iter_mut().find(|t| t.id == task_id) {
                    t.progress = 100;
                }
            });
            let _ = cache::remove_task(song_id).await;
            // Keep the 100% entry briefly so the user sees completion.
            leptos::task::spawn_local(async move {
                gloo_timers::future::TimeoutFuture::new(1200).await;
                tasks.update(|list| list.retain(|t| t.id != task_id));
            });
            COVER_MISS.with(|m| m.borrow_mut().clear());
            ctx.refresh_downloaded_ids();
        }
        // Neither a cancellation nor a preview-only song can succeed on
        // retry, so they leave no task behind.
        Err(DownloadError::Cancelled | DownloadError::TrialOnly) => {
            let _ = cache::remove_task(song_id).await;
            tasks.update(|list| list.retain(|t| t.id != task_id));
        }
        Err(e) => {
            // Keep the failed entry so the user can retry it from the
            // downloads page; it stays in IDB across reloads.
            tasks.update(|list| {
                if let Some(t) = list.iter_mut().find(|t| t.id == task_id) {
                    t.error = Some(e.to_string());
                }
            });
            let mut failed = initial;
            failed.error = Some(e.to_string());
            let _ = cache::put_task(&failed.to_persisted(&owner)).await;
        }
    }
    result
}

async fn perform_download(
    ctx: &AppCtx,
    song_id: i64,
    task_id: u64,
    name: &str,
    artists: &str,
    track_hint: Option<shared::Track>,
    abort: Option<&web_sys::AbortController>,
    _owner: &str,
) -> Result<(), DownloadError> {
    let signal = abort.map(|a| a.signal());
    let br = ctx
        .settings
        .get_untracked()
        .download_quality_br()
        .to_string();
    let url_value = match api::fetch_song_url_value(song_id, &br).await {
        Ok(value) => value,
        Err(e) => return Err(DownloadError::Other(e)),
    };
    let audio_url = url_value
        .get("url")
        .and_then(|u| u.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            DownloadError::Other("该歌曲暂无可用音源（可能需要登录或受版权限制）".to_string())
        })?
        .replace("http://", "https://");
    let audio_br = url_value.get("br").and_then(|b| b.as_u64()).unwrap_or(0) as u32;
    let audio_type = url_value
        .get("type")
        .and_then(|t| t.as_str())
        .unwrap_or("MP3")
        .to_string();
    // NetEase hands out a short preview (`freeTrialInfo`) when the account
    // cannot play the full song. Never store that as a download.
    if url_value.get("freeTrialInfo").is_some_and(|v| !v.is_null()) {
        return Err(DownloadError::TrialOnly);
    }

    sync_task(ctx, task_id, true, |t| t.audio_started = true);

    // 1. Audio bytes (bulk of the work).
    let audio = fetch_binary(&audio_url, signal.as_ref(), |received, total| {
        // Audio dominates the download: map bytes to 10–80 %. Unknown or zero
        // length: creep forward with a soft cap.
        let fraction = match total {
            Some(t) if t > 0 => received as f64 / t as f64,
            _ => (received as f64 / 12_000_000.0).min(0.85),
        };
        let percent = 10.0 + (fraction * 70.0).min(70.0);
        sync_task(ctx, task_id, false, |t| t.progress = percent as u8);
    })
    .await?;
    let audio_len = audio.len() as u64;
    if audio_len == 0 {
        return Err(DownloadError::Other("下载到空文件".to_string()));
    }
    sync_task(ctx, task_id, true, |t| t.progress = 80);

    // 2. Side resources. None of these is fatal: a song whose cover could
    //    not be fetched is still a complete download.
    let track: shared::Track = track_hint
        .or_else(|| track_from_value(&url_value))
        .unwrap_or_else(|| fallback_track(song_id, name, artists));
    let lyric_payload = api::fetch_lyric_full(song_id).await.ok();
    let album_id = track.album_id();
    let album_info = fetch_album_info(album_id).await;

    // Full-size cover first; fall back to the 512px thumbnail when the
    // original is missing or too large to keep.
    let cover_bytes = {
        let full = original_image_url(
            &track
                .album_ref()
                .and_then(|a| a.pic_url.clone())
                .unwrap_or_default(),
        );
        let mut bytes = fetch_optional(&full, signal.as_ref()).await;
        if bytes.is_none() {
            bytes = fetch_optional(&track.cover_or_default(512), signal.as_ref()).await;
        }
        bytes
    };
    download_artist_images(&track, signal.as_ref()).await;
    sync_task(ctx, task_id, true, |t| t.progress = 95);

    // 3. Commit everything to IDB. Downloads never expire and are never
    //    evicted automatically; only the user removes them.
    let meta = SongMeta {
        id: song_id,
        name: if track.name.is_empty() {
            name.to_string()
        } else {
            track.name.clone()
        },
        artists: if track.artist_names().is_empty() {
            artists.to_string()
        } else {
            track.artist_names()
        },
        album: track.album_name(),
        album_id,
        url: audio_url,
        br: if audio_br > 0 { audio_br / 1000 } else { 320 },
        size: audio_len,
        format: audio_type,
        downloaded_at: api::now_ms(),
        artist_ids: track.artist_ids(),
        track,
        album_info,
    };
    if let Err(e) = cache::put_audio(song_id, &audio).await {
        return Err(DownloadError::Other(format!("写入下载缓存失败：{e}")));
    }
    if let Err(e) = cache::put_meta(&meta).await {
        return Err(DownloadError::Other(format!("写入下载缓存失败：{e}")));
    }
    if let Some(json) = lyric_payload
        .as_ref()
        .and_then(|p| serde_json::to_value(p).ok())
    {
        let _ = cache::put_lyric(song_id, &json).await;
    }
    if let Some(bytes) = cover_bytes {
        let _ = cache::put_cover(album_id, &bytes).await;
    }
    Ok(())
}

/// Album record for the album page when opened offline. Returns `None` when
/// the album id is unknown or the request failed; the download still
/// succeeds without it.
async fn fetch_album_info(album_id: i64) -> Option<shared::Album> {
    if album_id == 0 {
        return None;
    }
    match api::fetch_album(album_id).await {
        Ok(mut album) => {
            // The full album record includes its whole track list; drop it
            // because every song of the album is not necessarily downloaded
            // and it bloats every download record.
            album.songs = Vec::new();
            Some(album)
        }
        Err(_) => None,
    }
}

/// Download every artist avatar that is not stored yet.
async fn download_artist_images(track: &shared::Track, signal: Option<&web_sys::AbortSignal>) {
    for artist in track.artist_refs() {
        if artist.id == 0 {
            continue;
        }
        let key = cache::artist_image_key(artist.id);
        if matches!(cache::get_image(&key).await, Ok(Some(_))) {
            continue;
        }
        let url = artist.image(512);
        if let Some(bytes) = fetch_optional(&url, signal).await {
            let _ = cache::put_image(&key, &bytes).await;
        }
    }
}

// ---------- cached playback / lyric helpers ----------

/// Turn cached audio bytes into a playable object URL. The MIME type is
/// derived from the format NetEase reported so FLAC/OGG files are not
/// mislabelled as MP3.
pub fn audio_object_url_for(bytes: &[u8], format: &str) -> Option<String> {
    let parts = js_sys::Array::new();
    parts.push(js_sys::Uint8Array::from(bytes).as_ref());
    let blob_options = web_sys::BlobPropertyBag::new();
    blob_options.set_type(audio_mime(format));
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &blob_options).ok()?;
    web_sys::Url::create_object_url_with_blob(&blob).ok()
}

/// Outcome of one download attempt, for batch summaries.
#[derive(Debug, Clone, PartialEq)]
pub enum DownloadOutcome {
    Downloaded,
    /// Already stored; nothing was done.
    Skipped,
    /// The task was still owned by another tab.
    Busy,
    Failed(String),
}

/// Register a new download in the shared task list and run it in background.
pub fn start_download(ctx: &AppCtx, song_id: i64) {
    let ctx = *ctx;
    leptos::task::spawn_local(async move {
        match run_download(&ctx, song_id).await {
            DownloadOutcome::Downloaded => ctx.toast("歌曲已下载，可离线播放"),
            DownloadOutcome::Failed(reason) => ctx.toast(format!("下载失败：{reason}")),
            // Already downloaded / running: nothing to report for a single
            // click.
            _ => {}
        }
    });
}

/// Run one download unless it is already stored or running here. Does not
/// toast; callers decide how to report.
pub async fn run_download(ctx: &AppCtx, song_id: i64) -> DownloadOutcome {
    // Only a task that is actually running blocks a new attempt; a failed
    // entry for the same song must be retryable.
    let running_here = ctx.download_tasks.with(|list| {
        list.iter()
            .any(|t| t.song_id == song_id && t.error.is_none())
    });
    if running_here {
        ctx.toast("该歌曲正在下载中");
        return DownloadOutcome::Busy;
    }
    if ctx.is_downloaded(song_id) {
        return DownloadOutcome::Skipped;
    }
    match download_song(ctx, song_id).await {
        Ok(()) => {
            COVER_MISS.with(|m| m.borrow_mut().clear());
            ctx.refresh_downloaded_ids();
            DownloadOutcome::Downloaded
        }
        Err(DownloadError::Cancelled) => DownloadOutcome::Busy,
        Err(e) => DownloadOutcome::Failed(e.to_string()),
    }
}

/// Abort a running download. The task entry is removed by `download_song`.
pub fn cancel_download(ctx: &AppCtx, song_id: i64) {
    let ctx = *ctx;
    let controller = RUNNING.with(|map| map.borrow().get(&song_id).cloned());
    match controller {
        Some(controller) => {
            controller.abort();
        }
        None => {
            // Not running in this tab: it is a persisted failed/paused task.
            leptos::task::spawn_local(async move {
                let _ = cache::remove_task(song_id).await;
                ctx.download_tasks
                    .update(|list| list.retain(|t| t.song_id != song_id));
            });
        }
    }
}

/// Retry a failed download from the downloads page.
pub fn retry_download(ctx: &AppCtx, song_id: i64) {
    let ctx = *ctx;
    leptos::task::spawn_local(async move {
        let _ = cache::remove_task(song_id).await;
        match run_download(&ctx, song_id).await {
            DownloadOutcome::Downloaded => ctx.toast("歌曲已下载，可离线播放"),
            DownloadOutcome::Failed(e) => ctx.toast(format!("下载失败：{e}")),
            _ => {}
        }
    });
}

/// Outcome of the startup recovery pass.
#[derive(Debug, Default, Clone, Copy)]
pub struct RecoverySummary {
    pub resumed: usize,
    pub failed: usize,
}

/// Called once at startup: turn tasks left in IndexedDB by a previous page
/// load (closed tab, crash, reload) into visible entries again.
///
/// A task that has an error stays as a retryable failed entry. A task with no
/// error was interrupted mid-download: it is shown as failed with a clear
/// reason so the user can retry with one click, instead of silently
/// resuming a fetch that may be stale.
pub async fn recover_tasks(ctx: &AppCtx) -> RecoverySummary {
    let tasks = match cache::list_tasks().await {
        Ok(tasks) => tasks,
        Err(_) => return RecoverySummary::default(),
    };
    let mut summary = RecoverySummary::default();
    for task in tasks {
        if ctx.is_downloaded(task.song_id) {
            let _ = cache::remove_task(task.song_id).await;
            continue;
        }
        summary.resumed += 1;
        if task.error.is_some() {
            summary.failed += 1;
        }
        let song_id = task.song_id;
        let error = task
            .error
            .clone()
            .unwrap_or_else(|| "下载被中断".to_string());
        let audio_started = task.progress >= 10;
        let progress = task.progress;
        let name = task.name.clone();
        let artists = task.artists.clone();
        ctx.download_tasks.update(|list| {
            if list.iter().any(|t| t.song_id == song_id) {
                return;
            }
            list.push(DownloadTask {
                id: next_task_id(),
                song_id,
                name,
                artists,
                progress,
                audio_started,
                error: Some(error.clone()),
            });
        });
        if task.error.is_none() {
            let _ = cache::put_task(&cache::PersistedTask {
                error: Some("下载被中断".to_string()),
                updated_at: api::now_ms(),
                ..task
            })
            .await;
        }
    }
    summary
}

/// Download many songs one after another. Songs already stored are skipped;
/// each failure is collected. Returns per-song outcomes in input order.
pub async fn download_many(
    ctx: &AppCtx,
    ids: &[i64],
    mut on_one: impl FnMut(usize, usize, i64, &DownloadOutcome),
) -> Vec<DownloadOutcome> {
    let total = ids.len();
    let mut outcomes = Vec::with_capacity(total);
    for (index, id) in ids.iter().enumerate() {
        let outcome = run_download(ctx, *id).await;
        on_one(index + 1, total, *id, &outcome);
        outcomes.push(outcome);
    }
    outcomes
}

/// Human summary for a batch download, e.g. `已下载 3 首，跳过 2 首，失败 1 首`.
pub fn batch_summary(outcomes: &[DownloadOutcome]) -> String {
    let downloaded = outcomes
        .iter()
        .filter(|o| **o == DownloadOutcome::Downloaded)
        .count();
    // A song that is already stored or being downloaded elsewhere is
    // skipped either way; both must show up so the counts add up.
    let skipped = outcomes
        .iter()
        .filter(|o| matches!(o, DownloadOutcome::Skipped | DownloadOutcome::Busy))
        .count();
    let failed = outcomes
        .iter()
        .filter(|o| matches!(o, DownloadOutcome::Failed(_)))
        .count();
    let mut parts = Vec::new();
    if downloaded > 0 {
        parts.push(format!("已下载 {downloaded} 首"));
    }
    if skipped > 0 {
        parts.push(format!("跳过 {skipped} 首"));
    }
    if failed > 0 {
        parts.push(format!("失败 {failed} 首"));
    }
    if parts.is_empty() {
        return "没有需要下载的歌曲".to_string();
    }
    parts.join("，")
}

/// Remove downloaded songs from the cache, then drop every cover and artist
/// avatar no remaining download refers to.
pub fn remove_downloads(ctx: &AppCtx, song_ids: Vec<i64>) {
    let ctx = *ctx;
    leptos::task::spawn_local(async move {
        let mut metas: Vec<cache::SongMeta> = Vec::new();
        for id in &song_ids {
            if let Ok(Some(meta)) = cache::get_meta(*id).await {
                metas.push(meta);
            }
        }
        let mut removed = 0usize;
        for id in &song_ids {
            match cache::remove_download(*id).await {
                Ok(()) => removed += 1,
                Err(e) => ctx.toast(format!("删除失败：{e}")),
            }
        }
        // Covers and avatars are shared between songs; only drop the ones no
        // remaining download refers to.
        let remaining = cache::list_downloads().await.unwrap_or_default();
        let touched_albums: HashSet<i64> = metas
            .iter()
            .map(|m| m.album_id)
            .filter(|a| *a != 0)
            .collect();
        let touched_artists: HashSet<i64> = metas
            .iter()
            .flat_map(|m| m.artist_ids.iter().copied())
            .filter(|a| *a != 0)
            .collect();
        for album_id in touched_albums {
            if remaining.iter().any(|m| m.album_id == album_id) {
                continue;
            }
            let _ = cache::remove_cover(album_id).await;
            forget_local_cover(album_id);
        }
        for artist_id in touched_artists {
            if remaining.iter().any(|m| {
                m.artist_ids.contains(&artist_id) || m.track.artist_ids().contains(&artist_id)
            }) {
                continue;
            }
            let _ = cache::remove_image(&cache::artist_image_key(artist_id)).await;
            forget_local_artist_image(artist_id);
        }
        // A deleted song must not stay queued as a failed task.
        for id in &song_ids {
            let _ = cache::remove_task(*id).await;
        }
        ctx.download_tasks
            .update(|list| list.retain(|t| !song_ids.contains(&t.song_id)));
        ctx.refresh_downloaded_ids();
        if removed > 0 {
            ctx.toast(if removed == 1 {
                "已删除下载".to_string()
            } else {
                format!("已删除 {removed} 首下载")
            });
        }
    });
}

/// Remove one downloaded song from the cache.
pub fn remove_download(ctx: &AppCtx, song_id: i64) {
    remove_downloads(ctx, vec![song_id]);
}

/// Ask the user before deleting one downloaded song (upstream confirm style).
pub fn confirm_remove_download(name: &str) -> bool {
    let message = if name.trim().is_empty() {
        "确定要删除这首已下载的歌曲吗？".to_string()
    } else {
        format!("确定要删除已下载的歌曲 {name}？")
    };
    web_sys::window()
        .and_then(|w| w.confirm_with_message(&message).ok())
        .unwrap_or(false)
}

/// Delete every downloaded song.
pub fn clear_downloads(ctx: &AppCtx) {
    let ctx = *ctx;
    leptos::task::spawn_local(async move {
        match cache::clear_all().await {
            Ok(()) => {
                forget_all_local_images();
                COVER_MISS.with(|m| m.borrow_mut().clear());
                ctx.download_tasks.update(|list| list.clear());
                ctx.refresh_downloaded_ids();
                ctx.toast("已清空所有下载");
            }
            Err(e) => ctx.toast(format!("清空失败：{e}")),
        }
    });
}

/// Convert a lyric payload into the player's reactive lyric state.
pub fn lyric_state(payload: shared::LyricPayload) -> crate::store::LyricState {
    crate::store::LyricState {
        lrc: payload.lrc.map(|l| l.lyric).unwrap_or_default(),
        tlyric: payload.tlyric.map(|l| l.lyric).unwrap_or_default(),
        romalrc: payload.romalrc.map(|l| l.lyric).unwrap_or_default(),
    }
}

/// Lyrics for a downloaded song, read from IndexedDB. Falls back to the
/// network only when the download has no lyric stored (e.g. the song is
/// instrumental or the lyric request failed at download time).
pub async fn lyric_from_download(song_id: i64) -> Result<crate::store::LyricState, String> {
    if let Some(json) = cache::get_lyric(song_id).await.unwrap_or(None)
        && let Ok(payload) = serde_json::from_value::<shared::LyricPayload>(json)
    {
        return Ok(lyric_state(payload));
    }
    api::fetch_lyric_full(song_id).await.map(lyric_state)
}

// ---------- local cover art ----------

thread_local! {
    /// album id -> `blob:` URL for covers that were stored by a download.
    /// Object URLs are valid for the lifetime of the document, so one is
    /// created per album and reused.
    static COVER_URLS: RefCell<HashMap<i64, String>> = RefCell::new(HashMap::new());
    /// album ids known NOT to have a local cover (avoids repeated IDB reads).
    static COVER_MISS: RefCell<HashSet<i64>> = RefCell::new(HashSet::new());
}

/// Resolve a cover image source, preferring the copy stored in IndexedDB by a
/// download. `network` is what the page would use online. The signal settles
/// asynchronously: it starts as `network` and flips to the blob URL once the
/// local cover has been read.
pub fn local_cover_source(album_id: i64, network: String) -> Memo<String> {
    let local = RwSignal::new(None::<String>);
    let cached = COVER_URLS.with(|m| m.borrow().get(&album_id).cloned());
    match cached {
        Some(url) => local.set(Some(url)),
        None if album_id != 0 && !COVER_MISS.with(|m| m.borrow().contains(&album_id)) => {
            leptos::task::spawn_local(async move {
                let bytes = cache::get_cover(album_id).await.ok().flatten();
                let url = bytes
                    .as_deref()
                    .and_then(cover_object_url)
                    .filter(|u| !u.is_empty());
                match url {
                    Some(url) => {
                        COVER_URLS.with(|m| m.borrow_mut().insert(album_id, url.clone()));
                        local.set(Some(url));
                    }
                    None => {
                        COVER_MISS.with(|m| {
                            m.borrow_mut().insert(album_id);
                        });
                    }
                }
            });
        }
        None => {}
    }
    Memo::new(move |_| local.get().unwrap_or_else(|| network.clone()))
}

/// Drop the cached blob URL for an album (called when its cover is deleted).
pub fn forget_local_cover(album_id: i64) {
    COVER_MISS.with(|m| m.borrow_mut().remove(&album_id));
    if let Some(url) = COVER_URLS.with(|m| m.borrow_mut().remove(&album_id)) {
        let _ = web_sys::Url::revoke_object_url(&url);
    }
}

fn cover_object_url(bytes: &[u8]) -> Option<String> {
    let parts = js_sys::Array::new();
    parts.push(js_sys::Uint8Array::from(bytes).as_ref());
    let options = web_sys::BlobPropertyBag::new();
    options.set_type("image/jpeg");
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &options).ok()?;
    web_sys::Url::create_object_url_with_blob(&blob).ok()
}

// ---------- local artist images ----------

thread_local! {
    /// artist id -> `blob:` URL for avatars stored by a download.
    static ARTIST_IMAGE_URLS: RefCell<HashMap<i64, String>> = RefCell::new(HashMap::new());
    /// artist ids known NOT to have a local avatar.
    static ARTIST_IMAGE_MISS: RefCell<HashSet<i64>> = RefCell::new(HashSet::new());
}

/// Resolve an artist avatar, preferring the copy stored by a download.
/// Behaves like [`local_cover_source`].
pub fn local_artist_image_source(artist_id: i64, network: String) -> Memo<String> {
    let local = RwSignal::new(None::<String>);
    let cached = ARTIST_IMAGE_URLS.with(|m| m.borrow().get(&artist_id).cloned());
    match cached {
        Some(url) => local.set(Some(url)),
        None if artist_id != 0 && !ARTIST_IMAGE_MISS.with(|m| m.borrow().contains(&artist_id)) => {
            leptos::task::spawn_local(async move {
                let bytes = cache::get_image(&cache::artist_image_key(artist_id))
                    .await
                    .ok()
                    .flatten();
                let url = bytes
                    .as_deref()
                    .and_then(cover_object_url)
                    .filter(|u| !u.is_empty());
                match url {
                    Some(url) => {
                        ARTIST_IMAGE_URLS.with(|m| m.borrow_mut().insert(artist_id, url.clone()));
                        local.set(Some(url));
                    }
                    None => {
                        ARTIST_IMAGE_MISS.with(|m| m.borrow_mut().insert(artist_id));
                    }
                }
            });
        }
        None => {}
    }
    Memo::new(move |_| local.get().unwrap_or_else(|| network.clone()))
}

/// Drop the cached blob URL for an artist avatar.
pub fn forget_local_artist_image(artist_id: i64) {
    ARTIST_IMAGE_MISS.with(|m| m.borrow_mut().remove(&artist_id));
    if let Some(url) = ARTIST_IMAGE_URLS.with(|m| m.borrow_mut().remove(&artist_id)) {
        let _ = web_sys::Url::revoke_object_url(&url);
    }
}

/// Drop every cached cover and avatar blob URL (after "clear all").
pub fn forget_all_local_images() {
    COVER_MISS.with(|m| m.borrow_mut().clear());
    ARTIST_IMAGE_MISS.with(|m| m.borrow_mut().clear());
    let covers: Vec<String> = COVER_URLS.with(|m| m.borrow_mut().drain().map(|(_, u)| u).collect());
    let avatars: Vec<String> =
        ARTIST_IMAGE_URLS.with(|m| m.borrow_mut().drain().map(|(_, u)| u).collect());
    for url in covers.into_iter().chain(avatars) {
        let _ = web_sys::Url::revoke_object_url(&url);
    }
}

/// "Download all" for a playlist or album. Confirms the count first, then
/// queues every song (the whole playlist, including tracks that are not
/// loaded on the page yet) and reports a summary when done.
pub fn download_playlist(ctx: &AppCtx, playlist_id: i64) {
    let ctx = *ctx;
    spawn_local(async move {
        let playlist = match api::fetch_playlist(playlist_id).await {
            Ok(playlist) => playlist,
            Err(e) => {
                ctx.toast(format!("获取歌单失败：{e}"));
                return;
            }
        };
        let mut ids: Vec<i64> = if !playlist.track_ids.is_empty() {
            playlist.track_ids.iter().map(|t| t.id).collect()
        } else {
            playlist.tracks.iter().map(|t| t.id).collect()
        };
        ids.retain(|id| *id > 0);
        ids.dedup();
        if !confirm_batch(&ctx, &ids, "歌单").await {
            return;
        }
        let outcomes = download_many(&ctx, &ids, |_, _, _, _| {}).await;
        ctx.toast(batch_summary(&outcomes));
    });
}

/// [`download_playlist`] for an album.
pub fn download_album(ctx: &AppCtx, album_id: i64) {
    let ctx = *ctx;
    spawn_local(async move {
        let album = match api::fetch_album(album_id).await {
            Ok(album) => album,
            Err(e) => {
                ctx.toast(format!("获取专辑失败：{e}"));
                return;
            }
        };
        let mut ids: Vec<i64> = album.songs.iter().map(|t| t.id).collect();
        ids.retain(|id| *id > 0);
        if !confirm_batch(&ctx, &ids, "专辑").await {
            return;
        }
        let outcomes = download_many(&ctx, &ids, |_, _, _, _| {}).await;
        ctx.toast(batch_summary(&outcomes));
    });
}

/// Ask before queuing a batch. Returns false when there is nothing new.
///
/// Reads IndexedDB rather than the in-memory index: a download that finished
/// a moment ago may not be reflected in the index yet, and the confirmation
/// must agree with what the batch will actually skip.
async fn confirm_batch(ctx: &AppCtx, ids: &[i64], kind: &str) -> bool {
    let stored: HashSet<i64> = cache::list_downloads()
        .await
        .map(|list| list.into_iter().map(|m| m.id).collect())
        .unwrap_or_default();
    // Bring the index in line so the batch skips these without refetching.
    ctx.downloaded_ids.set({
        let mut all: Vec<i64> = stored.iter().copied().collect();
        all.sort_unstable();
        all
    });
    let new_count = ids.iter().filter(|id| !stored.contains(id)).count();
    if new_count == 0 {
        ctx.toast("这些歌曲都已下载");
        return false;
    }
    let total = ids.len();
    let message = if new_count == total {
        format!("确定要下载这{kind}里的 {total} 首歌曲吗？")
    } else {
        format!(
            "确定要下载这{kind}里的 {total} 首歌曲吗（其中 {} 首已下载，将跳过）？",
            total - new_count
        )
    };
    web_sys::window()
        .and_then(|w| w.confirm_with_message(&message).ok())
        .unwrap_or(false)
}
