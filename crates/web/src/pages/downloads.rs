use crate::cache;
use crate::components::{ArtistsInLine, Icon, PageLoading};
use crate::downloads;
use crate::player;
use crate::store::{AppCtx, MenuState, MenuTarget, TrackContext};
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::components::A;
use leptos_router::hooks::use_navigate;
use shared::Track;
use std::rc::Rc;

/// Sort order of the download list.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SortKey {
    /// Newest download first.
    Date,
    Title,
    Artist,
    Album,
}

impl SortKey {
    fn label(self) -> &'static str {
        match self {
            Self::Date => "下载时间",
            Self::Title => "歌曲名",
            Self::Artist => "歌手",
            Self::Album => "专辑",
        }
    }
    const ALL: [SortKey; 4] = [
        SortKey::Date,
        SortKey::Title,
        SortKey::Artist,
        SortKey::Album,
    ];
}

fn sort_meta(list: &mut [cache::SongMeta], key: SortKey, ascending: bool) {
    // Compare case-insensitively so `a` and `A` sort next to each other.
    let fold = |s: &str| s.to_lowercase();
    match key {
        SortKey::Date => list.sort_by_key(|m| m.downloaded_at),
        SortKey::Title => list.sort_by(|a, b| fold(&a.name).cmp(&fold(&b.name))),
        SortKey::Artist => list.sort_by(|a, b| fold(&a.artists).cmp(&fold(&b.artists))),
        SortKey::Album => list.sort_by(|a, b| fold(&a.album).cmp(&fold(&b.album))),
    }
    if !ascending {
        list.reverse();
    }
}

/// Apply sort and keyword filter to the download records.
fn apply_view(
    list: Vec<cache::SongMeta>,
    key: SortKey,
    ascending: bool,
    query: &str,
) -> Vec<cache::SongMeta> {
    let query = query.trim().to_lowercase();
    let mut list: Vec<cache::SongMeta> = if query.is_empty() {
        list
    } else {
        list.into_iter()
            .filter(|m| {
                m.name.to_lowercase().contains(&query)
                    || m.artists.to_lowercase().contains(&query)
                    || m.album.to_lowercase().contains(&query)
            })
            .collect()
    };
    sort_meta(&mut list, key, ascending);
    list
}

fn source() -> crate::store::PlaylistSource {
    crate::store::PlaylistSource {
        kind: "downloads".to_string(),
        id: 0,
        path: "/downloads".to_string(),
    }
}

// ---------- in-flight / failed tasks ----------

/// One download task row: progress bar while running, error + actions once
/// it failed. Reads from the shared `download_tasks` signal so the same
/// entry is shown here and on the settings page.
#[component]
fn TaskRow(ctx: AppCtx, task: downloads::DownloadTask) -> impl IntoView {
    let song_id = task.song_id;
    let failed = task.error.is_some();
    let progress = task.progress as f64;
    let name = task.name.clone();
    let artists = task.artists.clone();
    let error = task.error.clone().unwrap_or_default();
    let running = !failed;
    view! {
        <div class="download-task-row" class:failed=failed>
            <div class="status-icon">
                <Show when=move || running fallback=|| view! { <Icon name="x" /> }>
                    <span class="spinner"></span>
                </Show>
            </div>
            <div class="info">
                <div class="name">{name}</div>
                <div class="artist">
                    <Show when=move || failed fallback=move || view! { {artists.clone()} }>
                        <span class="error-text">{error.clone()}</span>
                    </Show>
                </div>
                <Show when=move || running>
                    <div class="bar"><div class="fill" style=format!("width:{progress:.0}%")></div></div>
                </Show>
            </div>
            <div class="actions">
                <Show when=move || failed>
                    <button title="重试" on:click=move |_| downloads::retry_download(&ctx, song_id)>
                        <Icon name="refresh" />
                    </button>
                </Show>
                <button title=move || if failed { "移除" } else { "取消下载" } on:click=move |_| downloads::cancel_download(&ctx, song_id)>
                    <Icon name="x" />
                </button>
            </div>
        </div>
    }
}

/// Section listing every unfinished download above the finished list.
#[component]
fn TasksSection(ctx: AppCtx) -> impl IntoView {
    view! {
        <Show when=move || !ctx.download_tasks.with(Vec::is_empty)>
            <div class="downloads-tasks">
                <h2 class="section-title">"正在下载"</h2>
                {move || {
                    ctx.download_tasks
                        .get()
                        .into_iter()
                        .map(|task| view! { <TaskRow ctx task /> }.into_any())
                        .collect_view()
                }}
            </div>
        </Show>
    }
}

