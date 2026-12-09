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
    pub(crate) fn new(playlist_id: String, seq: u32, status: OpenStatus) -> Self {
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
        // The batch being read was asked for under the old number, so its answer will be
        // dropped and can no longer clear this marker; left in place, it would block every later
        // read if the new resolution then failed.
        open.in_flight = None;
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

impl OpenPlaylist {
    /// Takes a newly resolved list and plans the batches to read: the first, then those already
    /// loaded (read again, in order, so what is shown catches up while it stays on screen), and,
    /// if nothing is loaded yet, the next few in the background.
    pub(crate) fn set_list(&mut self, list: Vec<ListEntry>, stats: Option<PlaylistStats>) {
        self.list = list;
        self.stats = stats;
        self.status = OpenStatus::Ready;
        self.in_flight = None;
        let count = self.batch_count();
        // Batches past the new end are gone.
        self.batches.retain(|batch, _| *batch < count);
        let mut wanted: Vec<usize> = Vec::new();
        if count > 0 {
            wanted.push(0);
        }
        wanted.extend(self.batches.keys().copied().filter(|b| *b != 0));
        if self.batches.is_empty() {
            wanted.extend(1..=BACKGROUND_BATCHES.min(count.saturating_sub(1)));
        }
        let mut seen = std::collections::BTreeSet::new();
        wanted.retain(|b| seen.insert(*b));
        self.wanted = wanted.into();
    }

    /// The next batch to read, if none is being read: its number and the episode ids in it.
    pub(crate) fn next_request(&mut self) -> Option<(u32, Vec<String>)> {
        if self.in_flight.is_some() || self.status != OpenStatus::Ready {
            return None;
        }
        let count = self.batch_count();
        while let Some(batch) = self.wanted.pop_front() {
            if batch >= count {
                continue;
            }
            let start = batch * BATCH;
            let end = (start + BATCH).min(self.list.len());
            let ids: Vec<String> = self.list[start..end]
                .iter()
                .map(|e| e.episode_id.clone())
                .collect();
            self.in_flight = Some(batch);
            return Some((u32::try_from(batch).unwrap_or(u32::MAX), ids));
        }
        None
    }

    /// A batch of episodes has been read: keep the rows. A read that failed (`None`) leaves the
    /// batch unloaded; the shell scrolling to it asks again.
    pub(crate) fn store_rows(&mut self, batch: usize, episodes: Option<&[Episode]>) {
        if self.in_flight == Some(batch) {
            self.in_flight = None;
        }
        let Some(episodes) = episodes else {
            return;
        };
        let by_id: HashMap<&str, &Episode> = episodes.iter().map(|e| (e.id.as_str(), e)).collect();
        let start = batch * BATCH;
        let end = (start + BATCH).min(self.list.len());
        let rows: Vec<LoadedRow> = self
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
        self.batches.insert(batch, rows);
    }

    /// The shell is scrolling towards rows `from..to` (indices into the list): the batches that
    /// hold them go to the front of the queue, nearest first, ahead of the background ones.
    /// Batches already loaded, being read or wanted are left as they are.
    pub(crate) fn want_rows(&mut self, from: u32, to: u32) {
        if self.status != OpenStatus::Ready || self.list.is_empty() {
            return;
        }
        let last = self.list.len() - 1;
        let (from, to) = (
            from as usize,
            (to as usize).saturating_sub(1).max(from as usize),
        );
        let (first_batch, last_batch) = (from.min(last) / BATCH, to.min(last) / BATCH);
        for batch in (first_batch..=last_batch).rev() {
            if self.batches.contains_key(&batch) || self.in_flight == Some(batch) {
                continue;
            }
            self.wanted.retain(|b| *b != batch);
            self.wanted.push_front(batch);
        }
    }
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
    open.set_list(list, Some(stats));
    next_fetch(model).and(render())
}

/// Reads the next wanted batch, if none is being read.
fn next_fetch(model: &mut Model) -> Cmd {
    let Some(open) = model.playlist_view.as_mut() else {
        return Command::done();
    };
    let seq = open.seq;
    let Some((batch, ids)) = open.next_request() else {
        return Command::done();
    };
    Command::request_from_shell(StorageOperation::GetEpisodes { ids }).then_send(move |result| {
        Event::PlaylistViewRowsFetched {
            seq,
            batch,
            result: Box::new(result),
        }
    })
}

/// A batch of rows has been read.
pub(crate) fn on_rows_fetched(
    model: &mut Model,
    seq: u32,
    batch: u32,
    result: StorageResult,
) -> Cmd {
    let Some(open) = model.playlist_view.as_mut().filter(|o| o.seq == seq) else {
        return Command::done();
    };
    let episodes = match &result {
        StorageResult::Episodes(episodes) => Some(episodes.as_slice()),
        _ => None,
    };
    open.store_rows(batch as usize, episodes);
    next_fetch(model).and(render())
}

/// The shell is scrolling towards rows `from..to`: read the batches that hold them.
pub(crate) fn rows_needed(model: &mut Model, from: u32, to: u32) -> Cmd {
    let Some(open) = model.playlist_view.as_mut() else {
        return Command::done();
    };
    open.want_rows(from, to);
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

/// The loaded rows as the shell shows them: each with its show and the state of its download.
pub(crate) fn rows_view(
    model: &Model,
    open: &OpenPlaylist,
    current: Option<&crate::model::ActivePlayback>,
) -> Vec<PlaylistRowView> {
    // The playing place is named by its episode and its route: with Deduplicate off two places
    // can hold one episode. A route with no steps (one that could not be read back) names only the
    // episode, so that is all there is to go by.
    let playing = current.map(|a| {
        let origin = a.route.origin().to_vec();
        let json = (!origin.is_empty())
            .then(|| PlaybackRoute::try_from(origin).ok())
            .flatten()
            .and_then(|r| serde_json::to_string(&r).ok());
        (a.episode.id.as_str(), json)
    });
    let shows: HashMap<&str, (&str, Option<&str>)> = model
        .subscriptions
        .iter()
        .map(|s| (s.id.as_str(), (s.title.as_str(), s.artwork_url.as_deref())))
        .collect();
    open.batches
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
                // A route names the source entry the episode came through, so it is the episode
                // *and* the route together that name a place.
                is_current: playing.as_ref().is_some_and(|(episode, route)| {
                    *episode == row.episode_id
                        && route.as_ref().is_none_or(|route| *route == row.route_json)
                }),
            }
        })
        .collect()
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
    let rows = rows_view(model, open, active);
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
