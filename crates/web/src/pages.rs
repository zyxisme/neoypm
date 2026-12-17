//! Route pages.

use crate::api;
use crate::components::{AlbumCard, Cover, ErrorView, PlaylistCard, Spinner, TrackList};
use crate::player;
use crate::store::AppCtx;
use crate::util;
use gloo_timers::future::TimeoutFuture;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::components::A;
use leptos_router::hooks::{use_navigate, use_params_map, use_query_map};
use serde_json::Value;
use shared::{Album, ArtistRef, Playlist, Track, format_count, format_duration};

fn require_context() -> AppCtx {
    use_context::<AppCtx>().expect("AppCtx must be provided")
}

// ---------------- Home ----------------

#[component]
pub fn HomePage() -> impl IntoView {
    let personalized = LocalResource::new(|| api::fetch_personalized(12));
    let new_songs = LocalResource::new(|| api::fetch_new_songs("0"));
    let ctx = require_context();

    view! {
        <div class="page">
            <div class="hero">
                <div class="hero-text">
                    <h1>"发现音乐"</h1>
                    <p>"用 Rust 重写的 YesPlayMusic：内嵌网易云 API，单二进制部署。"</p>
                    <div class="hero-actions">
                        <button class="btn primary" on:click={
                            let ctx = ctx.clone();
                            move |_| player::play_personal_fm(&ctx)
                        }>"📻 播放私人 FM"</button>
                        <A href="/explore" attr:class="btn">"浏览排行榜"</A>
                    </div>
                </div>
                <div class="hero-art">"♪"</div>
            </div>

            <section class="section">
                <div class="section-head">
                    <h2>"推荐歌单"</h2>
                    <A href="/explore" attr:class="section-more">"更多 ›"</A>
                </div>
                {move || match personalized.get() {
                    None => view! { <div class="loading"><Spinner/>"加载推荐歌单..."</div> }.into_any(),
                    Some(Err(e)) => view! { <ErrorView message=e/> }.into_any(),
                    Some(Ok(list)) => view! {
                        <div class="grid cards">
                            {list.into_iter().map(|p| view! { <PlaylistCard playlist=p/> }).collect_view()}
                        </div>
                    }.into_any(),
                }}
            </section>

            <section class="section">
                <div class="section-head">
                    <h2>"新歌速递"</h2>
                </div>
                {move || match new_songs.get() {
                    None => view! { <div class="loading"><Spinner/>"加载新歌..."</div> }.into_any(),
                    Some(Err(e)) => view! { <ErrorView message=e/> }.into_any(),
                    Some(Ok(list)) => {
                        let list: Vec<Track> = list.into_iter().take(20).collect();
                        view! {
                            <TrackList tracks=list source="新歌速递".to_string() show_album=true />
                        }.into_any()
                    },
                }}
            </section>
        </div>
    }
}

// ---------------- Explore ----------------

#[component]
pub fn ExplorePage() -> impl IntoView {
    let toplist = LocalResource::new(api::fetch_toplist);
    let albums = LocalResource::new(|| api::fetch_new_albums("ALL", 18));
    view! {
        <div class="page">
            <h1 class="page-title">"探索"</h1>
            <section class="section">
                <div class="section-head"><h2>"排行榜"</h2></div>
                {move || match toplist.get() {
                    None => view! { <div class="loading"><Spinner/>"加载排行榜..."</div> }.into_any(),
                    Some(Err(e)) => view! { <ErrorView message=e/> }.into_any(),
                    Some(Ok(list)) => view! {
                        <div class="grid cards">
                            {list.into_iter().map(|p| view! { <PlaylistCard playlist=p/> }).collect_view()}
                        </div>
                    }.into_any(),
                }}
            </section>
            <section class="section">
                <div class="section-head"><h2>"新碟上架"</h2></div>
                {move || match albums.get() {
                    None => view! { <div class="loading"><Spinner/>"加载新碟..."</div> }.into_any(),
                    Some(Err(e)) => view! { <ErrorView message=e/> }.into_any(),
                    Some(Ok(list)) => view! {
                        <div class="grid cards">
                            {list.into_iter().map(|a| view! { <AlbumCard album=a/> }).collect_view()}
                        </div>
                    }.into_any(),
                }}
            </section>
        </div>
    }
}

// ---------------- Search ----------------

