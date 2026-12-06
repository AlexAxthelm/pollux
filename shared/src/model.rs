use std::collections::{HashMap, HashSet};

use crate::capabilities::player::MediaSource;
use crate::domain::{
    Episode, EpisodeSortOrder, EpisodeSource, PlaybackRoute, Playlist, Subscription,
};
use crate::library_stats::RowStats;
use crate::playlist_advance::{Advance, AdvanceRetry};
use crate::playlist_editor::PlaylistEditor;
use crate::playlist_view::OpenPlaylist;
use crate::playlists::{PendingPlaylistPlay, PlaylistNotice, UnreadablePlaylist};
use crate::settings::{SettingChange, Settings, SettingsScope};
use crate::theme::{ThemeId, ThemeMode};
use crate::view_model::DownloadNotice;

#[derive(Default)]
pub struct Model {
    pub subscriptions: Vec<Subscription>,
    // The saved playlists, in the order they were first saved, and the ones this build could
    // not read. Kept apart from the library `loading`/`error` like the settings are. Saving a
    // playlist must wait for `playlists_loaded`, as saving settings does (US-0235), or a failed
    // read could be overwritten by the next change.
    pub playlists: Vec<Playlist>,
    pub unreadable_playlists: Vec<UnreadablePlaylist>,
    pub playlists_loaded: bool,
    pub playlists_error: Option<String>,
    // Starting playback from a playlist takes two reads (the episodes to resolve, then the
    // chosen episode), so the request waits here between them. `playlist_play_seq` numbers the
    // requests, and an answer to any but the latest is dropped. A request that cannot start
    // leaves its reason in `playlist_notice`, and whatever was playing is left alone.
    pub playlist_play: Option<PendingPlaylistPlay>,
    pub playlist_play_seq: u32,
    pub playlist_notice: Option<PlaylistNotice>,
    // The numbers on the library's playlist rows (ADR-0058), by playlist id, worked out from one
    // read when the library is shown. `library_stats_wanted` is set by the shell asking and
    // cleared when the read is sent, which waits until the shows and the playlists have both
    // loaded; `library_stats_seq` numbers the reads, and an answer to any but the latest is
    // dropped. `playlists_loading` is true from `Started` until the playlists read answers, so
    // the library list can appear in one go (US-0241).
    pub library_stats: HashMap<String, RowStats>,
    pub library_stats_wanted: bool,
    pub library_stats_seq: u32,
    pub playlists_loading: bool,
    // The playlist page that is open, if any (ADR-0058): its resolved list, the rows loaded so far,
    // and the batches still to load. `playlist_view_seq` numbers the resolutions of it, so an
    // answer to an earlier one is dropped. `playlist_view_dirty` is set when something that can
    // change what a playlist lists was written (an episode started, finished or was left), and
    // the next confirmation from storage re-resolves the open playlist, so it is not read
    // before the write has landed.
    pub playlist_view: Option<OpenPlaylist>,
    pub playlist_view_seq: u32,
    /// Numbers the editor's requests for counts and preview rows across every editor that is
    /// opened, so that an answer for an editor that was closed can never be taken for one of the
    /// editor that is open now (`playlist_editor/counts.rs`).
    pub editor_seq: u32,
    pub playlist_view_dirty: bool,
    // The playlist being created or edited, if the editor is open (`playlist_editor.rs`).
    pub playlist_editor: Option<PlaylistEditor>,
    // Moving on when a playlist episode ends (ADR-0049): `advance` is the resolution in flight,
    // and `advance_retry` is the wait after one that failed, where Play tries again. Neither is
    // saved. See `playlist_advance.rs`.
    pub advance: Option<Advance>,
    pub advance_retry: Option<AdvanceRetry>,
    pub loading: bool,
    pub error: Option<String>,

    // Subscription details page. Kept separate from the library `loading`/`error`
    // above so opening a feed's episode list never clobbers the Library state.
    pub selected_subscription: Option<Subscription>,
    pub episodes: Vec<Episode>,
    pub episode_sort: EpisodeSortOrder,
    pub detail_loading: bool,
    pub detail_error: Option<String>,
    // A non-blocking warning that the episode list on screen may be out of date: a
    // reload (after a refresh) failed while a list was already showing. Unlike
    // `detail_error`, which replaces the whole list, this leaves the list in place and
    // is shown as a banner. While it is set, re-entering the feed and a 304 refresh of it
    // both retry the reload in place; it is cleared by a successful load or a feed switch.
    pub list_notice: Option<String>,

