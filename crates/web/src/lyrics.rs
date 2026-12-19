//! Full-screen lyrics page (Apple Music-style, matching upstream).

use crate::components::Icon;
use crate::player;
use crate::store::{AppCtx, MenuState, MenuTarget, RepeatMode};
use crate::util;
use gloo_timers::future::TimeoutFuture;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::components::A;
use leptos_router::hooks::use_navigate;
use shared::{Track, format_track_time};
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;

#[derive(Clone, PartialEq, Debug)]
struct DisplayLine {
    time: f64,
    primary: String,
    translation: String,
}

fn clock_now() -> String {
    let date = js_sys::Date::new_0();
    format!(
        "{:02}:{:02}:{:02}",
        date.get_hours() % 24,
        date.get_minutes(),
        date.get_seconds()
    )
}

fn gradient_for(track: Option<&Track>) -> String {
    let id = track.map(|t| t.id).unwrap_or(1).unsigned_abs();
    let hue = (id % 360) as i64;
    let hue2 = (hue + 42) % 360;
    let hue3 = (hue + 310) % 360;
    format!(
        "linear-gradient(to top left, hsl({hue}, 38%, 18%), hsl({hue2}, 46%, 40%), hsl({hue3}, 50%, 52%))"
    )
}

#[component]
pub fn LyricsPage() -> impl IntoView {
    let ctx = use_context::<AppCtx>().expect("AppCtx");
    let ctx_sv = StoredValue::new(ctx.clone());
    let navigate = use_navigate();
    let lyric_type = RwSignal::new("translation".to_string());
    let fullscreen = RwSignal::new(false);
    let date = RwSignal::new(clock_now());
    let alive = RwSignal::new(true);
    on_cleanup(move || alive.set(false));

    spawn_local(async move {
        loop {
            TimeoutFuture::new(1000).await;
            if !alive.get_untracked() {
                break;
            }
            date.set(clock_now());
        }
    });

    let current_track = Memo::new(move |_| ctx.player.get().current.clone());
    let bg_gradient = RwSignal::new(String::new());
    let bg_token = RwSignal::new(0u64);

    Effect::new(move |_| {
        let track_id = current_track.get().map(|t| t.id).unwrap_or(0);
        let _ = track_id;
        lyric_type.set("translation".to_string());
    });

    // Cover-derived gradient for the "on" lyrics background (upstream uses
    // Vibrant's DarkMuted palette).
    Effect::new(move |_| {
        let mode = ctx.settings.get().lyrics_background;
        let track = current_track.get();
        if mode != "on" {
            bg_gradient.set(String::new());
            return;
        }
        let Some(track) = track else {
            bg_gradient.set(String::new());
            return;
        };
        let id = track.id;
        bg_gradient.set(format!("background:{};", gradient_for(Some(&track))));
        let cover = track.cover_or_default(256);
        let token = bg_token.get_untracked() + 1;
        bg_token.set(token);
        spawn_local(async move {
            if let Some(palette) = crate::util::cover_palette(&cover).await {
                let still = current_track.get_untracked().map(|t| t.id).unwrap_or(0) == id;
                if still && bg_token.get_untracked() == token {
                    bg_gradient.set(format!(
                        "background:{};",
                        crate::util::gradient_from_base(palette.muted)
                    ));
                }
            }
        });
    });

    // Sync fullscreen state and support F11 like upstream.
    {
        if let Some(document) = web_sys::window().and_then(|w| w.document()) {
            let on_change = Closure::<dyn FnMut()>::new(move || {
                let is_fs = web_sys::window()
                    .and_then(|w| w.document())
                    .map(|d| d.fullscreen_element().is_some())
                    .unwrap_or(false);
                fullscreen.set(is_fs);
            });
            let _ = document.add_event_listener_with_callback(
                "fullscreenchange",
                on_change.as_ref().unchecked_ref(),
            );
            on_change.forget();
            let on_key = Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(
                move |ev: web_sys::KeyboardEvent| {
                    if ev.key() == "F11" {
                        ev.prevent_default();
                        toggle_fullscreen(fullscreen);
                    }
                },
            );
            let _ = document
                .add_event_listener_with_callback("keydown", on_key.as_ref().unchecked_ref());
            on_key.forget();
        }
    }

    // Leaving the lyrics page exits fullscreen (upstream watch showLyrics).
    Effect::new(move |_| {
        if !ctx.show_lyrics.get() {
            let is_fs = web_sys::window()
                .and_then(|w| w.document())
                .map(|d| d.fullscreen_element().is_some())
                .unwrap_or(false);
            if is_fs {
                let _ = js_sys::eval("document.exitFullscreen&&document.exitFullscreen()");
            }
            fullscreen.set(false);
        }
    });

    let lines = Memo::new(move |_| {
        let state = ctx.lyrics.get();
        let settings = ctx.settings.get();
        let kind = lyric_type.get();
        let lrc_lines = util::parse_lrc_lines(&state.lrc);
        let extra_src = if kind == "translation" {
            state.tlyric.clone()
        } else {
            state.romalrc.clone()
        };
        let extra_lines = util::parse_lrc_lines(&extra_src);
        lrc_lines
            .into_iter()
            .filter(|l| !l.content.is_empty())
            .map(|l| {
                let translation = if settings.show_lyrics_translation {
                    extra_lines
                        .iter()
                        .find(|e| e.raw_time == l.raw_time && !e.content.is_empty())
                        .map(|e| e.content.clone())
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                DisplayLine {
                    time: l.time,
                    primary: l.content,
                    translation,
                }
            })
            .collect::<Vec<_>>()
    });

    let can_switch_lyric = Memo::new(move |_| {
        let state = ctx.lyrics.get();
        let settings = ctx.settings.get();
        settings.show_lyrics_translation
            && !state.tlyric.trim().is_empty()
            && !state.romalrc.trim().is_empty()
    });

    let active_index = Memo::new(move |_| {
        let time = ctx.player.get().time;
        let list = lines.get();
        let mut idx: i32 = -1;
        for (i, line) in list.iter().enumerate() {
            if time + 0.08 >= line.time {
                idx = i as i32;
            } else {
                break;
            }
        }
        idx
    });

    // Auto-scroll highlighted lyric line into view.
    Effect::new(move |_| {
        if !ctx.show_lyrics.get() {
            return;
        }
        let idx = active_index.get();
        if idx >= 0 {
            let script = format!(
                "(function(){{var el=document.getElementById('lyric-line-{idx}');if(el)el.scrollIntoView({{behavior:'smooth',block:'center'}});}})()"
            );
            let _ = js_sys::eval(&script);
        }
    });

    let bg_image_url = Memo::new(move |_| {
        current_track
            .get()
            .map(|t| t.cover_or_default(512))
            .unwrap_or_default()
    });

    view! {
        <div
            class="lyrics-page"
            class:lyrics-hidden=move || !ctx.show_lyrics.get()
            class:no-lyric=move || lines.get().is_empty()
            data-theme=move || {
                if ctx.settings.get().lyrics_background == "on" {
                    "dark"
                } else {
                    "auto"
                }
            }
        >
            {move || {
                let mode = ctx.settings.get().lyrics_background;
                match mode.as_str() {
                    "blur" | "dynamic" => {
                        let img = bg_image_url.get();
                        let style = format!("background-image:url('{}');", img.replace('\'', "%27"));
                        let cls = if mode == "dynamic" {
                            "lyrics-background dynamic-background"
                        } else {
                            "lyrics-background"
                        };
                        view! {
                            <div class=cls>
                                <div class="top-right" style=style.clone()></div>
                                <div class="bottom-left" style=style></div>
                            </div>
                        }.into_any()
                    }
                    "on" => {
                        let style = bg_gradient.get();
                        view! { <div class="gradient-background" style=style></div> }.into_any()
                    }
                    _ => view! { <span></span> }.into_any(),
                }
            }}

            <div class="left-side">
                {move || {
                    let track_opt = current_track.get();
                    let Some(track) = track_opt else {
                        return view! { <div></div> }.into_any();
                    };
                    let state = ctx.player.get();
                    let settings = ctx.settings.get();
                    let track_id = track.id;
                    let title = track.name.clone();
                    let cover = crate::downloads::local_cover_source(
                        track.album_id(),
                        track.cover_or_default(1024),
                    );
                    let cover = move || cover.get();
                    let cover_shadow = {
                        let cover = cover;
                        move || {
                            format!(
                                "background-image:url('{}');",
                                cover().replace('\'', "%27")
                            )
                        }
                    };
                    let artist = track.artist_refs().first().cloned();
                    let album = track.album_ref().cloned();
                    let liked = Memo::new({
                        let ctx_like = ctx.clone();
                        move |_| ctx_like.liked.get().song_ids.contains(&track_id)
                    });
                    let has_list = !state.is_personal_fm && !state.playlist_source.path.is_empty();
                    let source_path = state.playlist_source.path.clone();
                    let duration = if state.duration > 0.5 {
                        state.duration
                    } else {
                        track.duration_ms() as f64 / 1000.0
                    };
                    let duration = if duration > 0.0 { duration } else { 1.0 };
                    let progress = (state.time / duration).clamp(0.0, 1.0) * 100.0;
                    let volume_pct = (state.volume * 100.0).clamp(0.0, 100.0);
                    let playing = state.playing;
                    let repeat_mode = state.repeat_mode;
                    let shuffle = state.shuffle;
                    let is_fm = state.is_personal_fm;

                    let nav_title = navigate.clone();
                    let ctx_play = ctx.clone();
                    let ctx_next = ctx.clone();
                    let ctx_repeat = ctx.clone();
                    let ctx_mute = ctx.clone();
                    let ctx_like = ctx.clone();
                    let ctx_plus = ctx.clone();
                    let ctx_close_lyrics = ctx.clone();
                    let show_lyrics_time = settings.show_lyrics_time;

                    let on_seek = {
                        let ctx = ctx.clone();
                        move |ev| {
                            let value: f64 = event_target_value(&ev).parse().unwrap_or(0.0);
                            player::seek(&ctx, value);
                        }
                    };
                    let on_volume = {
                        let ctx = ctx.clone();
                        move |ev| {
                            let value: f64 = event_target_value(&ev).parse().unwrap_or(0.0);
                            player::set_volume(&ctx, value);
                        }
                    };
                    let volume_icon = if state.volume == 0.0 {
                        "volume-mute"
                    } else if state.volume <= 0.5 {
                        "volume-half"
                    } else {
                        "volume"
                    };
                    let repeat_icon = if repeat_mode == RepeatMode::One {
                        "repeat-1"
                    } else {
                        "repeat"
                    };
                    let lyric_switch_label = if lyric_type.get() == "translation" { "译" } else { "音" };

                    view! {
                        <div>
                            <Show when=move || show_lyrics_time>
                                <div class="date">{move || date.get()}</div>
                            </Show>
                            <div class="cover">
                                <div class="cover-container">
                                    <img src=cover.clone() loading="lazy" alt="" />
                                    <div class="shadow" style=cover_shadow></div>
                                </div>
                            </div>
                            <div class="controls">
                                <div class="top-part">
                                    <div class="track-info">
                                        <div class="title" title=title.clone()>
                                            {if has_list {
                                                let title_link = title.clone();
                                                view! {
                                                    <a href="#" on:click=move |ev: web_sys::MouseEvent| {
                                                        ev.prevent_default();
                                                        nav_title(&source_path, Default::default());
                                                        ctx_close_lyrics.show_lyrics.set(false);
                                                    }>{title_link}</a>
                                                }.into_any()
                                            } else {
                                                view! { <span>{title.clone()}</span> }.into_any()
                                            }}
                                        </div>
                                        <div class="subtitle">
                                            {if let Some(ar) = artist.clone() {
                                                if ar.id != 0 {
                                                    let name = ar.name.clone();
                                                    view! {
                                                        <A href=format!("/artist/{}", ar.id)>{name}</A>
                                                    }.into_any()
                                                } else {
                                                    view! { <span>{ar.name.clone()}</span> }.into_any()
                                                }
                                            } else {
                                                view! { <span>"未知歌手"</span> }.into_any()
                                            }}
                                            {album.clone().map(|al| {
                                                let album_name = al.name.clone();
                                                let album_id = al.id;
                                                view! {
                                                    <span>
                                                        " - "
                                                        {if album_id != 0 {
                                                            view! { <A href=format!("/album/{album_id}")>{album_name}</A> }.into_any()
                                                        } else {
                                                            view! { <span>{album_name}</span> }.into_any()
                                                        }}
                                                    </span>
                                                }
                                            })}
                                        </div>
                                    </div>
                                    <div class="top-right">
                                        <div class="volume-control">
                                            <button class="button-icon" title="静音" on:click=move |_| player::toggle_mute(&ctx_mute)>
                                                <Icon name=volume_icon />
                                            </button>
                                            <div class="volume-bar">
                                                <input
                                                    type="range"
                                                    class="range-slider volume-slider"
                                                    min="0"
                                                    max="1"
                                                    step="0.01"
                                                    prop:value=format!("{:.2}", state.volume)
                                                    style=format!("--percent:{volume_pct:.2}%")
                                                    on:input=on_volume.clone()
                                                    on:change=on_volume.clone()
                                                />
                                            </div>
                                        </div>
                                        <div class="buttons">
                                            <button
                                                class="button-icon"
                                                title=move || if liked.get() { "取消喜欢" } else { "喜欢" }
                                                on:click=move |_| player::toggle_like(&ctx_like, track_id)
                                            >
                                                <Show when=move || liked.get() fallback=|| view! { <Icon name="heart" /> }>
                                                    <Icon name="heart-solid" />
                                                </Show>
                                            </button>
                                            <button class="button-icon" title="添加到歌单" on:click=move |_| {
                                                if !ctx_plus.is_account_logged_in() {
                                                    ctx_plus.toast("此操作需要登录网易云帐号");
                                                    return;
                                                }
                                                ctx_plus.modals.update(|m| {
                                                    m.add_track_id = track_id;
                                                    m.add_track_playlist_show = true;
                                                });
                                            }>
                                                <Icon name="plus" />
                                            </button>
                                        </div>
                                    </div>
                                </div>
                                <div class="progress-bar">
                                    <span>{format_track_time(state.time)}</span>
                                    <div class="slider">
                                        <input
                                            type="range"
                                            class="range-slider lyrics-slider"
                                            min="0"
                                            max=format!("{duration:.2}")
                                            step="0.1"
                                            prop:value=format!("{:.2}", state.time)
                                            style=format!("--percent:{progress:.2}%")
                                            on:input=on_seek.clone()
                                            on:change=on_seek.clone()
                                        />
                                    </div>
                                    <span>{format_track_time(duration)}</span>
                                </div>
                                <div class="media-controls">
                                    <Show when=move || !is_fm fallback=|| view! { <span></span> }>
                                        <button
                                            class="button-icon"
                                            class:active=repeat_mode != RepeatMode::Off
                                            title=if repeat_mode == RepeatMode::One { "单曲循环" } else { "循环播放" }
                                            on:click=move |_| player::cycle_repeat(&ctx_repeat)
                                        >
                                            <Icon name=repeat_icon />
                                        </button>
                                    </Show>
                                    <div class="middle">
                                        <Show
                                            when=move || !is_fm
                                            fallback=move || {
                                                let ctx_trash = ctx.clone();
                                                view! {
                                                    <button class="button-icon" title="不喜欢" on:click=move |_| player::move_to_fm_trash(&ctx_trash)>
                                                        <Icon name="thumbs-down" />
                                                    </button>
                                                }
                                            }
                                        >
                                            <button class="button-icon" title="上一首" on:click=move |_| ctx_sv.with_value(|ctx| player::play_prev(ctx))>
                                                <Icon name="previous" />
                                            </button>
                                        </Show>
                                        <button id="play" class="button-icon" title="播放/暂停" on:click=move |_| player::toggle_play(&ctx_play)>
                                            {if playing {
                                                view! { <Icon name="pause" /> }.into_any()
                                            } else {
                                                view! { <Icon name="play" /> }.into_any()
                                            }}
                                        </button>
                                        <button class="button-icon" title="下一首" on:click=move |_| player::play_next(&ctx_next, true)>
                                            <Icon name="next" />
                                        </button>
                                    </div>
                                    <Show when=move || !is_fm fallback=|| view! { <span></span> }>
                                        <button class="button-icon" class:active=shuffle title="随机播放" on:click=move |_| ctx_sv.with_value(|ctx| player::switch_shuffle(ctx))>
                                            <Icon name="shuffle" />
                                        </button>
                                    </Show>
                                    <Show when=move || can_switch_lyric.get()>
                                        <button class="button-icon" title="切换歌词" on:click=move |_| {
                                            lyric_type.update(|t| {
                                                *t = if t == "translation" {
                                                    "romaPronunciation".to_string()
                                                } else {
                                                    "translation".to_string()
                                                };
                                            });
                                        }>
                                            <span class="lyric-switch-icon">{lyric_switch_label}</span>
                                        </button>
                                    </Show>
                                </div>
                            </div>
                        </div>
                    }.into_any()
                }}
            </div>

            <div class="right-side">
                <div class="lyrics-container" style=move || format!("font-size:{}px;", ctx.settings.get().lyric_font_size)>
                    <div id="line-1" class="line"></div>
                    {move || {
                        let list = lines.get();
                        let active = active_index.get();
                        let pure_music = list.iter().any(|l| l.primary.contains("纯音乐，请欣赏"));
                        let ctx_line = ctx.clone();
                        list.into_iter()
                            .enumerate()
                            .map(|(index, line)| {
                                let is_highlight = index == active as usize;
                                let time = line.time;
                                let primary = line.primary.clone();
                                let translation = line.translation.clone();
                                let ctx_click = ctx_line.clone();
                                let ctx_dbl = ctx_line.clone();
                                let ctx_menu = ctx_line.clone();
                                let primary_for_menu = primary.clone();
                                let translation_for_menu = translation.clone();
                                view! {
                                    <div
                                        id=format!("lyric-line-{index}")
                                        class="line"
                                        class:highlight=is_highlight
                                        on:click=move |ev: web_sys::MouseEvent| {
                                            if window_selection_empty() && !pure_music {
                                                player::seek(&ctx_click, time);
                                            }
                                            let _ = &ev;
                                        }
                                        on:dblclick=move |_| {
                                            if !pure_music {
                                                player::seek(&ctx_dbl, time);
                                            }
                                            if !ctx_dbl.player.get_untracked().playing {
                                                player::resume(&ctx_dbl);
                                            }
                                        }
                                        on:contextmenu=move |ev: web_sys::MouseEvent| {
                                            ev.prevent_default();
                                            ctx_menu.menu.set(Some(MenuState {
                                                x: ev.client_x(),
                                                y: ev.client_y(),
                                                target: MenuTarget::Lyric {
                                                    text: primary_for_menu.clone(),
                                                    translation: translation_for_menu.clone(),
                                                },
                                            }));
                                        }
                                    >
                                        <div class="content">
                                            <span>{primary}</span>
                                            <br />
                                            {(!translation.is_empty()).then(|| view! {
                                                <span class="translation">{translation}</span>
                                            })}
                                        </div>
                                    </div>
                                }
                            })
                            .collect_view()
                    }}
                    <div id="line-end" class="line"></div>
                </div>
            </div>

            <div class="close-button" on:click=move |_| ctx.show_lyrics.set(false)>
                <button>
                    <Icon name="arrow-down" />
                </button>
            </div>
            <div
                class="close-button"
                style="left:24px;"
                on:click=move |_| toggle_fullscreen(fullscreen)
            >
                <button>
                    {move || if fullscreen.get() {
                        view! { <Icon name="fullscreen-exit" /> }.into_any()
                    } else {
                        view! { <Icon name="fullscreen" /> }.into_any()
                    }}
                </button>
            </div>
        </div>
    }
}

fn window_selection_empty() -> bool {
    web_sys::window()
        .and_then(|w| w.get_selection().ok().flatten())
        .map(|s| s.to_string().length() == 0)
        .unwrap_or(true)
}

fn toggle_fullscreen(fullscreen: RwSignal<bool>) {
    let is_fs = web_sys::window()
        .and_then(|w| w.document())
        .map(|d| d.fullscreen_element().is_some())
        .unwrap_or(false);
    if is_fs {
        let _ = js_sys::eval("document.exitFullscreen&&document.exitFullscreen()");
        fullscreen.set(false);
    } else {
        let _ = js_sys::eval(
            "document.documentElement.requestFullscreen&&document.documentElement.requestFullscreen()",
        );
        fullscreen.set(true);
    }
}