#[component]
pub fn SearchPage() -> impl IntoView {
    let query = use_query_map();
    let navigate = use_navigate();
    let keywords = Memo::new(move |_| query.get().get("q").unwrap_or_default());
    let input = RwSignal::new(String::new());
    // sync input with URL when landing directly
    Effect::new(move |_| {
        let kw = keywords.get();
        if !kw.is_empty() {
            input.set(kw);
        }
    });
    let tab = RwSignal::new(1u32);
    let results = LocalResource::new(move || {
        let kw = keywords.get();
        let kind = tab.get();
        async move {
            if kw.trim().is_empty() {
                Ok(Value::Null)
            } else {
                api::search(&kw, kind, 30).await
            }
        }
    });
    let submit = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        let kw = input.get_untracked();
        if kw.trim().is_empty() {
            return;
        }
        navigate(
            &format!("/search?q={}", api::encode_component(&kw)),
            Default::default(),
        );
    };
    let tabs = [(1u32, "单曲"), (1000, "歌单"), (10, "专辑"), (100, "歌手")];
    view! {
        <div class="page">
            <h1 class="page-title">"搜索"</h1>
            <form class="search-form" on:submit=submit>
                <input
                    class="search-input"
                    type="search"
                    placeholder="搜索歌曲、歌手、专辑、歌单..."
                    prop:value=input
                    on:input=move |ev| input.set(event_target_value(&ev))
                />
                <button class="btn primary" type="submit">"搜索"</button>
            </form>
            <div class="tabs">
                {tabs.iter().map(|(kind, label)| {
                    let kind = *kind;
                    view! {
                        <button
                            class="tab"
                            class:active=move || tab.get() == kind
                            on:click=move |_| tab.set(kind)
                        >{*label}</button>
                    }
                }).collect_view()}
            </div>
            {move || {
                let kw = keywords.get();
                if kw.trim().is_empty() {
                    return view! { <div class="empty">"输入关键词开始搜索"</div> }.into_any();
                }
                match results.get() {
                    None => view! { <div class="loading"><Spinner/>"搜索中..."</div> }.into_any(),
                    Some(Err(e)) => view! { <ErrorView message=e/> }.into_any(),
                    Some(Ok(value)) => render_search_results(value, tab.get_untracked()),
                }
            }}
        </div>
    }
}

fn render_search_results(value: Value, kind: u32) -> AnyView {
    let result = value.get("result").cloned().unwrap_or(Value::Null);
    match kind {
        1 => {
            let tracks: Vec<Track> = result
                .get("songs")
                .cloned()
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or_default();
            if tracks.is_empty() {
                view! { <div class="empty">"没有找到歌曲"</div> }.into_any()
            } else {
                view! { <TrackList tracks=tracks source="搜索结果".to_string() show_album=true /> }
                    .into_any()
            }
        }
        1000 => {
            let list: Vec<Playlist> = result
                .get("playlists")
                .cloned()
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or_default();
            if list.is_empty() {
                view! { <div class="empty">"没有找到歌单"</div> }.into_any()
            } else {
                view! {
                    <div class="grid cards">
                        {list.into_iter().map(|p| view! { <PlaylistCard playlist=p/> }).collect_view()}
                    </div>
                }.into_any()
            }
        }
        10 => {
            let list: Vec<Album> = result
                .get("albums")
                .cloned()
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or_default();
            if list.is_empty() {
                view! { <div class="empty">"没有找到专辑"</div> }.into_any()
            } else {
                view! {
                    <div class="grid cards">
                        {list.into_iter().map(|a| view! { <AlbumCard album=a/> }).collect_view()}
                    </div>
                }
                .into_any()
            }
        }
        _ => {
            let list: Vec<Value> = result
                .get("artists")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            if list.is_empty() {
                view! { <div class="empty">"没有找到歌手"</div> }.into_any()
            } else {
                view! {
                    <div class="grid artists">
                        {list.into_iter().map(|a| {
                            let id = a.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
                            let name = a.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
                            let pic = shared::thumb(a.get("picUrl").and_then(|v| v.as_str()).unwrap_or(""), 200);
                            let album_size = a.get("albumSize").and_then(|v| v.as_i64()).unwrap_or(0);
                            view! {
                                <div class="artist-card">
                                    <A href=format!("/artist/{id}") attr:class="artist-link">
                                        <Cover src=pic size=120 class="round".to_string() />
                                        <div class="artist-name">{name}</div>
                                        <div class="artist-sub">{format!("{album_size} 张专辑")}</div>
                                    </A>
                                </div>
                            }
                        }).collect_view()}
                    </div>
                }.into_any()
            }
        }
    }
}

// ---------------- Playlist ----------------

