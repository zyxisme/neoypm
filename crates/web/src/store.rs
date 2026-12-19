//! Global reactive application state, mirroring YesPlayMusic's Vuex store.

use crate::{api, util};
use gloo_timers::future::TimeoutFuture;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::{Deserialize, Serialize};
use shared::{ArtistRef, CloudTrack, Mv, PlayRecordItem, Playlist, Track, UserProfile};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
pub enum RepeatMode {
    #[default]
    Off,
    On,
    One,
}

impl RepeatMode {
    pub fn next(&self) -> Self {
        match self {
            Self::Off => Self::On,
            Self::On => Self::One,
            Self::One => Self::Off,
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize, Debug, Default)]
pub struct PlaylistSource {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub path: String,
}

#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
pub struct PlayerUi {
    #[serde(default)]
    pub current: Option<Track>,
    #[serde(default)]
    pub list: Vec<i64>,
    #[serde(default)]
    pub index: usize,
    #[serde(default)]
    pub shuffled_list: Vec<i64>,
    #[serde(default)]
    pub shuffled_index: usize,
    #[serde(default)]
    pub play_next_list: Vec<i64>,
    #[serde(default)]
    pub playing: bool,
    #[serde(default)]
    pub loading: bool,
    #[serde(default)]
    pub time: f64,
    #[serde(default)]
    pub duration: f64,
    #[serde(default = "default_volume")]
    pub volume: f64,
    #[serde(default = "default_volume")]
    pub volume_before_mute: f64,
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub repeat_mode: RepeatMode,
    #[serde(default)]
    pub shuffle: bool,
    #[serde(default)]
    pub reversed: bool,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub is_personal_fm: bool,
    #[serde(default)]
    pub playlist_source: PlaylistSource,
}

fn default_volume() -> f64 {
    1.0
}

impl Default for PlayerUi {
    fn default() -> Self {
        Self {
            current: None,
            list: Vec::new(),
            index: 0,
            shuffled_list: Vec::new(),
            shuffled_index: 0,
            play_next_list: Vec::new(),
            playing: false,
            loading: false,
            time: 0.0,
            duration: 0.0,
            volume: default_volume(),
            volume_before_mute: default_volume(),
            muted: false,
            repeat_mode: RepeatMode::Off,
            shuffle: false,
            reversed: false,
            enabled: false,
            is_personal_fm: false,
            playlist_source: PlaylistSource::default(),
        }
    }
}

impl PlayerUi {
    pub fn active_list(&self) -> &[i64] {
        if self.shuffle && !self.shuffled_list.is_empty() {
            &self.shuffled_list
        } else {
            &self.list
        }
    }

    pub fn active_index(&self) -> usize {
        if self.shuffle && !self.shuffled_list.is_empty() {
            self.shuffled_index
        } else {
            self.index
        }
    }

