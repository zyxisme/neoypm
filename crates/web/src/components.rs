//! Shared UI components matching YesPlayMusic v0.4.x's NetEase design.

use crate::player;
use crate::store::{AppCtx, MenuState, MenuTarget, PlaylistSource, TrackContext};
use crate::util;
use gloo_timers::future::TimeoutFuture;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::components::A;
use leptos_router::hooks::{use_location, use_navigate};
use shared::{Album, ArtistRef, Mv, Playlist, Track, format_duration, format_play_count};
use std::cell::RefCell;
use std::collections::HashMap;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};

// ---------------- primitives ----------------

#[component]
pub fn Icon(name: &'static str, #[prop(optional, into)] class: String) -> impl IntoView {
    let classes = if class.is_empty() {
        "svg-icon".to_string()
    } else {
        format!("svg-icon {class}")
    };
    view! {
        <svg class=classes aria-hidden="true">
            <use href=format!("#icon-{name}")></use>
        </svg>
    }
}

#[component]
pub fn Spinner() -> impl IntoView {
    view! { <div class="spinner"></div> }
}

#[component]
pub fn ErrorView(message: String) -> impl IntoView {
    view! { <div class="error-box">{message}</div> }
}

#[component]
pub fn PageLoading() -> impl IntoView {
    view! {
        <div class="page-loading">
            <Spinner />
        </div>
    }
}

// ---------------- Scrollbar ----------------

thread_local! {
    static SCROLL_POSITIONS: RefCell<HashMap<String, f64>> = RefCell::new(HashMap::new());
}

fn main_element() -> Option<web_sys::HtmlElement> {
    let document = web_sys::window()?.document()?;
    document
        .get_element_by_id("main")?
        .dyn_into::<web_sys::HtmlElement>()
        .ok()
}

/// Routes whose scroll position is restored when navigating back (upstream
/// `meta.savePosition`).
fn saves_scroll_position(path: &str) -> bool {
    path == "/"
        || path == "/explore"
        || path == "/library"
        || path == "/next"
        || path.starts_with("/artist/")
}

#[component]
pub fn Scrollbar() -> impl IntoView {
    let location = use_location();
    let top = RwSignal::new(0.0_f64);
    let thumb_height = RwSignal::new(0.0_f64);
    let visible = RwSignal::new(false);
    let active = RwSignal::new(false);
    let dragging = RwSignal::new(false);
    let drag_last_y = RwSignal::new(0.0_f64);
    let hide_seq = RwSignal::new(0u64);

    // Track #main scrolling, update the overlay thumb and remember positions.
    Effect::new(move |_| {
        let Some(window) = web_sys::window() else {
            return;
        };
        let Some(main) = main_element() else {
            return;
        };
        let on_scroll = Closure::<dyn FnMut()>::new(move || {
            let Some(main) = main_element() else {
                return;
            };
            let client_height = (main.client_height() - 128) as f64;
            let scroll_height = (main.scroll_height() - 128) as f64;
            if client_height <= 0.0 || scroll_height <= 0.0 {
                return;
            }
            let scroll_top = main.scroll_top() as f64;
            let mut t = (scroll_top / scroll_height) * client_height;
            let mut h = (client_height / scroll_height) * client_height;
            if h < 24.0 {
                h = 24.0;
            }
            if t > client_height - h {
                t = (client_height - h).max(0.0);
            }
            if t < 0.0 {
                t = 0.0;
            }
            top.set(t);
            thumb_height.set(h);
            if client_height != h {
                visible.set(true);
            }
            let path = web_sys::window()
                .and_then(|w| w.location().pathname().ok())
                .unwrap_or_default();
            if saves_scroll_position(&path) {
                SCROLL_POSITIONS.with(|m| {
                    m.borrow_mut().insert(path, scroll_top);
                });
            }
            let seq = hide_seq.get_untracked() + 1;
            hide_seq.set(seq);
            spawn_local(async move {
                TimeoutFuture::new(4000).await;
                if hide_seq.get_untracked() == seq
                    && !active.get_untracked()
                    && !dragging.get_untracked()
                {
                    visible.set(false);
                }
            });
        });
        let _ = main.add_event_listener_with_callback("scroll", on_scroll.as_ref().unchecked_ref());
        on_scroll.forget();

        let on_move =
            Closure::<dyn FnMut(web_sys::MouseEvent)>::new(move |ev: web_sys::MouseEvent| {
                if !dragging.get_untracked() {
                    return;
                }
                let Some(main) = main_element() else {
                    return;
                };
                let client_height = (main.client_height() - 128) as f64;
                let scroll_height = (main.scroll_height() - 128) as f64;
                if client_height <= 0.0 || scroll_height <= 0.0 {
                    return;
                }
                let y = ev.client_y() as f64;
                let last = drag_last_y.get_untracked();
                let offset = ((y - last) / client_height) * scroll_height;
                if offset != 0.0 {
                    let next = main.scroll_top() as f64 + offset;
                    main.set_scroll_top(next.round() as i32);
                }
                drag_last_y.set(y);
            });
        let on_up =
            Closure::<dyn FnMut(web_sys::MouseEvent)>::new(move |_ev: web_sys::MouseEvent| {
                if !dragging.get_untracked() {
                    return;
                }
                dragging.set(false);
                active.set(false);
                if let Some(body) = web_sys::window()
                    .and_then(|w| w.document())
                    .and_then(|d| d.body())
                {
                    let _ = body.style().set_property("user-select", "");
                }
            });
        if let Some(document) = window.document() {
            let _ = document
                .add_event_listener_with_callback("mousemove", on_move.as_ref().unchecked_ref());
            let _ = document
                .add_event_listener_with_callback("mouseup", on_up.as_ref().unchecked_ref());
        }
        on_move.forget();
        on_up.forget();
    });

    // Restore saved scroll position (or jump to top) after route changes.
    Effect::new(move |_| {
        let path = location.pathname.get();
        spawn_local(async move {
            TimeoutFuture::new(0).await;
            let saved = if saves_scroll_position(&path) {
                SCROLL_POSITIONS.with(|m| m.borrow().get(&path).copied())
            } else {
                None
            };
            if let Some(main) = main_element() {
                main.set_scroll_top(saved.unwrap_or(0.0) as i32);
            }
            if let Some(saved) = saved {
                if saved > 0.0 {
                    TimeoutFuture::new(350).await;
                    let still_same = web_sys::window()
                        .and_then(|w| w.location().pathname().ok())
                        .map(|p| p == path)
                        .unwrap_or(false);
                    if still_same {
                        if let Some(main) = main_element() {
                            if main.scroll_top() == 0 {
                                main.set_scroll_top(saved as i32);
                            }
                        }
                    }
                }
            }
        });
    });

    let begin_drag = move |ev: web_sys::MouseEvent| {
        ev.prevent_default();
        dragging.set(true);
        drag_last_y.set(ev.client_y() as f64);
        active.set(true);
        if let Some(body) = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.body())
        {
            let _ = body.style().set_property("user-select", "none");
        }
    };
    let thumb_enter = move |_| {
        active.set(true);
        visible.set(true);
    };
    let thumb_leave = move |_| {
        active.set(false);
        let seq = hide_seq.get_untracked() + 1;
        hide_seq.set(seq);
        spawn_local(async move {
            TimeoutFuture::new(600).await;
            if hide_seq.get_untracked() == seq
                && !active.get_untracked()
                && !dragging.get_untracked()
            {
                visible.set(false);
            }
        });
    };
    let track_click = move |ev: web_sys::MouseEvent| {
        let y = ev.client_y() as f64;
        let delta = if y < top.get_untracked() + 84.0 {
            -256
        } else {
            256
        };
        let _ = js_sys::eval(&format!(
            "(function(){{var m=document.getElementById('main');if(m)m.scrollBy({{top:{delta},behavior:'smooth'}});}})()"
        ));
    };
    let thumb_click = move |ev: web_sys::MouseEvent| ev.stop_propagation();

    view! {
        <div
            id="scrollbar"
            class:on-drag=move || dragging.get()
            style:display=move || if visible.get() { "" } else { "none" }
            on:click=track_click
        >
            <div
                id="thumbContainer"
                class:active=move || active.get()
                style=move || {
                    format!(
                        "transform:translateY({:.0}px);height:{:.0}px;",
                        top.get(),
                        thumb_height.get()
                    )
                }
                on:mouseenter=thumb_enter
                on:mouseleave=thumb_leave
                on:mousedown=begin_drag
                on:click=thumb_click
            >
                <div></div>
            </div>
        </div>
    }
}

// ---------------- Cover ----------------

