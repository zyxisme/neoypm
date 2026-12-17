//! Shared UI components: sidebar, track list, player bar, overlays.

use crate::player;
use crate::store::{AppCtx, format_time};
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::components::A;
use leptos_router::hooks::use_navigate;
use shared::{Album, Playlist, Track, format_count, format_duration};

#[component]
pub fn Spinner() -> impl IntoView {
    view! { <div class="spinner"></div> }
}

#[component]
pub fn ErrorView(message: String) -> impl IntoView {
    view! { <div class="error-box">"⚠️ " {message}</div> }
}

#[component]
pub fn Cover(
    src: String,
    #[prop(optional)] size: u32,
    #[prop(optional)] class: String,
) -> impl IntoView {
    let size = if size == 0 { 200 } else { size };
    let style = format!("width:{size}px;height:{size}px;");
    if src.is_empty() {
        view! {
            <div class=format!("cover placeholder {class}") style=style>
                <span>"♪"</span>
            </div>
        }
        .into_any()
    } else {
        view! {
            <div class=format!("cover {class}") style=style>
                <img src=src alt="" loading="lazy" />
            </div>
        }
        .into_any()
    }
}

#[component]
pub fn PlaylistCard(playlist: Playlist) -> impl IntoView {
    let navigate = use_navigate();
    let id = playlist.id;
    let cover = playlist.cover(320);
    let display_name = playlist.name.clone();
    let title_attr = playlist.name.clone();
    let plays = playlist.plays();
    let go = move |_| navigate(&format!("/playlist/{id}"), Default::default());
    view! {
        <div class="card playlist-card" on:click=go>
            <div class="card-art">
                <Cover src=cover size=0 class="card-cover".to_string() />
                <div class="card-plays">{format!("▶ {}", format_count(plays))}</div>
            </div>
            <div class="card-title" title=title_attr>{display_name}</div>
        </div>
    }
}

#[component]
pub fn AlbumCard(album: Album) -> impl IntoView {
    let navigate = use_navigate();
    let id = album.id;
    let cover = album.cover(320);
    let display_name = album.name.clone();
    let title_attr = album.name.clone();
    let display_artist = album.artist_name();
    let artist_attr = album.artist_name();
    let go = move |_| navigate(&format!("/album/{id}"), Default::default());
    view! {
        <div class="card" on:click=go>
            <div class="card-art">
                <Cover src=cover size=0 class="card-cover".to_string() />
            </div>
            <div class="card-title" title=title_attr>{display_name}</div>
            <div class="card-sub" title=artist_attr>{display_artist}</div>
        </div>
    }
}

#[component]
#[allow(unused_variables)]
pub fn TrackList(
    tracks: Vec<Track>,
    #[prop(optional, into)] source: String,
    #[prop(optional)] show_album: bool,
) -> impl IntoView {
    let ctx = use_context::<AppCtx>().expect("AppCtx");
    let current_id =
        Memo::new(move |_| ctx.player.get().current.as_ref().map(|t| t.id).unwrap_or(0));
    let all_tracks = tracks.clone();
    let rows = tracks
        .into_iter()
        .enumerate()
        .map(|(index, track)| {
            let ctx_click = ctx.clone();
            let ctx_like = ctx.clone();
            let play_queue = all_tracks.clone();
            let dbl_queue = all_tracks.clone();
            let id = track.id;
            let likes = ctx.liked;
            let is_liked = Memo::new(move |_| likes.get().contains(&id));
            let cover = track.cover(64);
            let name = track.name.clone();
            let name_title = track.name.clone();
            let artists = track.artist_names();
            let album_name = track.album_name();
            let album_title = track.album_name();
            let duration = format_duration(track.duration_ms());
            let vip = track.fee == 1 || track.fee == 4;
            view! {
                <div
                    class="track-row"
                    class:playing=move || current_id.get() == id
                    on:dblclick=move |_| {
                        player::play_track(&ctx_click, dbl_queue.clone(), index);
                    }
                >
                    <div class="track-index">{index + 1}</div>
                    <div class="track-main" on:click={
                        let ctx_play = ctx.clone();
                        move |_| player::play_track(&ctx_play, play_queue.clone(), index)
                    }>
                        <Cover src=cover size=40 />
                        <div class="track-meta">
                            <div class="track-name" title=name_title>
                                {name}
                                {vip.then(|| view! { <span class="tag vip">"VIP"</span> })}
                            </div>
                            <div class="track-artists">{artists}</div>
                        </div>
                    </div>
                    {show_album.then(|| view! {
                        <div class="track-album" title=album_title>{album_name}</div>
                    })}
                    <div class="track-actions">
                        <button
                            class="icon-btn heart"
                            class:active=move || is_liked.get()
                            title="喜欢"
                            on:click=move |_| player::toggle_like(&ctx_like, id)
                        >
                            {move || if is_liked.get() { "♥" } else { "♡" }}
                        </button>
                    </div>
                    <div class="track-duration">{duration}</div>
                </div>
            }
        })
        .collect_view();
    view! { <div class="track-list">{rows}</div> }
}

