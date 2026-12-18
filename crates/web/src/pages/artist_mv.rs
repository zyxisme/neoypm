use crate::api;
use crate::components::{ErrorView, MvRow, PageLoading};
use crate::store::AppCtx;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::hooks::use_params_map;
use shared::Mv;

#[component]
pub fn ArtistMvPage() -> impl IntoView {
    let ctx = use_context::<AppCtx>().expect("AppCtx");
    let params = use_params_map();
    let id = Memo::new(move |_| {
        params
            .get()
            .get("id")
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0)
    });
    let artist = LocalResource::new(move || {
        let id = id.get();
        async move {
            if id == 0 {
                Err("无效的歌手 ID".to_string())
            } else {
                api::fetch_artist(id).await.map(|(a, _)| a)
            }
        }
    });
    let mvs = RwSignal::new(Vec::<Mv>::new());
    let has_more = RwSignal::new(true);
    let loading = RwSignal::new(false);
    let seq = RwSignal::new(0u64);

    Effect::new(move |_| {
        let id = id.get();
        mvs.set(Vec::new());
        has_more.set(true);
        if id == 0 {
            return;
        }
        let request_seq = seq.get_untracked() + 1;
        seq.set(request_seq);
        loading.set(true);
        let ctx2 = ctx.clone();
        spawn_local(async move {
            match api::fetch_artist_mvs(id, 0, 100).await {
                Ok((list, more)) => {
                    if seq.get_untracked() != request_seq {
                        return;
                    }
                    mvs.set(list);
                    has_more.set(more);
                    loading.set(false);
                }
                Err(e) => {
                    if seq.get_untracked() == request_seq {
                        loading.set(false);
                        ctx2.toast(format!("加载 MV 失败：{e}"));
                    }
                }
            }
        });
    });

    let load_more = {
        let ctx = ctx.clone();
        move || {
            if loading.get_untracked() {
                return;
            }
            let id = id.get_untracked();
            let offset = mvs.with(|list| list.len()) as u32;
            let request_seq = seq.get_untracked() + 1;
            seq.set(request_seq);
            loading.set(true);
            let ctx2 = ctx.clone();
            spawn_local(async move {
                match api::fetch_artist_mvs(id, offset, 100).await {
                    Ok((list, more)) => {
                        if seq.get_untracked() != request_seq {
                            return;
                        }
                        mvs.update(|all| all.extend(list));
                        has_more.set(more);
                        loading.set(false);
                    }
                    Err(e) => {
                        if seq.get_untracked() == request_seq {
                            loading.set(false);
                            ctx2.toast(format!("加载失败：{e}"));
                        }
                    }
                }
            });
        }
    };

    let load_more_sv = StoredValue::new(load_more);

    view! {
        <div class="artist-mv-page">
            {move || match artist.get() {
                None => view! { <PageLoading /> }.into_any(),
                Some(Err(e)) => view! { <ErrorView message=e /> }.into_any(),
                Some(Ok(artist)) => {
                    let name = artist.name.clone();
                    let avatar = artist.image(1024);
                    view! {
                        <h1>
                            <img class="avatar" src=avatar loading="lazy" alt="" />
                            {format!("{name}'s Music Videos")}
                        </h1>
                        {move || view! { <MvRow mvs=mvs.get() subtitle="publishTime".to_string() /> }}
                        <div class="load-more">
                            <Show when=move || has_more.get()>
                                <button class="button-two-tone grey" disabled=move || loading.get() on:click=move |_| load_more_sv.with_value(|f| f())>
                                    {move || if loading.get() { "加载中..." } else { "加载更多" }}
                                </button>
                            </Show>
                        </div>
                    }.into_any()
                }
            }}
        </div>
    }
}
