use facet::Facet;
use serde::{Deserialize, Serialize};

#[derive(Facet, Serialize, Deserialize, Clone, Debug, PartialEq)]
#[repr(C)]
pub enum PlaybackStatus {
    Unplayed,
    InProgress,
    Played,
}

#[derive(Facet, Serialize, Deserialize, Clone, Debug, PartialEq)]
#[repr(C)]
pub enum DownloadStatus {
    NotDownloaded,
    Queued,
    Downloading,
    Downloaded,
    Failed,
    RemovedFromFeed,
}

#[derive(Facet, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(C)]
pub enum EpisodeSortOrder {
    /// Newest first. Episodes with no pub_date sort last.
    #[default]
    PubDateDesc,
    /// Oldest first. Episodes with no pub_date sort last.
    PubDateAsc,
    /// Alphabetical by title, case-insensitive.
    TitleAsc,
}

/// What an episode order looks at. A page's row and a resolver row both fill this in, so the
/// list on screen and the list playback moves down are one ordering (ADR-0028).
#[derive(Clone, Copy, Debug)]
pub struct OrderKey<'a> {
    pub pub_date: Option<i64>,
    pub title: &'a str,
    pub id: &'a str,
}

impl EpisodeSortOrder {
    /// How two episodes compare in this order. Undated episodes sort last in both date orders.
    /// Episodes that tie on what the order looks at (the same date, or the same title ignoring
    /// case) are put in the order of their ids, so the result never depends on the order the
    /// episodes arrived in.
    pub fn compare(self, a: OrderKey<'_>, b: OrderKey<'_>) -> std::cmp::Ordering {
        use std::cmp::Reverse;
        match self {
            // `Reverse` gives the descending order without negating (which would overflow
            // at i64::MIN).
            EpisodeSortOrder::PubDateDesc => (a.pub_date.is_none(), Reverse(a.pub_date), a.id)
                .cmp(&(b.pub_date.is_none(), Reverse(b.pub_date), b.id)),
            EpisodeSortOrder::PubDateAsc => (a.pub_date.is_none(), a.pub_date, a.id).cmp(&(
                b.pub_date.is_none(),
                b.pub_date,
                b.id,
            )),
            EpisodeSortOrder::TitleAsc => {
                (a.title.to_lowercase(), a.id).cmp(&(b.title.to_lowercase(), b.id))
            }
        }
    }
}

#[derive(Facet, Serialize, Deserialize, Clone, Debug)]
pub struct Episode {
    pub id: String,
    pub feed_guid: String,
    pub subscription_id: String,
    pub title: String,
    pub description: Option<String>,
    pub pub_date: Option<i64>,
    pub duration_secs: Option<u32>,
    pub enclosure_url: String,
    pub artwork_url: Option<String>,
    pub playback_status: PlaybackStatus,
    pub playback_position_secs: Option<u32>,
    pub download_status: DownloadStatus,
    pub is_flagged: bool,
    pub file_size_bytes: Option<u64>,
    pub local_path: Option<String>,
}

/// What resolving a playlist needs to know about an episode, and nothing more: which show it
/// is from, when it came out, its title (for the Title filter), how long it is, how far along it
/// is, and whether it is downloaded (for a playlist's counts).
/// Descriptions, files and artwork are most of an [`Episode`] and are left out so that a
/// resolution over a large library does not move them across the shell boundary
/// (ADR-0056). Once an episode is chosen, playback reads the whole thing by id.
#[derive(Facet, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ResolverEpisode {
    pub id: String,
    pub subscription_id: String,
    pub title: String,
    pub pub_date: Option<i64>,
    /// For a playlist's playtime. `None` when the feed gave none, and then it counts as zero.
    pub duration_secs: Option<u32>,
    pub playback_status: PlaybackStatus,
    pub playback_position_secs: Option<u32>,
    /// For "ready to play" (downloaded) counts, and later the Download status filter.
    pub download_status: DownloadStatus,
}