#[component]
pub fn Cover(
    id: i64,
    kind: String,
    image_url: String,
    #[prop(optional)] fixed_size: u32,
    #[prop(optional)] play_button_size: u32,
    #[prop(optional)] always_show_shadow: bool,
    #[prop(optional)] click_cover_to_play: bool,
    #[prop(optional)] cover_hover: bool,
) -> impl IntoView {
    let ctx = use_context::<AppCtx>().expect("AppCtx");
    let navigate = use_navigate();
    let focus = RwSignal::new(false);
    let is_artist = kind == "artist";
    let play_size = if play_button_size == 0 {
        22
    } else {
        play_button_size
    };
    let image = if image_url.is_empty() {
        shared::default_cover(if fixed_size > 0 { fixed_size } else { 512 })
    } else {
        image_url
    };
    let outer_style = if fixed_size > 0 {
        format!("width:{fixed_size}px;")
    } else {
        String::new()
    };
    let img_style = if fixed_size > 0 {
        format!("width:{fixed_size}px;height:{fixed_size}px;")
    } else {
        String::new()
    };
    let play_style = format!("width:{play_size}%;height:{play_size}%;");
    let shadow_style = format!("background-image:url('{}');", image.replace('\'', "%27"));
    let image_for_shadow = image.clone();
    let kind_for_play = kind.clone();
    let kind_for_nav = kind.clone();
    let kind_for_cover = kind.clone();
    let image_attr = image.clone();
    let _ = image_for_shadow;
    // Album covers stored by a download are shown when offline. The signal
    // starts at the network URL and flips to the local blob once read.
    let image_for_img = match kind.as_str() {
        "album" if id != 0 => crate::downloads::local_cover_source(id, image.clone()),
        "artist" if id != 0 => crate::downloads::local_artist_image_source(id, image.clone()),
        _ => Memo::new(move |_| image.clone()),
    };

    let play_action = {
        let ctx = ctx.clone();
        let kind = kind_for_play;
        move || match kind.as_str() {
            "album" => player::play_album(&ctx, id, None),
            "playlist" => player::play_playlist(&ctx, id, None, false),
            "artist" => player::play_artist(&ctx, id, None),
            _ => {}
        }
    };
    let play_action = play_action.clone();
    let on_cover_click = {
        let navigate = navigate.clone();
        let ctx = ctx.clone();
        let kind = kind_for_nav;
        let play_action = play_action.clone();
        move |_| {
            if click_cover_to_play {
                play_action();
            } else if id != 0 {
                let _ = &ctx;
                navigate(&format!("/{kind}/{id}"), Default::default());
            }
        }
    };
    let on_play_click = {
        let play_action = play_action.clone();
        move |ev: web_sys::MouseEvent| {
            ev.stop_propagation();
            play_action();
        }
    };
    let cover_class = format!(
        "cover {}{}",
        if is_artist { "artist " } else { "" },
        if cover_hover { "cover-hover" } else { "" }
    );
    let img_class = if is_artist { "round" } else { "" };
    let _ = kind_for_cover;
    let _ = image_for_img;
    let _ = image_attr;

    view! {
        <div
            class=cover_class
            style=outer_style
            on:mouseenter=move |_| focus.set(true)
            on:mouseleave=move |_| focus.set(false)
            on:click=on_cover_click
        >
            <div class="cover-container">
                <div class="shade">
                    <Show when=move || focus.get()>
                        <button class="play-button" style=play_style.clone() on:click=on_play_click.clone()>
                            <Icon name="play" />
                        </button>
                    </Show>
                </div>
                <img
                    src=move || image_for_img.get()
                    style=img_style
                    class=img_class
                    loading="lazy"
                    alt=""
                />
                <div
                    class="shadow"
                    class:visible=move || focus.get() || always_show_shadow
                    style=shadow_style
                ></div>
            </div>
        </div>
    }
}

// ---------------- CoverRow ----------------

#[derive(Clone, PartialEq, Debug)]
pub struct RowItem {
    pub id: i64,
    pub kind: String,
    pub name: String,
    pub image_url: String,
    pub play_count: Option<i64>,
    pub sub_line: String,
    pub sub_artist_id: i64,
    pub privacy: bool,
    pub explicit: bool,
}

impl RowItem {
    pub fn playlist(p: &Playlist, sub_text: &str) -> Self {
        let sub_line = match sub_text {
            "copywriter" => p.copywriter.clone().unwrap_or_default(),
            "updateFrequency" => p.update_frequency.clone().unwrap_or_default(),
            "creator" => format!("by {}", p.creator_name()),
            "appleMusic" => "by Apple Music".to_string(),
            _ => String::new(),
        };
        Self {
            id: p.id,
            kind: "playlist".to_string(),
            name: p.name.clone(),
            image_url: p.cover_or_default(512),
            play_count: Some(p.plays()),
            sub_line,
            sub_artist_id: 0,
            privacy: p.is_private(),
            explicit: false,
        }
    }

    pub fn album(a: &Album, sub_text: &str) -> Self {
        let sub_line = match sub_text {
            "artist" => a.artist_name(),
            "releaseYear" => util::year_from_ms(a.publish_time.unwrap_or(0)),
            "albumType+releaseYear" => format!(
                "{} · {}",
                a.display_type(),
                util::year_from_ms(a.publish_time.unwrap_or(0))
            ),
            _ => String::new(),
        };
        let sub_artist_id = if sub_text == "artist" {
            a.artist_id()
        } else {
            0
        };
        Self {
            id: a.id,
            kind: "album".to_string(),
            name: a.name.clone(),
            image_url: a.cover_or_default(512),
            play_count: None,
            sub_line,
            sub_artist_id,
            privacy: false,
            explicit: a.is_explicit(),
        }
    }

    pub fn artist(a: &ArtistRef) -> Self {
        Self {
            id: a.id,
            kind: "artist".to_string(),
            name: a.name.clone(),
            image_url: a.image(512),
            play_count: None,
            sub_line: String::new(),
            sub_artist_id: 0,
            privacy: false,
            explicit: false,
        }
    }
}

#[component]
pub fn CoverRow(
    items: Vec<RowItem>,
    #[prop(optional, into)] kind: String,
    #[prop(optional)] column_number: u32,
    #[prop(optional, into)] gap: String,
    #[prop(optional, into)] sub_text_font_size: String,
    #[prop(optional)] show_play_count: bool,
    #[prop(optional)] play_button_size: u32,
) -> impl IntoView {
    let cols = if column_number == 0 { 5 } else { column_number };
    let gap = if gap.is_empty() {
        "44px 24px".to_string()
    } else {
        gap
    };
    let title_size = if sub_text_font_size.is_empty() {
        "16px".to_string()
    } else {
        sub_text_font_size.clone()
    };
    let grid_style = format!("grid-template-columns:repeat({cols},1fr);gap:{gap};");
    let is_artist_row =
        kind == "artist" || items.first().map(|i| i.kind == "artist").unwrap_or(false);
    let row_class = if is_artist_row {
        "cover-row artist-row"
    } else {
        "cover-row"
    };
    let rows = items
        .into_iter()
        .map(|item| {
            let id = item.id;
            let item_kind = item.kind.clone();
            let name = item.name.clone();
            let name_attr = item.name.clone();
            let sub_line = item.sub_line.clone();
            let sub_artist_id = item.sub_artist_id;
            let privacy = item.privacy;
            let explicit = item.explicit;
            let play_count = item.play_count;
            let image_url = item.image_url.clone();
            let play_size = if play_button_size == 0 {
                22
            } else {
                play_button_size
            };
            view! {
                <div class="item" class:artist=item_kind == "artist">
                    <Cover
                        id=id
                        kind=item_kind.clone()
                        image_url=image_url
                        play_button_size=play_size
                    />
                    <div class="text">
                        {if show_play_count {
                            play_count.map(|count| view! {
                                <div class="info play-count-line">
                                    <span class="play-count">
                                        <Icon name="play" />
                                        {format_play_count(count)}
                                    </span>
                                </div>
                            })
                        } else {
                            None
                        }}
                        <div class="title" style=format!("font-size:{title_size};") title=name_attr>
                            {explicit.then(|| view! { <span class="explicit-symbol"><Icon name="explicit" /></span> })}
                            {privacy.then(|| view! { <span class="lock-icon"><Icon name="lock" /></span> })}
                            <A href=format!("/{item_kind}/{id}")>{name}</A>
                        </div>
                        {(!sub_line.is_empty()).then(|| {
                            if sub_artist_id != 0 {
                                view! {
                                    <div class="info">
                                        <A href=format!("/artist/{sub_artist_id}")>{sub_line}</A>
                                    </div>
                                }.into_any()
                            } else {
                                view! { <div class="info">{sub_line}</div> }.into_any()
                            }
                        })}
                    </div>
                </div>
            }
        })
        .collect_view();
    view! {
        <div class=row_class style=grid_style>
            {rows}
        </div>
    }
}

// ---------------- inline artists & explicit ----------------

#[component]
pub fn ArtistsInLine(
    artists: Vec<ArtistRef>,
    #[prop(optional, into)] exclude: String,
    #[prop(optional, into)] prefix: String,
) -> impl IntoView {
    let filtered: Vec<ArtistRef> = artists
        .into_iter()
        .filter(|a| exclude.is_empty() || a.name != exclude)
        .collect();
    let show_prefix = !filtered.is_empty() && !prefix.is_empty();
    let len = filtered.len();
    let prefix_view = if show_prefix {
        view! { <span>{prefix.clone()}</span> }.into_any()
    } else {
        view! { <span></span> }.into_any()
    };
    let items = filtered
        .into_iter()
        .enumerate()
        .map(|(index, ar)| {
            let id = ar.id;
            let name = ar.name.clone();
            view! {
                <>
                    {if id != 0 {
                        view! { <A href=format!("/artist/{id}")>{name}</A> }.into_any()
                    } else {
                        view! { <span>{name}</span> }.into_any()
                    }}
                    {if index + 1 != len {
                        view! { <span class="separator">","</span> }.into_any()
                    } else {
                        view! { <span></span> }.into_any()
                    }}
                </>
            }
        })
        .collect_view();
    view! {
        <span class="artist-in-line">
            {prefix_view}
            {items}
        </span>
    }
}

#[component]
pub fn ExplicitSymbol() -> impl IntoView {
    view! { <span class="explicit-symbol"><Icon name="explicit" /></span> }
}

