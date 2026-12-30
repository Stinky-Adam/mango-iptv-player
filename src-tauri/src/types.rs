use std::{
    collections::HashMap,
    process::Child,
    sync::{Arc, atomic::AtomicBool},
    thread::JoinHandle,
};

use indexmap::IndexMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use tokio_util::sync::CancellationToken;

/// The page gets the name and picture that the user chose, see edits.rs. In here it always has the playlist's name.
#[derive(Clone, PartialEq, Debug, Default, Deserialize, Serialize)]
#[serde(remote = "Self")]
pub struct Channel {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<i64>,
    pub name: String,
    pub url: Option<String>,
    pub group: Option<String>,
    pub image: Option<String>,
    pub media_type: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub series_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group_id: Option<i64>,
    pub favorite: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stream_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tv_archive: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub season_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub episode_num: Option<i64>,
    pub hidden: Option<bool>,
}

/// A channel as the page knows it.
#[derive(Deserialize, Serialize)]
struct ShownChannel {
    #[serde(flatten, with = "Channel")]
    channel: Channel,
    /// The playlist's, when the user chose another one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    real_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    edited: Option<bool>,
    /// The picture is the one that the user chose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    own_image: Option<bool>,
}

impl Serialize for Channel {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let Some(edit) = crate::edits::get(self) else {
            return Channel::serialize(self, serializer);
        };
        let mut channel = self.clone();
        let real_name = edit.name.map(|name| std::mem::replace(&mut channel.name, name));
        let own_image = edit.image.is_some().then_some(true);
        channel.image = edit.image.or(channel.image);
        ShownChannel { channel, real_name, edited: Some(true), own_image }.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Channel {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let ShownChannel { mut channel, real_name, .. } = ShownChannel::deserialize(deserializer)?;
        if let Some(name) = real_name {
            channel.name = name;
        }
        Ok(channel)
    }
}

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize, Default)]
pub struct Season {
    pub id: Option<i64>,
    pub name: String,
    pub season_number: i64,
    pub image: Option<String>,
    pub series_id: u64,
    pub source_id: i64,
}

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct Source {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<i64>,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url_origin: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    pub source_type: u8,
    pub use_tvg_id: Option<bool>,
    pub enabled: bool,
    pub user_agent: Option<String>,
    pub max_streams: Option<u8>,
    pub stream_user_agent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_updated: Option<i64>,
}

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct XtreamStatus {
    pub user_info: XtreamStatusUserInfo,
}

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct XtreamStatusUserInfo {
    #[serde(default)]
    pub exp_date: serde_json::Value,
    #[serde(default)]
    pub allowed_output_formats: serde_json::Value,
    #[serde(default)]
    pub max_connections: serde_json::Value,
}

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct Settings {
    pub recording_path: Option<String>,
    pub mpv_params: Option<String>,
    pub use_stream_caching: Option<bool>,
    pub default_view: Option<u8>,
    pub volume: Option<u8>,
    pub refresh_on_start: Option<bool>,
    pub restream_port: Option<u16>,
    pub enable_tray_icon: Option<bool>,
    pub zoom: Option<u16>,
    pub default_sort: Option<u8>,
    pub enable_hwdec: Option<bool>,
    pub always_ask_save: Option<bool>,
    pub enable_gpu: Option<bool>,
    /// Plays inside the app window instead of a separate mpv window. On unless turned off.
    pub embedded_player: Option<bool>,
    /// The section that the app opens with. Empty for the home page, 255 for the last one.
    pub start_section: Option<u8>,
    /// Plays the last channel when the app opens.
    pub resume_channel: Option<bool>,
    /// How old a playlist may get, in hours. 0 is every time the app opens, empty is never.
    pub refresh_hours: Option<u32>,
    pub open_fullscreen: Option<bool>,
    pub picture_shape: Option<String>,
    /// Empty for the volume of last time.
    pub start_volume: Option<u8>,
    pub start_close_to_live: Option<bool>,
    pub audio_language: Option<String>,
    /// "no" keeps them off.
    pub subtitle_language: Option<String>,
    /// Favourites have their own. Empty is the same as everywhere else.
    pub favorites_sort: Option<u8>,
    /// Empty for a folder in the one for recordings.
    pub download_path: Option<String>,
    /// Offers to skip intros, and the next episode at the credits. On unless turned off.
    pub skip_buttons: Option<bool>,
    pub pip_on_minimise: Option<bool>,
    /// The rows that are turned off on the home page, with commas in between.
    pub home_hidden: Option<String>,
    /// All of its rows in the order that was chosen, with commas in between. Empty is the normal order.
    pub home_order: Option<String>,
    /// Which competitions the Football Centre shows, see `is_shown` in sports/mod.rs.
    pub sports_hidden: Option<String>,
    /// The owner's own teams, as JSON.
    pub sports_teams: Option<String>,
    /// For the greeting on the home page. Nothing when it was never asked, empty when there is none.
    pub first_name: Option<String>,
    /// "provider", or TMDB when it was never chosen.
    pub metadata_source: Option<String>,
}

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct Filters {
    pub query: Option<String>,
    pub source_ids: Vec<i64>,
    pub media_types: Option<Vec<u8>>,
    pub view_type: u8,
    pub page: u32,
    pub series_id: Option<i64>,
    pub group_id: Option<i64>,
    pub use_keywords: bool,
    pub sort: u8,
    pub season: Option<i64>,
    /// Also the hidden ones, for the list of categories.
    #[serde(default)]
    pub with_hidden: bool,
}

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize, Default)]
pub struct ChannelHttpHeaders {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel_id: Option<i64>,
    pub referrer: Option<String>,
    pub user_agent: Option<String>,
    pub http_origin: Option<String>,
    pub ignore_ssl: Option<bool>,
}

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct CustomChannel {
    pub data: Channel,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub headers: Option<ChannelHttpHeaders>,
}

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct Group {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<i64>,
    pub name: String,
    pub image: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_id: Option<i64>,
    pub hidden: Option<bool>,
}

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct IdName {
    pub id: i64,
    pub name: String,
}

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct CustomChannelExtraData {
    pub headers: Option<ChannelHttpHeaders>,
    pub group: Option<Group>,
}

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct ExportedGroup {
    pub group: Group,
    pub channels: Vec<CustomChannel>,
}

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct ExportedSource {
    pub source: Source,
    pub groups: Vec<ExportedGroup>,
    pub channels: Vec<CustomChannel>,
}

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct EPGNotify {
    pub epg_id: String,
    pub title: String,
    pub start_timestamp: i64,
    pub channel_name: String,
    /// When to tell: this many minutes before the start.
    #[serde(default)]
    pub minutes_before: i64,
}

