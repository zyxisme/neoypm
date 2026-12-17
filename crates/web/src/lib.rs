//! YesPlayMusic Rust frontend (Leptos 0.8 CSR + WASM, Chrome 99 target).

mod api;
mod components;
mod pages;
mod player;
mod store;
mod util;

use components::{LyricsOverlay, PlayerBar, QueueDrawer, Sidebar, ToastHost};
use leptos::prelude::*;
use leptos_router::components::{Route, Router, Routes};
use leptos_router::path;
use pages::*;
use store::AppCtx;

#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn main() {
    console_error_panic_hook::set_once();
    if let Some(document) = web_sys::window().and_then(|w| w.document()) {
        if let Some(splash) = document.get_element_by_id("app") {
            splash.remove();
        }
    }
    leptos::mount::mount_to_body(App);
}

#[component]
fn App() -> impl IntoView {
    let ctx = AppCtx::new();
    provide_context(ctx.clone());
    player::init_audio(&ctx);
    player::restore_player(&ctx);
    player::spawn_ticker(ctx.clone());
    ctx.refresh_account();

    let ctx_theme = ctx.clone();
    Effect::new(move |_| {
        let settings = ctx_theme.settings.get();
        settings.apply_theme();
    });

    // Persist play mode / queue changes when they happen.
    let ctx_persist = ctx.clone();
    Effect::new(move |_| {
        let _ = ctx_persist.player.get();
        let state = ctx_persist.player.get_untracked();
        let value = serde_json::json!({
            "current": state.current,
            "queue": state.queue,
            "index": state.index,
            "mode": state.mode,
        });
        util::storage_set_json("ypm.player", &value);
    });

    view! {
        <Router>
            <div class="app">
                <Sidebar />
                <main class="main">
                    <Routes fallback=NotFoundPage>
                        <Route path=path!("/") view=HomePage />
                        <Route path=path!("/explore") view=ExplorePage />
                        <Route path=path!("/search") view=SearchPage />
                        <Route path=path!("/playlist/:id") view=PlaylistPage />
                        <Route path=path!("/album/:id") view=AlbumPage />
                        <Route path=path!("/artist/:id") view=ArtistPage />
                        <Route path=path!("/library") view=LibraryPage />
                        <Route path=path!("/library/liked-songs") view=LikedSongsPage />
                        <Route path=path!("/daily") view=DailyPage />
                        <Route path=path!("/login") view=LoginPage />
                        <Route path=path!("/settings") view=SettingsPage />
                    </Routes>
                </main>
                <PlayerBar />
                <QueueDrawer />
                <LyricsOverlay />
                <ToastHost />
            </div>
        </Router>
    }
}
