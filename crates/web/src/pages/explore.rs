use crate::api;
use crate::components::{CoverRow, Icon, RowItem};
use crate::store::{AppCtx, playlist_categories};
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::hooks::{use_navigate, use_query_map};
use shared::Playlist;

async fn load_category_page(
    ctx: &AppCtx,
    cat: &str,
    offset: usize,
    before: i64,
) -> Result<(Vec<Playlist>, bool, usize, i64), String> {
    match cat {
        "推荐歌单" => {
            let personalized = api::fetch_personalized(100).await.unwrap_or_default();
            let mut list = if ctx.is_account_logged_in() {
                let mut daily = api::fetch_daily_recommend_playlists()
                    .await
                    .unwrap_or_default();
                if !daily.is_empty() {
                    daily.remove(0);
                }
                let mut merged = daily;
                merged.extend(personalized);
                merged.truncate(100);
                merged
            } else {
                personalized
            };
            api::enrich_special_playlists(&mut list).await;
            Ok((list, false, 0, 0))
        }
        "排行榜" => {
            let list = api::fetch_toplist().await?;
            Ok((list, false, 0, 0))
        }
        "精品歌单" => {
            let (list, more) = api::fetch_high_quality_playlists(before, 50).await?;
            let next_before = list.last().and_then(|p| p.update_time).unwrap_or(before);
            let next_offset = offset + list.len();
            Ok((list, more, next_offset, next_before))
        }
        _ => {
            let (list, more) = api::fetch_top_playlists(cat, offset as u32, 50).await?;
            let next_offset = offset + list.len();
            Ok((list, more, next_offset, before))
        }
    }
}

