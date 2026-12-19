use crate::api::{self, SearchKind};
use crate::components::{CoverRow, Icon, MvRow, RowItem, TrackList};
use crate::store::AppCtx;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::components::A;
use leptos_router::hooks::{use_params_map, use_query_map};
use shared::{Album, ArtistRef, Mv, Playlist, Track};

#[component]
pub fn SearchPage() -> impl IntoView {
    let params = use_params_map();
    let query = use_query_map();
    let keywords = Memo::new(move |_| {
        params
            .get()
            .get("keywords")
            .or_else(|| query.get().get("q"))
            .unwrap_or_default()
    });

    let artists = LocalResource::new(move || {
        let kw = keywords.get();
        async move {
            if kw.trim().is_empty() {
                Ok::<_, String>((Vec::new(), false))
            } else {
                api::search_artists(&kw, 16, 0).await
            }
        }
    });
    let albums = LocalResource::new(move || {
        let kw = keywords.get();
        async move {
            if kw.trim().is_empty() {
                Ok::<_, String>((Vec::new(), false))
            } else {
                api::search_albums(&kw, 16, 0).await
            }
        }
    });
    let tracks = LocalResource::new(move || {
        let kw = keywords.get();
        async move {
            if kw.trim().is_empty() {
                Ok::<_, String>((Vec::new(), false))
            } else {
                api::search_tracks(&kw, 16, 0).await
            }
        }
    });
    let playlists = LocalResource::new(move || {
        let kw = keywords.get();
        async move {
            if kw.trim().is_empty() {
                Ok::<_, String>((Vec::new(), false))
            } else {
                api::search_playlists(&kw, 16, 0).await
            }
        }
    });
    let mvs = LocalResource::new(move || {
        let kw = keywords.get();
        async move {
            if kw.trim().is_empty() {
                Ok::<_, String>((Vec::new(), false))
            } else {
                api::search_mvs(&kw, 16, 0).await
            }
        }
    });

    let all_loaded = Memo::new(move |_| {
        artists.get().is_some()
            && albums.get().is_some()
            && tracks.get().is_some()
            && playlists.get().is_some()
            && mvs.get().is_some()
    });
    let any_result = Memo::new(move |_| {
        let a = artists
            .get()
            .and_then(|r| r.ok())
            .map(|(v, _)| !v.is_empty())
            .unwrap_or(false);
        let b = albums
            .get()
            .and_then(|r| r.ok())
            .map(|(v, _)| !v.is_empty())
            .unwrap_or(false);
        let c = tracks
            .get()
            .and_then(|r| r.ok())
            .map(|(v, _)| !v.is_empty())
            .unwrap_or(false);
        let d = playlists
            .get()
            .and_then(|r| r.ok())
            .map(|(v, _)| !v.is_empty())
            .unwrap_or(false);
        let e = mvs
            .get()
            .and_then(|r| r.ok())
            .map(|(v, _)| !v.is_empty())
            .unwrap_or(false);
        a || b || c || d || e
    });

    view! {
        <div class="search-page">
            <Show when=move || {
                let a = artists.get().and_then(|r| r.ok()).map(|(v, _)| !v.is_empty()).unwrap_or(false);
                let b = albums.get().and_then(|r| r.ok()).map(|(v, _)| !v.is_empty()).unwrap_or(false);
                a || b
            }>
                <div class="row">
                    <Show when=move || artists.get().and_then(|r| r.ok()).map(|(v, _)| !v.is_empty()).unwrap_or(false)>
                        <div class="artists">
                            {move || {
                                let list = artists.get().and_then(|r| r.ok()).map(|(v, _)| v).unwrap_or_default();
                                let kw = keywords.get();
                                let items: Vec<RowItem> = list.iter().take(3).map(RowItem::artist).collect();
                                view! {
                                    <div class="section-title">
                                        <span>"艺人"</span>
                                        <A href=format!("/search/{}/artists", api::encode_component(&kw))>"查看全部"</A>
                                    </div>
                                    <CoverRow items=items kind="artist".to_string() column_number=3 gap="34px 24px".to_string() />
                                }.into_any()
                            }}
                        </div>
                    </Show>
                    <Show when=move || albums.get().and_then(|r| r.ok()).map(|(v, _)| !v.is_empty()).unwrap_or(false)>
                        <div class="albums">
                            {move || {
                                let list = albums.get().and_then(|r| r.ok()).map(|(v, _)| v).unwrap_or_default();
                                let kw = keywords.get();
                                let items: Vec<RowItem> = list.iter().take(3).map(|a| RowItem::album(a, "artist")).collect();
                                view! {
                                    <div class="section-title">
                                        <span>"专辑"</span>
                                        <A href=format!("/search/{}/albums", api::encode_component(&kw))>"查看全部"</A>
                                    </div>
                                    <CoverRow
                                        items=items
                                        kind="album".to_string()
                                        column_number=3
                                        gap="34px 24px".to_string()
                                        sub_text_font_size="14px".to_string()
                                        play_button_size=26
                                    />
                                }.into_any()
                            }}
                        </div>
                    </Show>
                </div>
            </Show>

            <Show when=move || tracks.get().and_then(|r| r.ok()).map(|(v, _)| !v.is_empty()).unwrap_or(false)>
                <div class="tracks">
                    <div class="section-title">
                        <span>"歌曲"</span>
                        <A href=move || format!("/search/{}/tracks", api::encode_component(&keywords.get()))>"查看全部"</A>
                    </div>
                    {move || {
                        let list = tracks.get().and_then(|r| r.ok()).map(|(v, _)| v).unwrap_or_default();
                        view! { <TrackList tracks=list kind="tracklist".to_string() column_number=4 /> }
                    }}
                </div>
            </Show>

            <Show when=move || mvs.get().and_then(|r| r.ok()).map(|(v, _)| !v.is_empty()).unwrap_or(false)>
                <div class="music-videos">
                    <div class="section-title">
                        <span>"视频"</span>
                        <A href=move || format!("/search/{}/music-videos", api::encode_component(&keywords.get()))>"查看全部"</A>
                    </div>
                    {move || {
                        let list = mvs.get().and_then(|r| r.ok()).map(|(v, _)| v).unwrap_or_default();
                        let list: Vec<Mv> = list.into_iter().take(5).collect();
                        view! { <MvRow mvs=list /> }
                    }}
                </div>
            </Show>

            <Show when=move || playlists.get().and_then(|r| r.ok()).map(|(v, _)| !v.is_empty()).unwrap_or(false)>
                <div class="playlists">
                    <div class="section-title">
                        <span>"歌单"</span>
                        <A href=move || format!("/search/{}/playlists", api::encode_component(&keywords.get()))>"查看全部"</A>
                    </div>
                    {move || {
                        let list = playlists.get().and_then(|r| r.ok()).map(|(v, _)| v).unwrap_or_default();
                        let items: Vec<RowItem> = list.iter().take(12).map(|p| RowItem::playlist(p, "title")).collect();
                        view! {
                            <CoverRow
                                items=items
                                kind="playlist".to_string()
                                column_number=6
                                gap="34px 24px".to_string()
                                sub_text_font_size="14px".to_string()
                                play_button_size=26
                            />
                        }
                    }}
                </div>
            </Show>

            {move || {
                let kw = keywords.get();
                let loaded = all_loaded.get();
                if kw.trim().is_empty() {
                    return view! {
                        <div class="no-results">
                            <div><Icon name="search" />"输入关键字搜索"</div>
                        </div>
                    }.into_any();
                }
                if loaded && !any_result.get() {
                    return view! {
                        <div class="no-results">
                            <div><Icon name="search" />"暂无结果"</div>
                        </div>
                    }.into_any();
                }
                view! { <div></div> }.into_any()
            }}
        </div>
    }
}

