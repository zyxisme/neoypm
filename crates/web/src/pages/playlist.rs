use crate::api;
use crate::components::{Cover, ErrorView, Icon, PageLoading, TrackList};
use crate::player;
use crate::store::{AppCtx, MenuState, MenuTarget};
use crate::util;
use gloo_timers::future::TimeoutFuture;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::components::A;
use leptos_router::hooks::{use_params_map, use_query_map};
use shared::{Playlist, Track};

async fn load_more_chunks(
    ctx: AppCtx,
    playlist_state: RwSignal<Option<Playlist>>,
    tracks: RwSignal<Vec<Track>>,
    loaded_count: RwSignal<usize>,
    total_tracks: RwSignal<usize>,
    has_more: RwSignal<bool>,
    loading_more: RwSignal<bool>,
    max_add: usize,
) {
    if loading_more.get_untracked() {
        return;
    }
    loading_more.set(true);
    let mut added = 0usize;
    while added < max_add {
        let Some(pl) = playlist_state.get_untracked() else {
            break;
        };
        let ids: Vec<i64> = pl.track_ids.iter().map(|t| t.id).collect();
        if ids.is_empty() {
            has_more.set(false);
            break;
        }
        let start = loaded_count.get_untracked();
        if start >= ids.len() {
            has_more.set(false);
            break;
        }
        let take = 100usize.min(max_add - added).min(ids.len() - start);
        let chunk: Vec<i64> = ids[start..start + take].to_vec();
        match api::fetch_songs_detail(&chunk).await {
            Ok(new_tracks) => {
                let empty = new_tracks.is_empty();
                tracks.update(|all| all.extend(new_tracks));
                let next = start + take;
                loaded_count.set(next);
                added += take;
                has_more.set(next < ids.len() && total_tracks.get_untracked() > next);
                if empty {
                    break;
                }
            }
            Err(e) => {
                ctx.toast(format!("加载更多失败：{e}"));
                break;
            }
        }
    }
    loading_more.set(false);
}

#[component]
pub fn PlaylistPage() -> impl IntoView {
    view! { <PlaylistDetail liked=false /> }
}

#[component]
pub fn LikedSongsPage() -> impl IntoView {
    view! { <PlaylistDetail liked=true /> }
}

fn special_playlist(id: i64) -> Option<(&'static str, &'static str)> {
    Some(match id {
        2829816518 => ("欧美私人订制", "gradient-pink-purple-blue"),
        2890490211 => ("助眠鸟鸣声", "gradient-green"),
        5089855855 => ("夜的胡思乱想", "gradient-moonstone-blue"),
        2888212971 => ("全球百大DJ", "gradient-orange-red"),
        2829733864 => ("睡眠伴侣", "gradient-midnight-blue"),
        2829844572 => ("洗澡时听的歌", "gradient-yellow"),
        2920647537 => ("还是会想你", "gradient-dark-blue-midnight-blue"),
        2890501416 => ("助眠白噪声", "gradient-sky-blue"),
        5217150082 => ("摇滚唱片行", "gradient-yellow-red"),
        2829961453 => ("古风音乐大赏", "gradient-fog"),
        4923261701 => ("Trance", "gradient-light-red-light-blue"),
        5212729721 => ("欧美点唱机", "gradient-indigo-pink-yellow"),
        3103434282 => ("甜蜜少女心", "gradient-pink"),
        2829896389 => ("日系私人订制", "gradient-yellow-pink"),
        2829779628 => ("运动随身听", "gradient-orange-red"),
        2860654884 => ("独立女声精选", "gradient-sharp-blue"),
        898150 => ("浪漫婚礼专用", "gradient-pink"),
        2638104052 => ("牛奶泡泡浴", "gradient-fog"),
        5317236517 => ("后朋克精选", "gradient-pink-purple-blue"),
        2821115454 => ("一周原创发现", "gradient-blue-purple"),
        2829883282 => ("华语私人雷达", "gradient-yellow-red"),
        3136952023 => ("私人雷达", "gradient-radar"),
        _ => return None,
    })
}

