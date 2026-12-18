use crate::api;
use crate::components::{Cover, CoverRow, ErrorView, Icon, MvRow, PageLoading, RowItem, TrackList};
use crate::player;
use crate::store::{AppCtx, MenuState, MenuTarget};
use crate::util;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::components::A;
use leptos_router::hooks::{use_navigate, use_params_map};
use shared::{Album, ArtistRef, Mv, Track};

#[component]
pub fn ArtistPage() -> impl IntoView {
    let ctx = use_context::<AppCtx>().expect("AppCtx");
    let navigate = use_navigate();
    let nav_sv = StoredValue::new(navigate.clone());
    let params = use_params_map();
    let bump = ctx.reload_bump;
    let id = Memo::new(move |_| {
        params
            .get()
            .get("id")
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0)
    });

    let artist_res = LocalResource::new(move || {
        let id = id.get();
        let _bump = bump.get();
        async move {
            if id == 0 {
                Err("无效的歌手 ID".to_string())
            } else {
                api::fetch_artist(id).await
            }
        }
    });
    let albums_res = LocalResource::new(move || {
        let id = id.get();
        let _bump = bump.get();
        async move {
            if id == 0 {
                Ok::<_, String>(Vec::new())
            } else {
                api::fetch_artist_albums(id, 200).await
            }
        }
    });
    let mvs_res = LocalResource::new(move || {
        let id = id.get();
        async move {
            if id == 0 {
                Ok::<_, String>((Vec::new(), false))
            } else {
                api::fetch_artist_mvs(id, 0, 100).await
            }
        }
    });
    let similar_res = LocalResource::new(move || {
        let id = id.get();
        let logged = ctx.is_account_logged_in();
        async move {
            if id == 0 || !logged {
                Ok::<_, String>(Vec::new())
            } else {
                api::fetch_similar_artists(id).await
            }
        }
    });

    let followed = RwSignal::new(false);
    Effect::new(move |_| {
        if let Some(Ok((artist, _))) = artist_res.get() {
            followed.set(artist.followed);
        }
    });
    let show_more_pop = RwSignal::new(false);
    let show_desc = RwSignal::new(false);

    view! {
        <div class="artist-page">
            {move || match artist_res.get() {
                None => view! { <PageLoading /> }.into_any(),
                Some(Err(e)) => view! { <ErrorView message=e /> }.into_any(),
                Some(Ok((artist, songs))) => {
                    let artist_id = artist.id;
                    let name = artist.name.clone();
                    let image = artist.image(1024);
                    let brief = artist.brief_desc();
                    let brief_attr = brief.clone();
                    let music_size = artist.music_size.unwrap_or(0);
                    let album_size = artist.album_size.unwrap_or(0);
                    let mv_size = artist.mv_size.unwrap_or(0);
                    let source_path = format!("/artist/{artist_id}");

                    let open_menu = {
                        let ctx = ctx.clone();
                        move |x: i32, y: i32| {
                            ctx.menu.set(Some(MenuState {
                                x,
                                y,
                                target: MenuTarget::Artist { id: artist_id },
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
                    let play_popular = move |_| {
                        player::play_artist(&play_ctx, artist_id, None);
                    };
                    let follow_ctx = ctx.clone();
                    let toggle_follow = move |_| {
                        if !follow_ctx.is_account_logged_in() {
                            follow_ctx.toast("此操作需要登录网易云帐号");
                            return;
                        }
                        let ctx2 = follow_ctx.clone();
                        spawn_local(async move {
                            let now = !followed.get_untracked();
                            match api::follow_artist(artist_id, now).await {
                                Ok(_) => {
                                    followed.set(now);
                                    ctx2.toast(if now { "已关注" } else { "已取消关注" });
                                }
                                Err(e) => ctx2.toast(format!("操作失败：{e}")),
                            }
                        });
                    };

                    let scroll_to = move |section: &'static str| {
                        let _ = js_sys::eval(&format!(
                            "document.getElementById('{section}')?.scrollIntoView({{behavior:'smooth'}})"
                        ));
                    };
                    let scroll_pop = move |ev: web_sys::MouseEvent| {
                        ev.prevent_default();
                        scroll_to("popularTracks");
                    };
                    let scroll_albums = move |ev: web_sys::MouseEvent| {
                        ev.prevent_default();
                        scroll_to("seeMore");
                    };
                    let scroll_mvs = move |ev: web_sys::MouseEvent| {
                        ev.prevent_default();
                        scroll_to("mvs");
                    };

                    let popular: Vec<Track> = songs;
                    let popular_visible = popular
                        .iter()
                        .take(if show_more_pop.get() { 24 } else { 12 })
                        .cloned()
                        .collect::<Vec<_>>();

                    let albums_list: Vec<Album> = albums_res
                        .get()
                        .and_then(|r| r.ok())
                        .unwrap_or_default();
                    let latest_release = albums_list.first().cloned();
                    let albums: Vec<Album> = albums_list
                        .iter()
                        .filter(|a| a.kind == "专辑" || a.kind == "精选集")
                        .cloned()
                        .collect();
                    let eps: Vec<Album> = albums_list
                        .iter()
                        .filter(|a| matches!(a.kind.as_str(), "EP/Single" | "EP" | "Single"))
                        .cloned()
                        .collect();
                    let album_items: Vec<RowItem> = albums
                        .iter()
                        .map(|a| RowItem::album(a, "releaseYear"))
                        .collect();
                    let ep_items: Vec<RowItem> = eps
                        .iter()
                        .map(|a| RowItem::album(a, "albumType+releaseYear"))
                        .collect();

                    let (mvs, has_more_mv): (Vec<Mv>, bool) = mvs_res
                        .get()
                        .and_then(|r| r.ok())
                        .unwrap_or_default();
                    let latest_mv = mvs.first().cloned();
                    let has_latest = latest_release.is_some() || latest_mv.is_some();
                    let has_albums_block = !album_items.is_empty();
                    let has_mvs_block = !mvs.is_empty();
                    let has_eps_block = !ep_items.is_empty();

                    let similar: Vec<ArtistRef> = similar_res
                        .get()
                        .and_then(|r| r.ok())
                        .unwrap_or_default();
                    let has_similar = !similar.is_empty();
                    let similar_items: Vec<RowItem> = similar.iter().take(12).map(RowItem::artist).collect();

                    view! {
                        <div class="artist-info" on:contextmenu=open_menu_ev>
                            <div class="head">
                                <img src=image loading="lazy" alt="" />
                            </div>
                            <div>
                                <div class="name">{name.clone()}</div>
                                <div class="artist">"艺人"</div>
                                <div class="statistics">
                                    <a href="#" on:click=scroll_pop>{format!("{music_size} 首歌")}</a>
                                    " · "
                                    <a href="#" on:click=scroll_albums>{format!("{album_size} 张专辑")}</a>
                                    " · "
                                    <a href="#" on:click=scroll_mvs>{format!("{mv_size} 个 MV")}</a>
                                </div>
                                {(!brief.is_empty()).then(|| view! {
                                    <div class="description" on:click=move |_| show_desc.set(true)>{brief.clone()}</div>
                                })}
                                <div class="buttons">
                                    <button class="button-two-tone blue" on:click=play_popular.clone()>
                                        <Icon name="play" />"播放"
                                    </button>
                                    <button class="button-two-tone grey" on:click=toggle_follow.clone()>
                                        {move || if followed.get() { "正在关注" } else { "关注" }}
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

                        <Show when=move || has_latest>
                            <div class="latest-release">
                                <div class="section-title">"最新发布"</div>
                                <div class="release">
                                    {latest_release.clone().map(|album| {
                                        let album_id = album.id;
                                        let cover = album.cover_or_default(512);
                                        let name = album.name.clone();
                                        let date = util::format_date_ms(album.publish_time.unwrap_or(0));
                                        let kind = album.display_type();
                                        let size = album.size.unwrap_or_else(|| album.songs.len() as i64);
                                        view! {
                                            <div class="container">
                                                <Cover
                                                    id=album_id
                                                    kind="album".to_string()
                                                    image_url=cover
                                                    fixed_size=128
                                                    play_button_size=30
                                                />
                                                <div class="info">
                                                    <div class="name">
                                                        <A href=format!("/album/{album_id}")>{name}</A>
                                                    </div>
                                                    <div class="date">{date}</div>
                                                    <div class="type">{format!("{kind} · {size} 首歌")}</div>
                                                </div>
                                            </div>
                                        }
                                    })}
                                    {latest_mv.clone().map(|mv| {
                                        let mv_id = mv.mv_id();
                                        if mv_id == 0 {
                                            return view! { <span></span> }.into_any();
                                        }
                                        let cover = mv.cover_url(464);
                                        let mv_name = mv.display_name();
                                        let date = mv.publish_time_text();
                                        let hover = RwSignal::new(false);
                                        let nav_cover = format!("/mv/{mv_id}");
                                        view! {
                                            <div class="container latest-mv">
                                                <div
                                                    class="cover"
                                                    on:mouseenter=move |_| hover.set(true)
                                                    on:mouseleave=move |_| hover.set(false)
                                                    on:click=move |_| {
                                                        nav_sv.with_value(|n| n(&nav_cover, Default::default()));
                                                    }
                                                >
                                                    <img src=cover.clone() loading="lazy" alt="" />
                                                    <div
                                                        class="shadow"
                                                        class:visible=move || hover.get()
                                                        style=format!("background:url('{}');", cover.replace('\'', "%27"))
                                                    ></div>
                                                </div>
                                                <div class="info">
                                                    <div class="name">
                                                        <A href=format!("/mv/{mv_id}")>{mv_name}</A>
                                                    </div>
                                                    <div class="date">{date}</div>
                                                    <div class="type">"最新 MV"</div>
                                                </div>
                                            </div>
                                        }.into_any()
                                    })}
                                </div>
                            </div>
                        </Show>

                        <div id="popularTracks" class="popular-tracks">
                            <div class="section-title">"热门歌曲"</div>
                            {move || {
                                let pref = show_more_pop.get();
                                let list: Vec<Track> = popular
                                    .iter()
                                    .take(if pref { 24 } else { 12 })
                                    .cloned()
                                    .collect();
                                view! {
                                    <TrackList
                                        tracks=list
                                        kind="tracklist".to_string()
                                        source_kind="artist".to_string()
                                        source_id=artist_id
                                        source_path=source_path.clone()
                                    />
                                }
                            }}
                            <div id="seeMore" class="show-more">
                                <button on:click=move |_| show_more_pop.update(|v| *v = !*v)>
                                    {move || if show_more_pop.get() { "收起" } else { "显示更多" }}
                                </button>
                            </div>
                        </div>

                        <Show when=move || has_albums_block>
                            <div id="albums" class="albums">
                                <div class="section-title">"专辑"</div>
                                <CoverRow
                                    items=album_items.clone()
                                    kind="album".to_string()
                                    show_play_count=false
                                />
                            </div>
                        </Show>

                        <Show when=move || has_mvs_block>
                            <div id="mvs" class="mvs">
                                <div class="section-title">
                                    <span>"MVs"</span>
                                    {has_more_mv.then(|| view! {
                                        <A href=format!("/artist/{artist_id}/mv")>"查看全部"</A>
                                    })}
                                </div>
                                <MvRow mvs=mvs.clone() subtitle="publishTime".to_string() />
                            </div>
                        </Show>

                        <Show when=move || has_eps_block>
                            <div class="eps">
                                <div class="section-title">"EP 和单曲"</div>
                                <CoverRow items=ep_items.clone() kind="album".to_string() />
                            </div>
                        </Show>

                        <Show when=move || has_similar>
                            <div class="similar-artists">
                                <div class="section-title">"相似艺人"</div>
                                <CoverRow
                                    items=similar_items.clone()
                                    kind="artist".to_string()
                                    column_number=6
                                    gap="36px 28px".to_string()
                                />
                            </div>
                        </Show>

                        <Show when=move || show_desc.get()>
                            <div class="shade" on:click=move |_| show_desc.set(false)>
                                <div class="modal" style="width:50vw;" on:click=|ev| ev.stop_propagation()>
                                    <div class="header">
                                        <div class="title">"艺术家介绍"</div>
                                        <button class="close" on:click=move |_| show_desc.set(false)>
                                            <Icon name="x" />
                                        </button>
                                    </div>
                                    <div class="content">
                                        <p class="description-fulltext">{brief_attr.clone()}</p>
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