#[component]
pub fn Sidebar() -> impl IntoView {
    let ctx = use_context::<AppCtx>().expect("AppCtx");
    let user = ctx.user;
    let navigate = use_navigate();
    let nav_brand = navigate.clone();
    let nav_logout = navigate.clone();
    let ctx_logout = ctx.clone();
    let logout = move |_| {
        let ctx = ctx_logout.clone();
        let navigate = nav_logout.clone();
        spawn_local(async move {
            let _ = crate::api::logout().await;
            ctx.user.set(None);
            ctx.liked.set(Vec::new());
            ctx.toast("已退出登录");
            navigate("/", Default::default());
        });
    };
    let ctx_fm = ctx.clone();
    let user_panel = move || match user.get() {
        Some(profile) => {
            let nickname = profile.nickname.clone();
            let avatar = profile.avatar_url.clone();
            view! {
                <div class="user-panel">
                    <img class="avatar" src=avatar alt="" />
                    <div class="user-meta">
                        <div class="user-name">{nickname}</div>
                        <button class="link-btn" on:click=logout.clone()>"退出登录"</button>
                    </div>
                </div>
            }
            .into_any()
        }
        None => view! {
            <div class="user-panel">
                <div class="avatar placeholder">"👤"</div>
                <div class="user-meta">
                    <div class="user-name">"未登录"</div>
                    <A href="/login" attr:class="link-btn">"登录网易云"</A>
                </div>
            </div>
        }
        .into_any(),
    };
    view! {
        <aside class="sidebar">
            <div class="brand" on:click=move |_| nav_brand("/", Default::default())>
                <div class="brand-logo">"♪"</div>
                <div class="brand-text">"YesPlayMusic"</div>
            </div>
            <nav class="nav">
                <NavLink href="/" label="发现音乐" icon="🏠" />
                <NavLink href="/explore" label="探索" icon="🧭" />
                <NavLink href="/search" label="搜索" icon="🔍" />
                <NavLink href="/library" label="音乐库" icon="📚" />
                <NavLink href="/daily" label="每日推荐" icon="📅" />
            </nav>
            <div class="sidebar-section-title">"快捷入口"</div>
            <div class="nav">
                <button class="nav-link" on:click=move |_| player::play_personal_fm(&ctx_fm)>
                    <span class="nav-icon">"📻"</span>
                    <span>"私人 FM"</span>
                </button>
                <NavLink href="/settings" label="设置" icon="⚙️" />
            </div>
            <div class="sidebar-footer">{user_panel}</div>
            <div class="sidebar-hint">"Rust · 单二进制 · 同源 API"</div>
        </aside>
    }
}

#[component]
fn NavLink(href: &'static str, label: &'static str, icon: &'static str) -> impl IntoView {
    view! {
        <A href=href attr:class="nav-link">
            <span class="nav-icon">{icon}</span>
            <span>{label}</span>
        </A>
    }
}

