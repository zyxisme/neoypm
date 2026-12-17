#![allow(clippy::result_large_err)]

//! NetEase Cloud Music API core: transport, signing and endpoint registry.
//!
//! Rust port of the subset of `MFC-Creations/NeteaseCloudMusicApi` required by
//! the YesPlayMusic frontend, plus room for additional endpoints.

pub mod client;
pub mod cookie;
pub mod endpoints;
pub mod params;

pub use client::{
    ApiResult, CryptoKind, NcmClient, NcmResponse, RequestOptions, generate_device_id,
};
pub use params::Params;

/// Routes (after the `/api` prefix) implemented by this build.
pub const SUPPORTED_ROUTES: &[&str] = &[
    "/album",
    "/album/detail/dynamic",
    "/album/new",
    "/album/sub",
    "/album/sublist",
    "/artist/album",
    "/artist/mv",
    "/artists",
    "/artist/sub",
    "/artist/sublist",
    "/daily_signin",
    "/fm_trash",
    "/like",
    "/likelist",
    "/login",
    "/login/cellphone",
    "/login/qr/check",
    "/login/qr/create",
    "/login/qr/key",
    "/login/refresh",
    "/logout",
    "/lyric",
    "/mv/detail",
    "/mv/sub",
    "/mv/sublist",
    "/mv/url",
    "/personal_fm",
    "/personalized",
    "/playlist/catlist",
    "/playlist/create",
    "/playlist/delete",
    "/playlist/detail",
    "/playlist/subscribe",
    "/playlist/tracks",
    "/playmode/intelligence/list",
    "/recommend/resource",
    "/recommend/songs",
    "/scrobble",
    "/search",
    "/simi/artist",
    "/simi/mv",
    "/song/detail",
    "/song/url",
    "/toplist",
    "/toplist/artist",
    "/top/playlist",
    "/top/playlist/highquality",
    "/top/song",
    "/user/account",
    "/user/cloud",
    "/user/cloud/del",
    "/user/cloud/detail",
    "/user/detail",
    "/user/playlist",
    "/user/record",
    "/banner",
    "/cloudsearch",
    "/search/hot",
    "/search/suggest",
    "/comment/music",
    "/comment/album",
    "/comment/playlist",
    "/comment/hot",
    "/comment/like",
    "/artist/detail",
    "/playlist/track/all",
    "/personalized/newsong",
    "/toplist/detail",
    "/simi/song",
    "/simi/playlist",
    "/user/subcount",
    "/user/level",
    "/user/follows",
    "/user/followeds",
    "/check/music",
    "/top/artists",
    "/top/mv",
    "/top/album",
    "/mv/first",
    "/mv/exclusive/rcmd",
    "/song/url/v1",
];

pub fn is_supported(route: &str) -> bool {
    SUPPORTED_ROUTES.contains(&route)
}
