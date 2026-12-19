use crate::api;
use crate::components::{CoverRow, Icon, MvRow, PageLoading, RowItem, TrackList};
use crate::player;
use crate::store::AppCtx;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::hooks::use_navigate;
use shared::{Album, ArtistRef, CloudTrack, Mv, PlayRecordItem, Playlist, Track};

fn cloud_to_tracks(items: Vec<CloudTrack>) -> Vec<Track> {
    items
        .into_iter()
        .filter_map(|item| {
            let cloud_id = item.song_id;
            item.simple_song.map(|mut t| {
                if t.id == 0 {
                    t.id = cloud_id;
                }
                t
            })
        })
        .collect()
}

fn history_to_tracks(items: Vec<PlayRecordItem>) -> Vec<Track> {
    items
        .into_iter()
        .filter_map(|item| {
            let count = item.plays();
            item.song.map(|mut song| {
                song.play_count = Some(count);
                song
            })
        })
        .collect()
}

fn pick_lyric_lines(lrc: &str) -> Vec<String> {
    let lines: Vec<String> = crate::util::parse_lrc_lines(lrc)
        .into_iter()
        .map(|l| l.content)
        .filter(|c| {
            let c = c.trim();
            !c.is_empty() && !c.contains("作词") && !c.contains("作曲") && !c.contains("编曲")
        })
        .collect();
    if lines.is_empty() {
        return Vec::new();
    }
    let take = lines.len().min(3);
    let max_start = lines.len().saturating_sub(take);
    let start = if max_start == 0 {
        0
    } else {
        (js_sys::Math::random() * (max_start as f64 + 1.0)) as usize % (max_start + 1)
    };
    lines.into_iter().skip(start).take(take).collect()
}