    pub fn set_active_index(&mut self, index: usize) {
        if self.shuffle && !self.shuffled_list.is_empty() {
            self.shuffled_index = index;
        } else {
            self.index = index;
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    #[serde(default = "default_lang")]
    pub lang: String,
    #[serde(default = "default_appearance")]
    pub appearance: String,
    #[serde(default = "default_theme_color")]
    pub theme_color: String,
    #[serde(default = "default_music_language")]
    pub music_language: String,
    #[serde(default = "default_quality")]
    pub music_quality: String,
    /// Quality used when downloading songs for offline playback.
    #[serde(default = "default_quality")]
    pub download_quality: String,
    #[serde(default = "default_lyric_font_size")]
    pub lyric_font_size: u32,
    #[serde(default = "default_true")]
    pub show_playlists_by_apple_music: bool,
    #[serde(default)]
    pub sub_title_default: bool,
    #[serde(default)]
    pub enable_reversed_mode: bool,
    #[serde(default)]
    pub nyancat_style: bool,
    #[serde(default = "default_true")]
    pub show_lyrics_translation: bool,
    #[serde(default = "default_lyrics_background")]
    pub lyrics_background: String,
    #[serde(default)]
    pub show_lyrics_time: bool,
    #[serde(default = "default_enabled_categories")]
    pub enabled_playlist_categories: Vec<String>,
    #[serde(default = "default_volume")]
    pub volume: f64,
    /// Client-side download cache (audio + metadata + lyrics in IndexedDB).
    #[serde(default = "default_true", rename = "cacheEnabled")]
    pub cache_enabled: bool,
}

fn default_lang() -> String {
    "zh-CN".to_string()
}
fn default_appearance() -> String {
    "auto".to_string()
}
fn default_theme_color() -> String {
    "default".to_string()
}
fn default_music_language() -> String {
    "all".to_string()
}
fn default_quality() -> String {
    "320000".to_string()
}
fn default_lyric_font_size() -> u32 {
    28
}
fn default_true() -> bool {
    true
}
fn default_lyrics_background() -> String {
    "on".to_string()
}
fn default_enabled_categories() -> Vec<String> {
    playlist_categories()
        .iter()
        .filter(|c| c.enabled)
        .map(|c| c.name.to_string())
        .collect()
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            lang: default_lang(),
            appearance: default_appearance(),
            theme_color: default_theme_color(),
            music_language: default_music_language(),
            music_quality: default_quality(),
            download_quality: default_quality(),
            lyric_font_size: default_lyric_font_size(),
            show_playlists_by_apple_music: true,
            sub_title_default: false,
            enable_reversed_mode: false,
            nyancat_style: false,
            show_lyrics_translation: true,
            lyrics_background: default_lyrics_background(),
            show_lyrics_time: false,
            enabled_playlist_categories: default_enabled_categories(),
            volume: default_volume(),
            cache_enabled: true,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct PlaylistCategory {
    pub name: &'static str,
    pub big_cat: &'static str,
    pub enabled: bool,
}

pub fn playlist_categories() -> &'static [PlaylistCategory] {
    &[
        PlaylistCategory {
            name: "全部",
            big_cat: "static",
            enabled: true,
        },
        PlaylistCategory {
            name: "推荐歌单",
            big_cat: "static",
            enabled: true,
        },
        PlaylistCategory {
            name: "精品歌单",
            big_cat: "static",
            enabled: true,
        },
        PlaylistCategory {
            name: "官方",
            big_cat: "static",
            enabled: true,
        },
        PlaylistCategory {
            name: "排行榜",
            big_cat: "static",
            enabled: true,
        },
        PlaylistCategory {
            name: "华语",
            big_cat: "语种",
            enabled: false,
        },
        PlaylistCategory {
            name: "欧美",
            big_cat: "语种",
            enabled: true,
        },
        PlaylistCategory {
            name: "日语",
            big_cat: "语种",
            enabled: false,
        },
        PlaylistCategory {
            name: "韩语",
            big_cat: "语种",
            enabled: false,
        },
        PlaylistCategory {
            name: "粤语",
            big_cat: "语种",
            enabled: false,
        },
        PlaylistCategory {
            name: "流行",
            big_cat: "风格",
            enabled: true,
        },
        PlaylistCategory {
            name: "摇滚",
            big_cat: "风格",
            enabled: true,
        },
        PlaylistCategory {
            name: "民谣",
            big_cat: "风格",
            enabled: false,
        },
        PlaylistCategory {
            name: "电子",
            big_cat: "风格",
            enabled: true,
        },
        PlaylistCategory {
            name: "舞曲",
            big_cat: "风格",
            enabled: false,
        },
        PlaylistCategory {
            name: "说唱",
            big_cat: "风格",
            enabled: true,
        },
        PlaylistCategory {
            name: "轻音乐",
            big_cat: "风格",
            enabled: false,
        },
        PlaylistCategory {
            name: "爵士",
            big_cat: "风格",
            enabled: false,
        },
        PlaylistCategory {
            name: "乡村",
            big_cat: "风格",
            enabled: false,
        },
        PlaylistCategory {
            name: "R&B/Soul",
            big_cat: "风格",
            enabled: false,
        },
        PlaylistCategory {
            name: "古典",
            big_cat: "风格",
            enabled: false,
        },
        PlaylistCategory {
            name: "民族",
            big_cat: "风格",
            enabled: false,
        },
        PlaylistCategory {
            name: "英伦",
            big_cat: "风格",
            enabled: false,
        },
        PlaylistCategory {
            name: "金属",
            big_cat: "风格",
            enabled: false,
        },
        PlaylistCategory {
            name: "朋克",
            big_cat: "风格",
            enabled: false,
        },
        PlaylistCategory {
            name: "蓝调",
            big_cat: "风格",
            enabled: false,
        },
        PlaylistCategory {
            name: "雷鬼",
            big_cat: "风格",
            enabled: false,
        },
        PlaylistCategory {
            name: "世界音乐",
            big_cat: "风格",
            enabled: false,
        },
        PlaylistCategory {
            name: "拉丁",
            big_cat: "风格",
            enabled: false,
        },
        PlaylistCategory {
            name: "New Age",
            big_cat: "风格",
            enabled: false,
        },
        PlaylistCategory {
            name: "古风",
            big_cat: "风格",
            enabled: false,
        },
        PlaylistCategory {
            name: "后摇",
            big_cat: "风格",
            enabled: false,
        },
        PlaylistCategory {
            name: "Bossa Nova",
            big_cat: "风格",
            enabled: false,
        },
        PlaylistCategory {
            name: "清晨",
            big_cat: "场景",
            enabled: false,
        },
        PlaylistCategory {
            name: "夜晚",
            big_cat: "场景",
            enabled: false,
        },
        PlaylistCategory {
            name: "学习",
            big_cat: "场景",
            enabled: false,
        },
        PlaylistCategory {
            name: "工作",
            big_cat: "场景",
            enabled: false,
        },
        PlaylistCategory {
            name: "午休",
            big_cat: "场景",
            enabled: false,
        },
        PlaylistCategory {
            name: "下午茶",
            big_cat: "场景",
            enabled: false,
        },
        PlaylistCategory {
            name: "地铁",
            big_cat: "场景",
            enabled: false,
        },
        PlaylistCategory {
            name: "驾车",
            big_cat: "场景",
            enabled: false,
        },
        PlaylistCategory {
            name: "运动",
            big_cat: "场景",
            enabled: false,
        },
        PlaylistCategory {
            name: "旅行",
            big_cat: "场景",
            enabled: false,
        },
        PlaylistCategory {
            name: "散步",
            big_cat: "场景",
            enabled: false,
        },
        PlaylistCategory {
            name: "酒吧",
            big_cat: "场景",
            enabled: false,
        },
        PlaylistCategory {
            name: "怀旧",
            big_cat: "情感",
            enabled: false,
        },
        PlaylistCategory {
            name: "清新",
            big_cat: "情感",
            enabled: false,
        },
        PlaylistCategory {
            name: "浪漫",
            big_cat: "情感",
            enabled: false,
        },
        PlaylistCategory {
            name: "伤感",
            big_cat: "情感",
            enabled: false,
        },
        PlaylistCategory {
            name: "治愈",
            big_cat: "情感",
            enabled: false,
        },
        PlaylistCategory {
            name: "放松",
            big_cat: "情感",
            enabled: false,
        },
        PlaylistCategory {
            name: "孤独",
            big_cat: "情感",
            enabled: false,
        },
        PlaylistCategory {
            name: "感动",
            big_cat: "情感",
            enabled: false,
        },
        PlaylistCategory {
            name: "兴奋",
            big_cat: "情感",
            enabled: false,
        },
        PlaylistCategory {
            name: "快乐",
            big_cat: "情感",
            enabled: false,
        },
        PlaylistCategory {
            name: "安静",
            big_cat: "情感",
            enabled: false,
        },
        PlaylistCategory {
            name: "思念",
            big_cat: "情感",
            enabled: false,
        },
        PlaylistCategory {
            name: "综艺",
            big_cat: "主题",
            enabled: false,
        },
        PlaylistCategory {
            name: "影视原声",
            big_cat: "主题",
            enabled: false,
        },
        PlaylistCategory {
            name: "ACG",
            big_cat: "主题",
            enabled: true,
        },
        PlaylistCategory {
            name: "儿童",
            big_cat: "主题",
            enabled: false,
        },
        PlaylistCategory {
            name: "校园",
            big_cat: "主题",
            enabled: false,
        },
        PlaylistCategory {
            name: "游戏",
            big_cat: "主题",
            enabled: false,
        },
        PlaylistCategory {
            name: "70后",
            big_cat: "主题",
            enabled: false,
        },
        PlaylistCategory {
            name: "80后",
            big_cat: "主题",
            enabled: false,
        },
        PlaylistCategory {
            name: "90后",
            big_cat: "主题",
            enabled: false,
        },
        PlaylistCategory {
            name: "网络歌曲",
            big_cat: "主题",
            enabled: false,
        },
        PlaylistCategory {
            name: "KTV",
            big_cat: "主题",
            enabled: false,
        },
        PlaylistCategory {
            name: "经典",
            big_cat: "主题",
            enabled: false,
        },
        PlaylistCategory {
            name: "翻唱",
            big_cat: "主题",
            enabled: false,
        },
        PlaylistCategory {
            name: "吉他",
            big_cat: "主题",
            enabled: false,
        },
        PlaylistCategory {
            name: "钢琴",
            big_cat: "主题",
            enabled: false,
        },
        PlaylistCategory {
            name: "器乐",
            big_cat: "主题",
            enabled: false,
        },
        PlaylistCategory {
            name: "榜单",
            big_cat: "主题",
            enabled: false,
        },
        PlaylistCategory {
            name: "00后",
            big_cat: "主题",
            enabled: false,
        },
    ]
}

impl Settings {
    /// Load settings, migrating legacy YesPlayMusic and earlier NeoYPM objects.
    pub fn load() -> Self {
        let raw = util::storage_get("settings").or_else(|| util::storage_get("neoypm.settings"));
        let mut settings = Settings::default();
        if let Some(raw) = raw {
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(&raw) {
                if let Ok(parsed) = serde_json::from_value::<Settings>(value.clone()) {
                    settings = parsed;
                }
                // Legacy/current NeoYPM fields
                if let Some(dark) = value.get("dark").and_then(|v| v.as_bool()) {
                    if value.get("appearance").is_none() {
                        settings.appearance = if dark { "dark" } else { "light" }.to_string();
                    }
                }
                if let Some(q) = value.get("quality").and_then(|v| v.as_str()) {
                    if value.get("musicQuality").is_none() {
                        settings.music_quality = match q {
                            "standard" => "128000".to_string(),
                            "higher" => "192000".to_string(),
                            "exhigh" => "320000".to_string(),
                            "lossless" => "flac".to_string(),
                            other => other.to_string(),
                        };
                    }
                }
                // Upstream numeric musicQuality
                if let Some(q) = value.get("musicQuality").and_then(|v| v.as_i64()) {
                    settings.music_quality = q.to_string();
                } else if let Some(q) = value.get("musicQuality").and_then(|v| v.as_str()) {
                    settings.music_quality = q.to_string();
                }
                // Older settings only stored the playback quality; use it as
                // the initial download quality so existing users keep their
                // previous behaviour until they change it explicitly.
                if value.get("downloadQuality").is_none() {
                    settings.download_quality = settings.music_quality.clone();
                }
                if let Some(q) = value.get("downloadQuality").and_then(|v| v.as_i64()) {
                    settings.download_quality = q.to_string();
                } else if let Some(q) = value.get("downloadQuality").and_then(|v| v.as_str()) {
                    settings.download_quality = q.to_string();
                }
                if let Some(v) = value.get("lyricsBackground") {
                    settings.lyrics_background = match v {
                        serde_json::Value::Bool(true) => "on".to_string(),
                        serde_json::Value::Bool(false) => "off".to_string(),
                        serde_json::Value::String(s) => s.clone(),
                        _ => settings.lyrics_background,
                    };
                }
                if let Some(v) = value.get("lyricFontSize").and_then(|v| v.as_u64()) {
                    settings.lyric_font_size = v as u32;
                }
                if let Some(v) = value.get("showLyricsTranslation").and_then(|v| v.as_bool()) {
                    settings.show_lyrics_translation = v;
                }
                if let Some(v) = value.get("showLyricsTime").and_then(|v| v.as_bool()) {
                    settings.show_lyrics_time = v;
                }
                if let Some(v) = value
                    .get("showPlaylistsByAppleMusic")
                    .and_then(|v| v.as_bool())
                {
                    settings.show_playlists_by_apple_music = v;
                }
                if let Some(v) = value.get("subTitleDefault").and_then(|v| v.as_bool()) {
                    settings.sub_title_default = v;
                }
                if let Some(v) = value.get("enableReversedMode").and_then(|v| v.as_bool()) {
                    settings.enable_reversed_mode = v;
                }
                if let Some(v) = value.get("nyancatStyle").and_then(|v| v.as_bool()) {
                    settings.nyancat_style = v;
                }
                if let Some(v) = value.get("musicLanguage").and_then(|v| v.as_str()) {
                    settings.music_language = v.to_string();
                }
                if let Some(v) = value.get("themeColor").and_then(|v| v.as_str()) {
                    settings.theme_color = v.to_string();
                }
                if let Some(v) = value.get("lang").and_then(|v| v.as_str()) {
                    settings.lang = v.to_string();
                }
                if let Some(v) = value.get("volume").and_then(|v| v.as_f64()) {
                    settings.volume = v;
                }
                if let Some(arr) = value
                    .get("enabledPlaylistCategories")
                    .and_then(|v| v.as_array())
                {
                    let list: Vec<String> = arr
                        .iter()
                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                        .collect();
                    if !list.is_empty() {
                        settings.enabled_playlist_categories = list;
                    }
                }
            }
        }
        settings.apply_theme();
        settings.save();
        settings
    }

    pub fn save(&self) {
        if let Ok(raw) = serde_json::to_string(self) {
            util::storage_set("settings", &raw);
            util::storage_set("neoypm.settings", &raw);
        }
    }

    pub fn resolved_appearance(&self) -> &'static str {
        match self.appearance.as_str() {
            "light" => "light",
            "dark" => "dark",
            _ => {
                let prefers_dark = web_sys::window()
                    .and_then(|w| w.match_media("(prefers-color-scheme: dark)").ok().flatten())
                    .map(|m| m.matches())
                    .unwrap_or(false);
                if prefers_dark { "dark" } else { "light" }
            }
        }
    }

    pub fn apply_theme(&self) {
        let Some(window) = web_sys::window() else {
            return;
        };
        let Some(document) = window.document() else {
            return;
        };
        let dark = self.resolved_appearance() == "dark";
        if let Some(body) = document.body() {
            let _ = body.set_attribute("data-theme", if dark { "dark" } else { "light" });
            if let Some(root) = document.document_element() {
                let _ = root.set_attribute("data-theme", if dark { "dark" } else { "light" });
            }
            let (primary, primary_bg, primary_bg_t, primary_gradient) =
                theme_preset(&self.theme_color, dark);
            let style = body.style();
            let _ = style.set_property("--color-primary", primary);
            let _ = style.set_property("--color-primary-bg", primary_bg);
            let _ = style.set_property("--color-primary-bg-for-transparent", primary_bg_t);
            let _ = style.set_property("--color-primary-gradient", primary_gradient);
            // Theme colors used by CSS variable presets.
            let _ = style.set_property("-webkit-tap-highlight-color", "transparent");
        }
        if let Some(meta) = document
            .query_selector("meta[name=theme-color]")
            .ok()
            .flatten()
        {
            let _ = meta.set_attribute("content", if dark { "#222" } else { "#fff" });
        }
    }

    pub fn quality_br(&self) -> &'static str {
        util::quality_br(&self.music_quality)
    }