#[component]
pub fn PlayerBar() -> impl IntoView {
    let ctx = use_context::<AppCtx>().expect("AppCtx");
    let state = ctx.player;
    let navigate = use_navigate();
    let on_seek = {
        let ctx = ctx.clone();
        move |ev| {
            let value: f64 = event_target_value(&ev).parse().unwrap_or(0.0);
            player::seek(&ctx, value);
        }
    };
    let on_volume = {
        let ctx = ctx.clone();
        move |ev| {
            let value: f64 = event_target_value(&ev).parse().unwrap_or(0.0);
            player::set_volume(&ctx, value / 100.0);
        }
    };
    view! {
        <footer class="player-bar" class:hidden=move || state.get().current.is_none()>
            {move || {
                let s = state.get();
                let Some(track) = s.current.clone() else {
                    return view! { <div></div> }.into_any();
                };
                let liked_memo = Memo::new(move |_| ctx.liked.get().contains(&track.id));
                let cover = track.cover(96);
                let title = track.name.clone();
                let title_attr = track.name.clone();
                let artists = track.artist_names();
                let duration = if s.duration > 0.0 {
                    s.duration
                } else {
                    track.duration_ms() as f64 / 1000.0
                };
                let progress = if duration > 0.0 {
                    (s.time / duration).clamp(0.0, 1.0) * 100.0
                } else {
                    0.0
                };
                let album_id = track.album_ref().map(|a| a.id).unwrap_or(0);
                let nav_album = navigate.clone();
                let ctx_mode = ctx.clone();
                let ctx_prev = ctx.clone();
                let ctx_play = ctx.clone();
                let ctx_next = ctx.clone();
                let ctx_lyrics = ctx.clone();
                let ctx_like = ctx.clone();
                let ctx_mute = ctx.clone();
                let ctx_queue = ctx.clone();
                let mode_icon = s.mode.icon();
                let mode_label = s.mode.label();
                let play_icon = if s.loading {
                    "…"
                } else if s.playing {
                    "⏸"
                } else {
                    "▶"
                };
                let muted = s.muted;
                let show_queue = s.show_queue;
                let show_lyrics = s.show_lyrics;
                let volume_pct = (s.volume * 100.0).to_string();
                view! {
                    <div class="player-track" on:click=move |_| {
                        if album_id > 0 {
                            nav_album(&format!("/album/{album_id}"), Default::default());
                        }
                    }>
                        <Cover src=cover size=48 />
                        <div class="player-info">
                            <div class="player-title" title=title_attr>{title}</div>
                            <div class="player-artist">{artists}</div>
                        </div>
                    </div>
                    <div class="player-center">
                        <div class="player-controls">
                            <button class="icon-btn" title=mode_label on:click=move |_| player::cycle_mode(&ctx_mode)>{mode_icon}</button>
                            <button class="icon-btn" title="上一首" on:click=move |_| player::play_prev(&ctx_prev)>"⏮"</button>
                            <button class="play-btn" title="播放/暂停" on:click=move |_| player::toggle_play(&ctx_play)>{play_icon}</button>
                            <button class="icon-btn" title="下一首" on:click=move |_| player::play_next(&ctx_next, true)>"⏭"</button>
                            <button class="icon-btn" title="歌词" class:active=show_lyrics on:click=move |_| player::toggle_lyrics(&ctx_lyrics)>"词"</button>
                        </div>
                        <div class="player-progress">
                            <span class="time">{format_time(s.time)}</span>
                            <div class="range-wrap">
                                <div class="range-fill" style=format!("width:{progress}%")></div>
                                <input
                                    type="range"
                                    min="0"
                                    max=duration.to_string()
                                    step="0.5"
                                    prop:value=s.time.to_string()
                                    on:change=on_seek.clone()
                                />
                            </div>
                            <span class="time">{format_time(duration)}</span>
                        </div>
                    </div>
                    <div class="player-right">
                        <button
                            class="icon-btn heart"
                            class:active=move || liked_memo.get()
                            title="喜欢"
                            on:click=move |_| player::toggle_like(&ctx_like, track.id)
                        >
                            {move || if liked_memo.get() { "♥" } else { "♡" }}
                        </button>
                        <button class="icon-btn" title="音量" on:click=move |_| player::toggle_mute(&ctx_mute)>
                            {if muted { "🔇" } else { "🔊" }}
                        </button>
                        <input
                            class="volume-slider"
                            type="range"
                            min="0"
                            max="100"
                            prop:value=volume_pct
                            on:input=on_volume.clone()
                        />
                        <button class="icon-btn" title="播放队列" class:active=show_queue on:click=move |_| player::toggle_queue(&ctx_queue)>"☰"</button>
                    </div>
                }
                .into_any()
            }}
        </footer>
    }
}

