//! Moving on when a playlist episode ends (ADR-0049, ADR-0056).
//!
//! When the episode ends the playlist is resolved again, at that moment, and the next episode
//! is the one that follows the finished one in the list. The chain is the same shape as
//! starting a playlist (`playlists.rs`): read the episodes the playlist reaches, resolve, pick
//! the successor, read it whole, then start it. The finished episode is marked played only
//! when the successor is about to start, so the list is read while it is still in its place.
//!
//! **The finished episode is always the anchor.** ADR-0049 describes the anchor as needed only
//! when something has changed since the episode started (marked played by hand, a queue that
//! drained, a retry after a failed advance) or when a status filter was edited while it
//! played, and as unused at a normal advance. Passing it every time gives the same list when
//! nothing has changed, and it is what makes those cases work without tracking whether they
//! happened: a status filter edited while the episode played still holds it, and a retry after
//! a failure still finds an episode that is already marked played. It also protects a "not
//! played" or "in progress" playlist from a stored position that was last saved before the
//! episode's final stretch.
//!
//! **Nothing follows, or the finished copy is gone** (its source entry was removed, or its
//! playlist stopped providing it): playback ends, as it does for a show. **A deleted
//! playlist** ends the same way. **A failed resolution** never advances: the episode is
//! completed, and the player waits on it with "Couldn't load the playlist" until Play tries
//! again (`player::wait_after_failed_advance`). That wait is not saved.
//!
//! **"From the top"** (the playlist's `next_episode` setting, else the global one) chooses the
//! successor differently: the first episode of the list that is not played, the finished one
//! counting as played, and playback ends when every episode is played (ADR-0049).
//!
//! Not built: the queue that plays before the playlist resumes (ADR-0046).

use crux_core::{render::render, Command};

use crate::capabilities::storage::{StorageOperation, StorageResult};
use crate::domain::{EpisodeSource, PlaybackRoute, PlaybackStatus};
use crate::effect::Effect;
use crate::model::Model;
use crate::player;
use crate::playlist_resolver::{required_shows, resolve_anchored, Anchor, Library};
use crate::playlists::{all_playlists, find_playlist, library_order, playlist_graph};
use crate::settings::{self, NextEpisode};
use crate::Event;

type Cmd = Command<Effect, Event>;

/// What the player shows while it waits after a move-on that could not be worked out.
pub const COULDNT_LOAD: &str = "Couldn't load the playlist";

/// A move-on in flight, between its reads.
#[derive(Clone, Debug)]
pub struct Advance {
    pub seq: u32,
    /// The load the finished episode belongs to. If it has changed when an answer arrives,
    /// something else has started and this move-on is dropped.
    pub session: u32,
    pub playlist_id: String,
    pub anchor: Anchor,
    /// The episode that follows, and the route it was reached by, once the list is resolved.
    pub next: Option<(String, PlaybackRoute)>,
    /// Whether the successor starts playing. True until the listener pauses (or the system
    /// does) while the reads are out, so a late answer cannot undo a request for silence.
    pub autoplay: bool,
}

/// The wait after a failed move-on: what Play needs to try again.
#[derive(Clone, Debug)]
pub struct AdvanceRetry {
    pub playlist_id: String,
    pub anchor: Anchor,
}

/// The active episode reached its end. If it was played from a playlist, starts moving on and
/// returns the command; otherwise (a show, or a playlist that has been deleted) returns `None`
/// and the caller ends playback.
pub(crate) fn begin(model: &mut Model) -> Option<Cmd> {
    let active = model.active_playback.as_ref()?;
    let EpisodeSource::Playlist { id } = &active.source else {
        return None;
    };
    let playlist_id = id.clone();
    let anchor = Anchor::new(active.episode.id.clone(), &active.route);
    let session = active.session;
    if find_playlist(model, &playlist_id).is_none() {
        // Deleted, so its playing episode has finished and playback ends. Before the playlists
        // have loaded at launch it is only unknown, so wait and let Play try again.
        if model.playlists_loaded {
            return None;
        }
        return Some(fail(model, playlist_id, anchor));
    }
    Some(request(model, playlist_id, anchor, session))
}

/// Play, after a failed move-on: resolve again from the same anchor.
pub(crate) fn retry(model: &mut Model) -> Cmd {
    let Some(retry) = model.advance_retry.clone() else {
        return Command::done();
    };
    let Some(session) = model.active_playback.as_ref().map(|a| a.session) else {
        return Command::done();
    };
    if model.playlists_loaded && find_playlist(model, &retry.playlist_id).is_none() {
        // Deleted while it waited: nothing to move on in.
        return player::complete(model);
    }
    // The listener asked to play, so the player shows playing while the retry reads, as it does
    // for a move-on at the end of an episode. That is what lets a Pause or an interruption during
    // the read reach the move-on and cue the successor instead of starting it.
    if let Some(active) = model.active_playback.as_mut() {
        active.is_playing = true;
        active.error = None;
    }
    request(model, retry.playlist_id, retry.anchor, session).and(render())
}