// ---------- page ----------

/// Songs downloaded to the browser (IndexedDB). Reads only local data, so it
/// keeps working with no network at all.
#[component]
pub fn DownloadsPage() -> impl IntoView {
    let ctx = use_context::<AppCtx>().expect("AppCtx");
    let items = RwSignal::new(Vec::<cache::SongMeta>::new());
    let loaded = RwSignal::new(false);
    let usage = RwSignal::new(0u64);
    let sort_key = RwSignal::new(SortKey::Date);
    let ascending = RwSignal::new(false);
    let query = RwSignal::new(String::new());
    let search_focus = RwSignal::new(false);
    // Song ids ticked in multi-select mode.
    let selected = RwSignal::new(Vec::<i64>::new());
    let selecting = RwSignal::new(false);

    // Re-read whenever the download index changes.
    Effect::new({
        let ctx = ctx.clone();
        move |_| {
            ctx.downloaded_ids.get();
            spawn_local(async move {
                if let Ok(list) = cache::list_downloads().await {
                    items.set(list);
                }
                if let Ok(bytes) = cache::storage_usage().await {
                    usage.set(bytes);
                }
                loaded.set(true);
            });
        }
    });

    // What the table shows: filtered + sorted view of the records.
    let visible =
        Memo::new(move |_| apply_view(items.get(), sort_key.get(), ascending.get(), &query.get()));
    let total_size =
        Memo::new(move |_| cache::human_bytes(items.with(|l| l.iter().map(|m| m.size).sum())));

    let toggle_sort = move |key: SortKey| {
        if sort_key.get_untracked() == key {
            ascending.update(|a| *a = !*a);
        } else {
            sort_key.set(key);
            // Names read naturally A→Z on the first click; time reads
            // naturally newest-first.
            ascending.set(key != SortKey::Date);
        }
    };

    let toggle_selecting = move |_| {
        selecting.update(|s| *s = !*s);
        selected.set(Vec::new());
    };
    let toggle_selected = move |id: i64| {
        selected.update(|list| match list.iter().position(|x| *x == id) {
            Some(i) => {
                list.remove(i);
            }
            None => list.push(id),
        });
    };
    let select_all_visible = move |_| {
        let ids: Vec<i64> = visible.with(|l| l.iter().map(|m| m.id).collect());
        let all = selected.with(|s| ids.iter().all(|id| s.contains(id)));
        selected.set(if all { Vec::new() } else { ids });
    };
    let remove_selected = move |_| {
        let ids = selected.get_untracked();
        if ids.is_empty() {
            return;
        }
        let confirmed = web_sys::window()
            .and_then(|w| {
                w.confirm_with_message(&format!("确定要删除选中的 {} 首已下载歌曲吗？", ids.len()))
                    .ok()
            })
            .unwrap_or(false);
        if confirmed {
            downloads::remove_downloads(&ctx, ids);
            selected.set(Vec::new());
        }
    };
    let add_selected_to_queue = move |_| {
        // Push the ids directly: `add_to_play_next` toasts once per song.
        let ids: Vec<i64> = visible.with(|l| {
            l.iter()
                .filter(|m| selected.with(|s| s.contains(&m.id)))
                .map(|m| m.id)
                .collect()
        });
        if ids.is_empty() {
            return;
        }
        ctx.player
            .update(|p| p.play_next_list.extend(ids.iter().copied()));
        ctx.toast(format!("已添加 {} 首到队列", ids.len()));
        selected.set(Vec::new());
    };
    let selected_count = Memo::new(move |_| selected.with(Vec::len));
    let all_visible_selected = Memo::new(move |_| {
        let ids: Vec<i64> = visible.with(|l| l.iter().map(|m| m.id).collect());
        !ids.is_empty() && selected.with(|s| ids.iter().all(|id| s.contains(id)))
    });

    let play_all = move |_| {
        let tracks: Vec<Track> = visible.with(|l| l.iter().map(|m| m.track.clone()).collect());
        if tracks.is_empty() {
            return;
        }
        player::play_tracks(&ctx, tracks, 0, source());
    };
    let toggle_selected_cb = Callback::new(move |id: i64| toggle_selected(id));
    let search_input = move |ev| query.set(event_target_value(&ev));

    view! {
        <div class="downloads-page">
            <h1>"已下载"</h1>
            <div class="downloads-toolbar">
                <span class="summary">
                    {move || format!(
                        "{} 首 · {} · 占用 {}",
                        items.with(Vec::len),
                        total_size.get(),
                        cache::human_bytes(usage.get()),
                    )}
                </span>
                <span class="buttons">
                    <button
                        class="button-two-tone blue"
                        disabled=move || visible.with(Vec::is_empty)
                        on:click=play_all
                    >
                        <Icon name="play" />"播放全部"
                    </button>
                    <button class="button-two-tone grey" on:click=toggle_selecting>
                        {move || if selecting.get() { "完成" } else { "多选" }}
                    </button>
                </span>
            </div>

            <TasksSection ctx />

            <Show when=move || selecting.get()>
                <div class="downloads-batch">
                    <label class="select-all">
                        <input type="checkbox" prop:checked=all_visible_selected on:change=select_all_visible />
                        <span>"全选"</span>
                    </label>
                    <span class="count">{move || format!("已选 {} 首", selected_count.get())}</span>
                    <span class="buttons">
                        <button
                            class="button-two-tone grey"
                            disabled=move || selected_count.get() == 0
                            on:click=add_selected_to_queue
                        >"添加到队列"</button>
                        <button
                            class="button-two-tone grey"
                            disabled=move || selected_count.get() == 0
                            on:click=remove_selected
                        >"删除"</button>
                    </span>
                </div>
            </Show>

            <div class="tabs-row">
                <div class="tabs">
                    {SortKey::ALL.into_iter().map(|key| {
                        let active = move || sort_key.get() == key;
                        let arrow = move || {
                            if sort_key.get() != key {
                                ""
                            } else if ascending.get() {
                                " ↑"
                            } else {
                                " ↓"
                            }
                        };
                        view! {
                            <button class="tab" class:active=active on:click=move |_| toggle_sort(key)>
                                {key.label()}{arrow}
                            </button>
                        }
                    }).collect_view()}
                </div>
                <div class="search-box">
                    <div class="container" class:active=move || search_focus.get()>
                        <Icon name="search" />
                        <div class="input">
                            <input
                                type="search"
                                placeholder=move || if search_focus.get() { "" } else { "搜索已下载的歌曲" }
                                prop:value=query
                                on:input=search_input
                                on:focus=move |_| search_focus.set(true)
                                on:blur=move |_| search_focus.set(false)
                            />
                        </div>
                    </div>
                </div>
            </div>

            <Show when=move || !loaded.get()>
                <PageLoading />
            </Show>

            <Show when=move || loaded.get() && visible.with(Vec::is_empty) && query.with(|q| q.trim().is_empty())>
                <div class="empty-view">
                    "还没有下载的歌曲。在任意歌曲上右键选择“下载”，即可离线播放。"
                </div>
            </Show>
            <Show when=move || loaded.get() && visible.with(Vec::is_empty) && !query.with(|q| q.trim().is_empty())>
                <div class="empty-view">"没有找到匹配的歌曲"</div>
            </Show>

            <div class="track-list">
                <div class="downloads-list" class:selecting=move || selecting.get()>
                    {move || {
                        // One shared queue for every row: each row plays the
                        // whole visible list starting at its own index.
                        let queue: Rc<Vec<Track>> = Rc::new(visible.with(|l| l.iter().map(|m| m.track.clone()).collect()));
                        visible
                            .get()
                            .into_iter()
                            .enumerate()
                            .map(|(index, meta)| {
                                view! {
                                    <TrackRow
                                        ctx
                                        meta
                                        index
                                        queue=queue.clone()
                                        selecting
                                        selected
                                        toggle=toggle_selected_cb
                                    />
                                }
                            })
                            .collect_view()
                    }}
                </div>
            </div>
        </div>
    }
}

