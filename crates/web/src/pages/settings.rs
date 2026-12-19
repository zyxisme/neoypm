use crate::api;
use crate::components::Icon;
use crate::store::AppCtx;
use crate::util;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::components::A;
use leptos_router::hooks::use_navigate;

fn lastfm_name() -> Option<String> {
    let raw = util::storage_get("lastfm")?;
    let value: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let name = value.get("name").and_then(|v| v.as_str())?.to_string();
    if name.is_empty() { None } else { Some(name) }
}

/// Download summary for the settings page: size / count, in-flight progress
/// and a link to the full download manager page.
#[component]
fn DownloadsPanel(ctx: AppCtx) -> impl IntoView {
    let downloads = RwSignal::new(Vec::<crate::cache::SongMeta>::new());
    let total_bytes = RwSignal::new(0u64);

    // Reload whenever the download index changes (initial load + after each
    // completed / removed download).
    Effect::new({
        let ctx = ctx.clone();
        move |_| {
            ctx.downloaded_ids.get();
            spawn_local(async move {
                match crate::cache::list_downloads().await {
                    Ok(list) => {
                        // Audio + lyrics + covers + artist avatars, as
                        // actually held in IndexedDB.
                        let usage = crate::cache::storage_usage().await.unwrap_or(0);
                        total_bytes.set(if usage > 0 {
                            usage
                        } else {
                            list.iter().map(|m| m.size).sum()
                        });
                        downloads.set(list);
                    }
                    Err(e) => ctx.toast(format!("读取下载列表失败：{e}")),
                }
            });
        }
    });

    let clear_all = {
        let ctx = ctx.clone();
        move |_| {
            let confirmed = web_sys::window()
                .and_then(|w| {
                    w.confirm_with_message("确定要删除所有已下载的歌曲吗？")
                        .ok()
                })
                .unwrap_or(false);
            if confirmed {
                crate::downloads::clear_downloads(&ctx);
            }
        }
    };

    view! {
        <div class="downloads-panel">
            <div class="downloads-summary">
                <span>
                    {move || format!("已下载 {} 首 · {}", downloads.get().len(), crate::cache::human_bytes(total_bytes.get()))}
                </span>
                <span class="buttons">
                    <Show when=move || !downloads.get().is_empty()>
                        <A href="/downloads">"管理"</A>
                        <button on:click=clear_all>"清空下载"</button>
                    </Show>
                </span>
            </div>
            <Show when=move || !ctx.download_tasks.get().is_empty()>
                <div class="downloads-active">
                    {move || ctx.download_tasks.get().into_iter().map(|task| {
                        let failed = task.error.is_some();
                        let name = task.name.clone();
                        let artists = task.artists.clone();
                        let error = task.error.clone().unwrap_or_default();
                        let progress = task.progress;
                        let song_id = task.song_id;
                        let ctx_row = ctx.clone();
                        view! {
                            <div class="download-task" class:failed=failed>
                                <div class="info">
                                    <div class="name">{name}</div>
                                    <div class="artist">
                                        <Show when=move || failed fallback=move || view! { {artists.clone()} }>
                                            <span class="error-text">{error.clone()}</span>
                                        </Show>
                                    </div>
                                    <Show when=move || !failed>
                                        <div class="bar"><div class="fill" style=format!("width:{progress}%")></div></div>
                                    </Show>
                                </div>
                                <div class="row-actions">
                                    <Show when=move || failed>
                                        <button title="重试" on:click=move |_| crate::downloads::retry_download(&ctx_row, song_id)>
                                            <Icon name="refresh" />
                                        </button>
                                    </Show>
                                    <button title=move || if failed { "移除" } else { "取消下载" } on:click=move |_| crate::downloads::cancel_download(&ctx_row, song_id)>
                                        <Icon name="x" />
                                    </button>
                                </div>
                            </div>
                        }
                    }).collect_view()}
                </div>
            </Show>
        </div>
    }
}

