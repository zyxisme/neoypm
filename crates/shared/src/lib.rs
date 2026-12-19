//! Shared serde models between the API server and the WASM frontend.
//! NetEase returns several slightly different track shapes; the models below
//! accept all of them and expose normalized accessors.

use serde::{Deserialize, Deserializer, Serialize};

/// NetEase sometimes returns integer counts as JSON floats (e.g. 31982844.0)
/// or strings; accept all of them.
pub fn de_opt_i64<'de, D>(deserializer: D) -> Result<Option<i64>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(match value {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::Number(n)) => {
            n.as_i64().or_else(|| n.as_f64().map(|f| f.round() as i64))
        }
        Some(serde_json::Value::String(s)) => s
            .trim()
            .parse::<i64>()
            .ok()
            .or_else(|| s.trim().parse::<f64>().ok().map(|f| f.round() as i64)),
        _ => None,
    })
}

/// Treat `null` as an empty list (NetEase uses null for absent collections).
pub fn de_vec_default<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Option::<Vec<T>>::deserialize(deserializer)?.unwrap_or_default())
}

pub fn de_i64_default<'de, D>(deserializer: D) -> Result<i64, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(de_opt_i64(deserializer)?.unwrap_or(0))
}

/// Accept arrays, a single string, or empty/null for string lists
/// (NetEase returns `trans: ""` for some artists).
pub fn de_string_vec<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(match value {
        Some(serde_json::Value::Array(items)) => items
            .into_iter()
            .filter_map(|v| v.as_str().map(|s| s.to_string()))
            .filter(|s| !s.is_empty())
            .collect(),
        Some(serde_json::Value::String(s)) if !s.trim().is_empty() => vec![s],
        _ => Vec::new(),
    })
}

