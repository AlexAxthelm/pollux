use crux_core::capability::Operation;
use facet::Facet;
use serde::{Deserialize, Serialize};

use crate::domain::{
    DownloadStatus, Episode, EpisodeSource, PlaybackStatus, ResolverEpisode, StoredPlaylist,
    Subscription,
};
use crate::settings::{SavedSettings, SettingsScope};

#[derive(Facet, Serialize, Deserialize, Clone, Debug)]
#[repr(C)]
pub enum StorageOperation {
    UpsertSubscription(Subscription),
    GetSubscription {
        id: String,
    },
    ListSubscriptions,
    DeleteSubscription {
        id: String,
    },
    UpsertEpisode(Episode),
    GetEpisode {
        id: String,
    },
    ListEpisodesBySubscription {
        subscription_id: String,
    },
    /// Every episode currently marked `Downloading` or `Queued`, across all feeds.
    /// Used at launch to rebuild the download queue for downloads interrupted by a
    /// previous quit.
    ListPendingDownloads,
    GetEpisodeByFeedGuid {
        subscription_id: String,
        feed_guid: String,
    },
    UpdatePlaybackStatus {
        episode_id: String,
        status: PlaybackStatus,
        position_secs: Option<u32>,
    },
    /// Persists a download-state transition (status plus the file metadata that
    /// comes with it). `local_path`/`size_bytes` are cleared to NULL when `None` —
    /// e.g. on delete or failure — so the row never keeps a stale path for a file
    /// that is no longer there. (Live byte progress is transient and never stored.)
    UpdateDownloadState {
        episode_id: String,
        status: DownloadStatus,
        local_path: Option<String>,
        size_bytes: Option<u64>,
    },
    /// Records the active playback so the mini-player can be restored on cold start: the
    /// episode, and the source it was started from. Position lives on the episode row
    /// (`UpdatePlaybackStatus`). Single-row: saving replaces the previous value.
    SavePlayContext {
        episode_id: String,
        source: EpisodeSource,
        /// The playback route as JSON, written and read by the core and opaque to the shell
        /// (as the settings and the playlist rules are). `[]` when there is none.
        route_json: String,
    },
    /// The playback last saved by `SavePlayContext`, as `PlayContext`, or `NotFound`.
    LoadPlayContext,
    ClearPlayContext,
    /// Records the outcome of a refresh that did not produce a new feed body (304,
    /// 429, or a failure). `last_refreshed` is left unchanged when `None`; the error
    /// and retry-after columns are written verbatim (NULL when `None`). A moved
    /// `last_refreshed` (a 304) also confirms episodes already missing from the feed:
    /// those whose absence has lasted the grace period are flagged, and the count comes
    /// back as `StorageResult::EpisodesRemoved`.
    UpdateRefreshState {
        subscription_id: String,
        last_refreshed: Option<i64>,
        last_refresh_error: Option<String>,
        retry_after_until: Option<i64>,
    },
    UpsertFeedWithEpisodes {
        subscription: Subscription,
        episodes: Vec<Episode>,
    },
    /// Stores the settings overridden at one level, replacing what was there. The shell
    /// keeps `json` as an opaque string: the core owns its format (ADR-0045).
    SaveSettings {
        scope: SettingsScope,
        json: String,
    },
    /// Every saved settings document, as `StorageResult::AllSettings` (empty when nothing is
    /// saved). A subscription's document is removed with the subscription.
    LoadAllSettings,
    /// Stores a playlist's whole definition, replacing what was there: the name, the
    /// sources and the rule stack, in order, in one transaction.
    SavePlaylist(StoredPlaylist),
    /// Every saved playlist, as `StorageResult::Playlists`.
    LoadAllPlaylists,
    /// The slim rows of the episodes of these shows, or of every show when `None`, as
    /// `StorageResult::ResolverEpisodes`, in no particular order. What resolving a playlist
    /// reads (ADR-0056). Episodes removed from their feed are included.
    ListEpisodesForResolution {
        subscription_ids: Option<Vec<String>>,
    },
    /// The whole episodes with these ids, as `StorageResult::Episodes`, in the order asked, those
    /// that still exist. What a window of a playlist's rows is built from (ADR-0058).
    GetEpisodes {
        ids: Vec<String>,
    },
    /// Removes the playlist, its sources and rules, and it as a source of any other
    /// playlist. Deleting a subscription likewise removes it as a source.
    DeletePlaylist {
        id: String,
    },
}

#[derive(Facet, Serialize, Deserialize, Clone, Debug)]
#[repr(C)]
pub enum StorageResult {
    Success,
    Subscription(Subscription),
    Subscriptions(Vec<Subscription>),
    Episode(Episode),
    Episodes(Vec<Episode>),
    /// Answer to `LoadPlayContext`: the saved active episode and where it was started from.
    PlayContext {
        episode: Episode,
        source: EpisodeSource,
        route_json: String,
    },
    /// Answer to `UpdateRefreshState`: how many episodes that write flagged
    /// `RemovedFromFeed` (a 304 confirms pending absences; nothing else flags any).
    EpisodesRemoved(u64),
    /// Answer to `LoadAllSettings`: each level's saved JSON, exactly as it was saved.
    AllSettings(Vec<SavedSettings>),
    /// Answer to `LoadAllPlaylists`.
    Playlists(Vec<StoredPlaylist>),
    /// Answer to `ListEpisodesForResolution`.
    ResolverEpisodes(Vec<ResolverEpisode>),
    NotFound,
    Error(String),
}

impl Operation for StorageOperation {
    type Output = StorageResult;
}