#[component]
pub fn PlaylistPage() -> impl IntoView {
    let params = use_params_map();
    let ctx = require_context();
    let id = Memo::new(move |_| {
        params
            .get()
            .get("id")
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0)
    });
    let res = LocalResource::new(move || {
        let id = id.get();
        async move {
            if id == 0 {
                Err("无效的歌单 ID".to_string())
            } else {
                api::fetch_playlist(id).await
            }
        }
    });
    view! {
        <div class="page">
            {move || match res.get() {
                None => view! { <div class="loading"><Spinner/>"加载歌单..."</div> }.into_any(),
                Some(Err(e)) => view! { <ErrorView message=e/> }.into_any(),
                Some(Ok(playlist)) => {
                    let tracks = playlist.tracks.clone();
                    let pctx = ctx.clone();
                    let queue = tracks.clone();
                    let cover = playlist.cover(240);
                    let name = playlist.name.clone();
                    let name_title = playlist.name.clone();
                    let source_name = playlist.name.clone();
                    let desc = playlist.description.clone().unwrap_or_default();
                    let creator = playlist.creator.clone();
                    let count = playlist.count();
                    let plays = playlist.plays();
                    let pid = playlist.id;
                    let has_tracks = !tracks.is_empty();
                    view! {
                        <div class="detail-head">
                            <Cover src=cover size=220 class="detail-cover".to_string() />
                            <div class="detail-info">
                                <div class="detail-badge">"歌单"</div>
                                <h1 class="detail-title" title=name_title>{name}</h1>
                                <div class="detail-meta">
                                    {creator.as_ref().map(|c| view! {
                                        <span class="creator">
                                            <img class="avatar-sm" src=c.avatar_url.clone() alt="" />
                                            {c.nickname.clone()}
                                        </span>
                                    })}
                                    <span>{format!("{count} 首歌曲")}</span>
                                    <span>{format!("播放 {}", format_count(plays))}</span>
                                </div>
                                {(!desc.is_empty()).then(|| view! { <p class="detail-desc">{desc}</p> })}
                                <div class="detail-actions">
                                    <button class="btn primary" disabled=!has_tracks on:click={
                                        let pctx = pctx.clone();
                                        let queue = queue.clone();
                                        move |_| player::play_track(&pctx, queue.clone(), 0)
                                    }>"▶ 播放全部"</button>
                                    <button class="btn" on:click={
                                        let pctx = pctx.clone();
                                        move |_| {
                                            let pctx = pctx.clone();
                                            spawn_local(async move {
                                                let result = api::api("/playlist/subscribe", &[
                                                    ("id", pid.to_string()),
                                                    ("t", "1".to_string()),
                                                ])
                                                .await
                                                .and_then(api::ensure_ok);
                                                match result {
                                                    Ok(_) => pctx.toast("已收藏歌单"),
                                                    Err(e) => pctx.toast(format!("收藏失败：{e}")),
                                                }
                                            });
                                        }
                                    }>"收藏歌单"</button>
                                </div>
                            </div>
                        </div>
                        <TrackList tracks=tracks source=source_name show_album=true />
                    }.into_any()
                }
            }}
        </div>
    }
}

// ---------------- Album ----------------

#[component]
pub fn AlbumPage() -> impl IntoView {
    let params = use_params_map();
    let ctx = require_context();
    let id = Memo::new(move |_| {
        params
            .get()
            .get("id")
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0)
    });
    let res = LocalResource::new(move || {
        let id = id.get();
        async move {
            if id == 0 {
                Err("无效的专辑 ID".to_string())
            } else {
                api::fetch_album(id).await
            }
        }
    });
    view! {
        <div class="page">
            {move || match res.get() {
                None => view! { <div class="loading"><Spinner/>"加载专辑..."</div> }.into_any(),
                Some(Err(e)) => view! { <ErrorView message=e/> }.into_any(),
                Some(Ok(album)) => {
                    let tracks = album.songs.clone();
                    let queue = tracks.clone();
                    let pctx = ctx.clone();
                    let cover = album.cover(240);
                    let name = album.name.clone();
                    let name_title = album.name.clone();
                    let artist = album.artist_name();
                    let artist_label = artist.clone();
                    let source_name = album.name.clone();
                    let artist_id = album.artist.as_ref().map(|a| a.id)
                        .or_else(|| album.artists.first().map(|a| a.id))
                        .unwrap_or(0);
                    let desc = album.description.clone().unwrap_or_default();
                    let has_tracks = !tracks.is_empty();
                    view! {
                        <div class="detail-head">
                            <Cover src=cover size=220 class="detail-cover".to_string() />
                            <div class="detail-info">
                                <div class="detail-badge">"专辑"</div>
                                <h1 class="detail-title" title=name_title>{name}</h1>
                                <div class="detail-meta">
                                    {if artist_id > 0 {
                                        view! { <A href=format!("/artist/{artist_id}") attr:class="link">{artist}</A> }.into_any()
                                    } else {
                                        view! { <span>{artist_label}</span> }.into_any()
                                    }}
                                    <span>{format!("{} 首歌曲", tracks.len())}</span>
                                </div>
                                {(!desc.is_empty()).then(|| view! { <p class="detail-desc">{desc}</p> })}
                                <div class="detail-actions">
                                    <button class="btn primary" disabled=!has_tracks on:click={
                                        let pctx = pctx.clone();
                                        let queue = queue.clone();
                                        move |_| player::play_track(&pctx, queue.clone(), 0)
                                    }>"▶ 播放全部"</button>
                                </div>
                            </div>
                        </div>
                        <TrackList tracks=tracks source=source_name />
                    }.into_any()
                }
            }}
        </div>
    }
}

