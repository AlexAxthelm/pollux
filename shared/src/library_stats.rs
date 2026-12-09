//! The numbers on the library's playlist rows (ADR-0058): how many episodes, how long, and how
//! much is ready to play.
//!
//! They are worked out when the library is shown (the shell sends `LibraryShown`, and again
//! after a refresh, and more triggers can be added), from **one read** for every show the
//! playlists reach together, resolving each playlist from that one answer. A row keeps its
//! last numbers while it recounts, so nothing flickers back to a placeholder; a playlist that
//! cannot be resolved, or a failed read, marks its row failed. Nothing is cached beyond the
//! last result (ADR-0056).

use std::collections::HashMap;

use crux_core::{render::render, Command};

use crate::capabilities::storage::{StorageOperation, StorageResult};
use crate::domain::DownloadStatus;
use crate::effect::Effect;
use crate::model::Model;
use crate::playlist_resolver::{required_shows_for_all, resolve, Library, Occurrence};
use crate::playlists::{all_playlists, library_order, playlist_graph};
use crate::view_model::PlaylistStats;
use crate::Event;

type Cmd = Command<Effect, Event>;

/// What the library knows about one playlist row's numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowStats {
    Ready(PlaylistStats),
    Failed,
}

/// The numbers for a resolved list. Every occurrence counts, as the list would play it.
pub(crate) fn stats_of(list: &[Occurrence<'_>]) -> PlaylistStats {
    let mut stats = PlaylistStats::default();
    for occurrence in list {
        let secs = u64::from(occurrence.episode.duration_secs.unwrap_or(0));
        stats.episode_count = stats.episode_count.saturating_add(1);
        stats.total_secs = stats.total_secs.saturating_add(secs);
        if occurrence.episode.download_status == DownloadStatus::Downloaded {
            stats.ready_count = stats.ready_count.saturating_add(1);
            stats.ready_secs = stats.ready_secs.saturating_add(secs);
        }
    }
    stats
}

/// What a row shows: its numbers if they are ready, and whether they failed. Both false and
/// `None` means pending.
pub(crate) fn row(model: &Model, playlist_id: &str) -> (Option<PlaylistStats>, bool) {
    match model.library_stats.get(playlist_id) {
        Some(RowStats::Ready(stats)) => (Some(*stats), false),
        Some(RowStats::Failed) => (None, true),
        None => (None, false),
    }
}

/// The library is on screen (or a refresh finished while it was): count the rows again.
pub(crate) fn on_shown(model: &mut Model) -> Cmd {
    model.library_stats_wanted = true;
    maybe_request(model)
}

/// Sends the read if the numbers are wanted and what they depend on is in. Called when the
/// library is shown and when the shows or the playlists finish loading, whichever comes last.
/// The shows are needed because an All shows source takes its episodes from them, and the
/// playlists so that the user's own are counted too (the convenience ones always are).
pub(crate) fn maybe_request(model: &mut Model) -> Cmd {
    if !model.library_stats_wanted || !model.subscriptions_loaded || model.playlists_loading {
        return Command::done();
    }
    model.library_stats_wanted = false;
    model.library_stats_seq += 1;
    let seq = model.library_stats_seq;
    let subscription_ids = required_shows_for_all(&playlist_graph(model)).ids();
    Command::request_from_shell(StorageOperation::ListEpisodesForResolution { subscription_ids })
        .then_send(move |result| Event::LibraryEpisodesRead {
            seq,
            result: Box::new(result),
        })
}

/// The episodes have arrived: resolve every playlist from them.
pub(crate) fn on_read(model: &mut Model, seq: u32, result: StorageResult) -> Cmd {
    if seq != model.library_stats_seq {
        return Command::done();
    }
    let mut counted: HashMap<String, RowStats> = HashMap::new();
    match result {
        StorageResult::ResolverEpisodes(rows) => {
            let library =
                Library::from_rows(all_playlists(model).cloned(), library_order(model), rows);
            for playlist in all_playlists(model) {
                let outcome = match resolve(&library, &playlist.id) {
                    Ok(list) => RowStats::Ready(stats_of(&list)),
                    Err(_) => RowStats::Failed,
                };
                counted.insert(playlist.id.clone(), outcome);
            }
        }
        // The read failed: no row can be counted, and the next time the library is shown asks
        // again.
        _ => {
            for playlist in all_playlists(model) {
                counted.insert(playlist.id.clone(), RowStats::Failed);
            }
        }
    }
    model.library_stats = counted;
    render()
}

#[cfg(test)]
mod tests;