    // Download manager. Serial for MVP: at most one episode downloads at a time
    // (`downloading` holds its id), the rest wait in `download_queue` (front = next
    // up). Queue entries carry the enclosure URL so a download can start without its
    // feed's episodes being loaded — this is what lets `Started` re-enqueue downloads
    // interrupted by a previous quit (see `PendingDownloadsLoaded`). In-memory only:
    // the queue itself is rebuilt from the DB at launch.
    pub download_queue: Vec<QueuedDownload>,
    pub downloading: Option<String>,
    // Set once the first foreground activation has asked storage for downloads a
    // previous session left in flight, so later activations don't repeat the request.
    pub pending_downloads_requested: bool,

    // Live progress of the in-flight download (the one in `downloading`). Transient
    // and never persisted: a partial download can't resume across a restart, so a
    // stored percentage would only be stale. Cleared when a download ends or the
    // next one starts.
    pub active_download_progress: Option<DownloadProgress>,

    // Why a download failed, keyed by episode id, so the shell's specific reason
    // (disk full, HTTP status, filesystem error) can be shown beside Retry instead
    // of a generic "failed". In-memory only (like progress) and cleared as soon as
    // the episode leaves the Failed state; the persisted status is enough to know it
    // failed across a restart.
    pub download_errors: HashMap<String, String>,
    // Episodes whose download the listener cancelled or deleted this session. Playback
    // downloads what it streams, but skips these: it must not bring back what they just
    // turned away. Asking for the download again (`DownloadEpisode`) removes the entry.
    pub declined_downloads: HashSet<String>,

    // A transient, non-blocking notice for a download *operation* that failed without
    // changing the episode's state — a persistence write that didn't commit, or a file
    // that couldn't be removed. Tagged with the failing episode so the detail page can
    // scope it to that episode. Shown as a banner on the details page (NOT through
    // `detail_error`, which replaces the whole episode list). Cleared when the user
    // starts another download action or switches feeds.
    pub download_notice: Option<DownloadNotice>,

    // The episode the player is on (playing or paused), if any. Survives restarts via
    // the stored play context; see `player.rs`.
    pub active_playback: Option<ActivePlayback>,
    // Last session id handed to the engine (see `player.rs`). Only ever increases, so an
    // id is never reused across episodes or reloads.
    pub player_sessions: u32,

    // Feed refresh. Serial like downloads: at most one feed is fetched at a time
    // (`refreshing` holds its subscription id), the rest wait in `refresh_queue`
    // (front = next up). Kept apart from the library `loading`/`error`, which the
    // subscribe flow reads to detect success. In-memory only; per-feed outcomes
    // (error, retry-after) live on the `Subscription` and are persisted.
    pub refresh_queue: Vec<String>,
    pub refreshing: Option<String>,
    // Auto-refresh can be requested (the app became active) before the first library
    // load lands, when there is nothing to judge staleness against. The request is held
    // here and honoured as soon as the subscriptions arrive.
    pub subscriptions_loaded: bool,
    pub auto_refresh_pending: bool,

    // Active theme selection. Defaults (System / FollowSystem) reproduce the OS's
    // native appearance. Hard-coded for now — no UI changes it until the Settings
    // appearance section lands and drives `Event::SetTheme`.
    pub theme_id: ThemeId,
    pub theme_mode: ThemeMode,