fn request(model: &mut Model, playlist_id: String, anchor: Anchor, session: u32) -> Cmd {
    model.playlist_play_seq += 1;
    let seq = model.playlist_play_seq;
    let subscription_ids = required_shows(&playlist_graph(model), &playlist_id).ids();
    model.advance = Some(Advance {
        seq,
        session,
        playlist_id,
        anchor,
        next: None,
        autoplay: true,
    });
    Command::request_from_shell(StorageOperation::ListEpisodesForResolution { subscription_ids })
        .then_send(move |result| Event::AdvanceEpisodesRead {
            seq,
            result: Box::new(result),
        })
}

/// The move-on `seq`, if it is still the latest and the episode it is for is still the one
/// playing. Anything else started since, so its answer says nothing.
fn current(model: &Model, seq: u32) -> Option<Advance> {
    model
        .advance
        .clone()
        .filter(|a| a.seq == seq && player::is_current(model, a.session))
}

fn fail(model: &mut Model, playlist_id: String, anchor: Anchor) -> Cmd {
    model.advance = None;
    model.advance_retry = Some(AdvanceRetry {
        playlist_id,
        anchor,
    });
    player::wait_after_failed_advance(model, COULDNT_LOAD)
}

/// The episodes have arrived: resolve with the finished episode held in place, and take what
/// follows it.
pub(crate) fn on_episodes_read(model: &mut Model, seq: u32, result: StorageResult) -> Cmd {
    let Some(advance) = current(model, seq) else {
        return Command::done();
    };
    let StorageResult::ResolverEpisodes(rows) = result else {
        return fail(model, advance.playlist_id, advance.anchor);
    };
    let library = Library::from_rows(all_playlists(model).cloned(), library_order(model), rows);
    let Ok(list) = resolve_anchored(&library, &advance.playlist_id, Some(&advance.anchor)) else {
        return fail(model, advance.playlist_id, advance.anchor);
    };
    // "Next" is the one after the finished copy, or with "From the top" the first episode of
    // the list that is not played. Either way the finished copy has to still be in the list:
    // one that left it for a list change ends playback (ADR-0049). The setting is the active
    // playlist's own, else the global one, and does not follow the route (ADR-0044).
    let next_episode = settings::resolve(
        model
            .playlist_settings
            .get(&advance.playlist_id)
            .into_iter()
            .chain([&model.global_settings]),
    )
    .next_episode;
    let finished = advance.anchor.episode_id().to_string();
    let next = list
        .iter()
        .position(|o| advance.anchor.is_occurrence(o))
        .and_then(|i| match next_episode {
            NextEpisode::PlayNext => list.get(i + 1),
            // The finished episode counts as played, every copy of it: it has not been marked
            // yet, and picking it again would replay the first episode for ever.
            NextEpisode::FromTheTop => list.iter().find(|o| {
                o.episode.id != finished && o.episode.playback_status != PlaybackStatus::Played
            }),
        })
        .map(|o| (o.episode.id.clone(), o.playback_route()));
    let Some((episode_id, route)) = next else {
        // Nothing follows it, or its copy is no longer in the list: playback ends.
        return player::complete(model);
    };
    if let Some(pending) = model.advance.as_mut() {
        pending.next = Some((episode_id.clone(), route));
    }
    Command::request_from_shell(StorageOperation::GetEpisode { id: episode_id }).then_send(
        move |result| Event::AdvanceEpisodeFetched {
            seq,
            result: Box::new(result),
        },
    )
}

/// The successor has been read whole: mark the finished episode played and start it.
pub(crate) fn on_episode_fetched(model: &mut Model, seq: u32, result: StorageResult) -> Cmd {
    let Some(advance) = current(model, seq) else {
        return Command::done();
    };
    let (StorageResult::Episode(mut next), Some((_, route))) = (result, advance.next.clone())
    else {
        return fail(model, advance.playlist_id, advance.anchor);
    };
    // The successor was read before the finished episode is marked played. When it is another
    // copy of that same episode (Deduplicate off) what was read is the old, in-progress state,
    // so it is brought up to date: a played episode starts again from the top.
    if model
        .active_playback
        .as_ref()
        .is_some_and(|a| a.episode.id == next.id)
    {
        next.playback_status = PlaybackStatus::Played;
        next.playback_position_secs = Some(0);
    }
    let source = EpisodeSource::Playlist {
        id: advance.playlist_id,
    };
    let settled = player::settle_finished(model);
    settled.and(player::start_episode(
        model,
        next,
        source,
        route,
        advance.autoplay,
    ))
}

#[cfg(test)]
mod tests;