pub fn artists_inline_view(artists: Vec<ArtistRef>, exclude: String, prefix: String) -> AnyView {
    let filtered: Vec<ArtistRef> = artists
        .into_iter()
        .filter(|a| exclude.is_empty() || a.name != exclude)
        .collect();
    let show_prefix = !filtered.is_empty() && !prefix.is_empty();
    let len = filtered.len();
    let prefix_view = if show_prefix {
        view! { <span>{prefix.clone()}</span> }.into_any()
    } else {
        view! { <span></span> }.into_any()
    };
    let items = filtered
        .into_iter()
        .enumerate()
        .map(|(index, ar)| {
            let id = ar.id;
            let name = ar.name.clone();
            view! {
                <>
                    {if id != 0 {
                        view! { <A href=format!("/artist/{id}")>{name}</A> }.into_any()
                    } else {
                        view! { <span>{name}</span> }.into_any()
                    }}
                    {if index + 1 != len {
                        view! { <span class="separator">","</span> }.into_any()
                    } else {
                        view! { <span></span> }.into_any()
                    }}
                </>
            }
        })
        .collect_view();
    view! {
        <span class="artist-in-line">
            {prefix_view}
            {items}
        </span>
    }
    .into_any()
}

// ---------------- TrackList ----------------

#[component]
pub fn TrackList(
    tracks: Vec<Track>,
    #[prop(optional, into)] kind: String,
    #[prop(optional)] playlist_id: i64,
    #[prop(optional)] column_number: u32,
    #[prop(optional, into)] album_artist: String,
    #[prop(optional)] removable_playlist: bool,
    #[prop(optional)] removable_cloud: bool,
    #[prop(optional, into)] source_kind: String,
    #[prop(optional)] source_id: i64,
    #[prop(optional, into)] source_path: String,
    #[prop(default = true)] highlight_playing: bool,
    #[prop(optional)] queue_mode: bool,
    #[prop(optional)] queue_play: bool,
    #[prop(optional)] no_dblclick: bool,
    /// `playlist` / `album`: double-clicking fetches the full source list
    /// before starting playback (upstream `playPlaylistByID`/`playAlbumByID`).
    #[prop(optional, into)]
    play_mode: String,
) -> impl IntoView {
    let ctx = use_context::<AppCtx>().expect("AppCtx");
    let kind = if kind.is_empty() {
        "tracklist".to_string()
    } else {
        kind
    };
    let cols = if column_number == 0 { 4 } else { column_number };
    let grid_style = if kind == "tracklist" {
        format!("display:grid;gap:4px;grid-template-columns:repeat({cols},1fr);")
    } else {
        String::new()
    };
    let list_source = PlaylistSource {
        kind: if source_kind.is_empty() {
            kind.clone()
        } else {
            source_kind.clone()
        },
        id: if source_id != 0 {
            source_id
        } else {
            playlist_id
        },
        path: source_path.clone(),
    };
    let current_id =
        Memo::new(move |_| ctx.player.get().current.as_ref().map(|t| t.id).unwrap_or(0));
    let all_tracks = tracks.clone();
    let kind_for_rows = kind.clone();
    let play_mode_for_rows = play_mode.clone();
    let rows = tracks
        .into_iter()
        .enumerate()
        .map(|(index, track)| {
            let ctx_play = ctx.clone();
            let ctx_menu = ctx.clone();
            let ctx_like = ctx.clone();
            let ctx_nav = use_navigate();
            let id = track.id;
            let playable = track.is_playable(
                ctx.is_account_logged_in(),
                ctx.is_vip(),
            );
            let track_id = track.id;
            let name = track.name.clone();
            let explicit = track.explicit();
            let cover = track.cover_or_default(224);
            let album_id = track.album_id();
            let album_name = track.album_name();
            let duration = format_duration(track.duration_ms());
            let play_count = track.play_count;
            let artists = track.artist_refs().to_vec();
            let artists_album = track.artist_refs().to_vec();
            let config = ctx.settings;
            let alias_pref = config;
            let track_for_sub = track.clone();
            let subtitle = Memo::new(move |_| {
                let pref = alias_pref.get().sub_title_default;
                track_for_sub.sub_title(pref)
            });
            let likes = ctx.liked;
            let is_liked = Memo::new(move |_| likes.get().song_ids.contains(&id));
            let is_playing = {
                let current_id = current_id;
                move || highlight_playing && current_id.get() == id
            };
            let hover = RwSignal::new(false);
            let row_kind = kind_for_rows.clone();
            let is_album = row_kind == "album";
            let is_tracklist = row_kind == "tracklist";
            let is_cloud = row_kind == "cloudDisk";
            let show_like = !is_tracklist && !is_cloud;
            let show_time = !is_tracklist;
            let show_album = !is_album && !is_tracklist;
            let play_queue = all_tracks.clone();
            let source_for_row = list_source.clone();
            let refetch_playlist = play_mode_for_rows == "playlist" && playlist_id != 0;
            let refetch_album = play_mode_for_rows == "album" && playlist_id != 0;
            let liked_path = source_path == "/library/liked-songs";
            let unavailable_reason = track.reason.clone().unwrap_or_default();
            let play_now = {
                let ctx_play = ctx_play.clone();
                let source = source_for_row.clone();
                let play_queue = play_queue.clone();
                move || {
                    if queue_play {
                        player::play_queued_track(&ctx_play, id);
                    } else if refetch_playlist {
                        player::play_playlist(&ctx_play, playlist_id, Some(id), liked_path);
                    } else if refetch_album {
                        player::play_album(&ctx_play, playlist_id, Some(id));
                    } else {
                        player::play_tracks(&ctx_play, play_queue.clone(), index, source.clone());
                    }
                }
            };
            let play_btn = {
                let play_now = play_now.clone();
                move |ev: web_sys::MouseEvent| {
                    ev.stop_propagation();
                    play_now();
                }
            };
            let play_dbl = {
                let play_now = play_now.clone();
                move |_| {
                    if !no_dblclick {
                        play_now();
                    }
                }
            };
            let open_menu = {
                let ctx_menu = ctx_menu.clone();
                let track = track.clone();
                let menu_kind = row_kind.clone();
                let menu_album_artist = album_artist.clone();
                move |ev: web_sys::MouseEvent| {
                    ev.prevent_default();
                    ev.stop_propagation();
                    let context = TrackContext {
                        source_type: menu_kind.clone(),
                        playlist_id,
                        album_artist: menu_album_artist.clone(),
                        removable_playlist: removable_playlist && menu_kind == "playlist",
                        removable_cloud: removable_cloud && menu_kind == "cloudDisk",
                        queue_index: if queue_mode { Some(index) } else { None },
                    };
                    ctx_menu.menu.set(Some(MenuState {
                        x: ev.client_x(),
                        y: ev.client_y(),
                        target: MenuTarget::Track { track: track.clone(), context },
                    }));
                }
            };
            let go_album = {
                let ctx_nav = ctx_nav.clone();
                move |ev: web_sys::MouseEvent| {
                    ev.stop_propagation();
                    if album_id != 0 {
                        ctx_nav(&format!("/album/{album_id}"), Default::default());
                    }
                }
            };
            let like_click = {
                let ctx_like = ctx_like.clone();
                move |ev: web_sys::MouseEvent| {
                    ev.stop_propagation();
                    player::toggle_like(&ctx_like, track_id);
                }
            };
            let row_class = format!("track {row_kind}");
            let row_style = String::new();
            view! {
                <div
                    class=row_class
                    class:playing=move || is_playing()
                    class:focus=move || hover.get()
                    class:disable=move || !playable
                    title=unavailable_reason.clone()
                    style=row_style
                    on:mouseenter=move |_| hover.set(true)
                    on:mouseleave=move |_| hover.set(false)
                    on:dblclick=play_dbl
                    on:contextmenu=open_menu
                >
                    {(!is_album).then(|| view! {
                        <img
                            src=cover.clone()
                            loading="lazy"
                            class:hover=move || hover.get()
                            on:click=go_album.clone()
                            alt=""
                        />
                    })}
                    {is_album.then(|| view! {
                        <div class="no">
                            <Show when=move || hover.get() && playable && !is_playing()>
                                <button on:click=play_btn.clone()>
                                    <Icon name="play" class="track-play-icon".to_string() />
                                </button>
                            </Show>
                            <Show when=move || (!hover.get() || !playable) && !is_playing()>
                                <span>{index + 1}</span>
                            </Show>
                            <Show when=move || is_playing()>
                                <button>
                                    <Icon name="volume" class="track-volume-icon".to_string() />
                                </button>
                            </Show>
                        </div>
                    })}
                    <div class="title-and-artist">
                        <div class="container">
                            <div class="title">
                                {name}
                                {move || {
                                    let s = subtitle.get();
                                    (!s.is_empty()).then(|| view! { <span class="sub-title" title=s.clone()>{format!("({s})")}</span> })
                                }}
                                {is_album.then(|| view! {
                                    <span class="featured">
                                        <ArtistsInLine artists=artists_album.clone() exclude=album_artist.clone() prefix="-".to_string() />
                                    </span>
                                })}
                                {(is_album && explicit).then(|| view! {
                                    <span class="explicit-symbol"><Icon name="explicit" /></span>
                                })}
                            </div>
                            {(!is_album).then(|| view! {
                                <div class="artist">
                                    {explicit.then(|| view! { <span class="explicit-symbol before-artist"><Icon name="explicit" /></span> })}
                                    <ArtistsInLine artists=artists.clone() />
                                </div>
                            })}
                        </div>
                        <div></div>
                    </div>
                    {show_album.then(|| view! {
                        <div class="album">
                            <A href=format!("/album/{album_id}")>{album_name.clone()}</A>
                        </div>
                    })}
                    {show_like.then(|| view! {
                        <div class="actions">
                            <button on:click=like_click.clone()>
                                <Show when=move || hover.get() && !is_liked.get()>
                                    <Icon name="heart" />
                                </Show>
                                <Show when=move || is_liked.get()>
                                    <Icon name="heart-solid" />
                                </Show>
                            </button>
                        </div>
                    })}
                    {show_time.then(|| view! { <div class="time">{duration}</div> })}
                    {play_count.filter(|c| *c > 0).map(|c| view! { <div class="count">{c}</div> })}
                </div>
            }
        })
        .collect_view();
    view! {
        <div class="track-list">
            <div style=grid_style>{rows}</div>
        </div>
    }
}

