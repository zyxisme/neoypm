use crate::api;
use crate::components::{CoverRow, ErrorView, PageLoading, RowItem};
use leptos::prelude::*;

#[component]
pub fn NewAlbumPage() -> impl IntoView {
    let albums = LocalResource::new(|| async { api::fetch_new_albums("EA", 100).await });
    view! {
        <div class="newAlbum">
            <h1>"新专速递"</h1>
            {move || match albums.get() {
                None => view! { <PageLoading /> }.into_any(),
                Some(Err(e)) => view! { <ErrorView message=e /> }.into_any(),
                Some(Ok(list)) => {
                    let items: Vec<RowItem> = list
                        .iter()
                        .map(|a| RowItem::album(a, "artist"))
                        .collect();
                    view! {
                        <div class="playlist-row">
                            <div class="playlists">
                                <CoverRow items=items kind="album".to_string() />
                            </div>
                        </div>
                    }.into_any()
                }
            }}
        </div>
    }
}