#[component]
pub fn LibraryPage() -> impl IntoView {
    let ctx = use_context::<AppCtx>().expect("AppCtx");
    let navigate = use_navigate();
    let logged = Memo::new(move |_| ctx.user.get().is_some());
    let account_logged = Memo::new(move |_| {
        ctx.user.get().is_some() && ctx.login_mode.get().as_deref() == Some("account")
    });

    let playlists = RwSignal::new(Vec::<Playlist>::new());
    let albums = RwSignal::new(Vec::<Album>::new());
    let artists = RwSignal::new(Vec::<ArtistRef>::new());
    let mvs = RwSignal::new(Vec::<Mv>::new());
    let cloud = RwSignal::new(Vec::<CloudTrack>::new());
    let history_week = RwSignal::new(Vec::<Track>::new());
    let history_all = RwSignal::new(Vec::<Track>::new());
    let liked_details = RwSignal::new(Vec::<Track>::new());
    let picked_lyric = RwSignal::new(Vec::<String>::new());
    let current_tab = RwSignal::new("playlists".to_string());
    let playlist_filter = RwSignal::new("all".to_string());
    let history_mode = RwSignal::new("week".to_string());
    let filter_menu = RwSignal::new(None::<(i32, i32)>);
    let play_menu = RwSignal::new(None::<(i32, i32)>);

    Effect::new({
        let ctx = ctx.clone();
        let navigate = navigate.clone();
        move |_| {
            let ready = ctx.account_ready.get();
            let is_logged = logged.get();
            if !ready {
                return;
            }
            if !is_logged {
                navigate("/login", Default::default());
            }
        }
    });

    Effect::new({
        let ctx = ctx.clone();
        move |_| {
            let uid = ctx.user.get().map(|u| u.user_id).unwrap_or(0);
            let _bump = ctx.reload_bump.get();
            if uid == 0 {
                return;
            }
            let is_account = account_logged.get_untracked();

            // Playlists
            {
                let ctx2 = ctx.clone();
                spawn_local(async move {
                    if let Ok(list) = api::fetch_user_playlists(uid).await {
                        let liked_id = list
                            .iter()
                            .find(|p| p.special_type == Some(5))
                            .map(|p| p.id)
                            .or_else(|| list.first().map(|p| p.id))
                            .unwrap_or(0);
                        ctx2.liked.update(|l| {
                            l.liked_playlist_id = liked_id;
                            l.playlists = list.clone();
                        });
                        ctx2.persist_data();
                        playlists.set(list);
                    }
                });
            }
            // Albums, artists, MVs, cloud, history
            {
                spawn_local(async move {
                    if let Ok(list) = api::fetch_album_sublist().await {
                        albums.set(list);
                    }
                });
            }
            {
                spawn_local(async move {
                    if let Ok(list) = api::fetch_artist_sublist().await {
                        artists.set(list);
                    }
                });
            }
            {
                spawn_local(async move {
                    if let Ok(list) = api::fetch_mv_sublist().await {
                        mvs.set(list);
                    }
                });
            }
            {
                spawn_local(async move {
                    if let Ok(list) = api::fetch_cloud().await {
                        cloud.set(list);
                    }
                });
            }
            {
                spawn_local(async move {
                    if let Ok(list) = api::fetch_play_history(uid, true).await {
                        history_week.set(history_to_tracks(list));
                    }
                });
            }
            {
                spawn_local(async move {
                    if let Ok(list) = api::fetch_play_history(uid, false).await {
                        history_all.set(history_to_tracks(list));
                    }
                });
            }
            // Liked songs ids + first 12 details + random lyric
            {
                let ctx2 = ctx.clone();
                spawn_local(async move {
                    if let Ok(ids) = api::fetch_likelist(uid).await {
                        ctx2.liked.update(|l| l.song_ids = ids.clone());
                        if let Ok(tracks) = api::fetch_liked_songs_with_details(&ids, 12).await {
                            ctx2.liked.update(|l| l.songs_with_details = tracks.clone());
                            liked_details.set(tracks);
                        }
                        if is_account && !ids.is_empty() {
                            let pick = ids
                                [(js_sys::Math::random() * ids.len() as f64) as usize % ids.len()];
                            if let Ok(payload) = api::fetch_lyric_full(pick).await {
                                if let Some(lrc) = payload.lrc {
                                    let lines = pick_lyric_lines(&lrc.lyric);
                                    if !lines.is_empty() {
                                        picked_lyric.set(lines);
                                    }
                                }
                            }
                        }
                    }
                });
            }
        }
    });

    let ctx_filter = ctx.clone();
    let filtered_playlists = Memo::new(move |_| {
        let list = playlists.get();
        let uid = ctx_filter.user.get().map(|u| u.user_id).unwrap_or(0);
        let filter = playlist_filter.get();
        list.into_iter()
            .skip(1)
            .filter(|p| match filter.as_str() {
                "mine" => p.creator_id() == uid,
                "liked" => p.creator_id() != uid,
                _ => true,
            })
            .collect::<Vec<_>>()
    });

    view! {
        <div class="library-page">
            {move || {
                if !ctx.account_ready.get() || !logged.get() {
                    return view! { <PageLoading /> }.into_any();
                }
                let user = ctx.user.get().unwrap_or_default();
                let nickname = user.nickname.clone();
                let avatar = user.avatar(512);
                let liked_playlist_id = ctx.liked.get().liked_playlist_id;
                let liked_count = ctx.liked.get().song_ids.len();
                let filter_label = match playlist_filter.get().as_str() {
                    "mine" => "创建的歌单",
                    "liked" => "收藏的歌单",
                    _ => "全部歌单",
                };
                let ctx_albums = ctx.clone();
                let ctx_artists = ctx.clone();
                let ctx_mvs = ctx.clone();
                let ctx_cloud = ctx.clone();
                let ctx_history = ctx.clone();
                let ctx_play_liked = ctx.clone();
                let ctx_play_intel = ctx.clone();
                let ctx_new_btn = ctx.clone();
                let ctx_upload = ctx.clone();
                let nav_liked = navigate.clone();

                view! {
                    <h1>
                        <img class="avatar" src=avatar loading="lazy" alt="" />
                        {format!("{nickname}的音乐库")}
                    </h1>

                    <div class="section-one">
                        <div
                            class="liked-songs"
                            on:click=move |_| nav_liked("/library/liked-songs", Default::default())
                        >
                            <div class="top">
                                <p>
                                    {move || {
                                        picked_lyric.get().into_iter().map(|line| view! {
                                            <span>{line}<br /></span>
                                        }).collect_view()
                                    }}
                                </p>
                            </div>
                            <div class="bottom">
                                <div class="titles">
                                    <div class="title">"我喜欢的音乐"</div>
                                    <div class="sub-title">{format!("{liked_count} 首歌")}</div>
                                </div>
                                <button on:click=move |ev: web_sys::MouseEvent| {
                                    ev.stop_propagation();
                                    play_menu.set(Some((ev.client_x(), ev.client_y())));
                                }>
                                    <Icon name="play" />
                                </button>
                            </div>
                        </div>
                        <div class="songs">
                            {move || view! {
                                <TrackList
                                    tracks=liked_details.get()
                                    kind="tracklist".to_string()
                                    column_number=3
                                    source_kind="playlist".to_string()
                                    source_id=liked_playlist_id
                                    source_path="/library/liked-songs".to_string()
                                    play_mode="playlist".to_string()
                                />
                            }}
                        </div>
                    </div>

                    <div class="section-two">
                        <div class="tabs-row">
                            <div class="tabs">
                                <div
                                    class="tab dropdown"
                                    class:active=move || current_tab.get() == "playlists"
                                    on:click=move |_| current_tab.set("playlists".to_string())
                                >
                                    <span class="text">{filter_label}</span>
                                    <span class="icon" on:click=move |ev: web_sys::MouseEvent| {
                                        ev.stop_propagation();
                                        filter_menu.set(Some((ev.client_x(), ev.client_y())));
                                    }>
                                        <Icon name="dropdown" />
                                    </span>
                                </div>
                                <div
                                    class="tab"
                                    class:active=move || current_tab.get() == "albums"
                                    on:click=move |_| {
                                        if !ctx_albums.is_account_logged_in() {
                                            ctx_albums.toast("此操作需要登录网易云帐号");
                                            return;
                                        }
                                        current_tab.set("albums".to_string());
                                    }
                                >"专辑"</div>
                                <div
                                    class="tab"
                                    class:active=move || current_tab.get() == "artists"
                                    on:click=move |_| {
                                        if !ctx_artists.is_account_logged_in() {
                                            ctx_artists.toast("此操作需要登录网易云帐号");
                                            return;
                                        }
                                        current_tab.set("artists".to_string());
                                    }
                                >"艺人"</div>
                                <div
                                    class="tab"
                                    class:active=move || current_tab.get() == "mvs"
                                    on:click=move |_| {
                                        if !ctx_mvs.is_account_logged_in() {
                                            ctx_mvs.toast("此操作需要登录网易云帐号");
                                            return;
                                        }
                                        current_tab.set("mvs".to_string());
                                    }
                                >"MV"</div>
                                <div
                                    class="tab"
                                    class:active=move || current_tab.get() == "cloudDisk"
                                    on:click=move |_| {
                                        if !ctx_cloud.is_account_logged_in() {
                                            ctx_cloud.toast("此操作需要登录网易云帐号");
                                            return;
                                        }
                                        current_tab.set("cloudDisk".to_string());
                                    }
                                >"云盘"</div>
                                <div
                                    class="tab"
                                    class:active=move || current_tab.get() == "playHistory"
                                    on:click=move |_| {
                                        if !ctx_history.is_account_logged_in() {
                                            ctx_history.toast("此操作需要登录网易云帐号");
                                            return;
                                        }
                                        current_tab.set("playHistory".to_string());
                                    }
                                >"听歌排行"</div>
                            </div>
                            <Show when=move || current_tab.get() == "playlists">
                                <button class="tab-button" on:click={
                                    let ctx = ctx_new_btn.clone();
                                    move |_| {
                                        if !ctx.is_account_logged_in() {
                                            ctx.toast("此操作需要登录网易云帐号");
                                            return;
                                        }
                                        ctx.modals.update(|m| {
                                            m.after_create_add_track_id = 0;
                                            m.new_playlist_show = true;
                                        });
                                    }
                                }>
                                    <Icon name="plus" />"新建歌单"
                                </button>
                            </Show>
                            <Show when=move || current_tab.get() == "cloudDisk">
                                <button class="tab-button" on:click={
                                    let ctx = ctx_upload.clone();
                                    move |_| {
                                        let ctx2 = ctx.clone();
                                        spawn_local(async move {
                                            match api::upload_cloud_song().await {
                                                Ok(_) => ctx2.toast("上传成功"),
                                                Err(e) => ctx2.toast(format!("上传失败：{e}")),
                                            }
                                        });
                                    }
                                }>
                                    <Icon name="arrow-up-alt" />"上传歌曲"
                                </button>
                            </Show>
                        </div>

                        <Show when=move || current_tab.get() == "playlists">
                            <div>
                                {move || {
                                    if playlists.with(|l| l.len() <= 1) {
                                        return view! { <div></div> }.into_any();
                                    }
                                    let items: Vec<RowItem> = filtered_playlists
                                        .get()
                                        .iter()
                                        .map(|p| RowItem::playlist(p, "creator"))
                                        .collect();
                                    view! { <CoverRow items=items kind="playlist".to_string() /> }.into_any()
                                }}
                            </div>
                        </Show>

                        <Show when=move || current_tab.get() == "albums">
                            <div>
                                {move || {
                                    let items: Vec<RowItem> = albums
                                        .get()
                                        .iter()
                                        .map(|a| RowItem::album(a, "artist"))
                                        .collect();
                                    view! { <CoverRow items=items kind="album".to_string() /> }
                                }}
                            </div>
                        </Show>

                        <Show when=move || current_tab.get() == "artists">
                            <div>
                                {move || {
                                    let items: Vec<RowItem> =
                                        artists.get().iter().map(RowItem::artist).collect();
                                    view! { <CoverRow items=items kind="artist".to_string() /> }
                                }}
                            </div>
                        </Show>

                        <Show when=move || current_tab.get() == "mvs">
                            <div>
                                {move || view! { <MvRow mvs=mvs.get() /> }}
                            </div>
                        </Show>

                        <Show when=move || current_tab.get() == "cloudDisk">
                            <div>
                                {move || {
                                    let list = cloud_to_tracks(cloud.get());
                                    view! {
                                        <TrackList
                                            tracks=list
                                            kind="cloudDisk".to_string()
                                            playlist_id=-8
                                            removable_cloud=true
                                            source_kind="cloudDisk".to_string()
                                            source_id=-8
                                            source_path="/library".to_string()
                                        />
                                    }
                                }}
                            </div>
                        </Show>

                        <Show when=move || current_tab.get() == "playHistory">
                            <div>
                                <button
                                    class="playHistory-button"
                                    class:playHistory-button--selected=move || history_mode.get() == "week"
                                    on:click=move |_| history_mode.set("week".to_string())
                                >"最近一周"</button>
                                <button
                                    class="playHistory-button"
                                    class:playHistory-button--selected=move || history_mode.get() == "all"
                                    on:click=move |_| history_mode.set("all".to_string())
                                >"所有时间"</button>
                                {move || {
                                    let list = if history_mode.get() == "week" {
                                        history_week.get()
                                    } else {
                                        history_all.get()
                                    };
                                    view! {
                                        <TrackList
                                            tracks=list
                                            kind="tracklist".to_string()
                                            column_number=1
                                        />
                                    }
                                }}
                            </div>
                        </Show>
                    </div>

                    // Playlist filter dropdown
                    {move || filter_menu.get().map(|(x, y)| {
                        let left = x.min(1100).max(0);
                        let top = y.min(700).max(0);
                        view! {
                            <div class="menu-backdrop" on:mousedown=move |_| filter_menu.set(None)>
                                <div class="menu" style=format!("top:{top}px;left:{left}px;") on:mousedown=|ev| ev.stop_propagation()>
                                    <div class="item" on:click=move |_| {
                                        playlist_filter.set("all".to_string());
                                        filter_menu.set(None);
                                    }>"全部歌单"</div>
                                    <hr />
                                    <div class="item" on:click=move |_| {
                                        playlist_filter.set("mine".to_string());
                                        filter_menu.set(None);
                                    }>"创建的歌单"</div>
                                    <div class="item" on:click=move |_| {
                                        playlist_filter.set("liked".to_string());
                                        filter_menu.set(None);
                                    }>"收藏的歌单"</div>
                                </div>
                            </div>
                        }
                    })}

                    // Liked songs play mode menu
                    {move || {
                        let coords = play_menu.get();
                        let c_liked = ctx_play_liked.clone();
                        let c_intel = ctx_play_intel.clone();
                        coords.map(|(x, y)| {
                            let left = x.min(1100).max(0);
                            let top = y.min(700).max(0);
                            let c_liked2 = c_liked.clone();
                            let c_intel2 = c_intel.clone();
                            view! {
                                <div class="menu-backdrop" on:mousedown=move |_| play_menu.set(None)>
                                    <div class="menu" style=format!("top:{top}px;left:{left}px;") on:mousedown=|ev| ev.stop_propagation()>
                                        <div class="item" on:click=move |_| {
                                            play_menu.set(None);
                                            player::play_playlist(&c_liked2, liked_playlist_id, None, true);
                                        }>"我喜欢的音乐"</div>
                                        <hr />
                                        <div class="item" on:click=move |_| {
                                            play_menu.set(None);
                                            player::play_intelligence_list(&c_intel2, liked_playlist_id);
                                        }>"心动模式"</div>
                                    </div>
                                </div>
                            }
                        })
                    }}
                }.into_any()
            }}
        </div>
    }
}