// ---------------- Home cards ----------------

#[component]
pub fn DailyTracksCard() -> impl IntoView {
    let ctx = use_context::<AppCtx>().expect("AppCtx");
    let navigate = use_navigate();
    let default_covers = [
        "https://p2.music.126.net/0-Ybpa8FrDfRgKYCTJD8Xg==/109951164796696795.jpg",
        "https://p2.music.126.net/QxJA2mr4hhb9DZyucIOIQw==/109951165422200291.jpg",
        "https://p1.music.126.net/AhYP9TET8l-VSGOpWAKZXw==/109951165134386387.jpg",
    ];
    let cover_url = move || {
        ctx.daily_tracks
            .with(|list| list.first().map(|t| t.cover_or_default(1024)))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| default_covers[0].to_string())
    };
    let go = {
        let navigate = navigate.clone();
        let ctx = ctx.clone();
        move |_| {
            if ctx.is_account_logged_in() {
                navigate("/daily/songs", Default::default());
            } else {
                navigate("/login/account", Default::default());
            }
        }
    };
    let play = {
        let ctx = ctx.clone();
        move |ev: web_sys::MouseEvent| {
            ev.stop_propagation();
            if ctx.is_account_logged_in() {
                player::play_daily(&ctx);
            } else {
                ctx.toast("此操作需要登录网易云帐号");
            }
        }
    };
    view! {
        <div class="daily-recommend-card" on:click=go>
            <img src=cover_url loading="lazy" alt="" />
            <div class="container">
                <div class="title-box">
                    <div class="title">
                        <span>"每"</span>
                        <span>"日"</span>
                        <span>"推"</span>
                        <span>"荐"</span>
                    </div>
                </div>
            </div>
            <button class="play-button" on:click=play>
                <Icon name="play" />
            </button>
        </div>
    }
}

#[component]
pub fn FMCard() -> impl IntoView {
    let ctx = use_context::<AppCtx>().expect("AppCtx");
    let navigate = use_navigate();
    let tracks = ctx.personal_fm;
    let player_state = ctx.player;
    let background = RwSignal::new(String::new());
    let cover_token = RwSignal::new(0u64);
    // Derive the card gradient from the current cover (upstream Vibrant).
    Effect::new(move |_| {
        let list = tracks.get();
        let Some(track) = list.first().cloned() else {
            background.set(String::new());
            return;
        };
        let id = track.id;
        let cover = track.cover_or_default(256);
        let hue = (id.unsigned_abs() % 360) as i64;
        background.set(format!(
            "linear-gradient(to top left, hsl({hue}, 28%, 26%), hsl({}, 38%, 48%))",
            (hue + 40) % 360
        ));
        let token = cover_token.get_untracked() + 1;
        cover_token.set(token);
        spawn_local(async move {
            if let Some(palette) = crate::util::cover_palette(&cover).await {
                if cover_token.get_untracked() == token {
                    background.set(crate::util::gradient_from_base(palette.vibrant));
                }
            }
        });
    });
    let tracks_view = move || {
        let list = tracks.get();
        let Some(track) = list.first().cloned() else {
            return view! { <div class="fm"><div class="card-name">"私人FM"</div></div> }
                .into_any();
        };
        let next_cover = list
            .get(1)
            .map(|t| t.cover_or_default(512))
            .unwrap_or_default();
        let album_id = track.album_id();
        let cover = track.cover_or_default(512);
        let name = track.name.clone();
        let artists = track.artist_refs().to_vec();
        let id = track.id;
        let nav_album = navigate.clone();
        let play_ctx = ctx.clone();
        let next_ctx = ctx.clone();
        let trash_ctx = ctx.clone();
        let is_playing = move || {
            let s = player_state.get();
            s.playing && s.is_personal_fm && s.current.as_ref().map(|t| t.id) == Some(id)
        };
        let is_this_fm_playing = Memo::new(move |_| is_playing());
        view! {
            <div class="fm" style=move || format!("background:{};", background.get()) data-theme="dark">
                {(!next_cover.is_empty()).then(|| view! {
                    <img src=next_cover style="display:none" loading="lazy" alt="" />
                })}
                <img
                    class="cover"
                    src=cover
                    loading="lazy"
                    alt=""
                    on:click=move |_| {
                        if album_id != 0 {
                            nav_album(&format!("/album/{album_id}"), Default::default());
                        }
                    }
                />
                <div class="right-part">
                    <div class="info">
                        <div class="title">{name}</div>
                        <div class="artist">{artists_inline_view(artists, String::new(), String::new())}</div>
                    </div>
                    <div class="controls">
                        <div class="buttons">
                            <button class="button-icon" title="不喜欢" on:click=move |_| player::move_to_fm_trash(&trash_ctx)>
                                <Icon name="thumbs-down" />
                            </button>
                            <button class="button-icon play" title="播放/暂停" on:click=move |_| player::play_personal_fm(&play_ctx)>
                                <Show when=move || is_this_fm_playing.get() fallback=|| view! { <Icon name="play" /> }>
                                    <Icon name="pause" />
                                </Show>
                            </button>
                            <button class="button-icon" title="下一首" on:click=move |_| player::play_next_fm(&next_ctx)>
                                <Icon name="next" />
                            </button>
                        </div>
                        <div class="card-name"><Icon name="fm" />"私人FM"</div>
                    </div>
                </div>
            </div>
        }
        .into_any()
    };
    view! { {tracks_view} }
}

