//! An open playlist's page (ADR-0058).
//!
//! Opening a playlist resolves all of it, so its total is known at once, and keeps the resolved
//! list (an episode id and a route for each place in it). The rows are read in **batches** of
//! whole episodes and shown slim: the first batch comes first so the page appears quickly, the
//! next few follow in the background, and the shell asks for the batches near where it is
//! scrolling (`PlaylistRowsNeeded`), which go to the front of the queue. Any batch can be read
//! without the ones before it, so a jump in the scroll bar does not wait for every batch on the
//! way. The shell draws `total` rows and a placeholder of the same height for any it does not
//! have yet, so nothing shifts as they fill in (US-0241).
//!
//! The page is kept true while it is open (ADR-0058): it is resolved again when an episode
//! started, finished or was left (once storage has confirmed the write), when a feed refresh
//! saves, and when a download's state is saved. A refresh keeps the rows on screen and replaces
//! the loaded batches as they are read again, so nothing flickers. A newly started episode
//! enters an "In progress" list at the next of these (its position is zero until the first
//! checkpoint), and the status of a row already shown is mirrored at once (`sync_row`).
//!
//! If the first resolution fails the page is `Failed`. A later one that fails leaves what is
//! shown as it was, since it is better than an empty page.

use std::collections::{BTreeMap, HashMap, VecDeque};

use crux_core::{render::render, Command};

use crate::capabilities::storage::{StorageOperation, StorageResult};
use crate::domain::{Episode, EpisodeSource, PlaybackRoute, PlaybackStatus};
use crate::effect::Effect;
use crate::library_stats::stats_of;
use crate::model::Model;
use crate::playlist_resolver::{required_shows, resolve};
use crate::playlists::{all_playlists, find_playlist, library_order, playlist_graph};
use crate::view_model::{PlaylistDetailView, PlaylistRowView, PlaylistStats, PlaylistViewStatus};
use crate::Event;

type Cmd = Command<Effect, Event>;

/// How many rows are read at a time.
pub const BATCH: usize = 100;

/// How many batches are read in the background after the first, without the shell asking:
/// the first thousand rows are there before the listener is likely to scroll to them. Past that
/// a batch is read when the shell scrolls towards it. A number to tune by measuring (ADR-0058).
pub const BACKGROUND_BATCHES: usize = 9;

pub const COULD_NOT_LOAD: &str = "This playlist could not be loaded";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenStatus {
    Loading,
    Ready,
    Failed,
}

/// One place in the resolved list: the episode, and the route it was reached by.
#[derive(Clone, Debug)]
pub struct ListEntry {
    pub episode_id: String,
    pub route: PlaybackRoute,
}

/// A loaded row, with only what the page shows. The whole episode is dropped after it is read:
/// its show notes are most of its size and the page does not show them.
#[derive(Clone, Debug)]
pub struct LoadedRow {
    pub index: usize,
    pub episode_id: String,
    pub subscription_id: String,
    pub title: String,
    pub artwork_url: Option<String>,
    pub pub_date: Option<i64>,
    pub duration_secs: Option<u32>,
    pub playback_status: PlaybackStatus,
    pub playback_position_secs: Option<u32>,
    pub download_status: crate::domain::DownloadStatus,
    pub route_json: String,
}

#[derive(Clone, Debug)]
pub struct OpenPlaylist {
    pub playlist_id: String,
    /// The latest resolution requested. An answer to any other is dropped.
    pub seq: u32,
    pub status: OpenStatus,
    pub list: Vec<ListEntry>,
    pub stats: Option<PlaylistStats>,
    /// The rows read so far, by batch.
    pub batches: BTreeMap<usize, Vec<LoadedRow>>,
    /// Batches still to read, the next first.
    pub wanted: VecDeque<usize>,
    /// The batch being read.
    pub in_flight: Option<usize>,
}

impl OpenPlaylist {
    fn new(playlist_id: String, seq: u32, status: OpenStatus) -> Self {
        OpenPlaylist {
            playlist_id,
            seq,
            status,
            list: Vec::new(),
            stats: None,
            batches: BTreeMap::new(),
            wanted: VecDeque::new(),
            in_flight: None,
        }
    }