    // The user's global settings: only the values they have overridden, so an empty one
    // means every setting is at its app default. Set from the Settings screen. Read through
    // `crate::settings::resolve`, never directly.
    pub global_settings: Settings,
    // Each subscription's overridden settings, by subscription id. A subscription with no
    // entry has set nothing. Read through `crate::settings::resolve` with the global ones.
    pub subscription_settings: HashMap<String, Settings>,
    /// The settings a playlist has set, by playlist id. A playlist that has set nothing has no
    /// entry. Removed with the playlist.
    pub playlist_settings: HashMap<String, Settings>,
    /// The levels whose settings write has failed and has not since worked (US-0236): the change
    /// is in effect for this run but not saved. The user is told while this is not empty.
    pub settings_save_failed: Vec<crate::settings::SettingsScope>,
    // True once the saved settings have really been answered (found, not found, or found but
    // unparseable), and false while the load is pending or the read failed. Saving is held
    // until then, so a failed read can't be overwritten by the next change (US-0235).
    pub settings_loaded: bool,
    // Changes the user made while the launch load was pending, in order. They are applied in
    // memory at once, then replayed over what was saved when it arrives, and saved. They stay
    // here, unsaved, if the read failed.
    pub pending_settings: Vec<(SettingsScope, SettingChange)>,
    // True from `Started` until the launch settings read answers, whether or not it succeeded.
    // Playback events wait in `deferred_playback` meanwhile, so the first Play uses the saved
    // skip and rewind instead of the defaults, which a late `SettingsLoaded` could not undo.
    // False in any model that never started, so nothing waits there.
    pub settings_load_pending: bool,
    // A settings read has been requested and not answered, so a retry doesn't send a second.
    pub settings_load_in_flight: bool,
    pub deferred_playback: Vec<crate::Event>,
}

/// The player's current episode and transport state. Holds its own `Episode` copy so
/// playback doesn't depend on `model.episodes` (which only holds the feed on screen,
/// and is empty after a cold-start restore).
#[derive(Clone, Debug)]
pub struct ActivePlayback {
    pub episode: Episode,
    /// The engine load this state belongs to; engine news for any other is stale.
    pub session: u32,
    pub position_secs: u32,
    /// The engine's duration, authoritative over the feed's `episode.duration_secs`.
    pub duration_secs: Option<u32>,
    pub is_playing: bool,
    /// What the engine reads: the stream or the downloaded file.
    pub media: MediaSource,
    /// What playback was started from (a subscription today, a playlist later); named
    /// by the player's "From:" row and navigated back to from it.
    pub source: EpisodeSource,
    /// How the episode was reached from that source: the playlists and source entries it came
    /// through, optionally with a queue step at the head (ADR-0044, ADR-0054). Empty when it was
    /// played from a show or the library. Fixed when the episode starts and restored with it.
    pub route: PlaybackRoute,
    /// The settings in effect for this episode, resolved along its route when it started and
    /// resolved again when a setting changes while every step of the route still exists
    /// (`settings::refresh_active`, ADR-0044).
    pub settings: crate::settings::ResolvedSettings,
    /// Whether the shell's engine currently has this episode loaded. False right after
    /// a cold-start restore (and after an error), so the next Play issues a `Load`.
    pub loaded: bool,
    /// Position at the last persisted checkpoint, to space periodic writes.
    pub last_checkpoint_secs: u32,
    /// Set when an audio-session interruption paused playback that was running, so the
    /// end of that interruption may resume it. Cleared by any explicit play or seek, and
    /// never set when playback was already paused (the listener's choice stands).
    pub resume_after_interruption: bool,
    /// Whether this episode is known to be saved as the play context a relaunch restores.
    /// False from the moment playback starts until storage confirms the write; while it is
    /// false every checkpoint re-sends it, so one failed write can't leave a relaunch
    /// restoring the wrong episode (or none).
    pub context_saved: bool,
    /// How many writes of the play context have failed. Checkpoints retry only until
    /// `CONTEXT_SAVE_ATTEMPTS` have, so a write that can never succeed isn't retried for as
    /// long as playback goes on.
    pub context_save_failures: u32,
    /// A downloaded file for this episode was found unusable, and it has not played fine
    /// since. The first time that is put down to a missing or damaged file and it is
    /// downloaded again; if the fresh file is unusable too the file itself is bad, so it is
    /// not downloaded again (that would loop for as long as playback goes on). Cleared when
    /// a local file loads, which is proof it works.
    pub local_unusable: bool,
    pub error: Option<String>,
}

/// An episode waiting to be downloaded. Carries the enclosure URL so the download
/// can be issued from the queue alone, without the episode being loaded in
/// `model.episodes`.
#[derive(Clone, Debug)]
pub struct QueuedDownload {
    pub episode_id: String,
    pub url: String,
}

/// Byte progress of the currently-downloading episode. `total_bytes` is optional
/// because a server may omit `Content-Length`; when it's `None` the shell can't
/// know the size, so the UI shows an indeterminate indicator rather than a bar.
#[derive(Clone, Debug)]
pub struct DownloadProgress {
    pub episode_id: String,
    pub received_bytes: u64,
    pub total_bytes: Option<u64>,
}
