use facet::Facet;
use serde::{Deserialize, Serialize};

use crate::domain::{DownloadStatus, EpisodeSortOrder, EpisodeSource, PlaybackStatus};
use crate::theme::ThemeView;

#[derive(Facet, Serialize, Deserialize, Clone, Default)]
pub struct ViewModel {
    pub library: LibraryView,
    pub subscription_detail: SubscriptionDetailView,
    /// The open playlist's page, if one is open (see `PlaylistDetailView`).
    pub playlist_detail: PlaylistDetailView,
    /// The playlist being created or edited, if the editor is open (see `PlaylistEditorView`).
    pub playlist_editor: Option<PlaylistEditorView>,
    /// The active player, if any (see `PlayerView`).
    pub player: Option<PlayerView>,
    /// Active theme, resolved by the shell into platform colors. Present on every
    /// render so the shell can apply it globally without a separate query.
    pub theme: ThemeView,
    /// The global settings as the Settings screen shows them (see `SettingsView`).
    pub settings: SettingsView,
    /// The listener has chosen to see the advanced settings all the time, so a page shows them
    /// without its Advanced switch (the permanent opt-in, US-0176). A user preference, not a
    /// setting that cascades.
    pub show_advanced: bool,
    /// Set while a settings write has failed and not since worked: words ready to show. The
    /// change is in effect for now but may be gone at the next launch, and `RetrySettingsSave`
    /// writes it again (US-0236).
    pub settings_save_error: Option<String>,
}

/// The settings page for one level, one entry per setting. The global page and a subscription's
/// page have this shape, and a playlist's will too. `reset_value` holds the value inherited from
/// the level above, which is the app default at the global level.
#[derive(Facet, Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SettingsView {
    pub skip_forward_secs: SettingValue,
    pub skip_back_secs: SettingValue,
    pub resume_rewind_secs: SettingValue,
    /// How a playlist moves on when an episode ends: a choice, not a number, so its own type.
    pub next_episode: NextEpisodeSettingView,
    /// The order a show's episodes are listed and played in. Meaningful on the global page and a
    /// show's; a playlist's page has no such setting and ignores it (ADR-0028).
    pub episode_order: EpisodeOrderSettingView,
}

impl Default for SettingsView {
    /// Every setting at its app default, which is what an empty `Settings` projects to.
    fn default() -> Self {
        crate::settings::settings_view(
            &crate::settings::Settings::default(),
            &crate::settings::ResolvedSettings::default(),
            crate::settings::PageLevel::Global,
        )
    }
}

/// One setting as the page shows it: the value in effect, and what it would be if reset.
/// The shell writes "(default)" when `is_set` is false, and offers a reset when it is true.
#[derive(Facet, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettingValue {
    /// The value in effect at this level.
    pub value: u32,
    /// The value this setting takes when it isn't set here (the app default at the global
    /// level). Resetting the setting makes `value` equal to this. Not called `default`, which
    /// is a Swift keyword and so can't be a field in the generated types.
    pub reset_value: u32,
    /// The user has set this value at this level, so it is shown as customised. True even
    /// when `value == reset_value`: it was chosen on purpose, and it stays if the default
    /// changes (settings-cascade).
    pub is_set: bool,
    /// This setting is behind the **Advanced** switch on the page it is shown on: the shell shows
    /// it only while the switch is on. Which settings are advanced depends on what is being edited
    /// (a playlist, a show, the library), so the core says, not the shell (US-0233).
    pub advanced: bool,
}

/// The active episode's transport state, present whenever the mini-player should show
/// (playing or paused) and absent when nothing is active. The shell derives the
/// full-player and lock-screen presentation from this alone.
#[derive(Facet, Serialize, Deserialize, Clone)]
pub struct PlayerView {
    pub episode_id: String,
    pub episode_title: String,
    /// The episode's own feed (the Now Playing "artist"), distinct from `source`.
    pub feed_title: String,
    /// What playback was started from; the "From:" row names `source_title` and
    /// navigates back to `source`.
    pub source: EpisodeSource,
    pub source_title: String,
    /// Episode art, falling back to the feed's; the shell supplies the placeholder.
    pub artwork_url: Option<String>,
    pub position_secs: u32,
    pub duration_secs: Option<u32>,
    pub is_playing: bool,
    /// True while playing from the network rather than a downloaded file.
    pub is_streaming: bool,
    pub skip_forward_secs: u32,
    pub skip_back_secs: u32,
    /// The episode's show notes (raw HTML from the feed) for the player's show-notes
    /// page, or `None` when it has none (the page is then not shown). Plain-text
    /// `description_text` is the fallback shown until the shell has rendered the HTML.
    pub description: Option<String>,
    pub description_text: Option<String>,
    /// Why playback failed, shown as a transient banner; playback stays paused.
    pub error: Option<String>,
}

