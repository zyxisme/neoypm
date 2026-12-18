//! Global reactive application state.

use crate::{api, util};
use gloo_timers::future::TimeoutFuture;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::{Deserialize, Serialize};
use shared::{Track, UserProfile};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
pub enum PlayMode {
    #[default]
    Order,
    Loop,
    Single,
    Shuffle,
}

impl PlayMode {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Order => "顺序播放",
            Self::Loop => "列表循环",
            Self::Single => "单曲循环",
            Self::Shuffle => "随机播放",
        }
    }
    pub fn next(&self) -> Self {
        match self {
            Self::Order => Self::Loop,
            Self::Loop => Self::Single,
            Self::Single => Self::Shuffle,
            Self::Shuffle => Self::Order,
        }
    }
    pub fn icon(&self) -> &'static str {
        match self {
            Self::Order => "⇥",
            Self::Loop => "🔁",
            Self::Single => "🔂",
            Self::Shuffle => "🔀",
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
pub struct Settings {
    #[serde(default = "default_dark")]
    pub dark: bool,
    #[serde(default = "default_quality")]
    pub quality: String,
    #[serde(default = "default_volume")]
    pub volume: f64,
}

fn default_dark() -> bool {
    true
}
fn default_quality() -> String {
    "exhigh".to_string()
}
fn default_volume() -> f64 {
    0.8
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            dark: true,
            quality: default_quality(),
            volume: default_volume(),
        }
    }
}

impl Settings {
    /// Load settings, migrating the legacy YesPlayMusic `settings` object if present.
    pub fn load() -> Self {
        if let Some(raw) = util::storage_get("neoypm.settings") {
            if let Ok(s) = serde_json::from_str::<Settings>(&raw) {
                return s;
            }
        }
        let mut settings = Settings::default();
        if let Some(raw) = util::storage_get("settings") {
            if let Ok(legacy) = serde_json::from_str::<serde_json::Value>(&raw) {
                if let Some(appearance) = legacy.get("appearance").and_then(|v| v.as_str()) {
                    match appearance {
                        "dark" => settings.dark = true,
                        "light" => settings.dark = false,
                        _ => {}
                    }
                }
                if let Some(q) = legacy.get("musicQuality").and_then(|v| v.as_i64()) {
                    settings.quality = match q {
                        128000 => "standard",
                        192000 => "higher",
                        320000 => "exhigh",
                        999000 => "lossless",
                        _ => "exhigh",
                    }
                    .to_string();
                }
            }
        }
        settings.save();
        settings
    }

    pub fn save(&self) {
        if let Ok(raw) = serde_json::to_string(self) {
            util::storage_set("neoypm.settings", &raw);
        }
    }

    pub fn apply_theme(&self) {
        if let Some(window) = web_sys::window() {
            if let Some(document) = window.document() {
                if let Some(root) = document.document_element() {
                    let _ =
                        root.set_attribute("data-theme", if self.dark { "dark" } else { "light" });
                }
            }
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct PlayerUi {
    pub current: Option<Track>,
    pub queue: Vec<Track>,
    pub index: usize,
    pub playing: bool,
    pub time: f64,
    pub duration: f64,
    pub volume: f64,
    pub muted: bool,
    pub mode: PlayMode,
    pub loading: bool,
    pub show_queue: bool,
    pub show_lyrics: bool,
    pub source_label: String,
}

impl Default for PlayerUi {
    fn default() -> Self {
        Self {
            current: None,
            queue: Vec::new(),
            index: 0,
            playing: false,
            time: 0.0,
            duration: 0.0,
            volume: 0.8,
            muted: false,
            mode: PlayMode::Order,
            loading: false,
            show_queue: false,
            show_lyrics: false,
            source_label: String::new(),
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct ToastItem {
    pub id: u64,
    pub text: String,
}

#[derive(Clone)]
pub struct AppCtx {
    pub user: RwSignal<Option<UserProfile>>,
    pub player: RwSignal<PlayerUi>,
    pub settings: RwSignal<Settings>,
    pub toasts: RwSignal<Vec<ToastItem>>,
    pub lyrics: RwSignal<Vec<(f64, String)>>,
    pub liked: RwSignal<Vec<i64>>,
    pub account_ready: RwSignal<bool>,
}

static TOAST_SEQ: AtomicU64 = AtomicU64::new(1);

impl AppCtx {
    pub fn new() -> Self {
        let settings = Settings::load();
        settings.apply_theme();
        let player_ui = PlayerUi {
            volume: settings.volume,
            ..Default::default()
        };
        Self {
            user: RwSignal::new(None),
            player: RwSignal::new(player_ui),
            settings: RwSignal::new(settings),
            toasts: RwSignal::new(Vec::new()),
            lyrics: RwSignal::new(Vec::new()),
            liked: RwSignal::new(Vec::new()),
            account_ready: RwSignal::new(false),
        }
    }

    pub fn toast(&self, message: impl Into<String>) {
        let id = TOAST_SEQ.fetch_add(1, Ordering::Relaxed);
        let text = message.into();
        self.toasts.update(|list| list.push(ToastItem { id, text }));
        let toasts = self.toasts;
        spawn_local(async move {
            TimeoutFuture::new(2600).await;
            toasts.update(|list| list.retain(|t| t.id != id));
        });
    }

    pub fn is_liked(&self, id: i64) -> bool {
        self.liked.with(|l| l.contains(&id))
    }

    pub fn refresh_account(&self) {
        let ctx = self.clone();
        spawn_local(async move {
            match api::fetch_account().await {
                Ok(profile) => {
                    let logged_in = profile.is_some();
                    ctx.user.set(profile);
                    if let Some(user) = ctx.user.get_untracked() {
                        if let Ok(ids) = api::fetch_likelist(user.user_id).await {
                            ctx.liked.set(ids);
                        }
                    } else if logged_in {
                        ctx.liked.set(Vec::new());
                    }
                }
                Err(_) => {
                    ctx.user.set(None);
                }
            }
            ctx.account_ready.set(true);
        });
    }
}

pub fn format_time(seconds: f64) -> String {
    let total = seconds.max(0.0) as u64;
    format!("{:02}:{:02}", total / 60, total % 60)
}