/// One downloaded song, styled like the upstream playlist track row
/// (`TrackListItem.vue`). Keeps the regular track context menu, like button
/// and multi-select checkbox; extra download details sit inline with the
/// artist line so the row columns stay identical to the original design.
#[component]
fn TrackRow(
    ctx: AppCtx,
    meta: cache::SongMeta,
    index: usize,
    queue: Rc<Vec<Track>>,
    selecting: RwSignal<bool>,
    selected: RwSignal<Vec<i64>>,
    toggle: Callback<i64, ()>,
) -> impl IntoView {
    let id = meta.id;
    let track = meta.track.clone();
    let name = if track.name.is_empty() {
        meta.name.clone()
    } else {
        track.name.clone()
    };
    let artists = track.artist_refs().to_vec();
    let album_id = meta.album_id;
    let album = meta.album.clone();
    let duration = meta.duration_human();
    let quality = meta.quality_label();
    let format = meta.format.to_uppercase();
    let size = meta.size_human();
    let downloaded_at = meta.downloaded_at_human();
    let meta_title = format!("{quality} · {format} · {size} · {downloaded_at}");
    let meta_inline = format!(" · {quality} · {size} · {downloaded_at}");
    let cover = downloads::local_cover_source(album_id, track.cover_or_default(224));

    let current_id =
        Memo::new(move |_| ctx.player.get().current.as_ref().map(|t| t.id).unwrap_or(0));
    let is_playing = move || current_id.get() == id;
    let is_selected = Memo::new(move |_| selected.with(|s| s.contains(&id)));
    let likes = ctx.liked;
    let is_liked = Memo::new(move |_| likes.get().song_ids.contains(&id));
    let hover = RwSignal::new(false);

    let play = Rc::new({
        let ctx = ctx.clone();
        move || {
            player::play_tracks(&ctx, (*queue).clone(), index, source());
        }
    });
    let open_menu = Rc::new({
        let ctx = ctx.clone();
        let track = track.clone();
        move |ev: web_sys::MouseEvent| {
            ev.prevent_default();
            ev.stop_propagation();
            ctx.menu.set(Some(MenuState {
                x: ev.client_x(),
                y: ev.client_y(),
                target: MenuTarget::Track {
                    track: track.clone(),
                    context: TrackContext {
                        source_type: "downloads".to_string(),
                        ..Default::default()
                    },
                },
            }));
        }
    });
    let navigate = use_navigate();
    let go_album = {
        let navigate = navigate.clone();
        move |ev: web_sys::MouseEvent| {
            ev.stop_propagation();
            if album_id != 0 {
                navigate(&format!("/album/{album_id}"), Default::default());
            }
        }
    };
    let ctx_like = ctx;
    let like_click = {
        let ctx_like = ctx_like;
        move |ev: web_sys::MouseEvent| {
            ev.stop_propagation();
            player::toggle_like(&ctx_like, id);
        }
    };
    let remove_name = name.clone();
    let remove_click = move |ev: web_sys::MouseEvent| {
        ev.stop_propagation();
        if downloads::confirm_remove_download(&remove_name) {
            downloads::remove_download(&ctx_like, id);
        }
    };

    view! {
        <div
            class="track playlist downloads"
            class:playing=is_playing
            class:focus=move || hover.get()
            class:selected=is_selected
            on:mouseenter=move |_| hover.set(true)
            on:mouseleave=move |_| hover.set(false)
            on:dblclick={
                let play = Rc::clone(&play);
                move |_| {
                    if !selecting.get_untracked() {
                        play();
                    }
                }
            }
            on:contextmenu={
                let open_menu = Rc::clone(&open_menu);
                move |ev| open_menu(ev)
            }
        >
            <div class="select-box">
                <input
                    type="checkbox"
                    prop:checked=is_selected
                    on:click=move |ev| ev.stop_propagation()
                    on:change=move |_| toggle.run(id)
                />
            </div>
            <img
                src=move || cover.get()
                loading="lazy"
                class:hover=move || hover.get()
                on:click=go_album
                alt=""
            />
            <div class="title-and-artist">
                <div class="container">
                    <div class="title">{name}</div>
                    <div class="artist" title=meta_title.clone()>
                        <ArtistsInLine artists />
                        <span class="download-meta">{meta_inline.clone()}</span>
                    </div>
                </div>
                <div></div>
            </div>
            <div class="album">
                {if album_id != 0 {
                    view! { <A href=format!("/album/{album_id}")>{album}</A> }.into_any()
                } else {
                    view! { {album} }.into_any()
                }}
            </div>
            <div class="actions">
                <button
                    title=move || if is_liked.get() { "取消喜欢" } else { "喜欢" }
                    on:click=like_click
                >
                    <Show when=move || hover.get() && !is_liked.get()>
                        <Icon name="heart" />
                    </Show>
                    <Show when=move || is_liked.get()>
                        <Icon name="heart-solid" />
                    </Show>
                </button>
                <button title="删除下载" class="remove" on:click=remove_click>
                    <Icon name="x" />
                </button>
            </div>
            <div class="time">{duration}</div>
        </div>
    }
}