#[derive(Facet, Serialize, Deserialize, Clone, Default)]
pub struct LibraryView {
    pub subscriptions: Vec<SubscriptionSummary>,
    /// The user's playlists, in the order they were first saved.
    pub playlists: Vec<PlaylistSummary>,
    /// Why the saved playlists could not be read, if they could not. Not retried yet.
    pub playlists_error: Option<String>,
    /// Why the last request to play a playlist did not start, if it did not. The playlist it
    /// is about is named so the shell can show it there. Cleared by the next request.
    pub playlist_notice: Option<PlaylistNoticeView>,
    pub loading: bool,
    pub error: Option<String>,
    /// Any feed is queued for or being refreshed (drives the "Refresh all" button).
    pub refreshing: bool,
}

/// The playlist editor as the screen shows it (`playlists-editor`). Present while a draft is
/// open.
#[derive(Facet, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PlaylistEditorView {
    pub playlist_id: String,
    /// The playlist has never been saved.
    pub is_new: bool,
    /// The name as typed.
    pub name: String,
    /// There are changes to save, or leaving would lose a new playlist. The shell asks before
    /// leaving when this is set.
    pub dirty: bool,
    /// Save is enabled: the playlist is named and changed, and no save is out.
    pub can_save: bool,
    pub saving: bool,
    /// Why the last save did not work, in words ready to show.
    pub error: Option<String>,
    /// The Sources section, in order.
    pub sources: Vec<EditorSourceView>,
    /// How many episodes the sources give before any rule, when worked out for the draft as it
    /// is now (`None` while it is being worked out, or if it could not be).
    pub sources_count: Option<u32>,
    /// The Rules section, top to bottom.
    pub rules: Vec<EditorRuleView>,
    /// The preview of the draft's list, while the shell is showing it. The same shape as an open
    /// playlist's page (`PlaylistDetailView`), without the play state.
    pub preview: Option<PlaylistDetailView>,
    /// The playlist's own playback settings (skip and rewind), as the draft has them: `is_set` is
    /// whether the playlist sets the value, and `reset_value` is the global value, which is what a
    /// source with none of its own gets.
    pub settings: SettingsView,
    /// A choice of sources that would make a loop, waiting for the listener to say whether to add it
    /// anyway (`ConfirmPlaylistLoop`) or not (`CancelPlaylistLoop`).
    pub loop_prompt: Option<LoopPromptView>,
    /// There is an edit to take back (`UndoPlaylistEdit`).
    pub can_undo: bool,
    /// Something has been undone and can be done again (`RedoPlaylistEdit`); the shell shows Redo
    /// only while this is set.
    pub can_redo: bool,
    /// False while the editor's settings cannot be edited because the playlist's saved settings
    /// have not been read (the read failed, or is still out): the Settings section is shown
    /// locked, with a note, and unlocks when they arrive.
    pub settings_known: bool,
}

/// The question asked before a source makes a loop (ADR-0048).
#[derive(Facet, Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LoopPromptView {
    /// The question's words, ready to show: which sources already include this playlist and what
    /// adding them does.
    pub message: String,
    /// The names of those playlists.
    pub playlist_names: Vec<String>,
}

/// One choice setting at one level, as its page shows it (as `SettingValue` is for a number).
#[derive(Facet, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct NextEpisodeSettingView {
    /// Behind the Advanced switch, as for `SettingValue::advanced`.
    pub advanced: bool,
    /// What is in effect here: the value set, or the one it follows.
    pub value: crate::settings::NextEpisode,
    /// What it would be if reset: what the level above gives.
    pub reset_value: crate::settings::NextEpisode,
    pub is_set: bool,
}

/// The Episode order choice at one level, as `NextEpisodeSettingView` is for Next episode.
#[derive(Facet, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct EpisodeOrderSettingView {
    /// Behind the Advanced switch, as for `SettingValue::advanced`.
    pub advanced: bool,
    pub value: EpisodeSortOrder,
    pub reset_value: EpisodeSortOrder,
    pub is_set: bool,
}