    fn batch_count(&self) -> usize {
        self.list.len().div_ceil(BATCH)
    }
}

/// The page is opened (the shell sends this when it appears): resolve the playlist. A page
/// that is already open for it is refreshed instead.
pub(crate) fn open(model: &mut Model, playlist_id: String) -> Cmd {
    // The same page opened again (SwiftUI shows a screen again when the one pushed above it is
    // popped) is refreshed, not started over: what is on it stays while it is read again.
    if model
        .playlist_view
        .as_ref()
        .is_some_and(|open| open.playlist_id == playlist_id)
    {
        return refresh_if_open(model).and(render());
    }
    model.playlist_view_seq += 1;
    let seq = model.playlist_view_seq;
    if find_playlist(model, &playlist_id).is_none() {
        // Unknown, or a playlist this build cannot read.
        model.playlist_view = Some(OpenPlaylist::new(playlist_id, seq, OpenStatus::Failed));
        return render();
    }
    model.playlist_view = Some(OpenPlaylist::new(playlist_id, seq, OpenStatus::Loading));
    request_resolution(model).and(render())
}

/// The page is closed: nothing more is read for it, and a late answer is dropped.
pub(crate) fn close(model: &mut Model) -> Cmd {
    model.playlist_view = None;
    render()
}

/// Reads the episodes the open playlist reaches, to resolve it.
fn request_resolution(model: &mut Model) -> Cmd {
    let Some(open) = model.playlist_view.as_ref() else {
        return Command::done();
    };
    let seq = open.seq;
    let subscription_ids = required_shows(&playlist_graph(model), &open.playlist_id).ids();
    Command::request_from_shell(StorageOperation::ListEpisodesForResolution { subscription_ids })
        .then_send(move |result| Event::PlaylistViewEpisodesRead {
            seq,
            result: Box::new(result),
        })
}

/// Something that can change what the open playlist lists has been saved: resolve it again, if
/// one is open. What is shown stays until the new list and its rows arrive.
pub(crate) fn refresh_if_open(model: &mut Model) -> Cmd {
    if model.playlist_view.is_none() {
        return Command::done();
    }
    model.playlist_view_seq += 1;
    if let Some(open) = model.playlist_view.as_mut() {
        open.seq = model.playlist_view_seq;
    }
    request_resolution(model)
}

/// Marks that something which can change a playlist's list was written, so the next
/// confirmation from storage re-resolves the open one.
pub(crate) fn mark_dirty(model: &mut Model) {
    model.playlist_view_dirty = true;
}

/// A confirmation from storage arrived: if something was written that can change the open
/// playlist, resolve it again now that the write has landed.
pub(crate) fn on_write_confirmed(model: &mut Model) -> Cmd {
    if !model.playlist_view_dirty {
        return Command::done();
    }
    model.playlist_view_dirty = false;
    refresh_if_open(model)
}

fn fail_or_keep(model: &mut Model) -> Cmd {
    if let Some(open) = model.playlist_view.as_mut() {
        if open.status == OpenStatus::Loading {
            open.status = OpenStatus::Failed;
        }
    }
    render()
}

/// The episodes have arrived: resolve, keep the list, and plan the batches to read.
pub(crate) fn on_episodes_read(model: &mut Model, seq: u32, result: StorageResult) -> Cmd {
    let Some(playlist_id) = model
        .playlist_view
        .as_ref()
        .filter(|o| o.seq == seq)
        .map(|o| o.playlist_id.clone())
    else {
        return Command::done();
    };
    let StorageResult::ResolverEpisodes(rows) = result else {
        return fail_or_keep(model);
    };
    let library = crate::playlist_resolver::Library::from_rows(
        all_playlists(model).cloned(),
        library_order(model),
        rows,
    );
    let Ok(resolved) = resolve(&library, &playlist_id) else {
        return fail_or_keep(model);
    };
    let list: Vec<ListEntry> = resolved
        .iter()
        .map(|o| ListEntry {
            episode_id: o.episode.id.clone(),
            route: o.playback_route(),
        })
        .collect();
    let stats = stats_of(&resolved);
    drop(resolved);
    drop(library);

    let Some(open) = model.playlist_view.as_mut() else {
        return Command::done();
    };
    open.list = list;
    open.stats = Some(stats);
    open.status = OpenStatus::Ready;
    open.in_flight = None;
    let count = open.batch_count();
    // Batches past the new end are gone; the ones already loaded are read again, in order, so
    // what is shown catches up (they stay on screen until replaced).
    open.batches.retain(|batch, _| *batch < count);
    let mut wanted: Vec<usize> = Vec::new();
    if count > 0 {
        wanted.push(0);
    }
    wanted.extend(open.batches.keys().copied().filter(|b| *b != 0));
    if open.batches.is_empty() {
        wanted.extend(1..=BACKGROUND_BATCHES.min(count.saturating_sub(1)));
    }
    let mut seen = std::collections::BTreeSet::new();
    wanted.retain(|b| seen.insert(*b));
    open.wanted = wanted.into();
    next_fetch(model).and(render())
}