#[component]
pub fn LyricsOverlay() -> impl IntoView {
    let ctx = use_context::<AppCtx>().expect("AppCtx");
    let active_index = Memo::new(move |_| {
        let time = ctx.player.get().time;
        let lines = ctx.lyrics.get();
        let mut idx = 0usize;
        for (i, (t, text)) in lines.iter().enumerate() {
            if *t <= time + 0.2 && !text.is_empty() {
                idx = i;
            }
        }
        idx
    });
    view! {
        {move || {
            if !ctx.player.get().show_lyrics {
                return view! { <div></div> }.into_any();
            }
            let track = ctx.player.get().current;
            let title = track.as_ref().map(|t| t.name.clone()).unwrap_or_default();
            let artist = track.as_ref().map(|t| t.artist_names()).unwrap_or_default();
            let lines = ctx.lyrics.get();
            let current = active_index.get();
            let rows = if lines.is_empty() {
                view! { <div class="lyric-empty">"暂无歌词"</div> }.into_any()
            } else {
                lines
                    .into_iter()
                    .enumerate()
                    .map(|(i, (_, text))| {
                        let active = i == current;
                        view! { <div class="lyric-line" class:active=active>{text}</div> }
                    })
                    .collect_view()
                    .into_any()
            };
            let ctx_overlay = ctx.clone();
            let ctx_close = ctx.clone();
            view! {
                <div class="lyrics-overlay" on:click=move |_| player::toggle_lyrics(&ctx_overlay)>
                    <div class="lyrics-inner" on:click=|ev| ev.stop_propagation()>
                        <div class="lyrics-head">
                            <div>
                                <div class="lyrics-title">{title}</div>
                                <div class="lyrics-artist">{artist}</div>
                            </div>
                            <button class="icon-btn" on:click=move |_| player::toggle_lyrics(&ctx_close)>"✕"</button>
                        </div>
                        <div class="lyrics-body">{rows}</div>
                    </div>
                </div>
            }
            .into_any()
        }}
    }
}

#[component]
pub fn QueueDrawer() -> impl IntoView {
    let ctx = use_context::<AppCtx>().expect("AppCtx");
    view! {
        {move || {
            let s = ctx.player.get();
            if !s.show_queue {
                return view! { <div></div> }.into_any();
            }
            let queue = s.queue.clone();
            let current_index = s.index;
            let count = queue.len();
            let rows = queue
                .into_iter()
                .enumerate()
                .map(|(i, track)| {
                    let ctx_click = ctx.clone();
                    let q = s.queue.clone();
                    let cover = track.cover(64);
                    let name = track.name.clone();
                    let artist = track.artist_names();
                    let duration = format_duration(track.duration_ms());
                    view! {
                        <div
                            class="queue-row"
                            class:active=i == current_index
                            on:click=move |_| player::play_track(&ctx_click, q.clone(), i)
                        >
                            <Cover src=cover size=36 />
                            <div class="queue-meta">
                                <div class="queue-name">{name}</div>
                                <div class="queue-artist">{artist}</div>
                            </div>
                            <div class="queue-time">{duration}</div>
                        </div>
                    }
                })
                .collect_view();
            let ctx_close = ctx.clone();
            view! {
                <aside class="queue-drawer">
                    <div class="queue-head">
                        <span>"播放队列 · " {count}</span>
                        <button class="icon-btn" on:click=move |_| player::toggle_queue(&ctx_close)>"✕"</button>
                    </div>
                    <div class="queue-list">{rows}</div>
                </aside>
            }
            .into_any()
        }}
    }
}

#[component]
pub fn ToastHost() -> impl IntoView {
    let ctx = use_context::<AppCtx>().expect("AppCtx");
    view! {
        <div class="toast-host">
            {move || {
                ctx.toasts
                    .get()
                    .into_iter()
                    .map(|t| view! { <div class="toast">{t.text}</div> })
                    .collect_view()
            }}
        </div>
    }
}