// ---------------- Artist ----------------

#[component]
pub fn ArtistPage() -> impl IntoView {
    let params = use_params_map();
    let ctx = require_context();
    let id = Memo::new(move |_| {
        params
            .get()
            .get("id")
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0)
    });
    let artist_res = LocalResource::new(move || {
        let id = id.get();
        async move {
            if id == 0 {
                Err("无效的歌手 ID".to_string())
            } else {
                api::fetch_artist(id).await
            }
        }
    });
    let album_res = LocalResource::new(move || {
        let id = id.get();
        async move {
            if id == 0 {
                Ok(Vec::new())
            } else {
                api::fetch_artist_albums(id, 12).await
            }
        }
    });
    view! {
        <div class="page">
            {move || match artist_res.get() {
                None => view! { <div class="loading"><Spinner/>"加载歌手..."</div> }.into_any(),
                Some(Err(e)) => view! { <ErrorView message=e/> }.into_any(),
                Some(Ok((artist, songs))) => {
                    let pctx = ctx.clone();
                    let queue = songs.clone();
                    let name = artist.name.clone();
                    let initial = name.chars().next().map(|c| c.to_string()).unwrap_or_default();
                    view! {
                        <div class="artist-head">
                            <div class="artist-avatar">{initial}</div>
                            <div>
                                <div class="detail-badge">"歌手"</div>
                                <h1 class="detail-title">{name.clone()}</h1>
                                <div class="detail-meta"><span>{format!("{} 首热门歌曲", songs.len())}</span></div>
                                <div class="detail-actions">
                                    <button class="btn primary" disabled=songs.is_empty() on:click={
                                        let pctx = pctx.clone();
                                        let queue = queue.clone();
                                        move |_| player::play_track(&pctx, queue.clone(), 0)
                                    }>"▶ 播放热门歌曲"</button>
                                </div>
                            </div>
                        </div>
                        <section class="section">
                            <div class="section-head"><h2>"热门歌曲"</h2></div>
                            <TrackList tracks=songs source=name show_album=true />
                        </section>
                    }.into_any()
                }
            }}
            <section class="section">
                <div class="section-head"><h2>"专辑"</h2></div>
                {move || match album_res.get() {
                    None => view! { <div class="loading"><Spinner/>"加载专辑..."</div> }.into_any(),
                    Some(Err(e)) => view! { <ErrorView message=e/> }.into_any(),
                    Some(Ok(list)) if list.is_empty() => view! { <div class="empty">"暂无专辑"</div> }.into_any(),
                    Some(Ok(list)) => view! {
                        <div class="grid cards">
                            {list.into_iter().map(|a| view! { <AlbumCard album=a/> }).collect_view()}
                        </div>
                    }.into_any(),
                }}
            </section>
        </div>
    }
}

// ---------------- Library ----------------