#[component]
pub fn ExplorePage() -> impl IntoView {
    let ctx = use_context::<AppCtx>().expect("AppCtx");
    let query = use_query_map();
    let navigate = use_navigate();
    let category = Memo::new(move |_| {
        query
            .get()
            .get("category")
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "全部".to_string())
    });
    let playlists = RwSignal::new(Vec::<Playlist>::new());
    let has_more = RwSignal::new(false);
    let loading_more = RwSignal::new(false);
    let offset = RwSignal::new(0usize);
    let before = RwSignal::new(0i64);
    let show_cat_options = RwSignal::new(false);
    let request_seq = RwSignal::new(0u64);

    // Reload when the active category changes.
    Effect::new(move |_| {
        let cat = category.get();
        let ctx = ctx.clone();
        let seq = request_seq.get_untracked() + 1;
        request_seq.set(seq);
        playlists.set(Vec::new());
        offset.set(0);
        before.set(0);
        has_more.set(false);
        loading_more.set(true);
        spawn_local(async move {
            let result = load_category_page(&ctx, &cat, 0, 0).await;
            if request_seq.get_untracked() != seq {
                return;
            }
            loading_more.set(false);
            match result {
                Ok((list, more, next_offset, next_before)) => {
                    playlists.set(list);
                    has_more.set(more);
                    offset.set(next_offset);
                    before.set(next_before);
                }
                Err(e) => {
                    ctx.toast(format!("加载歌单失败：{e}"));
                }
            }
        });
    });

    let load_more = {
        let ctx = ctx.clone();
        move |_| {
            if loading_more.get_untracked() {
                return;
            }
            let cat = category.get_untracked();
            let off = offset.get_untracked();
            let bef = before.get_untracked();
            let seq = request_seq.get_untracked();
            let ctx2 = ctx.clone();
            loading_more.set(true);
            spawn_local(async move {
                let result = load_category_page(&ctx2, &cat, off, bef).await;
                if request_seq.get_untracked() != seq {
                    return;
                }
                loading_more.set(false);
                match result {
                    Ok((list, more, next_offset, next_before)) => {
                        playlists.update(|all| all.extend(list));
                        has_more.set(more);
                        offset.set(next_offset);
                        before.set(next_before);
                    }
                    Err(e) => ctx2.toast(format!("加载更多失败：{e}")),
                }
            });
        }
    };

    let enabled_categories = move || ctx.settings.get().enabled_playlist_categories;

    view! {
        <div class="explore-page">
            <h1>"发现"</h1>
            <div class="buttons">
                {move || {
                    let enabled = enabled_categories();
                    let current = category.get();
                    let showing_options = show_cat_options.get();
                    let nav = navigate.clone();
                    enabled.into_iter().map(|cat| {
                        let cat_for_click = cat.clone();
                        let nav = nav.clone();
                        let active = cat == current && !showing_options;
                        view! {
                            <div
                                class="button"
                                class:active=active
                                on:click=move |_| {
                                    show_cat_options.set(false);
                                    nav(
                                        &format!("/explore?category={}", api::encode_component(&cat_for_click)),
                                        Default::default(),
                                    );
                                }
                            >{cat}</div>
                        }
                    }).collect_view()
                }}
                <div
                    class="button more"
                    class:active=move || show_cat_options.get()
                    on:click=move |_| show_cat_options.update(|v| *v = !*v)
                >
                    <Icon name="more" />
                </div>
            </div>

            <Show when=move || show_cat_options.get()>
                <div class="panel">
                    {["语种", "风格", "场景", "情感", "主题"].iter().map(|big_cat| {
                        let big_cat = *big_cat;
                        view! {
                            <div class="big-cat">
                                <div class="name">{big_cat}</div>
                                <div class="cats">
                                    {playlist_categories().iter().filter(|c| c.big_cat == big_cat).map(|c| {
                                        let name = c.name.to_string();
                                        let active = move || {
                                            ctx.settings.with(|s| s.enabled_playlist_categories.contains(&name))
                                        };
                                        let ctx_toggle = ctx.clone();
                                        let name_for_click = c.name.to_string();
                                        view! {
                                            <div class="cat" class:active=active>
                                                <span on:click=move |_| {
                                                    ctx_toggle.settings.update(|s| {
                                                        if let Some(idx) = s.enabled_playlist_categories.iter().position(|x| *x == name_for_click) {
                                                            s.enabled_playlist_categories.remove(idx);
                                                        } else {
                                                            s.enabled_playlist_categories.push(name_for_click.clone());
                                                        }
                                                        s.save();
                                                    });
                                                }>{c.name}</span>
                                            </div>
                                        }
                                    }).collect_view()}
                                </div>
                            </div>
                        }
                    }).collect_view()}
                </div>
            </Show>

            <div class="playlists">
                {move || {
                    let cat = category.get();
                    let sub_text = if cat == "排行榜" {
                        "updateFrequency"
                    } else if cat == "推荐歌单" {
                        "copywriter"
                    } else {
                        ""
                    };
                    let show_play_count = cat != "排行榜";
                    let items: Vec<RowItem> = playlists
                        .get()
                        .iter()
                        .map(|p| RowItem::playlist(p, sub_text))
                        .collect();
                    if items.is_empty() {
                        if loading_more.get() {
                            view! { <div class="empty-view">"加载中..."</div> }.into_any()
                        } else {
                            view! { <div class="empty-view">"暂无歌单"</div> }.into_any()
                        }
                    } else {
                        view! {
                            <CoverRow
                                items=items
                                kind="playlist".to_string()
                                column_number=5
                                show_play_count=show_play_count
                            />
                        }.into_any()
                    }
                }}
            </div>

            <Show when=move || {
                let cat = category.get();
                has_more.get() && cat != "推荐歌单" && cat != "排行榜"
            }>
                <div class="load-more">
                    <button class="button-two-tone grey" disabled=move || loading_more.get() on:click=load_more.clone()>
                        {move || if loading_more.get() { "加载中..." } else { "加载更多" }}
                    </button>
                </div>
            </Show>
        </div>
    }
}