#[component]
pub fn MvRow(
    mvs: Vec<Mv>,
    #[prop(optional, into)] subtitle: String,
    #[prop(optional)] without_padding: bool,
) -> impl IntoView {
    let ctx = use_context::<AppCtx>().expect("AppCtx");
    let navigate = use_navigate();
    let autoplay = ctx.player.get_untracked().playing;
    let row_class = if without_padding {
        "mv-row without-padding"
    } else {
        "mv-row"
    };
    let rows = mvs
        .into_iter()
        .map(|mv| {
            let id = mv.mv_id();
            let title = mv.display_name();
            let cover = mv.cover_url(464);
            let artist = mv.artist();
            let publish = mv.publish_time_text();
            let subtitle = subtitle.clone();
            let navigate = navigate.clone();
            let hover = RwSignal::new(false);
            let nav_click = navigate.clone();
            view! {
                <div class="mv">
                    <div
                        class="cover"
                        on:mouseenter=move |_| hover.set(true)
                        on:mouseleave=move |_| hover.set(false)
                        on:click=move |_| {
                            nav_click(&format!("/mv/{id}?autoplay={autoplay}"), Default::default());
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
                        <div class="title">
                            <A href=format!("/mv/{id}")>{title}</A>
                        </div>
                        <div class="artist">
                            {if subtitle == "publishTime" {
                                view! { <span>{publish}</span> }.into_any()
                            } else if artist.0 != 0 {
                                view! { <A href=format!("/artist/{}", artist.0)>{artist.1}</A> }.into_any()
                            } else {
                                view! { <span>{artist.1}</span> }.into_any()
                            }}
                        </div>
                    </div>
                </div>
            }
        })
        .collect_view();
    view! { <div class=row_class>{rows}</div> }
}

// ---------------- Navbar ----------------

#[component]
pub fn Navbar() -> impl IntoView {
    let ctx = use_context::<AppCtx>().expect("AppCtx");
    let location = use_location();
    let navigate = use_navigate();
    let focus = RwSignal::new(false);
    let keywords = RwSignal::new(String::new());
    let pathname = location.pathname;
    let user = ctx.user;

    let on_input = move |ev| keywords.set(event_target_value(&ev));
    let on_keydown = {
        let navigate = navigate.clone();
        let pathname = location.pathname;
        move |ev: web_sys::KeyboardEvent| {
            if ev.key() == "Enter" {
                let kw = keywords.get_untracked();
                if kw.trim().is_empty() {
                    return;
                }
                let target = format!("/search/{}", crate::api::encode_component(kw.trim()));
                if pathname.get_untracked() == target {
                    return;
                }
                navigate(&target, Default::default());
            }
        }
    };
    let avatar_click = {
        let ctx = ctx.clone();
        move |ev: web_sys::MouseEvent| {
            ev.prevent_default();
            ctx.menu.set(Some(MenuState {
                x: ev.client_x(),
                y: ev.client_y(),
                target: MenuTarget::Navbar,
            }));
        }
    };
    let avatar_url = move || match user.get() {
        Some(profile) => profile.avatar(512),
        None => "https://s4.music.126.net/style/web2/img/default/default_avatar.jpg?param=60y60"
            .to_string(),
    };
    let go_back = move |_| {
        if let Some(window) = web_sys::window() {
            if let Ok(history) = window.history() {
                let _ = history.back();
            }
        }
    };
    let go_forward = move |_| {
        if let Some(window) = web_sys::window() {
            if let Ok(history) = window.history() {
                let _ = history.forward();
            }
        }
    };
    view! {
        <nav>
            <div class="navigation-buttons">
                <button class="button-icon" on:click=go_back>
                    <Icon name="arrow-left" />
                </button>
                <button class="button-icon" on:click=go_forward>
                    <Icon name="arrow-right" />
                </button>
            </div>
            <div class="navigation-links">
                <A href="/" class:active=move || pathname.get() == "/" >"首页"</A>
                <A href="/explore" class:active=move || pathname.get().starts_with("/explore") >"发现"</A>
                <A href="/library" class:active=move || pathname.get().starts_with("/library") >"音乐库"</A>
                <A href="/downloads" class:active=move || pathname.get().starts_with("/downloads") >"已下载"</A>
            </div>
            <div class="right-part">
                <div class="search-box">
                    <div class="container" class:active=move || focus.get()>
                        <Icon name="search" />
                        <div class="input">
                            <input
                                type="search"
                                placeholder=move || if focus.get() { "" } else { "搜索" }
                                prop:value=keywords
                                on:input=on_input
                                on:keydown=on_keydown
                                on:focus=move |_| focus.set(true)
                                on:blur=move |_| focus.set(false)
                            />
                        </div>
                    </div>
                </div>
                <img class="avatar" src=avatar_url loading="lazy" alt="" on:click=avatar_click />
            </div>
        </nav>
    }
}

// ---------------- Player ----------------

thread_local! {
    static PLAYER_MOUSE_DOWN: RefCell<Option<JsValue>> = const { RefCell::new(None) };
}

#[component]
pub fn PlayerBar() -> impl IntoView {
    let ctx = use_context::<AppCtx>().expect("AppCtx");
    let location = use_location();
    let pathname = location.pathname;
    let navigate = use_navigate();
    let visible = move || {
        let p = pathname.get();
        ctx.player.get().enabled
            && !p.starts_with("/login")
            && !p.starts_with("/mv")
            && !p.starts_with("/lastfm")
    };
    let body_ctx = ctx.clone();
    let nav_sv = StoredValue::new(navigate.clone());
    let on_player_mousedown = move |ev: web_sys::MouseEvent| {
        PLAYER_MOUSE_DOWN.with(|slot| {
            *slot.borrow_mut() = ev.target().map(JsValue::from);
        });
    };
    let on_player_click = {
        let ctx_click = ctx.clone();
        move |ev: web_sys::MouseEvent| {
            let same = ev
                .target()
                .map(|t| {
                    PLAYER_MOUSE_DOWN.with(|slot| {
                        slot.borrow()
                            .as_ref()
                            .map(|down| js_sys::Object::is(&JsValue::from(t), down))
                            .unwrap_or(false)
                    })
                })
                .unwrap_or(false);
            if same {
                let next = !ctx_click.show_lyrics.get_untracked();
                ctx_click.show_lyrics.set(next);
            }
        }
    };

    view! {
        <Show when=visible>
            {move || {
                let s = body_ctx.player.get();
                let Some(track) = s.current.clone() else {
                    return view! { <div></div> }.into_any();
                };
                let settings = body_ctx.settings.get();
                let liked = Memo::new({
                    let ctx_like = body_ctx.clone();
                    let id = track.id;
                    move |_| ctx_like.liked.get().song_ids.contains(&id)
                });
                // Prefer the cover stored alongside a download so the player
                // bar still shows artwork with no network.
                let cover = crate::downloads::local_cover_source(
                    track.album_id(),
                    track.cover_or_default(224),
                );
                let cover = move || cover.get();
                let title = track.name.clone();
                let artists = track.artist_refs().to_vec();
                let artists_text = track.artist_names();
                let duration = if s.duration > 0.5 {
                    s.duration
                } else {
                    track.duration_ms() as f64 / 1000.0
                };
                let duration = if duration > 0.0 { duration } else { 1.0 };
                let progress = (s.time / duration).clamp(0.0, 1.0) * 100.0;
                let volume_pct = (s.volume * 100.0).clamp(0.0, 100.0);
                let album_id = track.album_id();
                let has_list = !s.is_personal_fm && !s.playlist_source.path.is_empty();
                let source_path = s.playlist_source.path.clone();
                let is_fm = s.is_personal_fm;
                let playing = s.playing;
                let loading = s.loading;
                let repeat_mode = s.repeat_mode;
                let shuffle = s.shuffle;
                let reversed = s.reversed;
                let nyancat = settings.nyancat_style;
                let show_reversed = settings.enable_reversed_mode;
                let show_lyrics = body_ctx.show_lyrics.get();

                let nav_album = nav_sv.get_value();
                let nav_source = nav_sv.get_value();
                let nav_next = nav_sv.get_value();
                let is_next_page = pathname.get() == "/next";
                let ctx_prev = body_ctx.clone();
                let ctx_play = body_ctx.clone();
                let ctx_next = body_ctx.clone();
                let ctx_like = body_ctx.clone();
                let ctx_repeat = body_ctx.clone();
                let ctx_shuffle = body_ctx.clone();
                let ctx_reversed = body_ctx.clone();
                let ctx_mute = body_ctx.clone();
                let ctx_lyrics = body_ctx.clone();

                let on_seek = {
                    let ctx = body_ctx.clone();
                    move |ev| {
                        let value: f64 = event_target_value(&ev).parse().unwrap_or(0.0);
                        player::seek(&ctx, value);
                    }
                };
                let on_volume = {
                    let ctx = body_ctx.clone();
                    move |ev| {
                        let value: f64 = event_target_value(&ev).parse().unwrap_or(0.0);
                        player::set_volume(&ctx, value);
                    }
                };

                let progress_slider_class = if nyancat { "range-slider nyancat" } else { "range-slider" };
                let volume_icon = if s.volume == 0.0 {
                    "volume-mute"
                } else if s.volume <= 0.5 {
                    "volume-half"
                } else {
                    "volume"
                };
                let repeat_icon = if repeat_mode == crate::store::RepeatMode::One {
                    "repeat-1"
                } else {
                    "repeat"
                };
                let play_icon = if loading {
                    "play"
                } else if playing {
                    "pause"
                } else {
                    "play"
                };

                view! {
                    <div
                        class="player"
                        on:mousedown=on_player_mousedown.clone()
                        on:click=on_player_click.clone()
                    >
                        <div
                            class="progress-bar"
                            class:nyancat=nyancat
                            class:nyancat-stop=nyancat && !playing
                            on:click=|ev| ev.stop_propagation()
                        >
                            <input
                                type="range"
                                class=progress_slider_class
                                min="0"
                                max=format!("{duration:.2}")
                                step="0.1"
                                prop:value=format!("{:.2}", s.time)
                                style=format!("--percent:{progress:.2}%")
                                on:input=on_seek.clone()
                                on:change=on_seek.clone()
                            />
                        </div>
                        <div class="controls">
                            <div class="playing">
                                <div class="container" on:click=|ev| ev.stop_propagation()>
                                    <img
                                        src=cover
                                        loading="lazy"
                                        alt=""
                                        on:click=move |_| {
                                            if album_id != 0 {
                                                nav_album(&format!("/album/{album_id}"), Default::default());
                                            }
                                        }
                                    />
                                    <div class="track-info" title=artists_text.clone()>
                                        <div
                                            class="name"
                                            class:has-list=has_list
                                            on:click=move |_| {
                                                if has_list {
                                                    nav_source(&source_path, Default::default());
                                                }
                                            }
                                        >{title}</div>
                                        <div class="artist">{artists_inline_view(artists, String::new(), String::new())}</div>
                                    </div>
                                    <div class="like-button">
                                        <button
                                            class="button-icon"
                                            title=move || if liked.get() { "取消喜欢" } else { "喜欢" }
                                            on:click=move |_| player::toggle_like(&ctx_like, track.id)
                                        >
                                            <Show when=move || liked.get() fallback=|| view! { <Icon name="heart" /> }>
                                                <Icon name="heart-solid" />
                                            </Show>
                                        </button>
                                    </div>
                                    <DownloadButton ctx=body_ctx song_id=track.id />
                                </div>
                                <div class="blank"></div>
                            </div>
                            <div class="middle-control-buttons">
                                <div class="blank"></div>
                                <div class="container" on:click=|ev| ev.stop_propagation()>
                                    <Show
                                        when=move || !is_fm
                                        fallback=move || {
                                            let ctx_fm = body_ctx.clone();
                                            view! {
                                                <button class="button-icon" title="不喜欢" on:click=move |_| player::move_to_fm_trash(&ctx_fm)>
                                                    <Icon name="thumbs-down" />
                                                </button>
                                            }
                                        }
                                    >
                                        <button class="button-icon" title="上一首" on:click=move |_| player::play_prev(&ctx_prev)>
                                            <Icon name="previous" />
                                        </button>
                                    </Show>
                                    <button
                                        class="button-icon play"
                                        class:active=move || playing
                                        title=if playing { "暂停" } else { "播放" }
                                        on:click=move |_| player::toggle_play(&ctx_play)
                                    >
                                        <Icon name=play_icon />
                                    </button>
                                    <button class="button-icon" title="下一首" on:click=move |_| player::play_next(&ctx_next, true)>
                                        <Icon name="next" />
                                    </button>
                                </div>
                                <div class="blank"></div>
                            </div>
                            <div class="right-control-buttons">
                                <div class="blank"></div>
                                <div class="container" on:click=|ev| ev.stop_propagation()>
                                    <button
                                        class="button-icon"
                                        class:active=is_next_page
                                        class:disabled=is_fm
                                        disabled=is_fm
                                        title="播放列表"
                                        on:click=move |_| {
                                            if !is_fm {
                                                if is_next_page {
                                                    if let Some(w) = web_sys::window() {
                                                        if let Ok(history) = w.history() {
                                                            let _ = history.back();
                                                        }
                                                    }
                                                } else {
                                                    nav_next("/next", Default::default());
                                                }
                                            }
                                        }
                                    >
                                        <Icon name="list" />
                                    </button>
                                    <button
                                        class="button-icon"
                                        class:active=repeat_mode != crate::store::RepeatMode::Off
                                        class:disabled=is_fm
                                        disabled=is_fm
                                        title=if repeat_mode == crate::store::RepeatMode::One { "单曲循环" } else { "循环播放" }
                                        on:click=move |_| {
                                            if !is_fm {
                                                player::cycle_repeat(&ctx_repeat);
                                            }
                                        }
                                    >
                                        <Icon name=repeat_icon />
                                    </button>
                                    <button
                                        class="button-icon"
                                        class:active=shuffle
                                        class:disabled=is_fm
                                        disabled=is_fm
                                        title="随机播放"
                                        on:click=move |_| {
                                            if !is_fm {
                                                player::switch_shuffle(&ctx_shuffle);
                                            }
                                        }
                                    >
                                        <Icon name="shuffle" />
                                    </button>
                                    {show_reversed.then(|| view! {
                                        <button
                                            class="button-icon"
                                            class:active=reversed
                                            class:disabled=is_fm
                                            disabled=is_fm
                                            title="倒序播放"
                                            on:click=move |_| {
                                                if !is_fm {
                                                    player::switch_reversed(&ctx_reversed);
                                                }
                                            }
                                        >
                                            <Icon name="sort-up" />
                                        </button>
                                    })}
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
                                                prop:value=format!("{:.2}", s.volume)
                                                style=format!("--percent:{volume_pct:.2}%")
                                                on:input=on_volume.clone()
                                                on:change=on_volume.clone()
                                            />
                                        </div>
                                    </div>
                                    <button
                                        class="button-icon lyrics-button"
                                        class:active=show_lyrics
                                        title="歌词"
                                        on:click=move |_| {
                                            let v = !ctx_lyrics.show_lyrics.get_untracked();
                                            ctx_lyrics.show_lyrics.set(v);
                                        }
                                    >
                                        <Icon name="arrow-up" />
                                    </button>
                                </div>
                            </div>
                        </div>
                    </div>
                }
                .into_any()
            }}
        </Show>
    }
}

// ---------------- Download button ----------------

/// Download state of one song as a compact icon button. Used in the player
/// bar; the same three states apply anywhere a single song is shown.
#[component]
pub fn DownloadButton(ctx: AppCtx, song_id: i64) -> impl IntoView {
    let downloaded = Memo::new(move |_| ctx.is_downloaded(song_id));
    // Progress of this song's task, if it is the one currently downloading.
    let task = Memo::new(move |_| {
        ctx.download_tasks
            .get()
            .into_iter()
            .find(|t| t.song_id == song_id)
    });
    let click = move |_| {
        if downloaded.get_untracked() {
            if crate::downloads::confirm_remove_download("") {
                crate::downloads::remove_download(&ctx, song_id);
            }
        } else if task.with(|t| t.is_none()) {
            crate::downloads::start_download(&ctx, song_id);
        }
    };
    view! {
        <div class="download-button">
            <button
                class="button-icon"
                class:active=move || downloaded.get()
                title=move || match (downloaded.get(), task.get()) {
                    (true, _) => "已下载（点击删除）".to_string(),
                    (false, Some(t)) => t.error.unwrap_or_else(|| "正在下载…".to_string()),
                    (false, None) => "下载".to_string(),
                }
                on:click=click
            >
                <Show
                    when=move || downloaded.get()
                    fallback=move || {
                        view! {
                            <Show
                                when=move || task.with(|t| t.is_some())
                                fallback=|| view! { <Icon name="download" /> }
                            >
                                <span class="dl-ring"></span>
                            </Show>
                        }
                    }
                >
                    <Icon name="check" />
                </Show>
            </button>
        </div>
    }
}

// ---------------- Toast ----------------

#[component]
pub fn ToastHost() -> impl IntoView {
    let ctx = use_context::<AppCtx>().expect("AppCtx");
    view! {
        <div class="toast-host">
            {move || {
                ctx.toasts
                    .get()
                    .last()
                    .map(|t| view! { <div class="toast">{t.text.clone()}</div> })
            }}
        </div>
    }
}

// ---------------- Context menu ----------------

fn require_account(ctx: &AppCtx) -> bool {
    if !ctx.is_account_logged_in() {
        ctx.toast("此操作需要登录网易云帐号");
        false
    } else {
        true
    }
}

fn toast_copy_result(ctx: AppCtx, url: String) {
    spawn_local(async move {
        match util::copy_to_clipboard(&url).await {
            Ok(_) => ctx.toast("已复制"),
            Err(e) => ctx.toast(format!("复制失败：{e}")),
        }
    });
}

fn open_external(url: &str) {
    if let Some(window) = web_sys::window() {
        let _ = window.open_with_url(url);
    }
}

#[component]
pub fn ContextMenuHost() -> impl IntoView {
    let ctx = use_context::<AppCtx>().expect("AppCtx");
    let navigate = use_navigate();
    let menu_ref = NodeRef::<leptos::html::Div>::new();
    let pos = RwSignal::new((0i32, 0i32));

    // Lock background scrolling while the menu is open (upstream
    // ContextMenu.openMenu commits enableScrolling=false).
    Effect::new(move |_| {
        let open = ctx.menu.get().is_some();
        util::lock_main_scroll(open);
    });
    on_cleanup(move || util::lock_main_scroll(false));

    // Clamp the menu inside the viewport using its measured size, leaving
    // room for the player bar (upstream ContextMenu.setMenu).
    Effect::new(move |_| {
        let Some(menu) = ctx.menu.get() else {
            return;
        };
        pos.set((menu.x, menu.y));
        let ctx_measure = ctx.clone();
        spawn_local(async move {
            TimeoutFuture::new(0).await;
            let Some(el) = menu_ref.get() else {
                return;
            };
            let window = web_sys::window();
            let window_w = window
                .as_ref()
                .and_then(|w| w.inner_width().ok())
                .and_then(|v| v.as_f64())
                .unwrap_or(1280.0) as i32;
            let window_h = window
                .as_ref()
                .and_then(|w| w.inner_height().ok())
                .and_then(|v| v.as_f64())
                .unwrap_or(800.0) as i32;
            let menu_w = el.offset_width();
            let menu_h = el.offset_height();
            let height_offset = if ctx_measure.player.get_untracked().enabled {
                64
            } else {
                0
            };
            let max_top = (window_h - menu_h - height_offset).max(0);
            let max_left = (window_w - menu_w - 25).max(0);
            let left = menu.x.min(max_left).max(0);
            let top = menu.y.min(max_top).max(0);
            pos.set((left, top));
        });
    });

    view! {
        {move || {
            let Some(menu) = ctx.menu.get() else {
                return view! { <div></div> }.into_any();
            };
            let ctx_close = ctx.clone();
            let ctx_for_items = ctx.clone();
            let navigate_items = navigate.clone();
            let items: AnyView = match menu.target.clone() {
                MenuTarget::Navbar => {
                    let logged_in = ctx_for_items.user.get_untracked().is_some();
                    let c1 = ctx_for_items.clone();
                    let n1 = navigate_items.clone();
                    let c2 = ctx_for_items.clone();
                    let n2 = navigate_items.clone();
                    let c3 = ctx_for_items.clone();
                    let c4 = ctx_for_items.clone();
                    view! {
                        <>
                            <div class="item" on:click=move |_| {
                                c1.close_menu();
                                n1("/settings", Default::default());
                            }>
                                <Icon name="settings" />"设置"
                            </div>
                            {if !logged_in {
                                let c = c2.clone();
                                let n = n2.clone();
                                view! {
                                    <div class="item" on:click=move |_| {
                                        c.close_menu();
                                        n("/login", Default::default());
                                    }>
                                        <Icon name="login" />"登录"
                                    </div>
                                }.into_any()
                            } else {
                                let c = c3.clone();
                                let c_logout = c3.clone();
                                view! {
                                    <div class="item" on:click=move |_| {
                                        c_logout.close_menu();
                                        let confirmed = web_sys::window()
                                            .and_then(|w| w.confirm_with_message("确定要退出登录吗？").ok())
                                            .unwrap_or(false);
                                        if !confirmed {
                                            return;
                                        }
                                        let ctx2 = c.clone();
                                        let nav_home = navigate_items.clone();
                                        spawn_local(async move {
                                            let _ = crate::api::logout().await;
                                            ctx2.clear_login();
                                            nav_home("/", Default::default());
                                        });
                                    }>
                                        <Icon name="logout" />"登出"
                                    </div>
                                }.into_any()
                            }}
                            <hr />
                            <div class="item" on:click=move |_| {
                                c4.close_menu();
                                open_external("https://github.com/qier222/YesPlayMusic");
                            }>
                                <Icon name="github" />"GitHub 仓库"
                            </div>
                        </>
                    }.into_any()
                }
                MenuTarget::Track { track, context } => {
                    let is_cloud = context.source_type == "cloudDisk";
                    let liked = ctx_for_items.is_liked(track.id);
                    let track_name = track.name.clone();
                    let track_artists = track.artist_names();
                    let cover = track.cover_or_default(224);
                    let track_id = track.id;
                    let cloud_id = track.song_id.unwrap_or(track.id);
                    let remove_playlist = context.removable_playlist;
                    let remove_cloud = context.removable_cloud;
                    let playlist_track_name = track_name.clone();
                    let cloud_track_name = track_name.clone();
                    let undownload_name = track_name.clone();
                    let playlist_id = context.playlist_id;
                    let queue_index = context.queue_index;
                    let downloaded = ctx_for_items.is_downloaded(track.id);

                    let c_play = ctx_for_items.clone();
                    let t_play = track.clone();
                    let c_queue = ctx_for_items.clone();
                    let c_remove_queue = ctx_for_items.clone();
                    let c_like_on = ctx_for_items.clone();
                    let c_like_off = ctx_for_items.clone();
                    let c_remove_pl = ctx_for_items.clone();
                    let c_add_pl = ctx_for_items.clone();
                    let c_copy = ctx_for_items.clone();
                    let c_remove_cloud = ctx_for_items.clone();
                    let c_download = ctx_for_items.clone();
                    let c_undownload = ctx_for_items.clone();
                    view! {
                        <>
                            {(!is_cloud).then(|| view! {
                                <div class="item-info">
                                    <img src=cover loading="lazy" alt="" />
                                    <div class="info">
                                        <div class="title">{track_name.clone()}</div>
                                        <div class="subtitle">{track_artists.clone()}</div>
                                    </div>
                                </div>
                                <hr />
                            })}
                            <div class="item" on:click=move |_| {
                                c_play.close_menu();
                                player::play_now(&c_play, t_play.clone());
                            }>"播放"</div>
                            <div class="item" on:click=move |_| {
                                c_queue.close_menu();
                                player::add_to_play_next(&c_queue, track_id);
                            }>"添加到队列"</div>
                            {(!is_cloud && !downloaded).then(|| view! {
                                <div class="item" on:click=move |_| {
                                    c_download.close_menu();
                                    crate::downloads::start_download(&c_download, track_id);
                                }>"下载"</div>
                            })}
                            {(!is_cloud && downloaded).then(|| view! {
                                <div class="item" on:click=move |_| {
                                    c_undownload.close_menu();
                                    if crate::downloads::confirm_remove_download(&undownload_name) {
                                        crate::downloads::remove_download(&c_undownload, track_id);
                                    }
                                }>"删除下载"</div>
                            })}
                            {queue_index.map(|idx| {
                                let c = c_remove_queue.clone();
                                view! {
                                    <div class="item" on:click=move |_| {
                                        c.close_menu();
                                        player::remove_play_next(&c, idx);
                                    }>"从队列删除"</div>
                                }
                            })}
                            {(!is_cloud).then(|| view! { <hr /> })}
                            {(!is_cloud && !liked).then(|| view! {
                                <div class="item" on:click=move |_| {
                                    c_like_on.close_menu();
                                    player::toggle_like(&c_like_on, track_id);
                                }>"添加到我喜欢的音乐"</div>
                            })}
                            {(!is_cloud && liked).then(|| view! {
                                <div class="item" on:click=move |_| {
                                    c_like_off.close_menu();
                                    player::toggle_like(&c_like_off, track_id);
                                }>"从喜欢的音乐中删除"</div>
                            })}
                            {remove_playlist.then(|| view! {
                                <div class="item" on:click=move |_| {
                                    c_remove_pl.close_menu();
                                    let confirmed = web_sys::window()
                                        .and_then(|w| {
                                            w.confirm_with_message(&format!(
                                                "确定要从歌单删除 {playlist_track_name}？"
                                            ))
                                            .ok()
                                        })
                                        .unwrap_or(false);
                                    if !confirmed {
                                        return;
                                    }
                                    let ctx2 = c_remove_pl.clone();
                                    spawn_local(async move {
                                        match crate::api::playlist_tracks_op("del", playlist_id, track_id).await {
                                            Ok(_) => {
                                                ctx2.toast("已从歌单中删除");
                                                ctx2.reload_bump.update(|n| *n += 1);
                                            }
                                            Err(e) => ctx2.toast(format!("删除失败：{e}")),
                                        }
                                    });
                                }>"从歌单中删除"</div>
                            })}
                            {(!is_cloud).then(|| view! {
                                <div class="item" on:click=move |_| {
                                    c_add_pl.close_menu();
                                    if !require_account(&c_add_pl) {
                                        return;
                                    }
                                    c_add_pl.modals.update(|m| {
                                        m.add_track_id = track_id;
                                        m.add_track_playlist_show = true;
                                    });
                                }>"添加到歌单"</div>
                            })}
                            {(!is_cloud).then(|| view! {
                                <div class="item" on:click=move |_| {
                                    c_copy.close_menu();
                                    toast_copy_result(
                                        c_copy.clone(),
                                        format!("https://music.163.com/song?id={track_id}"),
                                    );
                                }>"复制链接"</div>
                            })}
                            {remove_cloud.then(|| view! {
                                <div class="item" on:click=move |_| {
                                    c_remove_cloud.close_menu();
                                    let confirmed = web_sys::window()
                                        .and_then(|w| {
                                            w.confirm_with_message(&format!(
                                                "确定要从云盘删除 {cloud_track_name}？"
                                            ))
                                            .ok()
                                        })
                                        .unwrap_or(false);
                                    if !confirmed {
                                        return;
                                    }
                                    let ctx2 = c_remove_cloud.clone();
                                    spawn_local(async move {
                                        match crate::api::delete_cloud(cloud_id).await {
                                            Ok(_) => {
                                                ctx2.toast("已将此歌曲从云盘删除");
                                                ctx2.reload_bump.update(|n| *n += 1);
                                            }
                                            Err(e) => ctx2.toast(format!("删除失败：{e}")),
                                        }
                                    });
                                }>"从云盘中删除"</div>
                            })}
                        </>
                    }.into_any()
                }
                MenuTarget::Playlist { id, name: menu_playlist_name, subscribed, is_own } => {
                    let c_sub = ctx_for_items.clone();
                    let c_search = ctx_for_items.clone();
                    let n_search = navigate_items.clone();
                    let c_edit = ctx_for_items.clone();
                    let c_del = ctx_for_items.clone();
                    view! {
                        <>
                            <div class="item" on:click=move |_| {
                                c_sub.close_menu();
                                if !require_account(&c_sub) {
                                    return;
                                }
                                let ctx2 = c_sub.clone();
                                spawn_local(async move {
                                    match crate::api::subscribe_playlist(id, !subscribed).await {
                                        Ok(_) => {
                                            ctx2.toast(if subscribed { "已从音乐库删除" } else { "已保存到音乐库" });
                                            ctx2.reload_bump.update(|n| *n += 1);
                                        }
                                        Err(e) => ctx2.toast(format!("操作失败：{e}")),
                                    }
                                });
                            }>{if subscribed { "从音乐库删除" } else { "保存到音乐库" }}</div>
                            <div class="item" on:click=move |_| {
                                c_search.close_menu();
                                let loc = web_sys::window().map(|w| w.location());
                                let path = loc.as_ref().and_then(|l| l.pathname().ok()).unwrap_or_default();
                                let search = loc.as_ref().and_then(|l| l.search().ok()).unwrap_or_default();
                                let is_open = path == format!("/playlist/{id}") && search.contains("search=1");
                                if is_open {
                                    n_search(&format!("/playlist/{id}"), Default::default());
                                } else {
                                    n_search(&format!("/playlist/{id}?search=1"), Default::default());
                                }
                            }>"歌单内搜索"</div>
                            {is_own.then(|| view! {
                                <div class="item" on:click=move |_| {
                                    c_edit.close_menu();
                                    c_edit.toast("此功能开发中");
                                }>"编辑歌单信息"</div>
                            })}
                            {is_own.then(|| view! {
                                <div class="item" on:click=move |_| {
                                    c_del.close_menu();
                                    if !require_account(&c_del) {
                                        return;
                                    }
                                    let playlist_name = menu_playlist_name.clone();
                                    let confirmed = web_sys::window()
                                        .and_then(|w| {
                                            w.confirm_with_message(&format!(
                                                "确定要删除歌单 {playlist_name}？"
                                            ))
                                            .ok()
                                        })
                                        .unwrap_or(false);
                                    if !confirmed {
                                        return;
                                    }
                                    let ctx2 = c_del.clone();
                                    spawn_local(async move {
                                        match crate::api::delete_playlist(id).await {
                                            Ok(_) => {
                                                ctx2.toast(format!(
                                                    "已删除歌单 {playlist_name}"
                                                ));
                                                ctx2.reload_bump.update(|n| *n += 1);
                                                if let Some(w) = web_sys::window() {
                                                    if let Some(history) = w.history().ok() {
                                                        let _ = history.back();
                                                    }
                                                }
                                            }
                                            Err(e) => ctx2.toast(format!("删除失败：{e}")),
                                        }
                                    });
                                }>"删除歌单"</div>
                            })}
                        </>
                    }.into_any()
                }
                MenuTarget::Album { id, subscribed } => {
                    let c_sub = ctx_for_items.clone();
                    let c_copy = ctx_for_items.clone();
                    let c_open = ctx_for_items.clone();
                    view! {
                        <>
                            <div class="item" on:click=move |_| {
                                c_sub.close_menu();
                                if !require_account(&c_sub) {
                                    return;
                                }
                                let ctx2 = c_sub.clone();
                                spawn_local(async move {
                                    match crate::api::like_album(id, !subscribed).await {
                                        Ok(_) => {
                                            ctx2.toast(if subscribed { "已从音乐库删除" } else { "已保存到音乐库" });
                                            ctx2.reload_bump.update(|n| *n += 1);
                                        }
                                        Err(e) => ctx2.toast(format!("操作失败：{e}")),
                                    }
                                });
                            }>{if subscribed { "从音乐库删除" } else { "保存到音乐库" }}</div>
                            <div class="item" on:click=move |_| {
                                c_copy.close_menu();
                                toast_copy_result(c_copy.clone(), format!("https://music.163.com/#/album?id={id}"));
                            }>"复制链接"</div>
                            <div class="item" on:click=move |_| {
                                c_open.close_menu();
                                open_external(&format!("https://music.163.com/#/album?id={id}"));
                            }>"在浏览器中打开"</div>
                        </>
                    }.into_any()
                }
                MenuTarget::Artist { id } => {
                    let c_copy = ctx_for_items.clone();
                    let c_open = ctx_for_items.clone();
                    view! {
                        <>
                            <div class="item" on:click=move |_| {
                                c_copy.close_menu();
                                toast_copy_result(c_copy.clone(), format!("https://music.163.com/#/artist?id={id}"));
                            }>"复制链接"</div>
                            <div class="item" on:click=move |_| {
                                c_open.close_menu();
                                open_external(&format!("https://music.163.com/#/artist?id={id}"));
                            }>"在浏览器中打开"</div>
                        </>
                    }.into_any()
                }
                MenuTarget::Mv { id } => {
                    let c_copy = ctx_for_items.clone();
                    let c_open = ctx_for_items.clone();
                    view! {
                        <>
                            <div class="item" on:click=move |_| {
                                c_copy.close_menu();
                                toast_copy_result(c_copy.clone(), format!("https://music.163.com/#/mv?id={id}"));
                            }>"复制链接"</div>
                            <div class="item" on:click=move |_| {
                                c_open.close_menu();
                                open_external(&format!("https://music.163.com/#/mv?id={id}"));
                            }>"在浏览器中打开"</div>
                        </>
                    }.into_any()
                }
                MenuTarget::Lyric { text, translation } => {
                    let c_copy = ctx_for_items.clone();
                    let c_copy_t = ctx_for_items.clone();
                    let text2 = text.clone();
                    let trans2 = translation.clone();
                    view! {
                        <>
                            <div class="item" on:click=move |_| {
                                c_copy.close_menu();
                                toast_copy_result(c_copy.clone(), text.clone());
                            }>"复制歌词"</div>
                            {(!translation.is_empty()).then(|| view! {
                                <div class="item" on:click=move |_| {
                                    c_copy_t.close_menu();
                                    toast_copy_result(c_copy_t.clone(), format!("{text2} {trans2}"));
                                }>"复制歌词（含翻译）"</div>
                            })}
                        </>
                    }.into_any()
                }
            };
            view! {
                <div class="menu-backdrop" on:mousedown=move |_| ctx_close.close_menu()>
                    <div
                        class="menu"
                        node_ref=menu_ref
                        style=move || {
                            let (left, top) = pos.get();
                            format!("top:{top}px;left:{left}px;")
                        }
                        on:mousedown=|ev| ev.stop_propagation()
                    >
                        {items}
                    </div>
                </div>
            }
            .into_any()
        }}
    }
}

// ---------------- Modals ----------------

#[component]
pub fn ModalsHost() -> impl IntoView {
    let ctx = use_context::<AppCtx>().expect("AppCtx");
    let own_playlists = RwSignal::new(Vec::<Playlist>::new());
    let new_title = RwSignal::new(String::new());
    let new_private = RwSignal::new(false);
    let was_new_open = RwSignal::new(false);

    Effect::new(move |_| {
        let open = ctx.modals.get().new_playlist_show;
        if open && !was_new_open.get_untracked() {
            new_title.set(String::new());
            new_private.set(false);
        }
        was_new_open.set(open);
    });

    // Refresh own playlists whenever the add-track modal opens.
    let ctx_fetch = ctx.clone();
    Effect::new(move |_| {
        let modals = ctx_fetch.modals.get();
        if modals.add_track_playlist_show {
            let ctx2 = ctx_fetch.clone();
            spawn_local(async move {
                let Some(user) = ctx2.user.get_untracked() else {
                    return;
                };
                if let Ok(list) = crate::api::fetch_user_playlists(user.user_id).await {
                    let mut liked_id = ctx2.liked.get_untracked().liked_playlist_id;
                    if liked_id == 0 {
                        liked_id = list
                            .iter()
                            .find(|p| p.special_type == Some(5))
                            .map(|p| p.id)
                            .or_else(|| list.first().map(|p| p.id))
                            .unwrap_or(0);
                        if liked_id != 0 {
                            ctx2.liked.update(|l| l.liked_playlist_id = liked_id);
                            ctx2.persist_data();
                        }
                    }
                    let own: Vec<Playlist> = list
                        .into_iter()
                        .filter(|p| p.creator_id() == user.user_id && p.id != liked_id)
                        .collect();
                    own_playlists.set(own);
                }
            });
        }
    });

    view! {
        {move || {
            let modals = ctx.modals.get();
            let add_modal = if modals.add_track_playlist_show {
                let selected_track = modals.add_track_id;
                let playlists = own_playlists.get();
                let c_shade = ctx.clone();
                let c_close = ctx.clone();
                let c_new = ctx.clone();
                let rows = playlists
                    .into_iter()
                    .map(|playlist| {
                        let id = playlist.id;
                        let name = playlist.name.clone();
                        let cover = playlist.cover_or_default(224);
                        let count = playlist.count();
                        let c_click = ctx.clone();
                        view! {
                            <div class="playlist" on:click=move |_| {
                                let ctx2 = c_click.clone();
                                spawn_local(async move {
                                    match crate::api::playlist_tracks_op("add", id, selected_track).await {
                                        Ok(_) => {
                                            ctx2.modals.update(|m| m.add_track_playlist_show = false);
                                            ctx2.toast("已添加到歌单");
                                        }
                                        Err(e) => ctx2.toast(format!("添加失败：{e}")),
                                    }
                                });
                            }>
                                <img src=cover loading="lazy" alt="" />
                                <div class="info">
                                    <div class="title">{name}</div>
                                    <div class="track-count">{format!("{count} 首")}</div>
                                </div>
                            </div>
                        }
                    })
                    .collect_view();
                Some(view! {
                    <div class="shade" on:click=move |_| { let _ = &c_shade; }>
                        <div class="modal add-track-to-playlist-modal" style="width:25vw;" on:click=|ev| ev.stop_propagation()>
                            <div class="header">
                                <div class="title">"添加到歌单"</div>
                                <button class="close" on:click=move |_| c_close.modals.update(|m| m.add_track_playlist_show = false)>
                                    <Icon name="x" />
                                </button>
                            </div>
                            <div class="content">
                                <div class="new-playlist-button" on:click=move |_| {
                                    c_new.modals.update(|m| {
                                        m.add_track_playlist_show = false;
                                        m.after_create_add_track_id = selected_track;
                                        m.new_playlist_show = true;
                                    });
                                    new_title.set(String::new());
                                    new_private.set(false);
                                }>
                                    <Icon name="plus" />"新建歌单"
                                </div>
                                {rows}
                            </div>
                        </div>
                    </div>
                }.into_any())
            } else {
                None
            };

            let new_modal = if modals.new_playlist_show {
                let after_add = modals.after_create_add_track_id;
                let c_shade = ctx.clone();
                let c_close = ctx.clone();
                let c_create = ctx.clone();
                Some(view! {
                    <div class="shade" on:click=move |_| { let _ = &c_shade; }>
                        <div class="modal add-playlist-modal" style="width:25vw;" on:click=|ev| ev.stop_propagation()>
                            <div class="header">
                                <div class="title">"新建歌单"</div>
                                <button class="close" on:click=move |_| c_close.modals.update(|m| m.new_playlist_show = false)>
                                    <Icon name="x" />
                                </button>
                            </div>
                            <div class="content">
                                <input
                                    type="text"
                                    placeholder="歌单标题"
                                    maxlength="40"
                                    prop:value=new_title
                                    on:input=move |ev| new_title.set(event_target_value(&ev))
                                />
                                <div class="checkbox">
                                    <input
                                        id="checkbox-private"
                                        type="checkbox"
                                        prop:checked=new_private
                                        on:change=move |ev| new_private.set(event_target_checked(&ev))
                                    />
                                    <label for="checkbox-private">"设置为隐私歌单"</label>
                                </div>
                            </div>
                            <div class="footer">
                                <button class="primary block" on:click=move |_| {
                                    let title = new_title.get_untracked();
                                    if title.trim().is_empty() {
                                        c_create.toast("请输入歌单标题");
                                        return;
                                    }
                                    let private = new_private.get_untracked();
                                    let ctx2 = c_create.clone();
                                    spawn_local(async move {
                                        match crate::api::create_playlist(title.trim(), private).await {
                                            Ok(pid) => {
                                                if after_add != 0 && pid != 0 {
                                                    let _ = crate::api::playlist_tracks_op("add", pid, after_add).await;
                                                }
                                                ctx2.toast("成功创建歌单");
                                                ctx2.modals.update(|m| {
                                                    m.new_playlist_show = false;
                                                    m.after_create_add_track_id = 0;
                                                });
                                                ctx2.reload_bump.update(|n| *n += 1);
                                            }
                                            Err(e) => ctx2.toast(format!("创建失败：{e}")),
                                        }
                                    });
                                }>"创建"</button>
                            </div>
                        </div>
                    </div>
                }.into_any())
            } else {
                None
            };

            view! {
                <>
                    {add_modal}
                    {new_modal}
                </>
            }
        }}
    }
}