    pub fn download_quality_br(&self) -> &'static str {
        util::quality_br(&self.download_quality)
    }
}

fn theme_preset(
    theme: &str,
    dark: bool,
) -> (&'static str, &'static str, &'static str, &'static str) {
    match (theme, dark) {
        ("sunset", false) => (
            "#dd2476",
            "#ffe1ed",
            "rgba(221, 36, 118, 0.2)",
            "linear-gradient(135deg, #ff512f 0%, #dd2476 100%)",
        ),
        ("sunset", true) => (
            "#ff6fa5",
            "#3d182b",
            "rgba(255, 111, 165, 0.24)",
            "linear-gradient(135deg, #ff512f 0%, #dd2476 100%)",
        ),
        ("ocean", false) => (
            "#0072ff",
            "#e0f2ff",
            "rgba(0, 114, 255, 0.18)",
            "linear-gradient(135deg, #00c6ff 0%, #0072ff 100%)",
        ),
        ("ocean", true) => (
            "#5aa2ff",
            "#15233a",
            "rgba(90, 162, 255, 0.24)",
            "linear-gradient(135deg, #00c6ff 0%, #0072ff 100%)",
        ),
        ("forest", false) => (
            "#56ab2f",
            "#e6f7da",
            "rgba(86, 171, 47, 0.18)",
            "linear-gradient(135deg, #56ab2f 0%, #a8e063 100%)",
        ),
        ("forest", true) => (
            "#7cd957",
            "#1b3020",
            "rgba(124, 217, 87, 0.24)",
            "linear-gradient(135deg, #56ab2f 0%, #a8e063 100%)",
        ),
        (_, false) => ("#335eea", "#eaeffd", "rgba(189, 207, 255, 0.28)", "#335eea"),
        (_, true) => ("#335eea", "#bbcdff", "rgba(255, 255, 255, 0.12)", "#335eea"),
    }
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct LikedState {
    pub song_ids: Vec<i64>,
    pub songs_with_details: Vec<Track>,
    pub playlists: Vec<Playlist>,
    pub liked_playlist_id: i64,
    pub albums: Vec<shared::Album>,
    pub artists: Vec<ArtistRef>,
    pub mvs: Vec<Mv>,
    pub cloud: Vec<CloudTrack>,
    pub play_history_week: Vec<PlayRecordItem>,
    pub play_history_all: Vec<PlayRecordItem>,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct LyricState {
    pub lrc: String,
    pub tlyric: String,
    pub romalrc: String,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Modals {
    pub add_track_playlist_show: bool,
    pub add_track_id: i64,
    pub new_playlist_show: bool,
    pub after_create_add_track_id: i64,
}

#[derive(Clone, PartialEq, Debug)]
pub struct MenuState {
    pub x: i32,
    pub y: i32,
    pub target: MenuTarget,
}

#[derive(Clone, PartialEq, Debug)]
pub enum MenuTarget {
    Navbar,
    Track {
        track: Track,
        context: TrackContext,
    },
    Playlist {
        id: i64,
        name: String,
        subscribed: bool,
        is_own: bool,
    },
    Album {
        id: i64,
        subscribed: bool,
    },
    Artist {
        id: i64,
    },
    Mv {
        id: i64,
    },
    Lyric {
        text: String,
        translation: String,
    },
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct TrackContext {
    pub source_type: String,
    pub playlist_id: i64,
    pub album_artist: String,
    pub removable_playlist: bool,
    pub removable_cloud: bool,
    pub queue_index: Option<usize>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct ToastItem {
    pub id: u64,
    pub text: String,
}

#[derive(Clone, Copy)]
pub struct AppCtx {
    pub user: RwSignal<Option<UserProfile>>,
    pub login_mode: RwSignal<Option<String>>,
    pub account_ready: RwSignal<bool>,
    pub player: RwSignal<PlayerUi>,
    pub settings: RwSignal<Settings>,
    pub toasts: RwSignal<Vec<ToastItem>>,
    pub lyrics: RwSignal<LyricState>,
    pub liked: RwSignal<LikedState>,
    pub daily_tracks: RwSignal<Vec<Track>>,
    pub personal_fm: RwSignal<Vec<Track>>,
    pub modals: RwSignal<Modals>,
    pub menu: RwSignal<Option<MenuState>>,
    pub show_lyrics: RwSignal<bool>,
    pub reload_bump: RwSignal<u32>,
    /// Songs currently being downloaded (progress for the settings manager).
    pub download_tasks: RwSignal<Vec<crate::downloads::DownloadTask>>,
    /// IDs of fully downloaded songs, mirrored from IndexedDB at startup.
    pub downloaded_ids: RwSignal<Vec<i64>>,
}

static TOAST_SEQ: AtomicU64 = AtomicU64::new(1);

impl AppCtx {
    pub fn new() -> Self {
        let settings = Settings::load();
        let mut player_ui = PlayerUi::default();
        player_ui.volume = settings.volume;
        let (user, login_mode, liked_playlist_id) = load_persisted_data();
        let liked = LikedState {
            liked_playlist_id,
            ..Default::default()
        };
        Self {
            user: RwSignal::new(user),
            login_mode: RwSignal::new(login_mode),
            account_ready: RwSignal::new(false),
            player: RwSignal::new(player_ui),
            settings: RwSignal::new(settings),
            toasts: RwSignal::new(Vec::new()),
            lyrics: RwSignal::new(LyricState::default()),
            liked: RwSignal::new(liked),
            daily_tracks: RwSignal::new(Vec::new()),
            personal_fm: RwSignal::new(Vec::new()),
            modals: RwSignal::new(Modals::default()),
            menu: RwSignal::new(None),
            show_lyrics: RwSignal::new(false),
            reload_bump: RwSignal::new(0),
            download_tasks: RwSignal::new(Vec::new()),
            downloaded_ids: RwSignal::new(Vec::new()),
        }
    }

    /// True when the song's audio is stored locally in IndexedDB.
    pub fn is_downloaded(&self, id: i64) -> bool {
        self.downloaded_ids
            .with(|list| list.binary_search(&id).is_ok())
    }

    /// Refresh the downloaded-id index from IndexedDB (sorted for bsearch).
    pub fn refresh_downloaded_ids(&self) {
        let ctx = self.clone();
        spawn_local(async move {
            let ids = match crate::cache::list_downloads().await {
                Ok(list) => {
                    let mut ids: Vec<i64> = list.iter().map(|m| m.id).collect();
                    ids.sort_unstable();
                    ids
                }
                Err(_) => Vec::new(),
            };
            ctx.downloaded_ids.set(ids);
        });
    }

    pub fn toast(&self, message: impl Into<String>) {
        let id = TOAST_SEQ.fetch_add(1, Ordering::Relaxed);
        let text = message.into();
        self.toasts.update(|list| list.push(ToastItem { id, text }));
        let toasts = self.toasts;
        spawn_local(async move {
            TimeoutFuture::new(3200).await;
            toasts.update(|list| list.retain(|t| t.id != id));
        });
    }

    pub fn is_liked(&self, id: i64) -> bool {
        self.liked.with(|l| l.song_ids.contains(&id))
    }

    pub fn is_account_logged_in(&self) -> bool {
        self.user.get_untracked().is_some()
            && self.login_mode.get_untracked().as_deref() == Some("account")
    }

    pub fn is_vip(&self) -> bool {
        self.user
            .get_untracked()
            .and_then(|u| u.vip_type)
            .map(|v| v != 0)
            .unwrap_or(false)
    }

    pub fn persist_data(&self) {
        let value = serde_json::json!({
            "user": self.user.get_untracked(),
            "loginMode": self.login_mode.get_untracked(),
            "likedSongPlaylistID": self.liked.get_untracked().liked_playlist_id,
        });
        util::storage_set("data", &value.to_string());
    }

    pub fn refresh_account(&self) {
        let ctx = self.clone();
        spawn_local(async move {
            match api::fetch_account().await {
                Ok(Some(profile)) => ctx.apply_account(profile),
                Ok(None) => {
                    if ctx.login_mode.get_untracked().as_deref() != Some("username") {
                        ctx.user.set(None);
                        ctx.login_mode.set(None);
                        ctx.persist_data();
                    } else {
                        ctx.refresh_likelist();
                    }
                    ctx.load_daily_tracks();
                }
                Err(_) => {
                    // A transient failure (offline, upstream hiccup) must not
                    // clear a session the user just signed into. Keep the
                    // persisted state so a later refresh can confirm it.
                    if ctx.login_mode.get_untracked().as_deref() == Some("username") {
                        ctx.refresh_likelist();
                    }
                }
            }
            ctx.account_ready.set(true);
            ctx.refresh_personal_fm();
        });
    }

    /// Adopt a profile that NetEase just confirmed for this session.
    pub fn apply_account(&self, profile: UserProfile) {
        self.user.set(Some(profile));
        self.login_mode.set(Some("account".to_string()));
        self.persist_data();
        self.reload_bump.update(|n| *n += 1);
        self.refresh_likelist();
        // Load daily songs for the home card.
        self.load_daily_tracks();
        self.account_ready.set(true);
    }

    /// Complete a password login: establish the session from the login
    /// response without depending on a second `/user/account` round trip.
    pub async fn finish_login(&self, success: api::LoginSuccess) -> Result<(), String> {
        let profile = api::establish_login(success).await?;
        self.apply_account(profile);
        Ok(())
    }

    pub fn refresh_likelist(&self) {
        let ctx = self.clone();
        spawn_local(async move {
            let Some(profile) = ctx.user.get_untracked() else {
                return;
            };
            if let Ok(ids) = api::fetch_likelist(profile.user_id).await {
                ctx.liked.update(|l| l.song_ids = ids);
            }
        });
    }

    pub fn load_daily_tracks(&self) {
        if !self.is_account_logged_in() {
            return;
        }
        let ctx = self.clone();
        spawn_local(async move {
            if let Ok(tracks) = api::fetch_daily_songs().await {
                ctx.daily_tracks.set(tracks);
            }
        });
    }

    pub fn refresh_personal_fm(&self) {
        let ctx = self.clone();
        spawn_local(async move {
            if let Ok(tracks) = api::fetch_personal_fm().await {
                ctx.personal_fm.set(tracks);
            }
        });
    }

    pub fn enter_username_mode(&self, profile: UserProfile) {
        self.user.set(Some(profile));
        self.login_mode.set(Some("username".to_string()));
        self.persist_data();
        self.refresh_likelist();
    }

    pub fn clear_login(&self) {
        self.user.set(None);
        self.login_mode.set(None);
        self.liked.update(|l| {
            l.song_ids.clear();
            l.songs_with_details.clear();
            l.playlists.clear();
            l.liked_playlist_id = 0;
            l.albums.clear();
            l.artists.clear();
            l.mvs.clear();
            l.cloud.clear();
            l.play_history_week.clear();
            l.play_history_all.clear();
        });
        self.daily_tracks.set(Vec::new());
        self.persist_data();
    }

    pub fn close_menu(&self) {
        self.menu.set(None);
    }
}

fn load_persisted_data() -> (Option<UserProfile>, Option<String>, i64) {
    let raw = util::storage_get("data");
    let Some(raw) = raw else {
        return (None, None, 0);
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return (None, None, 0);
    };
    let user = value
        .get("user")
        .cloned()
        .filter(|v| !v.is_null())
        .and_then(|v| serde_json::from_value::<UserProfile>(v).ok())
        .filter(|u| u.user_id != 0);
    let login_mode = value
        .get("loginMode")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let liked_playlist_id = value
        .get("likedSongPlaylistID")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    (user, login_mode, liked_playlist_id)
}