#[derive(Debug, Default)]
pub struct AppState {
    pub notify_stop: Arc<AtomicBool>,
    pub thread_handle: Option<JoinHandle<Result<(), anyhow::Error>>>,
    pub restream_stop_signal: Arc<AtomicBool>,
    pub restream_child: Option<Child>,

    pub play_stop: HashMap<i64, IndexMap<String, CancellationToken>>,
}

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct NetworkInfo {
    pub port: u16,
    pub local_ips: Vec<String>,
    pub wan_ip: Option<String>,
}

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct ChannelPreserve {
    pub name: String,
    pub favorite: bool,
    pub last_watched: Option<usize>,
    pub hidden: Option<bool>,
    /// What a category is hidden for, as in `groups.hidden`. Older files don't have it.
    #[serde(default)]
    pub hidden_kinds: Option<i64>,
    #[serde(default)]
    pub is_group: bool,
    /// These tell channels with the same name apart. Older files don't have them. Not the address,
    /// as that contains the login.
    #[serde(default)]
    pub media_type: Option<u8>,
    #[serde(default)]
    pub group: Option<String>,
    /// Where the user put it among the favourites.
    #[serde(default)]
    pub favorite_place: Option<i64>,
    /// Place among those that are the same in everything above.
    #[serde(default)]
    pub place: i64,
}