pub fn de_bool_default<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(match value {
        None | Some(serde_json::Value::Null) => false,
        Some(serde_json::Value::Bool(b)) => b,
        Some(serde_json::Value::Number(n)) => n.as_i64().unwrap_or(0) != 0,
        Some(serde_json::Value::String(s)) => s == "true" || s == "1",
        _ => false,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiError {
    pub code: i64,
    pub msg: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ArtistRef {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default, rename = "picUrl")]
    pub pic_url: Option<String>,
    #[serde(default, rename = "img1v1Url")]
    pub img1v1_url: Option<String>,
    #[serde(default, rename = "briefDesc")]
    pub brief_desc: Option<String>,
    #[serde(default, rename = "musicSize", deserialize_with = "de_opt_i64")]
    pub music_size: Option<i64>,
    #[serde(default, rename = "albumSize", deserialize_with = "de_opt_i64")]
    pub album_size: Option<i64>,
    #[serde(default, rename = "mvSize", deserialize_with = "de_opt_i64")]
    pub mv_size: Option<i64>,
    #[serde(default, deserialize_with = "de_bool_default")]
    pub followed: bool,
    #[serde(default, deserialize_with = "de_string_vec")]
    pub alias: Vec<String>,
    #[serde(default, deserialize_with = "de_string_vec")]
    pub trans: Vec<String>,
}

impl ArtistRef {
    /// Best square avatar URL for an artist (NetEase mixes picUrl and img1v1Url).
    pub fn image(&self, size: u32) -> String {
        let url = self
            .img1v1_url
            .as_deref()
            .filter(|s| !s.is_empty())
            .or(self.pic_url.as_deref())
            .unwrap_or("");
        if url.is_empty() {
            return String::new();
        }
        // Special placeholder returned by NetEase for artists without avatar.
        if url.ends_with("5639395138885805.jpg") {
            return "https://p2.music.126.net/VnZiScyynLG7atLIZ2YPkw==/18686200114669622.jpg?param=512y512"
                .to_string();
        }
        thumb(&url.replace("http://", "https://"), size)
    }

    pub fn brief_desc(&self) -> String {
        self.brief_desc.clone().unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct AlbumRef {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default, rename = "picUrl")]
    pub pic_url: Option<String>,
    #[serde(default)]
    pub pic: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Privilege {
    #[serde(default, deserialize_with = "de_i64_default")]
    pub id: i64,
    #[serde(default, deserialize_with = "de_i64_default")]
    pub pl: i64,
    #[serde(default, deserialize_with = "de_i64_default")]
    pub fee: i64,
    #[serde(default, deserialize_with = "de_i64_default")]
    pub st: i64,
    #[serde(default, deserialize_with = "de_i64_default")]
    pub cs: i64,
    #[serde(default, deserialize_with = "de_i64_default")]
    pub maxbr: i64,
    #[serde(default, deserialize_with = "de_i64_default")]
    pub fl: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Track {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default, deserialize_with = "de_vec_default")]
    pub ar: Vec<ArtistRef>,
    #[serde(default, deserialize_with = "de_vec_default")]
    pub artists: Vec<ArtistRef>,
    #[serde(default)]
    pub al: Option<AlbumRef>,
    #[serde(default)]
    pub album: Option<AlbumRef>,
    #[serde(default, deserialize_with = "de_opt_i64")]
    pub dt: Option<i64>,
    #[serde(default, deserialize_with = "de_opt_i64")]
    pub duration: Option<i64>,
    #[serde(default, deserialize_with = "de_i64_default")]
    pub fee: i64,
    #[serde(default, deserialize_with = "de_i64_default")]
    pub mv: i64,
    #[serde(default)]
    pub no: i32,
    #[serde(default, rename = "alia", deserialize_with = "de_string_vec")]
    pub alias: Vec<String>,
    #[serde(default, deserialize_with = "de_string_vec")]
    pub tns: Vec<String>,
    #[serde(default, deserialize_with = "de_opt_i64")]
    pub cd: Option<i64>,
    #[serde(default, deserialize_with = "de_opt_i64")]
    pub mark: Option<i64>,
    #[serde(default)]
    pub privilege: Option<Privilege>,
    #[serde(default)]
    pub playable: Option<bool>,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub pc: Option<serde_json::Value>,
    #[serde(default, rename = "songId")]
    pub song_id: Option<i64>,
    #[serde(default, rename = "playCount")]
    pub play_count: Option<i64>,
}

impl Track {
    pub fn artist_refs(&self) -> &[ArtistRef] {
        if !self.ar.is_empty() {
            &self.ar
        } else {
            &self.artists
        }
    }

    pub fn artist_names(&self) -> String {
        let names: Vec<String> = self
            .artist_refs()
            .iter()
            .map(|a| a.name.clone())
            .filter(|n| !n.is_empty())
            .collect();
        if names.is_empty() {
            "未知歌手".to_string()
        } else {
            names.join(" / ")
        }
    }

    pub fn artist_ids(&self) -> Vec<i64> {
        self.artist_refs().iter().map(|a| a.id).collect()
    }

    pub fn album_ref(&self) -> Option<&AlbumRef> {
        self.al.as_ref().or(self.album.as_ref())
    }

    pub fn album_name(&self) -> String {
        self.album_ref()
            .map(|a| a.name.clone())
            .unwrap_or_else(|| "未知专辑".to_string())
    }

    pub fn album_id(&self) -> i64 {
        self.album_ref().map(|a| a.id).unwrap_or(0)
    }

    pub fn cover(&self, size: u32) -> String {
        let url = self
            .album_ref()
            .and_then(|a| a.pic_url.clone())
            .unwrap_or_default();
        thumb(&url.replace("http://", "https://"), size)
    }

    pub fn cover_or_default(&self, size: u32) -> String {
        let cover = self.cover(size);
        if cover.is_empty() {
            default_cover(size)
        } else {
            cover
        }
    }

    pub fn duration_ms(&self) -> i64 {
        self.dt.or(self.duration).unwrap_or(0)
    }

    pub fn explicit(&self) -> bool {
        self.mark
            .map(|m| (m & 1_048_576) == 1_048_576)
            .unwrap_or(false)
    }

    pub fn sub_title(&self, prefer_alias: bool) -> String {
        let tn = self.tns.first().filter(|t| **t != self.name).cloned();
        if prefer_alias {
            self.alias.first().cloned().or(tn).unwrap_or_default()
        } else {
            tn.or_else(|| self.alias.first().cloned())
                .unwrap_or_default()
        }
    }

    pub fn fee_type(&self) -> i64 {
        if self.fee != 0 {
            self.fee
        } else {
            self.privilege.as_ref().map(|p| p.fee).unwrap_or(0)
        }
    }

    /// Mirrors YesPlayMusic's playability heuristic for greyed-out songs.
    pub fn is_playable(&self, logged_in: bool, vip: bool) -> bool {
        if let Some(p) = &self.privilege {
            if p.pl > 0 {
                return true;
            }
            if logged_in && p.cs > 0 {
                return true;
            }
            if p.st < 0 && logged_in {
                return false;
            }
        }
        if let Some(true) = self.playable {
            return true;
        }
        let fee = self.fee_type();
        if fee == 1 || fee == 4 {
            return logged_in && vip && fee == 1;
        }
        if self.privilege.is_none() && self.playable.is_none() {
            return true;
        }
        true
    }

    pub fn unplayable_reason(&self) -> &'static str {
        let fee = self.fee_type();
        if fee == 1 {
            "VIP Only"
        } else if fee == 4 {
            "付费专辑"
        } else if self.privilege.as_ref().map(|p| p.st < 0).unwrap_or(false)
            && self.reason.as_deref() != Some("无版权")
        {
            "已下架"
        } else {
            "无版权"
        }
    }

    pub fn plays_placeholder(&self) -> bool {
        self.id == 0
    }
}

