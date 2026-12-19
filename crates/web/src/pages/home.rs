use crate::api;
use crate::components::{CoverRow, DailyTracksCard, ErrorView, FMCard, PageLoading, RowItem};
use crate::store::AppCtx;
use leptos::prelude::*;
use leptos_router::components::A;
use shared::Playlist;

const APPLE_MUSIC: [(&str, i64, &str); 5] = [
    (
        "Happy Hits",
        5278068783,
        "https://p2.music.126.net/GvYQoflE99eoeGi9jG4Bsw==/109951165375336156.jpg",
    ),
    (
        "中嘻合璧",
        5277771961,
        "https://p2.music.126.net/5CJeYN35LnzRDsv5Lcs0-Q==/109951165374966765.jpg",
    ),
    (
        "Heartbreak Pop",
        5277965913,
        "https://p1.music.126.net/cPaBXr1wZSg86ddl47AK7Q==/109951165375130918.jpg",
    ),
    (
        "Festival Bangers",
        5277969451,
        "https://p2.music.126.net/FDtX55P2NjccDna-LBj9PA==/109951165375065973.jpg",
    ),
    (
        "Bedtime Beats",
        5277778542,
        "https://p2.music.126.net/hC0q2dGbOWHVfg4nkhIXPg==/109951165374881177.jpg",
    ),
];

fn apple_music_items() -> Vec<RowItem> {
    APPLE_MUSIC
        .iter()
        .map(|(name, id, cover)| RowItem {
            id: *id,
            kind: "playlist".to_string(),
            name: name.to_string(),
            image_url: shared::thumb(cover, 512),
            play_count: None,
            sub_line: "by Apple Music".to_string(),
            sub_artist_id: 0,
            privacy: false,
            explicit: false,
        })
        .collect()
}

#[component]
pub fn HomePage() -> impl IntoView {
    let ctx = use_context::<AppCtx>().expect("AppCtx");

    let ctx_recommended = ctx.clone();
    let recommended = LocalResource::new(move || {
        let logged_in = ctx_recommended.is_account_logged_in();
        async move {
            let personalized = api::fetch_personalized(10).await.unwrap_or_default();
            let mut list: Vec<Playlist> = if logged_in {
                let daily = api::fetch_daily_recommend_playlists()
                    .await
                    .unwrap_or_default();
                let mut merged: Vec<Playlist> = daily;
                merged.extend(personalized);
                merged.truncate(10);
                merged
            } else {
                personalized
            };
            api::enrich_special_playlists(&mut list).await;
            Ok::<_, String>(list)
        }
    });

    let ctx_albums = ctx.clone();
    let new_albums = LocalResource::new(move || {
        let area = match ctx_albums.settings.get().music_language.as_str() {
            "zh" => "ZH",
            "ea" => "EA",
            "jp" => "JP",
            "kr" => "KR",
            _ => "ALL",
        };
        async move { api::fetch_new_albums(area, 10).await }
    });

    let ctx_artists = ctx.clone();
    let artists = LocalResource::new(move || {
        let area = ctx_artists.settings.get().music_language;
        async move {
            let mut list = api::fetch_artist_toplist(&area).await?;
            // Pick 6 random artists, like upstream.
            let mut picked = Vec::new();
            while !list.is_empty() && picked.len() < 6 {
                let idx = (js_sys::Math::random() * list.len() as f64) as usize % list.len();
                picked.push(list.remove(idx));
            }
            Ok::<_, String>(picked)
        }
    });

    let toplists = LocalResource::new(|| async {
        let all = api::fetch_toplist().await?;
        let ids: [i64; 5] = [19723756, 180106, 60198, 3812895, 60131];
        let filtered: Vec<Playlist> = all
            .iter()
            .filter(|p| ids.contains(&p.id))
            .cloned()
            .collect();
        if filtered.is_empty() {
            Ok::<_, String>(all.into_iter().take(5).collect())
        } else {
            Ok(filtered)
        }
    });

    view! {
        <div class="home">
            <Show when=move || ctx.settings.get().show_playlists_by_apple_music>
                <div class="index-row first-row">
                    <div class="title">" by Apple Music "</div>
                    <CoverRow items=apple_music_items() kind="playlist".to_string() column_number=5 />
                </div>
            </Show>

            <div class="index-row">
                <div class="title">
                    <span>"推荐歌单"</span>
                    <A href="/explore?category=%E6%8E%A8%E8%8D%90%E6%AD%8C%E5%8D%95">"查看全部"</A>
                </div>
                {move || match recommended.get() {
                    None => view! { <PageLoading /> }.into_any(),
                    Some(Err(e)) => view! { <ErrorView message=e /> }.into_any(),
                    Some(Ok(list)) => {
                        let items: Vec<RowItem> = list
                            .iter()
                            .map(|p| RowItem::playlist(p, "copywriter"))
                            .collect();
                        view! { <CoverRow items=items kind="playlist".to_string() column_number=5 /> }.into_any()
                    }
                }}
            </div>

            <div class="index-row">
                <div class="title">" For You "</div>
                <div class="for-you-row">
                    <DailyTracksCard />
                    <FMCard />
                </div>
            </div>

            <div class="index-row">
                <div class="title">"推荐艺人"</div>
                {move || match artists.get() {
                    None => view! { <PageLoading /> }.into_any(),
                    Some(Err(e)) => view! { <ErrorView message=e /> }.into_any(),
                    Some(Ok(list)) => {
                        let items: Vec<RowItem> = list.iter().map(RowItem::artist).collect();
                        view! { <CoverRow items=items kind="artist".to_string() column_number=6 /> }.into_any()
                    }
                }}
            </div>

            <div class="index-row">
                <div class="title">
                    <span>"新专速递"</span>
                    <A href="/new-album">"查看全部"</A>
                </div>
                {move || match new_albums.get() {
                    None => view! { <PageLoading /> }.into_any(),
                    Some(Err(e)) => view! { <ErrorView message=e /> }.into_any(),
                    Some(Ok(list)) => {
                        let items: Vec<RowItem> = list
                            .iter()
                            .map(|a| RowItem::album(a, "artist"))
                            .collect();
                        view! { <CoverRow items=items kind="album".to_string() column_number=5 /> }.into_any()
                    }
                }}
            </div>

            <div class="index-row">
                <div class="title">
                    <span>"排行榜"</span>
                    <A href="/explore?category=%E6%8E%92%E8%A1%8C%E6%A6%9C">"查看全部"</A>
                </div>
                {move || match toplists.get() {
                    None => view! { <PageLoading /> }.into_any(),
                    Some(Err(e)) => view! { <ErrorView message=e /> }.into_any(),
                    Some(Ok(list)) => {
                        let items: Vec<RowItem> = list
                            .iter()
                            .map(|p| RowItem::playlist(p, "updateFrequency"))
                            .collect();
                        view! { <CoverRow items=items kind="playlist".to_string() column_number=5 /> }.into_any()
                    }
                }}
            </div>
        </div>
    }
}
