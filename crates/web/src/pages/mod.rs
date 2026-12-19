mod album;
mod artist;
mod artist_mv;
mod daily;
mod downloads;
mod explore;
mod home;
mod library;
mod login;
mod mv;
mod new_album;
mod next;
mod playlist;
mod search;
mod settings;

pub use album::AlbumPage;
pub use artist::ArtistPage;
pub use artist_mv::ArtistMvPage;
pub use daily::DailyPage;
pub use downloads::DownloadsPage;
pub use explore::ExplorePage;
pub use home::HomePage;
pub use library::LibraryPage;
pub use login::{LastfmCallbackPage, LoginAccountPage, LoginPage, LoginUsernamePage};
pub use mv::MvPage;
pub use new_album::NewAlbumPage;
pub use next::NextPage;
pub use playlist::{LikedSongsPage, PlaylistPage};
pub use search::{SearchPage, SearchTypePage};
pub use settings::SettingsPage;

use leptos::prelude::*;
use leptos_router::components::A;

#[component]
pub fn NotFoundPage() -> impl IntoView {
    view! {
        <div class="not-found-page">
            <h1>"404"</h1>
            <p>"你访问的页面可能已被移除或链接有误。"</p>
            <A href="/" attr:class="button-two-tone blue">"回到首页"</A>
        </div>
    }
}