/// Add NetEase image resize parameters when the URL points at their CDN.
pub fn thumb(url: &str, size: u32) -> String {
    if url.is_empty() {
        return String::new();
    }
    if url.contains("music.126.net") && !url.contains("param=") {
        if url.contains('?') {
            format!("{url}&param={size}y{size}")
        } else {
            format!("{url}?param={size}y{size}")
        }
    } else {
        url.to_string()
    }
}

pub fn default_cover(size: u32) -> String {
    format!(
        "https://p2.music.126.net/UeTuwE7pvjBpypWLudqukA==/3132508627578625.jpg?param={size}y{size}"
    )
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct TrackIdRef {
    #[serde(default)]
    pub id: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Playlist {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default, rename = "coverImgUrl")]
    pub cover_img_url: Option<String>,
    #[serde(default)]
    pub cover_url: Option<String>,
    #[serde(default, rename = "picUrl")]
    pub pic_url: Option<String>,
    #[serde(default, rename = "trackCount", deserialize_with = "de_opt_i64")]
    pub track_count: Option<i64>,
    #[serde(default, rename = "playCount", deserialize_with = "de_opt_i64")]
    pub play_count: Option<i64>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub creator: Option<UserProfile>,
    #[serde(default, deserialize_with = "de_vec_default")]
    pub tracks: Vec<Track>,
    #[serde(default, rename = "trackIds", deserialize_with = "de_vec_default")]
    pub track_ids: Vec<TrackIdRef>,
    #[serde(default, rename = "updateTime", deserialize_with = "de_opt_i64")]
    pub update_time: Option<i64>,
    #[serde(default, deserialize_with = "de_bool_default")]
    pub subscribed: bool,
    #[serde(default, deserialize_with = "de_opt_i64")]
    pub privacy: Option<i64>,
    #[serde(default)]
    pub copywriter: Option<String>,
    #[serde(default, rename = "updateFrequency")]
    pub update_frequency: Option<String>,
    #[serde(default)]
    pub special_type: Option<i64>,
    #[serde(default, rename = "englishTitle")]
    pub english_title: Option<String>,
    #[serde(default, deserialize_with = "de_bool_default")]
    pub high_quality: bool,
}

impl Playlist {
    pub fn cover(&self, size: u32) -> String {
        let url = self
            .cover_img_url
            .clone()
            .or_else(|| self.pic_url.clone())
            .or_else(|| self.cover_url.clone())
            .unwrap_or_default();
        thumb(&url.replace("http://", "https://"), size)
    }

    pub fn cover_or_default(&self, size: u32) -> String {
        let cover = self.cover(size);
        if cover.is_empty() {
            default_cover(size)
        } else {
            cover
        }
    }

    pub fn count(&self) -> i64 {
        self.track_count.unwrap_or(self.tracks.len() as i64)
    }

    pub fn plays(&self) -> i64 {
        self.play_count.unwrap_or(0)
    }

    pub fn creator_name(&self) -> String {
        self.creator
            .as_ref()
            .map(|c| c.nickname.clone())
            .unwrap_or_default()
    }

    pub fn creator_id(&self) -> i64 {
        self.creator.as_ref().map(|c| c.user_id).unwrap_or(0)
    }