#[component]
pub fn LibraryPage() -> impl IntoView {
    let ctx = require_context();
    let user = ctx.user;
    let ready = ctx.account_ready;
    let tab = RwSignal::new(0u32);

    let playlists = LocalResource::new(move || {
        let u = user.get();
        async move {
            match u {
                Some(profile) => api::fetch_user_playlists(profile.user_id).await,
                None => Ok(Vec::new()),
            }
        }
    });
    let albums = LocalResource::new(move || {
        let u = user.get();
        async move {
            if u.is_some() {
                api::fetch_album_sublist().await
            } else {
                Ok(Vec::new())
            }
        }
    });
    let artists = LocalResource::new(move || {
        let u = user.get();
        async move {
            if u.is_some() {
                api::fetch_artist_sublist().await
            } else {
                Ok(Vec::new())
            }
        }
    });
    let cloud = LocalResource::new(move || {
        let u = user.get();
        async move {
            if u.is_some() {
                api::fetch_cloud().await
            } else {
                Ok(Vec::new())
            }
        }
    });

    view! {
        <div class="page">
            <h1 class="page-title">"音乐库"</h1>
            {move || {
                if !ready.get() {
                    return view! { <div class="loading"><Spinner/>"检查登录状态..."</div> }.into_any();
                }
                if user.get().is_none() {
                    return view! {
                        <div class="empty-card">
                            <h2>"登录后查看你的音乐库"</h2>
                            <p>"歌单、喜欢的音乐、收藏的专辑和歌手、音乐云盘都会同步到这里。"</p>
                            <A href="/login" attr:class="btn primary">"去登录"</A>
                        </div>
                    }.into_any();
                }
                let tabs = [(0u32, "歌单"), (1, "收藏专辑"), (2, "关注歌手"), (3, "音乐云盘")];
                view! {
                    <div class="quick-row">
                        <A href="/library/liked-songs" attr:class="quick-card">
                            <span class="quick-icon">"❤️"</span>
                            <div>
                                <div class="quick-title">"我喜欢的音乐"</div>
                                <div class="quick-sub">"查看全部红心歌曲"</div>
                            </div>
                        </A>
                        <A href="/daily" attr:class="quick-card">
                            <span class="quick-icon">"📅"</span>
                            <div>
                                <div class="quick-title">"每日推荐"</div>
                                <div class="quick-sub">"根据口味每日更新"</div>
                            </div>
                        </A>
                    </div>
                    <div class="tabs">
                        {tabs.iter().map(|(t, label)| {
                            let t = *t;
                            view! {
                                <button class="tab" class:active=move || tab.get() == t on:click=move |_| tab.set(t)>{*label}</button>
                            }
                        }).collect_view()}
                    </div>
                }.into_any()
            }}
            {move || {
                if user.get_untracked().is_none() {
                    return view! { <div></div> }.into_any();
                }
                match tab.get() {
                    0 => match playlists.get() {
                        None => view! { <div class="loading"><Spinner/></div> }.into_any(),
                        Some(Err(e)) => view! { <ErrorView message=e/> }.into_any(),
                        Some(Ok(list)) if list.is_empty() => view! { <div class="empty">"暂无歌单"</div> }.into_any(),
                        Some(Ok(list)) => view! {
                            <div class="grid cards">
                                {list.into_iter().map(|p| view! { <PlaylistCard playlist=p/> }).collect_view()}
                            </div>
                        }.into_any(),
                    },
                    1 => match albums.get() {
                        None => view! { <div class="loading"><Spinner/></div> }.into_any(),
                        Some(Err(e)) => view! { <ErrorView message=e/> }.into_any(),
                        Some(Ok(list)) if list.is_empty() => view! { <div class="empty">"暂无收藏专辑"</div> }.into_any(),
                        Some(Ok(list)) => view! {
                            <div class="grid cards">
                                {list.into_iter().map(|a| view! { <AlbumCard album=a/> }).collect_view()}
                            </div>
                        }.into_any(),
                    },
                    2 => match artists.get() {
                        None => view! { <div class="loading"><Spinner/></div> }.into_any(),
                        Some(Err(e)) => view! { <ErrorView message=e/> }.into_any(),
                        Some(Ok(list)) if list.is_empty() => view! { <div class="empty">"暂无关注歌手"</div> }.into_any(),
                        Some(Ok(list)) => view! {
                            <div class="grid artists">
                                {list.into_iter().map(|a: ArtistRef| view! {
                                    <A href=format!("/artist/{}", a.id) attr:class="artist-link simple">
                                        <div class="artist-avatar small">{a.name.chars().next().map(|c| c.to_string()).unwrap_or_default()}</div>
                                        <div class="artist-name">{a.name.clone()}</div>
                                    </A>
                                }).collect_view()}
                            </div>
                        }.into_any(),
                    },
                    _ => match cloud.get() {
                        None => view! { <div class="loading"><Spinner/></div> }.into_any(),
                        Some(Err(e)) => view! { <ErrorView message=e/> }.into_any(),
                        Some(Ok(list)) if list.is_empty() => view! { <div class="empty">"音乐云盘为空"</div> }.into_any(),
                        Some(Ok(list)) => view! { <TrackList tracks=list source="音乐云盘".to_string() show_album=true /> }.into_any(),
                    },
                }
            }}
        </div>
    }
}

#[component]
pub fn LikedSongsPage() -> impl IntoView {
    let ctx = require_context();
    let user = ctx.user;
    let res = LocalResource::new(move || {
        let u = user.get();
        async move {
            let Some(profile) = u else {
                return Ok(Vec::new());
            };
            let ids = api::fetch_likelist(profile.user_id).await?;
            let mut result = Vec::new();
            for chunk in ids.chunks(300) {
                result.extend(api::fetch_songs_detail(chunk).await?);
            }
            Ok::<_, String>(result)
        }
    });
    view! {
        <div class="page">
            <h1 class="page-title">"我喜欢的音乐"</h1>
            {move || match res.get() {
                None => view! { <div class="loading"><Spinner/>"加载喜欢的歌曲..."</div> }.into_any(),
                Some(Err(e)) => view! { <ErrorView message=e/> }.into_any(),
                Some(Ok(list)) if list.is_empty() => view! {
                    <div class="empty-card">
                        <h2>"还没有喜欢的歌曲"</h2>
                        <p>"登录后点击歌曲右侧的 ♡ 即可收藏到这里。"</p>
                        <A href="/login" attr:class="btn">"登录网易云"</A>
                    </div>
                }.into_any(),
                Some(Ok(list)) => view! { <TrackList tracks=list source="我喜欢的音乐".to_string() show_album=true /> }.into_any(),
            }}
        </div>
    }
}