/// One row of the editor's Rules section.
#[derive(Facet, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct EditorRuleView {
    /// The rule with its values. The shell edits it and sends it back whole (`SetPlaylistRule`).
    pub rule: crate::domain::PlaylistRule,
    /// What the rule does, in words ready to show.
    pub summary: String,
    /// How many episodes are left after this rule, as for `sources_count`.
    pub count: Option<u32>,
}

/// One row of the editor's Sources section.
#[derive(Facet, Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct EditorSourceView {
    /// The entry's own id, which the shell sends back to remove or move it.
    pub entry_id: String,
    pub kind: EditorSourceKind,
    /// The show's or playlist's id; empty for All shows. The pickers use these to pre-check what
    /// is already a source.
    pub target_id: String,
    /// What the row says: the show's or playlist's name, or "All shows".
    pub title: String,
    /// The show or playlist is no longer there (unsubscribed, deleted, or one this build cannot
    /// read). The row is kept so it can be removed.
    pub missing: bool,
}

#[derive(Facet, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub enum EditorSourceKind {
    Show,
    Playlist,
    AllShows,
}

/// A playlist that could not be started, and why, in words ready to show.
#[derive(Facet, Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PlaylistNoticeView {
    pub playlist_id: String,
    pub message: String,
}

/// What a playlist row shows beside its name: how many episodes, how long, and how much of
/// that is ready to play (downloaded). Counted per occurrence, as the list would play, so an
/// episode that occurs twice counts twice. An episode with no known duration counts as zero
/// seconds.
#[derive(Facet, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlaylistStats {
    pub episode_count: u32,
    pub total_secs: u64,
    pub ready_count: u32,
    pub ready_secs: u64,
}

/// Where an open playlist's page has got to.
#[derive(Facet, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub enum PlaylistViewStatus {
    /// No playlist is open.
    #[default]
    Closed,
    /// Opened, and being resolved. Nothing is known yet.
    Loading,
    /// Resolved. `total` is known (and may be zero: an empty playlist is valid), and `rows`
    /// holds what has been loaded so far.
    Ready,
    /// It could not be resolved or read, or it is not a playlist this build can read.
    Failed,
}

/// An open playlist's page (ADR-0058): the whole list is resolved at once, so the total is known
/// from the start, and the rows arrive in batches, the first quickly and the rest in the
/// background and as the shell scrolls towards them. The shell draws `total` rows, with a
/// placeholder of the same height for any index not in `rows`, so nothing shifts as they fill in
/// (US-0241).
#[derive(Facet, Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct PlaylistDetailView {
    pub playlist_id: Option<String>,
    pub title: String,
    /// A convenience playlist: no config menu, never edited or deleted.
    pub system: bool,
    pub status: PlaylistViewStatus,
    /// Why it could not be shown, in words ready to show, when `status` is `Failed`.
    pub message: Option<String>,
    /// How many episodes the list has, whether or not their rows are loaded.
    pub total: u32,
    /// The summary numbers (episodes, playtime, and what is ready to play).
    pub stats: Option<PlaylistStats>,
    /// The rows loaded so far, in order of `index`, which need not be contiguous.
    pub rows: Vec<PlaylistRowView>,
    /// This playlist is the one playing from (so its play control resumes and pauses).
    pub is_active: bool,
    pub is_playing: bool,
    /// The episode playing from this playlist, to mark its row.
    pub playing_episode_id: Option<String>,
}

/// One episode row of an open playlist. Slim on purpose: the view is sent to the shell whole on
/// every render, position ticks included, so a row carries what the row shows and not the show
/// notes.
#[derive(Facet, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PlaylistRowView {
    /// Its place in the list.
    pub index: u32,
    pub episode_id: String,
    pub title: String,
    /// The show the episode is from, so the shell can open the episode through it.
    pub subscription_id: String,
    pub show_title: String,
    /// The episode's own art, else its show's; the shell supplies the placeholder.
    pub artwork_url: Option<String>,
    pub pub_date: Option<i64>,
    pub duration_secs: Option<u32>,
    pub playback_status: PlaybackStatus,
    pub playback_position_secs: Option<u32>,
    pub download_status: DownloadStatus,
    /// Live progress of the download in flight, present only for that episode.
    pub download_received_bytes: Option<u64>,
    pub download_total_bytes: Option<u64>,
    pub download_error: Option<String>,
    /// The route this row was reached by, as an opaque value to send back with a play request,
    /// so that with Deduplicate off the right copy starts (ADR-0056).
    pub route_json: String,
    /// This place is the one playing (playing or paused): the episode the player is on, reached by
    /// this route. With Deduplicate off the same episode can be in the list twice, and only the
    /// copy that was started is current.
    pub is_current: bool,
}