    pub fn is_private(&self) -> bool {
        self.privacy == Some(10)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct UserProfile {
    #[serde(default, rename = "userId", deserialize_with = "de_i64_default")]
    pub user_id: i64,
    #[serde(default)]
    pub nickname: String,
    #[serde(default, rename = "avatarUrl")]
    pub avatar_url: String,
    #[serde(default)]
    pub signature: Option<String>,
    #[serde(default, rename = "vipType", deserialize_with = "de_opt_i64")]
    pub vip_type: Option<i64>,
    #[serde(default)]
    pub gender: Option<i64>,
    #[serde(default)]
    pub province: Option<i64>,
    #[serde(default)]
    pub city: Option<i64>,
}

impl UserProfile {
    pub fn avatar(&self, size: u32) -> String {
        if self.avatar_url.is_empty() {
            "http://s4.music.126.net/style/web2/img/default/default_avatar.jpg?param=60y60"
                .to_string()
        } else {
            thumb(&self.avatar_url.replace("http://", "https://"), size)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Album {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default, rename = "picUrl")]
    pub pic_url: Option<String>,
    #[serde(default, rename = "publishTime", deserialize_with = "de_opt_i64")]
    pub publish_time: Option<i64>,
    #[serde(default)]
    pub artist: Option<ArtistRef>,
    #[serde(default, deserialize_with = "de_vec_default")]
    pub artists: Vec<ArtistRef>,
    #[serde(default, deserialize_with = "de_vec_default")]
    pub songs: Vec<Track>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub company: Option<String>,
    #[serde(default, rename = "type")]
    pub kind: String,
    #[serde(default, deserialize_with = "de_opt_i64")]
    pub size: Option<i64>,
    #[serde(default, deserialize_with = "de_opt_i64")]
    pub mark: Option<i64>,
    #[serde(default)]
    pub info: Option<serde_json::Value>,
    #[serde(default, rename = "subType")]
    pub sub_type: Option<String>,
}

impl Album {
    pub fn cover(&self, size: u32) -> String {
        thumb(
            self.pic_url
                .as_deref()
                .unwrap_or("")
                .replace("http://", "https://")
                .as_str(),
            size,
        )
    }

    pub fn cover_or_default(&self, size: u32) -> String {
        let cover = self.cover(size);
        if cover.is_empty() {
            default_cover(size)
        } else {
            cover
        }
    }

    pub fn artist_name(&self) -> String {
        if let Some(a) = &self.artist
            && !a.name.is_empty()
        {
            return a.name.clone();
        }
        self.artists
            .iter()
            .map(|a| a.name.clone())
            .collect::<Vec<_>>()
            .join(" / ")
    }

    pub fn artist_id(&self) -> i64 {
        self.artist
            .as_ref()
            .map(|a| a.id)
            .or_else(|| self.artists.first().map(|a| a.id))
            .unwrap_or(0)
    }

    pub fn display_type(&self) -> String {
        match self.kind.as_str() {
            "EP/Single" => {
                if self.size.unwrap_or(0) <= 1 {
                    "Single".to_string()
                } else {
                    "EP".to_string()
                }
            }
            "Single" => "Single".to_string(),
            "专辑" => "Album".to_string(),
            "" => "Album".to_string(),
            other => other.to_string(),
        }
    }

    pub fn is_explicit(&self) -> bool {
        self.mark
            .map(|m| (m & 1_048_576) == 1_048_576)
            .unwrap_or(false)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct MvCreator {
    #[serde(default, rename = "userId", deserialize_with = "de_i64_default")]
    pub user_id: i64,
    #[serde(default, rename = "userName")]
    pub user_name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Mv {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub vid: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub cover: Option<String>,
    #[serde(default, rename = "coverUrl")]
    pub cover_url: Option<String>,
    #[serde(default)]
    pub imgurl16v9: Option<String>,
    #[serde(default, rename = "artistId", deserialize_with = "de_opt_i64")]
    pub artist_id: Option<i64>,
    #[serde(default, rename = "artistName")]
    pub artist_name: Option<String>,
    #[serde(default, deserialize_with = "de_vec_default")]
    pub creator: Vec<MvCreator>,
    #[serde(default, rename = "playCount", deserialize_with = "de_parse_i64")]
    pub play_count: Option<i64>,
    #[serde(default, rename = "publishTime")]
    pub publish_time: Option<serde_json::Value>,
    #[serde(default, deserialize_with = "de_bool_default")]
    pub subed: bool,
    #[serde(default)]
    pub duration: Option<String>,
    #[serde(default, deserialize_with = "de_vec_default")]
    pub brs: Vec<MvBr>,
    #[serde(default)]
    pub desc: Option<String>,
}

fn de_parse_i64<'de, D>(deserializer: D) -> Result<Option<i64>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(match value {
        Some(serde_json::Value::Number(n)) => {
            n.as_i64().or_else(|| n.as_f64().map(|f| f.round() as i64))
        }
        Some(serde_json::Value::String(s)) => s.trim().parse::<i64>().ok(),
        _ => None,
    })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct MvBr {
    #[serde(default, deserialize_with = "de_i64_default")]
    pub br: i64,
}

impl Mv {
    pub fn mv_id(&self) -> i64 {
        if self.id != 0 {
            self.id
        } else {
            self.vid
                .as_deref()
                .and_then(|v| v.parse::<i64>().ok())
                .unwrap_or(0)
        }
    }

    pub fn display_name(&self) -> String {
        self.name
            .clone()
            .or_else(|| self.title.clone())
            .unwrap_or_default()
    }

    pub fn cover_url(&self, size: u32) -> String {
        let url = self
            .imgurl16v9
            .clone()
            .or_else(|| self.cover.clone())
            .or_else(|| self.cover_url.clone())
            .unwrap_or_default();
        if url.is_empty() {
            return default_cover(size);
        }
        let https = url.replace("http://", "https://");
        if size == 464 {
            format!("{https}?param=464y260")
        } else {
            thumb(&https, size)
        }
    }

    pub fn artist(&self) -> (i64, String) {
        if let Some(name) = &self.artist_name {
            return (self.artist_id.unwrap_or(0), name.clone());
        }
        if let Some(c) = self.creator.first() {
            return (c.user_id, c.user_name.clone());
        }
        (0, String::new())
    }

    pub fn publish_time_text(&self) -> String {
        match &self.publish_time {
            Some(serde_json::Value::String(s)) => s.clone(),
            Some(serde_json::Value::Number(n)) => n.to_string(),
            _ => String::new(),
        }
    }
}

pub fn format_duration(ms: i64) -> String {
    if ms <= 0 {
        return String::new();
    }
    let total = (ms / 1000) as u64;
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let seconds = total % 60;
    if hours != 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

pub fn format_track_time(seconds: f64) -> String {
    if seconds <= 0.0 {
        return String::new();
    }
    let total = seconds as u64;
    format!("{}:{:02}", total / 60, total % 60)
}

pub fn format_count(n: i64) -> String {
    if n >= 100_000_000 {
        format!("{:.1}亿", n as f64 / 100_000_000.0)
    } else if n >= 10_000 {
        format!("{:.1}万", n as f64 / 10_000.0)
    } else {
        n.to_string()
    }
}

/// Mirrors YesPlayMusic's zh-CN `formatPlayCount` filter (floor at fixed
/// precision depending on magnitude).
pub fn format_play_count(count: i64) -> String {
    if count <= 0 {
        return String::new();
    }
    if count > 100_000_000 {
        let value = ((count as f64 / 100_000_000.0) * 100.0).floor() / 100.0;
        format!("{}亿", trim_float(value))
    } else if count > 100_000 {
        let value = ((count as f64 / 10_000.0) * 10.0).floor() / 10.0;
        format!("{}万", trim_float(value))
    } else if count > 10_000 {
        let value = ((count as f64 / 10_000.0) * 100.0).floor() / 100.0;
        format!("{}万", trim_float(value))
    } else {
        count.to_string()
    }
}

fn trim_float(value: f64) -> String {
    if (value * 100.0).fract().abs() < f64::EPSILON {
        format!("{value:.0}")
    } else if (value * 10.0).fract().abs() < f64::EPSILON {
        format!("{value:.1}")
    } else {
        format!("{value:.2}")
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct LyricPayload {
    #[serde(default)]
    pub lrc: Option<LyricText>,
    #[serde(default)]
    pub tlyric: Option<LyricText>,
    #[serde(default)]
    pub romalrc: Option<LyricText>,
    #[serde(default, rename = "lyricUser")]
    pub lyric_user: Option<serde_json::Value>,
    #[serde(default, rename = "transUser")]
    pub trans_user: Option<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct LyricText {
    #[serde(default)]
    pub lyric: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct CloudTrack {
    #[serde(default, rename = "songId")]
    pub song_id: i64,
    #[serde(default, rename = "songName")]
    pub song_name: String,
    #[serde(default)]
    pub album: Option<AlbumRef>,
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default, rename = "simpleSong")]
    pub simple_song: Option<Track>,
    #[serde(default, rename = "fileSize")]
    pub file_size: Option<i64>,
}

impl CloudTrack {
    pub fn track(&self) -> Option<Track> {
        self.simple_song.clone()
    }

    pub fn display_name(&self) -> String {
        self.simple_song
            .as_ref()
            .map(|t| t.name.clone())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| self.song_name.clone())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct PlayRecordItem {
    #[serde(default, rename = "playCount", deserialize_with = "de_parse_i64")]
    pub play_count: Option<i64>,
    #[serde(default)]
    pub score: Option<i64>,
    #[serde(default)]
    pub song: Option<Track>,
}

impl PlayRecordItem {
    pub fn plays(&self) -> i64 {
        self.play_count.unwrap_or(0)
    }
}
