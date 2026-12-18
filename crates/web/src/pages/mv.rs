use crate::api;
use crate::components::{ErrorView, Icon, MvRow, PageLoading};
use crate::player;
use crate::store::{AppCtx, MenuState, MenuTarget};
use gloo_timers::future::TimeoutFuture;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::components::A;
use leptos_router::hooks::{use_params_map, use_query_map};
use shared::format_play_count;

#[component]
pub fn MvPage() -> impl IntoView {
    let ctx = use_context::<AppCtx>().expect("AppCtx");
    let params = use_params_map();
    let query = use_query_map();
    let id = Memo::new(move |_| {
        params
            .get()
            .get("id")
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0)
    });
    let autoplay = query.get_untracked().get("autoplay").as_deref() == Some("true");

    let detail = LocalResource::new(move || {
        let id = id.get();
        async move {
            if id == 0 {
                Err("无效的 MV ID".to_string())
            } else {
                api::fetch_mv_detail(id).await
            }
        }
    });
    let url_res = LocalResource::new(move || {
        let id = id.get();
        async move {
            if id == 0 {
                return Err("无效的 MV ID".to_string());
            }
            for r in [1080u32, 720, 480, 240] {
                if let Ok(url) = api::fetch_mv_url(id, r).await {
                    if !url.is_empty() {
                        return Ok(url);
                    }
                }
                TimeoutFuture::new(50).await;
            }
            Err("无法获取 MV 播放地址".to_string())
        }
    });
    let simi = LocalResource::new(move || {
        let id = id.get();
        async move {
            if id == 0 {
                Ok::<_, String>(Vec::new())
            } else {
                api::fetch_similar_mvs(id).await
            }
        }
    });
    let subed = RwSignal::new(false);
    Effect::new(move |_| {
        if let Some(Ok(mv)) = detail.get() {
            subed.set(mv.subed);
        }
    });

    view! {
        <div class="mv-page">
            {move || match detail.get() {
                None => view! { <PageLoading /> }.into_any(),
                Some(Err(e)) => view! { <ErrorView message=e /> }.into_any(),
                Some(Ok(mv)) => {
                    let mv_id = mv.mv_id();
                    let name = mv.display_name();
                    let cover = mv.cover_url(464);
                    let (artist_id, artist_name) = mv.artist();
                    let play_count = mv.play_count.unwrap_or(0);
                    let publish = mv.publish_time_text();
                    let desc = mv.desc.clone().unwrap_or_default();
                    let ctx_sub = ctx.clone();
                    let toggle_sub = move |_| {
                        if !ctx_sub.is_account_logged_in() {
                            ctx_sub.toast("此操作需要登录网易云帐号");
                            return;
                        }
                        let ctx2 = ctx_sub.clone();
                        spawn_local(async move {
                            let now = !subed.get_untracked();
                            match api::like_mv(mv_id, now).await {
                                Ok(_) => subed.set(now),
                                Err(e) => ctx2.toast(format!("操作失败：{e}")),
                            }
                        });
                    };
                    let ctx_menu = ctx.clone();
                    let open_menu = move |ev: web_sys::MouseEvent| {
                        ev.stop_propagation();
                        ctx_menu.menu.set(Some(MenuState {
                            x: ev.client_x(),
                            y: ev.client_y(),
                            target: MenuTarget::Mv { id: mv_id },
                        }));
                    };
                    let ctx_player = ctx.clone();
                    let on_video_play = move |_| player::pause(&ctx_player);

                    view! {
                        <div class="current-video">
                            <div class="video">
                                {move || match url_res.get() {
                                    None => view! { <div class="mv-loading">"加载视频中..."</div> }.into_any(),
                                    Some(Err(e)) => view! { <div class="mv-error">{e}</div> }.into_any(),
                                    Some(Ok(url)) => view! {
                                        <video
                                            class="mv-video"
                                            controls=true
                                            autoplay=autoplay
                                            poster=cover.clone()
                                            src=url
                                            on:play=on_video_play.clone()
                                        ></video>
                                    }.into_any(),
                                }}
                            </div>
                            <div class="video-info">
                                <div class="title">
                                    {if artist_id != 0 {
                                        view! {
                                            <A href=format!("/artist/{artist_id}")>{artist_name.clone()}</A>
                                        }.into_any()
                                    } else {
                                        view! { <span>{artist_name.clone()}</span> }.into_any()
                                    }}
                                    " - "
                                    {name.clone()}
                                    <div class="buttons">
                                        <button class="button-icon" on:click=toggle_sub.clone()>
                                            {move || if subed.get() {
                                                view! { <Icon name="heart-solid" /> }.into_any()
                                            } else {
                                                view! { <Icon name="heart" /> }.into_any()
                                            }}
                                        </button>
                                        <button class="button-icon" on:click=open_menu.clone()>
                                            <Icon name="more" />
                                        </button>
                                    </div>
                                </div>
                                <div class="info">
                                    {format!("{} Views · {}", format_play_count(play_count), publish)}
                                </div>
                                {(!desc.is_empty()).then(|| view! { <div class="desc">{desc.clone()}</div> })}
                            </div>
                        </div>
                        <div class="more-video">
                            <div class="section-title">"更多视频"</div>
                            {move || {
                                let list = simi.get().and_then(|r| r.ok()).unwrap_or_default();
                                view! { <MvRow mvs=list /> }
                            }}
                        </div>
                    }.into_any()
                }
            }}
        </div>
    }
}