#[component]
pub fn SettingsPage() -> impl IntoView {
    let app = use_context::<AppCtx>().expect("AppCtx");
    let settings = app.settings;
    let user = app.user;
    let ctx_sv = StoredValue::new(app);
    let navigate = use_navigate();
    let lastfm = RwSignal::new(lastfm_name());

    let update_settings = move |f: &dyn Fn(&mut crate::store::Settings)| {
        settings.update(|s| {
            f(s);
            s.save();
        });
        let current = settings.get_untracked();
        current.apply_theme();
    };

    let appearance_change = {
        let update_settings = update_settings.clone();
        move |ev| {
            let value = event_target_value(&ev);
            update_settings(&|s| s.appearance = value.clone());
        }
    };
    let theme_change = {
        let update_settings = update_settings.clone();
        move |ev| {
            let value = event_target_value(&ev);
            update_settings(&|s| s.theme_color = value.clone());
        }
    };
    let lang_change = {
        let update_settings = update_settings.clone();
        move |ev| {
            let value = event_target_value(&ev);
            update_settings(&|s| s.lang = value.clone());
        }
    };
    let music_lang_change = {
        let update_settings = update_settings.clone();
        move |ev| {
            let value = event_target_value(&ev);
            update_settings(&|s| s.music_language = value.clone());
        }
    };
    let quality_change = {
        let update_settings = update_settings.clone();
        move |ev| {
            let value = event_target_value(&ev);
            update_settings(&|s| s.music_quality = value.clone());
        }
    };
    let download_quality_change = {
        let update_settings = update_settings.clone();
        move |ev| {
            let value = event_target_value(&ev);
            update_settings(&|s| s.download_quality = value.clone());
        }
    };
    let lyrics_bg_change = {
        let update_settings = update_settings.clone();
        move |ev| {
            let value = event_target_value(&ev);
            update_settings(&|s| s.lyrics_background = value.clone());
        }
    };
    let font_change = {
        let update_settings = update_settings.clone();
        move |ev| {
            let value: u32 = event_target_value(&ev).parse().unwrap_or(28);
            update_settings(&|s| s.lyric_font_size = value);
        }
    };

    view! {
        <div class="settings-page">
            <div class="container">
                {move || user.get().map(|user| {
                    let avatar = user.avatar(512);
                    let nickname = user.nickname.clone();
                    let signature = user.signature.clone().unwrap_or_default();
                    let vip = user.vip_type.map(|v| v != 0).unwrap_or(false);
                    let nav_logout = navigate.clone();
                    view! {
                        <div class="user">
                            <div class="left">
                                <img class="avatar" src=avatar loading="lazy" alt="" />
                                <div class="info">
                                    <div class="nickname">{nickname}</div>
                                    <div class="extra-info">
                                        {if vip {
                                            view! {
                                                <span class="vip">
                                                    <img class="cvip" src="/img/cvip.png" alt="" />
                                                    <span class="text">"黑胶VIP"</span>
                                                </span>
                                            }.into_any()
                                        } else {
                                            view! { <span class="text">{signature}</span> }.into_any()
                                        }}
                                    </div>
                                </div>
                            </div>
                            <div class="right">
                                <button on:click=move |_| {
                                    let nav = nav_logout.clone();
                                    ctx_sv.with_value(|ctx| {
                                        let ctx2 = ctx.clone();
                                        spawn_local(async move {
                                            let _ = api::logout().await;
                                            ctx2.clear_login();
                                            nav("/", Default::default());
                                        });
                                    });
                                }>
                                    <Icon name="logout" />"登出"
                                </button>
                            </div>
                        </div>
                    }
                })}

                <div class="item">
                    <div class="left"><div class="title">"语言"</div></div>
                    <div class="right">
                        <select
                            prop:value=move || settings.get().lang
                            on:change=lang_change
                        >
                            <option value="en">"🇬🇧 English"</option>
                            <option value="tr">"🇹🇷 Türkçe"</option>
                            <option value="zh-CN">"🇨🇳 简体中文"</option>
                            <option value="zh-TW">"繁體中文"</option>
                        </select>
                    </div>
                </div>

                <div class="item">
                    <div class="left"><div class="title">"外观"</div></div>
                    <div class="right">
                        <select
                            prop:value=move || settings.get().appearance
                            on:change=appearance_change
                        >
                            <option value="auto">"自动"</option>
                            <option value="light">"🌞 浅色"</option>
                            <option value="dark">"🌚 深色"</option>
                        </select>
                    </div>
                </div>

                <div class="item">
                    <div class="left"><div class="title">"主题颜色"</div></div>
                    <div class="right">
                        <select
                            prop:value=move || settings.get().theme_color
                            on:change=theme_change
                        >
                            <option value="default">"原始颜色"</option>
                            <option value="sunset">"日落渐变"</option>
                            <option value="ocean">"海洋渐变"</option>
                            <option value="forest">"森林渐变"</option>
                        </select>
                    </div>
                </div>

                <div class="item">
                    <div class="left"><div class="title">"音乐语种偏好"</div></div>
                    <div class="right">
                        <select
                            prop:value=move || settings.get().music_language
                            on:change=music_lang_change
                        >
                            <option value="all">"无偏好"</option>
                            <option value="zh">"华语"</option>
                            <option value="ea">"欧美"</option>
                            <option value="jp">"日语"</option>
                            <option value="kr">"韩语"</option>
                        </select>
                    </div>
                </div>

                <div class="item">
                    <div class="left"><div class="title">"音质选择"</div></div>
                    <div class="right">
                        <select
                            prop:value=move || settings.get().music_quality
                            on:change=quality_change
                        >
                            <option value="128000">"普通 - 128Kbps"</option>
                            <option value="192000">"较高 - 192Kbps"</option>
                            <option value="320000">"极高 - 320Kbps"</option>
                            <option value="flac">"无损 - FLAC"</option>
                            <option value="999000">"Hi-Res"</option>
                        </select>
                    </div>
                </div>

                <h3>"歌词"</h3>
                <div class="item">
                    <div class="left"><div class="title">"显示歌词翻译"</div></div>
                    <div class="right">
                        <div class="toggle">
                            <input
                                id="show-lyrics-translation"
                                type="checkbox"
                                prop:checked=move || settings.get().show_lyrics_translation
                                on:change={
                                    let update_settings = update_settings.clone();
                                    move |ev| {
                                        let checked = event_target_checked(&ev);
                                        update_settings(&|s| s.show_lyrics_translation = checked);
                                    }
                                }
                            />
                            <label for="show-lyrics-translation"></label>
                        </div>
                    </div>
                </div>
                <div class="item">
                    <div class="left"><div class="title">"显示歌词背景"</div></div>
                    <div class="right">
                        <select
                            prop:value=move || settings.get().lyrics_background
                            on:change=lyrics_bg_change
                        >
                            <option value="off">"关闭"</option>
                            <option value="on">"打开"</option>
                            <option value="blur">"模糊封面"</option>
                            <option value="dynamic">"动态（GPU 占用较高）"</option>
                        </select>
                    </div>
                </div>
                <div class="item">
                    <div class="left"><div class="title">"显示当前时间"</div></div>
                    <div class="right">
                        <div class="toggle">
                            <input
                                id="show-lyrics-time"
                                type="checkbox"
                                prop:checked=move || settings.get().show_lyrics_time
                                on:change={
                                    let update_settings = update_settings.clone();
                                    move |ev| {
                                        let checked = event_target_checked(&ev);
                                        update_settings(&|s| s.show_lyrics_time = checked);
                                    }
                                }
                            />
                            <label for="show-lyrics-time"></label>
                        </div>
                    </div>
                </div>
                <div class="item">
                    <div class="left"><div class="title">"歌词字体大小"</div></div>
                    <div class="right">
                        <select
                            prop:value=move || settings.get().lyric_font_size.to_string()
                            on:change=font_change
                        >
                            <option value="16">"小 - 16px"</option>
                            <option value="22">"中 - 22px"</option>
                            <option value="28">"大（默认） - 28px"</option>
                            <option value="36">"超大 - 36px"</option>
                        </select>
                    </div>
                </div>

                <h3>"自定义"</h3>
                <div class="item">
                    <div class="left">
                        <div class="title">
                            {move || match lastfm.get() {
                                Some(name) => format!("已连接到 Last.fm ({name})"),
                                None => "连接 Last.fm ".to_string(),
                            }}
                        </div>
                    </div>
                    <div class="right">
                        {move || if lastfm.get().is_some() {
                            view! {
                                <button on:click=move |_| {
                                    util::storage_remove("lastfm");
                                    lastfm.set(None);
                                    ctx_sv.with_value(|ctx| ctx.toast("已断开 Last.fm 连接"));
                                }>"断开连接"</button>
                            }.into_any()
                        } else {
                            view! {
                                <button on:click=move |_| {
                                    ctx_sv.with_value(|ctx| ctx.toast("当前构建未配置 Last.fm API Key"));
                                }>"授权连接"</button>
                            }.into_any()
                        }}
                    </div>
                </div>

                <h3>"其他"</h3>
                <div class="item">
                    <div class="left"><div class="title">"首页显示来自 Apple Music 的歌单"</div></div>
                    <div class="right">
                        <div class="toggle">
                            <input
                                id="show-playlists-by-apple-music"
                                type="checkbox"
                                prop:checked=move || settings.get().show_playlists_by_apple_music
                                on:change={
                                    let update_settings = update_settings.clone();
                                    move |ev| {
                                        let checked = event_target_checked(&ev);
                                        update_settings(&|s| s.show_playlists_by_apple_music = checked);
                                    }
                                }
                            />
                            <label for="show-playlists-by-apple-music"></label>
                        </div>
                    </div>
                </div>
                <div class="item">
                    <div class="left"><div class="title">"副标题使用别名"</div></div>
                    <div class="right">
                        <div class="toggle">
                            <input
                                id="sub-title-default"
                                type="checkbox"
                                prop:checked=move || settings.get().sub_title_default
                                on:change={
                                    let update_settings = update_settings.clone();
                                    move |ev| {
                                        let checked = event_target_checked(&ev);
                                        update_settings(&|s| s.sub_title_default = checked);
                                    }
                                }
                            />
                            <label for="sub-title-default"></label>
                        </div>
                    </div>
                </div>
                <div class="item">
                    <div class="left"><div class="title">"启用倒序播放功能 (实验性功能)"</div></div>
                    <div class="right">
                        <div class="toggle">
                            <input
                                id="enable-reversed-mode"
                                type="checkbox"
                                prop:checked=move || settings.get().enable_reversed_mode
                                on:change={
                                    let update_settings = update_settings.clone();
                                    move |ev| {
                                        let checked = event_target_checked(&ev);
                                        update_settings(&|s| s.enable_reversed_mode = checked);
                                        if !checked {
                                            ctx_sv.with_value(|ctx| ctx.player.update(|p| p.reversed = false));
                                        }
                                    }
                                }
                            />
                            <label for="enable-reversed-mode"></label>
                        </div>
                    </div>
                </div>
                <div class="item">
                    <div class="left"><div class="title" style="transform: scaleX(-1);">"🐈️ 🏳️‍🌈"</div></div>
                    <div class="right">
                        <div class="toggle">
                            <input
                                id="nyancat-style"
                                type="checkbox"
                                prop:checked=move || settings.get().nyancat_style
                                on:change={
                                    let update_settings = update_settings.clone();
                                    move |ev| {
                                        let checked = event_target_checked(&ev);
                                        update_settings(&|s| s.nyancat_style = checked);
                                    }
                                }
                            />
                            <label for="nyancat-style"></label>
                        </div>
                    </div>
                </div>

                <h3>"下载"</h3>
                <div class="item">
                    <div class="left"><div class="title">"下载默认音质"</div></div>
                    <div class="right">
                        <select
                            prop:value=move || settings.get().download_quality
                            on:change=download_quality_change
                        >
                            <option value="128000">"普通 - 128Kbps"</option>
                            <option value="192000">"较高 - 192Kbps"</option>
                            <option value="320000">"极高 - 320Kbps"</option>
                            <option value="flac">"无损 - FLAC"</option>
                            <option value="999000">"Hi-Res"</option>
                        </select>
                    </div>
                </div>
                <div class="item">
                    <div class="left">
                        <div class="title">"优先播放已下载的歌曲"</div>
                    </div>
                    <div class="right">
                        <div class="toggle">
                            <input
                                id="cache-enabled"
                                type="checkbox"
                                prop:checked=move || settings.get().cache_enabled
                                on:change={
                                    let update_settings = update_settings.clone();
                                    move |ev| {
                                        let checked = event_target_checked(&ev);
                                        update_settings(&|s| s.cache_enabled = checked);
                                    }
                                }
                            />
                            <label for="cache-enabled"></label>
                        </div>
                    </div>
                </div>
                {move || {
                    let ctx_dl = ctx_sv.with_value(|ctx| ctx.clone());
                    view! { <DownloadsPanel ctx=ctx_dl /> }.into_any()
                }}

                <div class="footer">
                    <p class="author">"MADE BY "<a href="http://github.com/qier222" target="_blank" rel="noreferrer">"QIER222"</a></p>
                    <p class="version">{format!("v{}", env!("CARGO_PKG_VERSION"))}</p>
                    <a href="https://vercel.com/?utm_source=ohmusic&utm_campaign=oss" target="_blank" rel="noreferrer">
                        <img
                            height="36"
                            src="https://www.datocms-assets.com/31049/1618983297-powered-by-vercel.svg"
                            alt=""
                        />
                    </a>
                </div>
            </div>
        </div>
    }
}
