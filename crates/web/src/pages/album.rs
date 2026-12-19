use crate::api;
use crate::components::{Cover, CoverRow, ErrorView, Icon, PageLoading, RowItem, TrackList};
use crate::player;
use crate::store::{AppCtx, MenuState, MenuTarget};
use crate::util;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::components::A;
use leptos_router::hooks::use_params_map;
use shared::Track;
use std::collections::BTreeMap;

#[component]
pub fn AlbumPage() -> impl IntoView {
    let ctx = use_context::<AppCtx>().expect("AppCtx");
    let params = use_params_map();
    let bump = ctx.reload_bump;
    let id = Memo::new(move |_| {
        params
            .get()
            .get("id")
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0)
    });

    let album_res = LocalResource::new(move || {
        let id = id.get();
        let _bump = bump.get();
        async move {
            if id == 0 {
                Err("无效的专辑 ID".to_string())
            } else {
                match api::fetch_album(id).await {
                    Ok(album) => Ok(album),
                    // Offline (or API error): rebuild the page from the
                    // album record stored alongside a downloaded song.
                    Err(e) => offline_album(id).await.ok_or(e),
                }
            }
        }
    });
    let sub_res = LocalResource::new(move || {
        let id = id.get();
        let _bump = bump.get();
        async move {
            if id == 0 || !ctx.is_account_logged_in() {
                Ok(false)
            } else {
                api::fetch_album_subscribed(id).await
            }
        }
    });
    let subscribed = RwSignal::new(false);
    Effect::new(move |_| {
        if let Some(Ok(v)) = sub_res.get() {
            subscribed.set(v);
        }
    });
    let artist_id = Memo::new(move |_| {
        album_res
            .get()
            .and_then(|r| r.ok())
            .map(|a| a.artist_id())
            .unwrap_or(0)
    });
    let more_res = LocalResource::new(move || {
        let aid = artist_id.get();
        async move {
            if aid == 0 {
                Ok::<_, String>(Vec::new())
            } else {
                api::fetch_artist_albums(aid, 100).await
            }
        }
    });
    let show_desc = RwSignal::new(false);
    Effect::new(move |_| {
        crate::util::lock_main_scroll(show_desc.get());
    });
    on_cleanup(move || crate::util::lock_main_scroll(false));

    view! {
        <div class="album-page">
            {move || match album_res.get() {
                None => view! { <PageLoading /> }.into_any(),
                Some(Err(e)) => view! { <ErrorView message=e /> }.into_any(),
                Some(Ok(album)) => {
                    let album_id = album.id;
                    let cover = album.cover_or_default(1024);
                    let split1 = util::split_soundtrack_title(&album.name);
                    let split2 = util::split_album_title(&split1.0);
                    let title = split2.0.clone();
                    let subtitle = match (split1.1.is_empty(), split2.1.is_empty()) {
                        (false, false) => format!("{} · {}", split1.1, split2.1),
                        (true, false) => split2.1.clone(),
                        (false, true) => split1.1.clone(),
                        (true, true) => String::new(),
                    };
                    let artist_name = album.artist_name();
                    let artist_name_artist = artist_name.clone();
                    let artist_name_more = artist_name.clone();
                    let artist_id_val = album.artist_id();
                    let album_type = album.display_type();
                    let publish_time = album.publish_time.unwrap_or(0);
                    let year = util::year_from_ms(publish_time);
                    let size = album
                        .size
                        .unwrap_or_else(|| album.songs.len() as i64);
                    let duration_ms: i64 = album.songs.iter().map(|t| t.duration_ms()).sum();
                    let human_duration = util::format_duration_human(duration_ms);
                    let description = album.description.clone().unwrap_or_default();
                    let description_attr = description.clone();
                    let explicit = album.is_explicit();
                    let company = album.company.clone().unwrap_or_default();
                    let tracks = album.songs.clone();
                    let description_nonempty = !description.is_empty();

                    let open_menu = {
                        let ctx = ctx.clone();
                        move |x: i32, y: i32| {
                            ctx.menu.set(Some(MenuState {
                                x,
                                y,
                                target: MenuTarget::Album {
                                    id: album_id,
                                    subscribed: subscribed.get_untracked(),
                                },
                            }));
                        }
                    };
                    let open_menu_ev = {
                        let open_menu = open_menu.clone();
                        move |ev: web_sys::MouseEvent| {
                            ev.prevent_default();
                            open_menu(ev.client_x(), ev.client_y());
                        }
                    };
                    let open_menu_click = {
                        let open_menu = open_menu.clone();
                        move |ev: web_sys::MouseEvent| {
                            ev.stop_propagation();
                            open_menu(ev.client_x(), ev.client_y());
                        }
                    };
                    let play_ctx = ctx.clone();
                    let play_album = move |_| {
                        player::play_album(&play_ctx, album_id, None);
                    };
                    let dl_ctx = ctx.clone();
                    let download_all = move |_| {
                        crate::downloads::download_album(&dl_ctx, album_id);
                    };
                    let sub_ctx = ctx.clone();
                    let toggle_sub = move |_| {
                        if !sub_ctx.is_account_logged_in() {
                            sub_ctx.toast("此操作需要登录网易云帐号");
                            return;
                        }
                        let ctx2 = sub_ctx.clone();
                        spawn_local(async move {
                            let now = !subscribed.get_untracked();
                            match api::like_album(album_id, now).await {
                                Ok(_) => {
                                    subscribed.set(now);
                                    ctx2.toast(if now {
                                        "已保存到音乐库"
                                    } else {
                                        "已从音乐库删除"
                                    });
                                    ctx2.reload_bump.update(|n| *n += 1);
                                }
                                Err(e) => ctx2.toast(format!("操作失败：{e}")),
                            }
                        });
                    };

                    // Group tracks by disc.
                    let mut discs: BTreeMap<i64, Vec<Track>> = BTreeMap::new();
                    for track in tracks.clone() {
                        let disc = track.cd.unwrap_or(1);
                        discs.entry(disc).or_default().push(track);
                    }
                    let multi_disc = discs.len() > 1;
                    let discs_view = discs
                        .into_iter()
                        .map(|(disc, list)| {
                            view! {
                                <div>
                                    {multi_disc.then(|| view! { <h2 class="disc">{format!("Disc {disc}")}</h2> })}
                                    <TrackList
                                        tracks=list
                                        kind="album".to_string()
                                        playlist_id=album_id
                                        album_artist=artist_name.clone()
                                        source_kind="album".to_string()
                                        source_id=album_id
                                        source_path=format!("/album/{album_id}")
                                        play_mode="album".to_string()
                                    />
                                </div>
                            }
                        })
                        .collect_view();

                    // Upstream `filteredMoreAlbums`: prefer full albums, fall
                    // back to EPs when the artist has no other album, then
                    // fill with the rest; cap at 5.
                    let more_items: Vec<RowItem> = {
                        let all = more_res
                            .get()
                            .and_then(|r| r.ok())
                            .unwrap_or_default();
                        let others: Vec<shared::Album> = all
                            .into_iter()
                            .filter(|a| a.id != album_id)
                            .collect();
                        let real: Vec<shared::Album> = others
                            .iter()
                            .filter(|a| a.kind == "专辑")
                            .cloned()
                            .collect();
                        let eps: Vec<shared::Album> = others
                            .iter()
                            .filter(|a| {
                                a.kind == "EP"
                                    || (a.kind == "EP/Single" && a.size.unwrap_or(0) > 1)
                            })
                            .cloned()
                            .collect();
                        let rest: Vec<shared::Album> = others
                            .iter()
                            .filter(|a| {
                                !real.iter().any(|r| r.id == a.id)
                                    && !eps.iter().any(|e| e.id == a.id)
                            })
                            .cloned()
                            .collect();
                        let ordered: Vec<shared::Album> = if real.is_empty() {
                            eps.into_iter().chain(rest).collect()
                        } else {
                            real.into_iter().chain(rest).collect()
                        };
                        ordered
                            .into_iter()
                            .take(5)
                            .map(|a| RowItem::album(&a, "albumType+releaseYear"))
                            .collect()
                    };
                    let show_more = !more_items.is_empty();
                    let artist_link = artist_id_val;

                    view! {
                        <div class="playlist-info" on:contextmenu=open_menu_ev>
                            <Cover
                                id=album_id
                                kind="album".to_string()
                                image_url=cover
                                fixed_size=288
                                play_button_size=18
                                always_show_shadow=true
                                click_cover_to_play=true
                                cover_hover=false
                            />
                            <div class="info">
                                <div class="title">{title}</div>
                                {(!subtitle.is_empty()).then(|| view! { <div class="subtitle">{subtitle}</div> })}
                                <div class="artist">
                                    {if artist_id_val == 104700 {
                                        view! { <span>"Compilation by Various Artists"</span> }.into_any()
                                    } else {
                                        view! {
                                            <span>
                                                {format!("{album_type} by ")}
                                                <A href=format!("/artist/{artist_link}")>{artist_name_artist.clone()}</A>
                                            </span>
                                        }.into_any()
                                    }}
                                </div>
                                <div class="date-and-count">
                                    {explicit.then(|| view! { <span class="explicit-symbol"><Icon name="explicit" /></span> })}
                                    <span title=util::format_date_ms(publish_time)>{year}</span>
                                    <span>{format!(" · {size} 首歌")}</span>
                                    {format!(", {human_duration}")}
                                </div>
                                {description_nonempty.then(|| view! {
                                    <div class="description" on:click=move |_| show_desc.set(true)>{description.clone()}</div>
                                })}
                                <div class="buttons" style="margin-top:32px;">
                                    <button class="button-two-tone blue" on:click=play_album.clone()>
                                        <Icon name="play" />"播放"
                                    </button>
                                    <button
                                        class="button-two-tone grey"
                                        style=move || if subscribed.get() {
                                            "width:38px;padding:8px 0;color:var(--color-primary);background:var(--color-secondary-bg);"
                                        } else {
                                            "width:38px;padding:8px 0;"
                                        }
                                        on:click=toggle_sub.clone()
                                    >
                                        {move || if subscribed.get() {
                                            view! { <Icon name="heart-solid" /> }.into_any()
                                        } else {
                                            view! { <Icon name="heart" /> }.into_any()
                                        }}
                                    </button>
                                    <button
                                        class="button-two-tone grey"
                                        style="width:38px;padding:8px 0;"
                                        title="下载全部"
                                        on:click=download_all
                                    >
                                        <Icon name="download" />
                                    </button>
                                    <button
                                        class="button-two-tone grey"
                                        style="width:38px;padding:8px 0;"
                                        on:click=open_menu_click
                                    >
                                        <Icon name="more" />
                                    </button>
                                </div>
                            </div>
                        </div>
                        {discs_view}
                        <div class="extra-info">
                            <div class="release-date">{format!("发行于 {}", util::format_date_ms(publish_time))}</div>
                            {(!company.is_empty()).then(|| view! { <div class="copyright">{format!("© {company}")}</div> })}
                        </div>
                        {show_more.then(|| {
                            view! {
                                <div class="more-by">
                                    <div class="section-title">
                                        <span>"More by "</span>
                                        <A href=format!("/artist/{artist_link}")>{artist_name_more}</A>
                                    </div>
                                    <CoverRow items=more_items.clone() kind="album".to_string() />
                                </div>
                            }
                        })}
                        {move || {
                            if show_desc.get() {
                                let desc = description_attr.clone();
                                view! {
                                    <div class="shade" on:click=move |_| show_desc.set(false)>
                                        <div class="modal" style="width:50vw;" on:click=|ev| ev.stop_propagation()>
                                            <div class="header">
                                                <div class="title">"专辑介绍"</div>
                                                <button class="close" on:click=move |_| show_desc.set(false)>
                                                    <Icon name="x" />
                                                </button>
                                            </div>
                                            <div class="content">
                                                <p class="description-fulltext">{desc}</p>
                                            </div>
                                        </div>
                                    </div>
                                }.into_any()
                            } else {
                                view! { <div></div> }.into_any()
                            }
                        }}
                    }.into_any()
                }
            }}
        </div>
    }
}

/// Album page data with no network: the album record captured at download
/// time plus the downloaded songs of that album as its track list.
async fn offline_album(album_id: i64) -> Option<shared::Album> {
    let downloads = crate::cache::list_downloads().await.ok()?;
    let mine: Vec<shared::Track> = downloads
        .iter()
        .filter(|m| m.album_id == album_id)
        .map(|m| m.track.clone())
        .collect();
    let meta = downloads.iter().find(|m| m.album_id == album_id)?;
    let mut album = meta.album_info.clone()?;
    album.songs = mine;
    Some(album)
}