#[component]
pub fn DailyPage() -> impl IntoView {
    let ctx = require_context();
    let user = ctx.user;
    let ready = ctx.account_ready;
    let res = LocalResource::new(move || {
        let u = user.get();
        async move {
            if u.is_some() {
                api::fetch_daily_songs().await
            } else {
                Ok(Vec::new())
            }
        }
    });
    view! {
        <div class="page">
            <h1 class="page-title">"每日推荐"</h1>
            {move || {
                if !ready.get() {
                    return view! { <div class="loading"><Spinner/></div> }.into_any();
                }
                if user.get().is_none() {
                    return view! {
                        <div class="empty-card">
                            <h2>"每日推荐需要登录"</h2>
                            <p>"登录网易云账号后，每天会根据你的音乐口味生成推荐歌曲。"</p>
                            <A href="/login" attr:class="btn primary">"去登录"</A>
                        </div>
                    }.into_any();
                }
                match res.get() {
                    None => view! { <div class="loading"><Spinner/>"加载每日推荐..."</div> }.into_any(),
                    Some(Err(e)) => view! { <ErrorView message=e/> }.into_any(),
                    Some(Ok(list)) => view! { <TrackList tracks=list source="每日推荐".to_string() show_album=true /> }.into_any(),
                }
            }}
        </div>
    }
}

// ---------------- Login ----------------

