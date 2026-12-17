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
    #[serde(default, rename = "alia")]
    pub alias: Vec<String>,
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

    pub fn cover(&self, size: u32) -> String {
        let url = self
            .album_ref()
            .and_then(|a| a.pic_url.clone())
            .unwrap_or_default();
        thumb(&url, size)
    }

    pub fn duration_ms(&self) -> i64 {
        self.dt.or(self.duration).unwrap_or(0)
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
}

impl Playlist {
    pub fn cover(&self, size: u32) -> String {
        let url = self
            .cover_img_url
            .clone()
            .or_else(|| self.pic_url.clone())
            .or_else(|| self.cover_url.clone())
            .unwrap_or_default();
        thumb(&url, size)
    }

    pub fn count(&self) -> i64 {
        self.track_count.unwrap_or(0)
    }

    pub fn plays(&self) -> i64 {
        self.play_count.unwrap_or(0)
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
}

impl Album {
    pub fn cover(&self, size: u32) -> String {
        thumb(self.pic_url.as_deref().unwrap_or(""), size)
    }
    pub fn artist_name(&self) -> String {
        if let Some(a) = &self.artist {
            return a.name.clone();
        }
        self.artists
            .iter()
            .map(|a| a.name.clone())
            .collect::<Vec<_>>()
            .join(" / ")
    }
}

pub fn format_duration(ms: i64) -> String {
    let total = (ms.max(0) / 1000) as u64;
    format!("{:02}:{:02}", total / 60, total % 60)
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

#[derive(Debug, Clone, PartialEq, Deserialize, Default)]
pub struct LyricPayload {
    #[serde(default)]
    pub lrc: Option<LyricText>,
    #[serde(default)]
    pub tlyric: Option<LyricText>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Default)]
pub struct LyricText {
    #[serde(default)]
    pub lyric: String,
}