#[component]
fn PlaylistDetail(liked: bool) -> impl IntoView {
    let ctx = use_context::<AppCtx>().expect("AppCtx");
    let params = use_params_map();
    let query = use_query_map();
    let bump = ctx.reload_bump;

    let playlist_id = Memo::new(move |_| {
        if liked {
            ctx.liked.get().liked_playlist_id
        } else {
            params
                .get()
                .get("id")
                .and_then(|s| s.parse::<i64>().ok())
                .unwrap_or(0)
        }
    });

    let detail = LocalResource::new(move || {
        let mut id = playlist_id.get();
        let _bump = bump.get();
        let ctx = ctx.clone();
        async move {
            if liked && id == 0 {
                if let Some(user) = ctx.user.get_untracked() {
                    if let Ok(list) = api::fetch_user_playlists(user.user_id).await {
                        if let Some(first) = list.first() {
                            id = first.id;
                            ctx.liked.update(|l| l.liked_playlist_id = id);
                            ctx.persist_data();
                        }
                    }
                }
            }
            if id == 0 {
                return Err(if liked {
                    "登录后查看我喜欢的音乐".to_string()
                } else {
                    "无效的歌单 ID".to_string()
                });
            }
            api::fetch_playlist(id).await
        }
    });

    let playlist_state = RwSignal::new(None::<Playlist>);
    let tracks = RwSignal::new(Vec::<Track>::new());
    let total_tracks = RwSignal::new(0usize);
    let loaded_count = RwSignal::new(0usize);
    let has_more = RwSignal::new(false);
    let loading_more = RwSignal::new(false);
    let show_desc = RwSignal::new(false);
    let search_open = RwSignal::new(query.get_untracked().get("search").as_deref() == Some("1"));
    let search_input = RwSignal::new(String::new());
    let search_keyword = RwSignal::new(String::new());
    let search_seq = RwSignal::new(0u64);
    let input_focus = RwSignal::new(false);
    let search_input_ref = NodeRef::<leptos::html::Input>::new();
    Effect::new(move |_| {
        if search_open.get() {
            spawn_local(async move {
                TimeoutFuture::new(50).await;
                if let Some(input) = search_input_ref.get() {
                    let _ = input.focus();
                }
            });
        }
    });

    Effect::new(move |_| {
        let want = query.get().get("search").as_deref() == Some("1");
        if want {
            search_open.set(true);
        } else if search_open.get_untracked() {
            search_open.set(false);
            search_input.set(String::new());
            search_keyword.set(String::new());
            search_seq.update(|n| *n += 1);
        }
    });

    // Like upstream `searchInPlaylist`: opening search preloads up to 500 tracks.
    Effect::new(move |_| {
        if search_open.get() && playlist_state.get().is_some() && !loading_more.get_untracked() {
            let ctx_search = ctx.clone();
            spawn_local(async move {
                load_more_chunks(
                    ctx_search,
                    playlist_state,
                    tracks,
                    loaded_count,
                    total_tracks,
                    has_more,
                    loading_more,
                    500,
                )
                .await;
            });
        }
    });

    // Lock background scrolling while the description modal is open.
    Effect::new(move |_| {
        crate::util::lock_main_scroll(show_desc.get());
    });
    on_cleanup(move || crate::util::lock_main_scroll(false));

    Effect::new(move |_| {
        if let Some(result) = detail.get() {
            if let Ok(pl) = result {
                let len = pl.tracks.len();
                let total = if !pl.track_ids.is_empty() {
                    pl.track_ids.len()
                } else {
                    len
                };
                loaded_count.set(len);
                total_tracks.set(total);
                has_more.set(total > len);
                tracks.set(pl.tracks.clone());
                playlist_state.set(Some(pl));
            }
        }
    });

    let filtered_tracks = Memo::new(move |_| {
        let kw = search_keyword.get().trim().to_lowercase();
        let list = tracks.get();
        if kw.is_empty() {
            return list;
        }
        list.into_iter()
            .filter(|t| {
                t.name.to_lowercase().contains(&kw)
                    || t.album_name().to_lowercase().contains(&kw)
                    || t.artist_refs()
                        .iter()
                        .any(|a| a.name.to_lowercase().contains(&kw))
            })
            .collect()
    });

    let on_search_input = move |ev| {
        let value = event_target_value(&ev);
        search_input.set(value.clone());
        let seq = search_seq.get_untracked() + 1;
        search_seq.set(seq);
        spawn_local(async move {
            TimeoutFuture::new(500).await;
            if search_seq.get_untracked() == seq {
                search_keyword.set(value);
            }
        });
    };

    view! {
        <div class="page-playlist">
            {move || match detail.get() {
                None => view! { <PageLoading /> }.into_any(),
                Some(Err(e)) => {
                    if liked {
                        view! {
                            <div class="empty-card">
                                <h2>"登录后查看我喜欢的音乐"</h2>
                                <p>"登录网易云账号后同步你的红心歌曲。"</p>
                                <A href="/login" attr:class="button-two-tone blue">"去登录"</A>
                            </div>
                        }.into_any()
                    } else {
                        view! { <ErrorView message=e /> }.into_any()
                    }
                }
                Some(Ok(_)) => {
                    let Some(pl) = playlist_state.get() else {
                        return view! { <PageLoading /> }.into_any();
                    };
                    let pid = pl.id;
                    let is_liked_page = liked;
                    let user_id = ctx.user.get().map(|u| u.user_id).unwrap_or(0);
                    let is_own = pl.creator_id() == user_id
                        && user_id != 0
                        && pid != ctx.liked.get_untracked().liked_playlist_id;
                    let subscribed = pl.subscribed;
                    let show_subscribe = !liked && pl.creator_id() != user_id;
                    let pname = pl.name.clone();
                    let pname_attr = pl.name.clone();
                    let cover = pl.cover_or_default(1024);
                    let creator_name = pl.creator_name();
                    let creator_id = pl.creator_id();
                    let count = pl.count();
                    let desc = pl.description.clone().unwrap_or_default();
                    let desc_attr = desc.clone();
                    let update_time = pl.update_time.unwrap_or(0);
                    let is_private = pl.is_private();
                    let special_apple = [5277771961, 5277965913, 5277969451, 5277778542, 5278068783]
                        .contains(&pid);
                    let source_path = if liked {
                        "/library/liked-songs".to_string()
                    } else {
                        format!("/playlist/{pid}")
                    };

                    let ctx_menu = ctx.clone();
                    let pname_for_menu = pl.name.clone();
                    let open_menu = move |ev: web_sys::MouseEvent| {
                        ev.prevent_default();
                        ctx_menu.menu.set(Some(MenuState {
                            x: ev.client_x(),
                            y: ev.client_y(),
                            target: MenuTarget::Playlist {
                                id: pid,
                                name: pname_for_menu.clone(),
                                subscribed,
                                is_own,
                            },
                        }));
                    };
                    let open_menu_btn = open_menu.clone();
                    let play_ctx = ctx.clone();
                    let play_playlist = move |_| {
                        player::play_playlist(&play_ctx, pid, None, is_liked_page);
                    };
                    let dl_ctx = ctx.clone();
                    let download_all = move |_| {
                        crate::downloads::download_playlist(&dl_ctx, pid);
                    };
                    let sub_ctx = ctx.clone();
                    let toggle_sub = move |_| {
                        if !sub_ctx.is_account_logged_in() {
                            sub_ctx.toast("此操作需要登录网易云帐号");
                            return;
                        }
                        let ctx2 = sub_ctx.clone();
                        spawn_local(async move {
                            match api::subscribe_playlist(pid, !subscribed).await {
                                Ok(_) => {
                                    ctx2.toast(if subscribed {
                                        "已从音乐库删除"
                                    } else {
                                        "已保存到音乐库"
                                    });
                                    ctx2.reload_bump.update(|n| *n += 1);
                                }
                                Err(e) => ctx2.toast(format!("操作失败：{e}")),
                            }
                        });
                    };

                    let special = if is_liked_page { None } else { special_playlist(pid) };
                    let header = if is_liked_page {
                        let (avatar, nickname) = match ctx.user.get() {
                            Some(user) => (user.avatar(512), user.nickname.clone()),
                            None => (String::new(), "我".to_string()),
                        };
                        view! {
                            <div class="user-info">
                                <h1>
                                    <img class="avatar" src=avatar loading="lazy" alt="" />
                                    {format!("{nickname}喜欢的音乐")}
                                </h1>
                                <div class="search-box-likepage" on:click=move |_| search_open.set(true)>
                                    <div class="container" class:active=move || input_focus.get()>
                                        <Icon name="search" />
                                        <div class="input" style=move || if search_open.get() { "width:172px;" } else { "width:0px;" }>
                                            <Show when=move || search_open.get()>
                                                <input
                                                    node_ref=search_input_ref
                                                    type="search"
                                                    placeholder=move || if input_focus.get() { "" } else { "搜索歌单音乐" }
                                                    prop:value=search_input
                                                    on:input=on_search_input
                                                    on:focus=move |_| input_focus.set(true)
                                                    on:blur=move |_| input_focus.set(false)
                                                />
                                            </Show>
                                        </div>
                                    </div>
                                </div>
                            </div>
                        }.into_any()
                    } else if let Some((special_name, gradient)) = special {
                        let subtitle_parts: Vec<String> = [
                            pl.english_title.clone().unwrap_or_default(),
                            pl.update_frequency.clone().unwrap_or_default(),
                        ]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect();
                        let subtitle = subtitle_parts.join(" · ");
                        let sub_ctx = ctx.clone();
                        let toggle_sub_special = move |_| {
                            if !sub_ctx.is_account_logged_in() {
                                sub_ctx.toast("此操作需要登录网易云帐号");
                                return;
                            }
                            let ctx2 = sub_ctx.clone();
                            spawn_local(async move {
                                match api::subscribe_playlist(pid, !subscribed).await {
                                    Ok(_) => {
                                        ctx2.toast(if subscribed { "已从音乐库删除" } else { "已保存到音乐库" });
                                        ctx2.reload_bump.update(|n| *n += 1);
                                    }
                                    Err(e) => ctx2.toast(format!("操作失败：{e}")),
                                }
                            });
                        };
                        let ctx_special_menu = ctx.clone();
                        let open_special_ev = move |ev: web_sys::MouseEvent| {
                            ev.stop_propagation();
                            ctx_special_menu.menu.set(Some(MenuState {
                                x: ev.client_x(),
                                y: ev.client_y(),
                                target: MenuTarget::Playlist {
                                    id: pid,
                                    name: special_name.to_string(),
                                    subscribed,
                                    is_own,
                                },
                            }));
                        };
                        view! {
                            <div class="special-playlist">
                                <div class=format!("title {gradient}") on:contextmenu=open_special_ev.clone()>
                                    {special_name}
                                </div>
                                <div class="subtitle">{subtitle}</div>
                                <div class="buttons">
                                    <button class="button-two-tone grey play-button" on:click=play_playlist.clone()>
                                        <Icon name="play" />"播放"
                                    </button>
                                    {show_subscribe.then(|| view! {
                                        <button
                                            class="button-two-tone grey"
                                            style=if subscribed { "width:38px;padding:8px 0;color:var(--color-primary);background:var(--color-secondary-bg);" } else { "width:38px;padding:8px 0;" }
                                            on:click=toggle_sub_special.clone()
                                        >
                                            <Icon name=if subscribed { "heart-solid" } else { "heart" } />
                                        </button>
                                    })}
                                    <button class="button-two-tone grey" style="width:38px;padding:8px 0;" on:click=open_special_ev>
                                        <Icon name="more" />
                                    </button>
                                </div>
                            </div>
                        }.into_any()
                    } else {
                        view! {
                            <div class="playlist-info" on:contextmenu=open_menu.clone()>
                                <Cover
                                    id=pid
                                    kind="playlist".to_string()
                                    image_url=cover
                                    fixed_size=288
                                    play_button_size=18
                                    always_show_shadow=true
                                    click_cover_to_play=true
                                    cover_hover=false
                                />
                                <div class="info">
                                    <div class="title" title=pname_attr.clone()>
                                        {is_private.then(|| view! { <span class="lock-icon"><Icon name="lock" /></span> })}
                                        {pname.clone()}
                                    </div>
                                    <div class="artist">
                                        <span>"Playlist by "</span>
                                        {if special_apple {
                                            view! { <span style="font-weight:600;">"Apple Music"</span> }.into_any()
                                        } else {
                                            view! {
                                                <a
                                                    href=format!("https://music.163.com/#/user/home?id={creator_id}")
                                                    target="_blank"
                                                    rel="noreferrer"
                                                >{creator_name}</a>
                                            }.into_any()
                                        }}
                                    </div>
                                    <div class="date-and-count">
                                        {format!(
                                            "最后更新于 {} · {} 首歌",
                                            util::format_date_ms(update_time),
                                            count
                                        )}
                                    </div>
                                    {(!desc.is_empty()).then(|| view! {
                                        <div
                                            class="description"
                                            on:click=move |_| show_desc.set(true)
                                        >{desc.clone()}</div>
                                    })}
                                    <div class="buttons">
                                        <button class="button-two-tone blue" on:click=play_playlist.clone()>
                                            <Icon name="play" />"播放"
                                        </button>
                                        {if show_subscribe {
                                            view! {
                                                <button
                                                    class="button-two-tone grey"
                                                    style=if subscribed { "color: var(--color-primary); background: var(--color-secondary-bg); width:38px; padding:8px 0;" } else { "width:38px; padding:8px 0;" }
                                                    on:click=toggle_sub.clone()
                                                >
                                                    <Icon name=if subscribed { "heart-solid" } else { "heart" } />
                                                </button>
                                            }.into_any()
                                        } else {
                                            view! { <span></span> }.into_any()
                                        }}
                                        <button
                                            class="button-two-tone grey"
                                            style="width:38px; padding:8px 0;"
                                            title="下载全部"
                                            on:click=download_all.clone()
                                        >
                                            <Icon name="download" />
                                        </button>
                                        <button
                                            class="button-two-tone grey"
                                            style="width:38px; padding:8px 0;"
                                            on:click=open_menu_btn.clone()
                                        >
                                            <Icon name="more" />
                                        </button>
                                    </div>
                                </div>
                                <Show when=move || search_open.get()>
                                    <div class="search-box">
                                        <div class="container" class:active=move || input_focus.get()>
                                            <Icon name="search" />
                                            <div class="input">
                                                <input
                                                    node_ref=search_input_ref
                                                    type="search"
                                                    placeholder=move || if input_focus.get() { "" } else { "搜索歌单音乐" }
                                                    prop:value=search_input
                                                    on:input=on_search_input
                                                    on:focus=move |_| input_focus.set(true)
                                                    on:blur=move |_| input_focus.set(false)
                                                />
                                            </div>
                                        </div>
                                    </div>
                                </Show>
                            </div>
                        }.into_any()
                    };

                    view! {
                        <div class="playlist">
                            {header}
                            {move || {
                                let list = filtered_tracks.get();
                                if list.is_empty() && !search_keyword.get().trim().is_empty() {
                                    view! { <div class="empty-view">"没有找到匹配的歌曲"</div> }.into_any()
                                } else {
                                    view! {
                                        <TrackList
                                            tracks=list
                                            kind="playlist".to_string()
                                            playlist_id=pid
                                            removable_playlist=is_own && !liked
                                            source_kind="playlist".to_string()
                                            source_id=pid
                                            source_path=source_path.clone()
                                            play_mode="playlist".to_string()
                                        />
                                    }.into_any()
                                }
                            }}
                            <div class="load-more">
                                <Show when=move || has_more.get() && search_keyword.get_trimmed_empty()>
                                    <button
                                        class="button-two-tone grey"
                                        disabled=move || loading_more.get()
                                        on:click=move |_| {
                                            let ctx_more = ctx.clone();
                                            spawn_local(async move {
                                                load_more_chunks(
                                                    ctx_more,
                                                    playlist_state,
                                                    tracks,
                                                    loaded_count,
                                                    total_tracks,
                                                    has_more,
                                                    loading_more,
                                                    100,
                                                )
                                                .await;
                                            });
                                        }
                                    >
                                        {move || if loading_more.get() { "加载中..." } else { "加载更多" }}
                                    </button>
                                </Show>
                            </div>
                        </div>

                        <Show when=move || show_desc.get()>
                            <div class="shade" on:click=move |_| show_desc.set(false)>
                                <div class="modal" style="width:50vw;" on:click=|ev| ev.stop_propagation()>
                                    <div class="header">
                                        <div class="title">"歌单介绍"</div>
                                        <button class="close" on:click=move |_| show_desc.set(false)>
                                            <Icon name="x" />
                                        </button>
                                    </div>
                                    <div class="content">
                                        <p class="description-fulltext">{desc_attr.clone()}</p>
                                    </div>
                                </div>
                            </div>
                        </Show>
                    }.into_any()
                }
            }}
        </div>
    }
}

trait StrExt {
    fn get_trimmed_empty(&self) -> bool;
}

impl StrExt for RwSignal<String> {
    fn get_trimmed_empty(&self) -> bool {
        self.with(|s| s.trim().is_empty())
    }
}