#[component]
pub fn LoginPage() -> impl IntoView {
    let ctx = require_context();
    let navigate = use_navigate();
    let tab = RwSignal::new(0u32);
    let status = RwSignal::new(String::new());

    // QR login state
    let qr_key = RwSignal::new(String::new());
    let qr_image = RwSignal::new(String::new());
    let qr_status = RwSignal::new("正在生成二维码...".to_string());
    let alive = RwSignal::new(true);
    on_cleanup(move || alive.set(false));

    let nav_for_qr = navigate.clone();
    let ctx_for_effect = ctx.clone();
    Effect::new(move |_| {
        let ctx = ctx_for_effect.clone();
        let nav = nav_for_qr.clone();
        spawn_local(async move {
            let mut key = String::new();
            for _ in 0..3 {
                match api::qr_key().await {
                    Ok(k) => {
                        key = k;
                        break;
                    }
                    Err(e) => {
                        qr_status.set(format!("获取 key 失败：{e}"));
                        TimeoutFuture::new(1500).await;
                    }
                }
            }
            if key.is_empty() {
                return;
            }
            qr_key.set(key.clone());
            match api::qr_create(&key).await {
                Ok((url, img)) => {
                    qr_image.set(img);
                    qr_status.set(format!("请使用网易云音乐 App 扫码登录"));
                    if url.is_empty() {
                        qr_status.set("二维码生成失败".to_string());
                    }
                }
                Err(e) => qr_status.set(format!("二维码生成失败：{e}")),
            }
            while alive.get_untracked() {
                TimeoutFuture::new(2000).await;
                if !alive.get_untracked() {
                    break;
                }
                match api::qr_check(&key).await {
                    Ok(v) => {
                        let code = api::code_of(&v);
                        match code {
                            800 => {
                                qr_status.set("二维码已过期，请刷新".to_string());
                                break;
                            }
                            801 => qr_status.set("等待扫码...".to_string()),
                            802 => qr_status.set("已扫码，请在手机上确认".to_string()),
                            803 => {
                                api::sync_cookies_from_body(&v);
                                qr_status.set("登录成功".to_string());
                                ctx.toast("登录成功");
                                ctx.refresh_account();
                                nav("/", Default::default());
                                break;
                            }
                            _ => qr_status.set(format!("{} ({})", api::msg_of(&v), code)),
                        }
                    }
                    Err(e) => qr_status.set(format!("检查登录状态失败：{e}")),
                }
            }
        });
    });

    let refresh_qr = {
        let ctx = ctx.clone();
        move |_| {
            let ctx = ctx.clone();
            spawn_local(async move {
                // Reload the page to restart the QR effect cleanly.
                let _ = ctx;
                if let Some(window) = web_sys::window() {
                    let _ = window.location().reload();
                }
            });
        }
    };

    // Phone login
    let phone = RwSignal::new(String::new());
    let phone_password = RwSignal::new(String::new());
    let country = RwSignal::new("86".to_string());
    let phone_submit = {
        let ctx = ctx.clone();
        let navigate = navigate.clone();
        move |ev: web_sys::SubmitEvent| {
            ev.prevent_default();
            let ctx = ctx.clone();
            let navigate = navigate.clone();
            let p = phone.get_untracked();
            let pw = phone_password.get_untracked();
            let cc = country.get_untracked();
            status.set(String::new());
            spawn_local(async move {
                match api::login_cellphone(&p, &pw, &cc).await {
                    Ok(_) => {
                        ctx.toast("登录成功");
                        ctx.refresh_account();
                        navigate("/", Default::default());
                    }
                    Err(e) => status.set(format!("登录失败：{e}")),
                }
            });
        }
    };

    // Email login
    let email = RwSignal::new(String::new());
    let email_password = RwSignal::new(String::new());
    let email_submit = {
        let ctx = ctx.clone();
        let navigate = navigate.clone();
        move |ev: web_sys::SubmitEvent| {
            ev.prevent_default();
            let ctx = ctx.clone();
            let navigate = navigate.clone();
            let e = email.get_untracked();
            let pw = email_password.get_untracked();
            status.set(String::new());
            spawn_local(async move {
                match api::login_email(&e, &pw).await {
                    Ok(_) => {
                        ctx.toast("登录成功");
                        ctx.refresh_account();
                        navigate("/", Default::default());
                    }
                    Err(e) => status.set(format!("登录失败：{e}")),
                }
            });
        }
    };

    view! {
        <div class="page login-page">
            <div class="login-card">
                <h1>"登录网易云音乐"</h1>
                <p class="login-sub">"登录后可同步歌单、每日推荐、红心歌曲与云盘。"</p>
                {move || {
                    let ctx = ctx.clone();
                    let refresh_qr = refresh_qr.clone();
                    let phone_submit = phone_submit.clone();
                    let email_submit = email_submit.clone();
                    if let Some(profile) = ctx.user.get() {
                        let avatar = profile.avatar_url.clone();
                        let nickname = profile.nickname.clone();
                        return view! {
                            <div class="logged-in">
                                <img class="avatar-lg" src=avatar alt="" />
                                <h2>{nickname}</h2>
                                <p>"你已登录。可以返回首页继续听歌。"</p>
                                <A href="/" attr:class="btn primary">"回到首页"</A>
                            </div>
                        }.into_any();
                    }
                    let tabs = [(0u32, "扫码登录"), (1, "手机登录"), (2, "邮箱登录")];
                    view! {
                        <>
                            <div class="tabs">
                                {tabs.iter().map(|(t, label)| {
                                    let t = *t;
                                    view! {
                                        <button class="tab" class:active=move || tab.get() == t on:click=move |_| tab.set(t)>{*label}</button>
                                    }
                                }).collect_view()}
                            </div>
                            {move || match tab.get() {
                                0 => view! {
                                    <div class="qr-panel">
                                        {move || {
                                            let img = qr_image.get();
                                            if img.is_empty() {
                                                view! { <div class="qr-box">"…"</div> }.into_any()
                                            } else {
                                                view! { <div class="qr-box"><img src=img alt="登录二维码" /></div> }.into_any()
                                            }
                                        }}
                                        <div class="qr-status">{move || qr_status.get()}</div>
                                        <button class="link-btn" on:click=refresh_qr.clone()>"刷新二维码"</button>
                                    </div>
                                }.into_any(),
                                1 => view! {
                                    <form class="login-form" on:submit=phone_submit.clone()>
                                        <label>"手机号"</label>
                                        <input type="tel" placeholder="手机号" prop:value=phone on:input=move |ev| phone.set(event_target_value(&ev)) />
                                        <label>"密码"</label>
                                        <input type="password" placeholder="密码" prop:value=phone_password on:input=move |ev| phone_password.set(event_target_value(&ev)) />
                                        <label>"国家/地区代码"</label>
                                        <input type="text" prop:value=country on:input=move |ev| country.set(event_target_value(&ev)) />
                                        <button class="btn primary" type="submit">"登录"</button>
                                    </form>
                                }.into_any(),
                                _ => view! {
                                    <form class="login-form" on:submit=email_submit.clone()>
                                        <label>"邮箱"</label>
                                        <input type="email" placeholder="网易邮箱" prop:value=email on:input=move |ev| email.set(event_target_value(&ev)) />
                                        <label>"密码"</label>
                                        <input type="password" placeholder="密码" prop:value=email_password on:input=move |ev| email_password.set(event_target_value(&ev)) />
                                        <button class="btn primary" type="submit">"登录"</button>
                                    </form>
                                }.into_any(),
                            }}
                            <div class="login-error">{move || status.get()}</div>
                        </>
                    }.into_any()
                }}
            </div>
        </div>
    }
}

// ---------------- Settings ----------------

