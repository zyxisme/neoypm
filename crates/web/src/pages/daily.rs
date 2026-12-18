use crate::api;
use crate::components::{Icon, PageLoading, TrackList};
use crate::player;
use crate::store::AppCtx;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::hooks::use_navigate;

#[component]
pub fn DailyPage() -> impl IntoView {
    let ctx = use_context::<AppCtx>().expect("AppCtx");
    let navigate = use_navigate();
    let logged = Memo::new(move |_| {
        ctx.user.get().is_some() && ctx.login_mode.get().as_deref() == Some("account")
    });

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
                navigate("/login/account", Default::default());
                return;
            }
            if ctx.daily_tracks.with(|list| list.is_empty()) {
                let ctx2 = ctx.clone();
                spawn_local(async move {
                    if let Ok(list) = api::fetch_daily_songs().await {
                        ctx2.daily_tracks.set(list);
                    }
                });
            }
        }
    });

    view! {
        <div class="daily-page">
            {move || {
                if !ctx.account_ready.get() {
                    return view! { <PageLoading /> }.into_any();
                }
                if !logged.get() {
                    return view! { <PageLoading /> }.into_any();
                }
                if ctx.daily_tracks.with(|l| l.is_empty()) {
                    return view! { <PageLoading /> }.into_any();
                }
                let ctx_play = ctx.clone();
                view! {
                    <div class="special-playlist">
                        <div class="title gradient">"每日歌曲推荐"</div>
                        <div class="subtitle">"根据你的音乐口味生成 · 每天6:00更新"</div>
                        <div class="buttons">
                            <button class="button-two-tone grey" on:click=move |_| player::play_daily(&ctx_play)>
                                <Icon name="play" />"播放"
                            </button>
                        </div>
                    </div>
                    <TrackList
                        tracks=ctx.daily_tracks.get()
                        kind="playlist".to_string()
                        source_kind="url".to_string()
                        source_id=0
                        source_path="/daily/songs".to_string()
                    />
                }.into_any()
            }}
        </div>
    }
}