/// Reads the next wanted batch, if none is being read.
fn next_fetch(model: &mut Model) -> Cmd {
    let Some(open) = model.playlist_view.as_mut() else {
        return Command::done();
    };
    if open.in_flight.is_some() || open.status != OpenStatus::Ready {
        return Command::done();
    }
    let count = open.batch_count();
    while let Some(batch) = open.wanted.pop_front() {
        if batch >= count {
            continue;
        }
        let start = batch * BATCH;
        let end = (start + BATCH).min(open.list.len());
        let ids: Vec<String> = open.list[start..end]
            .iter()
            .map(|e| e.episode_id.clone())
            .collect();
        open.in_flight = Some(batch);
        let seq = open.seq;
        let batch = u32::try_from(batch).unwrap_or(u32::MAX);
        return Command::request_from_shell(StorageOperation::GetEpisodes { ids }).then_send(
            move |result| Event::PlaylistViewRowsFetched {
                seq,
                batch,
                result: Box::new(result),
            },
        );
    }
    Command::done()
}

/// A batch of rows has been read.
pub(crate) fn on_rows_fetched(
    model: &mut Model,
    seq: u32,
    batch: u32,
    result: StorageResult,
) -> Cmd {
    let batch = batch as usize;
    let Some(open) = model.playlist_view.as_mut().filter(|o| o.seq == seq) else {
        return Command::done();
    };
    if open.in_flight == Some(batch) {
        open.in_flight = None;
    }
    if let StorageResult::Episodes(episodes) = result {
        let by_id: HashMap<&str, &Episode> = episodes.iter().map(|e| (e.id.as_str(), e)).collect();
        let start = batch * BATCH;
        let end = (start + BATCH).min(open.list.len());
        let rows: Vec<LoadedRow> = open
            .list
            .get(start..end)
            .unwrap_or_default()
            .iter()
            .enumerate()
            .filter_map(|(offset, entry)| {
                // An episode deleted since the list was resolved is simply not shown.
                let episode = by_id.get(entry.episode_id.as_str())?;
                Some(LoadedRow {
                    index: start + offset,
                    episode_id: episode.id.clone(),
                    subscription_id: episode.subscription_id.clone(),
                    title: episode.title.clone(),
                    artwork_url: episode.artwork_url.clone(),
                    pub_date: episode.pub_date,
                    duration_secs: episode.duration_secs,
                    playback_status: episode.playback_status.clone(),
                    playback_position_secs: episode.playback_position_secs,
                    download_status: episode.download_status.clone(),
                    // A route is a list of ids and cannot fail to serialize.
                    route_json: serde_json::to_string(&entry.route)
                        .unwrap_or_else(|_| "[]".to_string()),
                })
            })
            .collect();
        open.batches.insert(batch, rows);
    }
    // A read that failed leaves the batch unloaded; the shell scrolling to it asks again.
    next_fetch(model).and(render())
}