#[component]
pub fn SettingsPage() -> impl IntoView {
    let ctx = require_context();
    let navigate = use_navigate();
    view! {
        <div class="page">
            <h1 class="page-title">"设置"</h1>
            <div class="settings-grid">
                <section class="settings-card">
                    <h2>"外观"</h2>
                    <div class="setting-row">
                        <div>
                            <div class="setting-title">"深色模式"</div>
                            <div class="setting-desc">"切换页面主题（自动保存到本地）"</div>
                        </div>
                        <label class="switch">
                            <input
                                type="checkbox"
                                prop:checked=move || ctx.settings.get().dark
                                on:change=move |ev| {
                                    let checked = event_target_checked(&ev);
                                    ctx.settings.update(|s| {
                                        s.dark = checked;
                                        s.save();
                                        s.apply_theme();
                                    });
                                }
                            />
                            <span class="slider"></span>
                        </label>
                    </div>
                </section>

                <section class="settings-card">
                    <h2>"音质"</h2>
                    <div class="setting-row">
                        <div>
                            <div class="setting-title">"播放音质"</div>
                            <div class="setting-desc">"受版权或账号等级限制时会自动降级"</div>
                        </div>
                        <select
                            class="select"
                            prop:value=move || ctx.settings.get().quality
                            on:change={
                                let ctx_quality = ctx.clone();
                                move |ev| {
                                    let value = event_target_value(&ev);
                                    ctx_quality.settings.update(|s| {
                                        s.quality = value;
                                        s.save();
                                    });
                                    ctx_quality.toast("音质设置已更新");
                                }
                            }
                        >
                            <option value="standard">"标准 128k"</option>
                            <option value="higher">"较高 192k"</option>
                            <option value="exhigh">"极高 320k"</option>
                            <option value="lossless">"无损 FLAC"</option>
                        </select>
                    </div>
                    <div class="setting-row">
                        <div>
                            <div class="setting-title">"音量"</div>
                            <div class="setting-desc">{move || format!("{}%", (ctx.settings.get().volume * 100.0).round() as i32)}</div>
                        </div>
                        <input
                            type="range"
                            min="0"
                            max="100"
                            prop:value=move || (ctx.settings.get().volume * 100.0).to_string()
                            on:input={
                                let ctx_volume = ctx.clone();
                                move |ev| {
                                    let value: f64 = event_target_value(&ev).parse().unwrap_or(80.0);
                                    player::set_volume(&ctx_volume, value / 100.0);
                                }
                            }
                        />
                    </div>
                </section>

                <section class="settings-card">
                    <h2>"数据与账号"</h2>
                    <div class="setting-row">
                        <div>
                            <div class="setting-title">"当前账号"</div>
                            <div class="setting-desc">{move || ctx.user.get().map(|u| format!("{} (ID {})", u.nickname, u.user_id)).unwrap_or_else(|| "未登录".to_string())}</div>
                        </div>
                        {move || {
                            if ctx.user.get().is_some() {
                                let ctx = ctx.clone();
                                let navigate = navigate.clone();
                                view! {
                                    <button class="btn" on:click=move |_| {
                                        let ctx = ctx.clone();
                                        let navigate = navigate.clone();
                                        spawn_local(async move {
                                            let _ = api::logout().await;
                                            ctx.user.set(None);
                                            ctx.liked.set(Vec::new());
                                            ctx.toast("已退出登录");
                                            navigate("/", Default::default());
                                        });
                                    }>"退出登录"</button>
                                }.into_any()
                            } else {
                                view! { <A href="/login" attr:class="btn primary">"去登录"</A> }.into_any()
                            }
                        }}
                    </div>
                    <div class="setting-row">
                        <div>
                            <div class="setting-title">"清除本地数据"</div>
                            <div class="setting-desc">"清空设置、播放队列等本地存储并刷新页面"</div>
                        </div>
                        <button class="btn danger" on:click=move |_| {
                            util::storage_remove("ypm.settings");
                            util::storage_remove("ypm.player");
                            if let Some(window) = web_sys::window() {
                                let _ = window.location().reload();
                            }
                        }>"清除并刷新"</button>
                    </div>
                </section>

                <section class="settings-card">
                    <h2>"关于"</h2>
                    <p class="about-text">
                        "YesPlayMusic Rust 重写版：Leptos CSR/WASM 前端 + axum 服务端 + 内嵌网易云 API，单个 musl 静态二进制即可运行。"
                    </p>
                    <div class="about-meta">
                        <span>"前端目标：Chrome 99+"</span>
                        <span>"版本：" {env!("CARGO_PKG_VERSION")}</span>
                    </div>
                </section>
            </div>
        </div>
    }
}

#[component]
pub fn NotFoundPage() -> impl IntoView {
    view! {
        <div class="page">
            <div class="empty-card">
                <h2>"404 · 页面不存在"</h2>
                <p>"你访问的页面可能已被移除或链接有误。"</p>
                <A href="/" attr:class="btn primary">"回到首页"</A>
            </div>
        </div>
    }
}

#[allow(dead_code)]
fn _unused(_: Playlist, _: Track, _: &dyn Fn() -> String) -> String {
    format_duration(0) + &format_count(0)
}