/// One playlist as the library lists it.
#[derive(Facet, Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PlaylistSummary {
    pub id: String,
    pub name: String,
    /// A convenience playlist: ready-made, with no config menu, and never edited or deleted.
    pub system: bool,
    /// The row's numbers, once they have been worked out; `None` while they are pending (the
    /// shell shows a placeholder of the same size, US-0241) or if they failed. They are worked
    /// out when the library is shown, so a row keeps its last numbers while it recounts.
    pub stats: Option<PlaylistStats>,
    /// The numbers could not be worked out for this playlist: it could not be resolved, or the
    /// read failed. The row shows a small error state.
    pub stats_failed: bool,
    /// False for a playlist this build could not read (written by a newer build). It is
    /// listed so it is not silently missing, and the shell should not offer to play or edit
    /// it (ADR-0055).
    pub readable: bool,
    /// For an unreadable playlist, what is wrong, in words for the listener (the row shows it).
    pub unreadable_reason: Option<String>,
}

#[derive(Facet, Serialize, Deserialize, Clone)]
pub struct SubscriptionSummary {
    pub id: String,
    pub title: String,
    pub artwork_url: Option<String>,
    /// Queued for, or in the middle of, a refresh.
    pub refreshing: bool,
    /// Why the last refresh failed, for the row's failure indicator. Absent after a
    /// successful refresh.
    pub refresh_error: Option<String>,
}

/// The selected subscription's episode list, shown on the details page. Empty by
/// default (no subscription selected); populated after `SelectSubscription`.
#[derive(Facet, Serialize, Deserialize, Clone, Default)]
pub struct SubscriptionDetailView {
    pub subscription_id: Option<String>,
    pub title: String,
    pub artwork_url: Option<String>,
    pub episodes: Vec<EpisodeSummary>,
    pub sort_order: EpisodeSortOrder,
    pub loading: bool,
    pub error: Option<String>,
    /// A transient, non-blocking notice for a failed download *operation* (a
    /// persistence write or file removal that didn't take). Shown as a banner that
    /// leaves the episode list and its controls intact, unlike `error`. Tagged with
    /// the episode it concerns so an episode's detail page shows it only when it's
    /// about that episode, while the list shows it for any.
    pub download_notice: Option<DownloadNotice>,
    /// The open feed is queued for or being refreshed.
    pub refreshing: bool,
    /// A non-blocking warning that the list below may be out of date, because reloading
    /// it after a refresh failed. Shown as a banner above the list, which stays in place
    /// (unlike `error`, which replaces it).
    pub list_notice: Option<String>,
    /// The selected subscription's settings page. A value it hasn't set shows what it
    /// inherits from the global settings, and a reset gives that value. Default when no
    /// subscription is selected.
    pub settings: SettingsView,
}

/// A failed-download-operation notice, paired with the episode it's about. Transient
/// and non-blocking (see `SubscriptionDetailView::download_notice`).
#[derive(Facet, Serialize, Deserialize, Clone)]
pub struct DownloadNotice {
    pub episode_id: String,
    pub message: String,
}

/// Read-only projection of an `Episode` for display. Dates and durations stay raw
/// (`i64`/`u32`) so the shell can format them locale-aware; the core owns which
/// data ships and its ordering.
#[derive(Facet, Serialize, Deserialize, Clone)]
pub struct EpisodeSummary {
    pub id: String,
    pub title: String,
    /// Raw description (may contain HTML); the detail page renders it as rich text.
    pub description: Option<String>,
    /// Plain-text description for compact previews (HTML stripped, core-side).
    pub description_text: Option<String>,
    pub pub_date: Option<i64>,
    pub duration_secs: Option<u32>,
    pub artwork_url: Option<String>,
    pub playback_status: PlaybackStatus,
    pub playback_position_secs: Option<u32>,
    pub download_status: DownloadStatus,
    /// Live download progress, present only for the episode currently downloading.
    /// `received`/`total` are byte counts; `total` is absent when the server didn't
    /// report a size, in which case the shell shows an indeterminate indicator.
    /// Transient and never persisted (see `Model::active_download_progress`).
    pub download_received_bytes: Option<u64>,
    pub download_total_bytes: Option<u64>,
    /// Why the download failed, present only for a `Failed` episode. Lets the shell
    /// show the specific reason (disk full, HTTP status, …) beside Retry rather than
    /// a generic message. Transient (see `Model::download_errors`).
    pub download_error: Option<String>,
}