/// The shell is scrolling towards rows `from..to` (indices into the list): read the batches
/// that hold them, ahead of the background ones. Batches already loaded, being read or wanted
/// are left as they are.
pub(crate) fn rows_needed(model: &mut Model, from: u32, to: u32) -> Cmd {
    let Some(open) = model.playlist_view.as_mut() else {
        return Command::done();
    };
    if open.status != OpenStatus::Ready || open.list.is_empty() {
        return Command::done();
    }
    let last = open.list.len() - 1;
    let (from, to) = (
        from as usize,
        (to as usize).saturating_sub(1).max(from as usize),
    );
    let (first_batch, last_batch) = (from.min(last) / BATCH, to.min(last) / BATCH);
    // In front, nearest first, so that what the listener is heading for is read before
    // anything in the background.
    for batch in (first_batch..=last_batch).rev() {
        let loaded = open.batches.contains_key(&batch);
        if loaded || open.in_flight == Some(batch) {
            continue;
        }
        open.wanted.retain(|b| *b != batch);
        open.wanted.push_front(batch);
    }
    next_fetch(model)
}

/// An episode's play state changed in memory: show it on its row at once.
pub(crate) fn sync_row(
    model: &mut Model,
    episode_id: &str,
    status: &PlaybackStatus,
    position_secs: Option<u32>,
) {
    let Some(open) = model.playlist_view.as_mut() else {
        return;
    };
    for rows in open.batches.values_mut() {
        for row in rows.iter_mut().filter(|r| r.episode_id == episode_id) {
            row.playback_status = status.clone();
            row.playback_position_secs = position_secs;
        }
    }
}

/// The open playlist as the shell shows it.
pub(crate) fn view(model: &Model) -> PlaylistDetailView {
    let Some(open) = model.playlist_view.as_ref() else {
        return PlaylistDetailView::default();
    };
    let playlist = find_playlist(model, &open.playlist_id);
    let title = playlist.map(|p| p.name.clone()).unwrap_or_else(|| {
        // An unreadable playlist is not resolvable but is still named.
        model
            .unreadable_playlists
            .iter()
            .find(|p| p.id == open.playlist_id)
            .map(|p| p.name.clone())
            .unwrap_or_default()
    });
    let active = model
        .active_playback
        .as_ref()
        .filter(|a| matches!(&a.source, EpisodeSource::Playlist { id } if *id == open.playlist_id));
    let shows: HashMap<&str, (&str, Option<&str>)> = model
        .subscriptions
        .iter()
        .map(|s| (s.id.as_str(), (s.title.as_str(), s.artwork_url.as_deref())))
        .collect();
    let rows = open
        .batches
        .values()
        .flatten()
        .map(|row| {
            let (show_title, show_art) = shows
                .get(row.subscription_id.as_str())
                .copied()
                .unwrap_or(("", None));
            let progress = model
                .active_download_progress
                .as_ref()
                .filter(|p| p.episode_id == row.episode_id);
            PlaylistRowView {
                index: u32::try_from(row.index).unwrap_or(u32::MAX),
                episode_id: row.episode_id.clone(),
                title: row.title.clone(),
                subscription_id: row.subscription_id.clone(),
                show_title: show_title.to_string(),
                artwork_url: row
                    .artwork_url
                    .clone()
                    .or_else(|| show_art.map(str::to_string)),
                pub_date: row.pub_date,
                duration_secs: row.duration_secs,
                playback_status: row.playback_status.clone(),
                playback_position_secs: row.playback_position_secs,
                download_status: row.download_status.clone(),
                download_received_bytes: progress.map(|p| p.received_bytes),
                download_total_bytes: progress.and_then(|p| p.total_bytes),
                download_error: model.download_errors.get(&row.episode_id).cloned(),
                route_json: row.route_json.clone(),
            }
        })
        .collect();
    let status = match open.status {
        OpenStatus::Loading => PlaylistViewStatus::Loading,
        OpenStatus::Ready => PlaylistViewStatus::Ready,
        OpenStatus::Failed => PlaylistViewStatus::Failed,
    };
    PlaylistDetailView {
        playlist_id: Some(open.playlist_id.clone()),
        title,
        system: playlist.is_some_and(|p| p.is_system()),
        status,
        message: (open.status == OpenStatus::Failed).then(|| COULD_NOT_LOAD.to_string()),
        total: u32::try_from(open.list.len()).unwrap_or(u32::MAX),
        stats: open.stats,
        rows,
        is_active: active.is_some(),
        is_playing: active.is_some_and(|a| a.is_playing),
        playing_episode_id: active.map(|a| a.episode.id.clone()),
    }
}

#[cfg(test)]
mod tests;