#[component]
pub fn SearchTypePage() -> impl IntoView {
    let ctx = use_context::<AppCtx>().expect("AppCtx");
    let params = use_params_map();
    let keywords = Memo::new(move |_| params.get().get("keywords").unwrap_or_default());
    let kind =
        Memo::new(move |_| SearchKind::from_slug(&params.get().get("type").unwrap_or_default()));

    let tracks = RwSignal::new(Vec::<Track>::new());
    let albums = RwSignal::new(Vec::<Album>::new());
    let artists = RwSignal::new(Vec::<ArtistRef>::new());
    let playlists = RwSignal::new(Vec::<Playlist>::new());
    let mvs = RwSignal::new(Vec::<Mv>::new());
    let has_more = RwSignal::new(true);
    let loading = RwSignal::new(false);
    let seq = RwSignal::new(0u64);

    let fetch_page = {
        let ctx = ctx.clone();
        move |reset: bool| {
            let Some(kind) = kind.get_untracked() else {
                return;
            };
            let kw = keywords.get_untracked();
            if kw.trim().is_empty() {
                return;
            }
            if loading.get_untracked() && !reset {
                return;
            }
            if reset {
                tracks.set(Vec::new());
                albums.set(Vec::new());
                artists.set(Vec::new());
                playlists.set(Vec::new());
                mvs.set(Vec::new());
                has_more.set(true);
            }
            let offset = match kind {
                SearchKind::Tracks => tracks.get_untracked().len(),
                SearchKind::Albums => albums.get_untracked().len(),
                SearchKind::Artists => artists.get_untracked().len(),
                SearchKind::Playlists => playlists.get_untracked().len(),
                SearchKind::MusicVideos => mvs.get_untracked().len(),
            } as u32;
            let request_seq = seq.get_untracked() + 1;
            seq.set(request_seq);
            loading.set(true);
            let ctx2 = ctx.clone();
            spawn_local(async move {
                let result = match kind {
                    SearchKind::Tracks => {
                        api::search_tracks(&kw, 30, offset)
                            .await
                            .map(|(list, more)| {
                                tracks.update(|all| all.extend(list));
                                more
                            })
                    }
                    SearchKind::Albums => {
                        api::search_albums(&kw, 30, offset)
                            .await
                            .map(|(list, more)| {
                                albums.update(|all| all.extend(list));
                                more
                            })
                    }
                    SearchKind::Artists => {
                        api::search_artists(&kw, 30, offset)
                            .await
                            .map(|(list, more)| {
                                artists.update(|all| all.extend(list));
                                more
                            })
                    }
                    SearchKind::Playlists => {
                        api::search_playlists(&kw, 30, offset)
                            .await
                            .map(|(list, more)| {
                                playlists.update(|all| all.extend(list));
                                more
                            })
                    }
                    SearchKind::MusicVideos => {
                        api::search_mvs(&kw, 30, offset).await.map(|(list, more)| {
                            mvs.update(|all| all.extend(list));
                            more
                        })
                    }
                };
                if seq.get_untracked() != request_seq {
                    return;
                }
                loading.set(false);
                match result {
                    Ok(more) => has_more.set(more),
                    Err(e) => ctx2.toast(format!("搜索失败：{e}")),
                }
            });
        }
    };

    Effect::new({
        let fetch_page = fetch_page.clone();
        move |_| {
            let _kw = keywords.get();
            let _kind = kind.get();
            fetch_page(true);
        }
    });

    let type_name = move || match kind.get() {
        Some(SearchKind::Tracks) => "歌曲",
        Some(SearchKind::Albums) => "专辑",
        Some(SearchKind::Artists) => "艺人",
        Some(SearchKind::Playlists) => "歌单",
        Some(SearchKind::MusicVideos) => "视频",
        None => "",
    };

    view! {
        <div class="search-type-page">
            {move || {
                let Some(kind) = kind.get() else {
                    return view! { <div class="empty-view">"页面不存在"</div> }.into_any();
                };
                let kw = keywords.get();
                let body: AnyView = match kind {
                    SearchKind::Artists => {
                        let items: Vec<RowItem> = artists.get().iter().map(RowItem::artist).collect();
                        view! {
                            <CoverRow items=items kind="artist".to_string() column_number=6 />
                        }.into_any()
                    }
                    SearchKind::Albums => {
                        let items: Vec<RowItem> = albums.get().iter().map(|a| RowItem::album(a, "artist")).collect();
                        view! {
                            <CoverRow items=items kind="album".to_string() sub_text_font_size="14px".to_string() />
                        }.into_any()
                    }
                    SearchKind::Tracks => {
                        let list = tracks.get();
                        view! { <TrackList tracks=list kind="playlist".to_string() /> }.into_any()
                    }
                    SearchKind::MusicVideos => {
                        let list = mvs.get();
                        view! { <MvRow mvs=list /> }.into_any()
                    }
                    SearchKind::Playlists => {
                        let items: Vec<RowItem> = playlists.get().iter().map(|p| RowItem::playlist(p, "title")).collect();
                        view! {
                            <CoverRow items=items kind="playlist".to_string() />
                        }.into_any()
                    }
                };
                view! {
                    <h1>
                        <span>{format!("搜索 {}", type_name())}</span>
                        {format!(" \"{kw}\"")}
                    </h1>
                    {body}
                    <div class="load-more">
                        <Show when=move || has_more.get()>
                            <button class="button-two-tone grey" disabled=move || loading.get() on:click={
                                let fetch_page = fetch_page.clone();
                                move |_| fetch_page(false)
                            }>
                                {move || if loading.get() { "加载中..." } else { "加载更多" }}
                            </button>
                        </Show>
                    </div>
                }.into_any()
            }}
        </div>
    }
}
