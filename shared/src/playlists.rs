//! The playlists the user has made, as the core holds them: read at launch, kept in the
//! model, and listed in the view, and the start of playback from one.
//!
//! # Starting playback from a playlist
//!
//! A playlist is resolved before anything changes (ADR-0029, `playlists-playback`), and
//! resolving needs episodes the core does not hold (ADR-0056), so a start is a short chain:
//! read the episodes the playlist reaches, resolve, pick the occurrence, read that episode
//! whole, then start it. Each step can fail or be overtaken by a newer request, and until the
//! last one succeeds whatever was playing is left alone.

use std::collections::HashMap;

use crux_core::{render::render, Command};

use crate::capabilities::storage::{StorageOperation, StorageResult};
use crate::domain::{system_playlists, EpisodeSource, PlaybackRoute, Playlist, Subscription};
use crate::effect::Effect;
use crate::model::Model;
use crate::player;
use crate::playlist_resolver::{required_shows, resolve, Library};
use crate::view_model::{PlaylistNoticeView, PlaylistSummary};
use crate::Event;

type Cmd = Command<Effect, Event>;

/// A saved playlist this build could not read (for example one with a rule written by a
/// newer build). Kept by name so it still shows, and is not played or edited; what to do
/// about it for good is ADR-0055.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnreadablePlaylist {
    pub id: String,
    pub name: String,
    /// What is wrong, in words for the listener.
    pub reason: String,
}

/// Why a request to play a playlist did not start anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaylistNoticeKind {
    /// The playlist could not be resolved or read: the work bound or the nesting limit was
    /// passed, a storage read failed, or it is not a playlist this build can read.
    CouldNotLoad,
    /// It resolved to nothing. An empty playlist is valid, but there is nothing to play.
    Empty,
    /// The episode that was pressed is no longer in the playlist (it changed since the view
    /// was drawn).
    EpisodeNotInPlaylist,
    /// Storage could not delete it, so it is still there.
    CouldNotDelete,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaylistNotice {
    pub playlist_id: String,
    pub kind: PlaylistNoticeKind,
}

/// A request to play a playlist, between its two reads.
#[derive(Clone, Debug)]
pub struct PendingPlaylistPlay {
    pub seq: u32,
    pub playlist_id: String,
    /// The episode pressed, or `None` to start at the first.
    pub episode_id: Option<String>,
    /// The route of the row pressed, if the shell sent a readable one.
    pub route: Option<PlaybackRoute>,
    /// Set once the playlist has been resolved: the occurrence to start, and the route it was
    /// reached by.
    pub chosen: Option<(String, PlaybackRoute)>,
    /// Whether the episode starts playing when it is ready. True when the request is made (it
    /// is a request for sound), and false from a Pause or an interruption while it reads, until
    /// a Play takes that back, so a late answer cannot start audio the listener has stopped.
    pub autoplay: bool,
}

/// Asks storage for every saved playlist. A metadata read, safe on a background launch.
pub(crate) fn load_all() -> Cmd {
    Command::request_from_shell(StorageOperation::LoadAllPlaylists)
        .then_send(|r| Event::PlaylistsLoaded(Box::new(r)))
}

pub(crate) fn on_loaded(model: &mut Model, result: StorageResult) -> Cmd {
    // Answered, whether or not the read worked: the list no longer waits for it.
    model.playlists_loading = false;
    match result {
        StorageResult::Playlists(stored) => {
            model.playlists.clear();
            model.unreadable_playlists.clear();
            for row in &stored {
                match Playlist::from_stored(row) {
                    Ok(playlist) => model.playlists.push(playlist),
                    Err(why) => model.unreadable_playlists.push(UnreadablePlaylist {
                        id: row.id.clone(),
                        name: row.name.clone(),
                        reason: why.message(),
                    }),
                }
            }
            model.playlists_loaded = true;
            model.playlists_error = None;
        }
        StorageResult::Error(e) => model.playlists_error = Some(e),
        unexpected => {
            model.playlists_error = Some(format!("unexpected storage result: {unexpected:?}"))
        }
    }
    render()
}

/// Every playlist the core can resolve: the convenience playlists, built by the app, then the
/// user's. The unreadable ones are in neither (they cannot be resolved).
pub(crate) fn all_playlists(model: &Model) -> impl Iterator<Item = &Playlist> {
    system_playlists().iter().chain(model.playlists.iter())
}

/// The playlist with this id, convenience or the user's.
pub(crate) fn find_playlist<'a>(model: &'a Model, id: &str) -> Option<&'a Playlist> {
    all_playlists(model).find(|p| p.id == id)
}

/// Every resolvable playlist by id, for walking a playlist's graph.
pub(crate) fn playlist_graph(model: &Model) -> HashMap<String, Playlist> {
    all_playlists(model)
        .map(|p| (p.id.clone(), p.clone()))
        .collect()
}

/// The playlists as the library lists them, in alphabetical order (case-insensitive, as the
/// shows are; locale-aware collation is `library-ordering`). The convenience playlists are
/// among them, flagged. Putting them in an order of the user's own is a later feature.
pub(crate) fn summaries(model: &Model) -> Vec<PlaylistSummary> {
    let readable = all_playlists(model).map(|p| {
        let (stats, stats_failed) = crate::library_stats::row(model, &p.id);
        PlaylistSummary {
            id: p.id.clone(),
            name: p.name.clone(),
            system: p.is_system(),
            stats,
            stats_failed,
            readable: true,
            unreadable_reason: None,
        }
    });
    let unreadable = model.unreadable_playlists.iter().map(|p| PlaylistSummary {
        id: p.id.clone(),
        name: p.name.clone(),
        system: false,
        stats: None,
        stats_failed: false,
        readable: false,
        unreadable_reason: Some(p.reason.clone()),
    });
    let mut all: Vec<PlaylistSummary> = readable.chain(unreadable).collect();
    all.sort_by_cached_key(|p| p.name.to_lowercase());
    all
}

/// The subscription ids in the library's order, as the library lists them (by title).
pub(crate) fn library_order(model: &Model) -> Vec<String> {
    let mut shows: Vec<&Subscription> = model.subscriptions.iter().collect();
    shows.sort_by_cached_key(|s| s.title.to_lowercase());
    shows.into_iter().map(|s| s.id.clone()).collect()
}

/// The words for a notice, ready to show.
pub(crate) fn notice_view(model: &Model) -> Option<PlaylistNoticeView> {
    model.playlist_notice.as_ref().map(|n| PlaylistNoticeView {
        playlist_id: n.playlist_id.clone(),
        message: match n.kind {
            PlaylistNoticeKind::CouldNotLoad => "This playlist could not be loaded",
            PlaylistNoticeKind::Empty => "This playlist is empty",
            PlaylistNoticeKind::EpisodeNotInPlaylist => {
                "That episode is no longer in this playlist"
            }
            PlaylistNoticeKind::CouldNotDelete => "This playlist could not be deleted",
        }
        .to_string(),
    })
}

/// Gives up on the pending request: nothing starts, and the reason is shown on the playlist.
fn fail(model: &mut Model, playlist_id: String, kind: PlaylistNoticeKind) -> Cmd {
    model.playlist_play = None;
    model.playlist_notice = Some(PlaylistNotice { playlist_id, kind });
    render()
}

/// The pending request, if `seq` is still the latest. An answer to an earlier request says
/// nothing about this one.
fn pending(model: &Model, seq: u32) -> Option<PendingPlaylistPlay> {
    model.playlist_play.clone().filter(|p| p.seq == seq)
}

/// The listener pressed play on a playlist, or on an episode in it. Starts the chain; does
/// nothing to the current playback yet.
pub(crate) fn play_from_playlist(
    model: &mut Model,
    playlist_id: String,
    episode_id: Option<String>,
    route_json: Option<String>,
) -> Cmd {
    model.playlist_notice = None;
    // A new request supersedes one still waiting on its reads.
    model.playlist_play = None;
    // The play control of the playlist that is already active resumes it, and after a failed
    // move-on retries it (ADR-0029); only a playlist that is not active starts at its first
    // episode. A press on an episode is a choice of that episode, and goes the long way.
    let is_active = matches!(
        model.active_playback.as_ref().map(|a| &a.source),
        Some(EpisodeSource::Playlist { id }) if *id == playlist_id
    );
    if episode_id.is_none() && is_active {
        return player::play(model).and(render());
    }
    if find_playlist(model, &playlist_id).is_none() {
        // Not a playlist this build holds: unknown, or one it could not read.
        return fail(model, playlist_id, PlaylistNoticeKind::CouldNotLoad);
    }
    // A route that will not read is treated as not sent: the first copy of the episode starts.
    let route = route_json
        .and_then(|json| serde_json::from_str::<PlaybackRoute>(&json).ok())
        .map(PlaybackRoute::into_origin);
    model.playlist_play_seq += 1;
    let seq = model.playlist_play_seq;
    let subscription_ids = required_shows(&playlist_graph(model), &playlist_id).ids();
    model.playlist_play = Some(PendingPlaylistPlay {
        seq,
        playlist_id,
        episode_id,
        route,
        chosen: None,
        autoplay: true,
    });
    Command::request_from_shell(StorageOperation::ListEpisodesForResolution { subscription_ids })
        .then_send(move |result| Event::PlaylistEpisodesRead {
            seq,
            result: Box::new(result),
        })
        .and(render())
}

/// The episodes the playlist needs have arrived: resolve, pick the occurrence, and read it.
pub(crate) fn on_episodes_read(model: &mut Model, seq: u32, result: StorageResult) -> Cmd {
    let Some(request) = pending(model, seq) else {
        return Command::done();
    };
    let StorageResult::ResolverEpisodes(rows) = result else {
        return fail(model, request.playlist_id, PlaylistNoticeKind::CouldNotLoad);
    };
    let library = Library::from_rows(all_playlists(model).cloned(), library_order(model), rows);
    let Ok(list) = resolve(&library, &request.playlist_id) else {
        return fail(model, request.playlist_id, PlaylistNoticeKind::CouldNotLoad);
    };
    if list.is_empty() {
        return fail(model, request.playlist_id, PlaylistNoticeKind::Empty);
    }
    let chosen = match (&request.episode_id, &request.route) {
        (None, _) => list.first(),
        // The exact copy: the episode and the route of the row pressed.
        (Some(id), Some(route)) => list
            .iter()
            .find(|o| o.episode.id == *id && o.playback_route().steps() == route.steps()),
        // No usable route: the first copy of the episode.
        (Some(id), None) => list.iter().find(|o| o.episode.id == *id),
    };
    let Some(chosen) = chosen else {
        return fail(
            model,
            request.playlist_id,
            PlaylistNoticeKind::EpisodeNotInPlaylist,
        );
    };
    let (episode_id, route) = (chosen.episode.id.clone(), chosen.playback_route());
    if let Some(pending) = model.playlist_play.as_mut() {
        pending.chosen = Some((episode_id.clone(), route));
    }
    Command::request_from_shell(StorageOperation::GetEpisode { id: episode_id }).then_send(
        move |result| Event::PlaylistEpisodeFetched {
            seq,
            result: Box::new(result),
        },
    )
}

/// The chosen episode has been read whole: start it, or resume it if it is already the one
/// playing from this playlist by this route. This is where the previous playback is replaced.
pub(crate) fn on_episode_fetched(model: &mut Model, seq: u32, result: StorageResult) -> Cmd {
    let Some(request) = pending(model, seq) else {
        return Command::done();
    };
    let (StorageResult::Episode(episode), Some((_, route))) = (result, request.chosen.clone())
    else {
        return fail(model, request.playlist_id, PlaylistNoticeKind::CouldNotLoad);
    };
    model.playlist_play = None;
    model.playlist_notice = None;
    let source = EpisodeSource::Playlist {
        id: request.playlist_id,
    };
    // The episode that is already playing is not loaded again, whatever it was playing from:
    // it carries on, and is now played from this playlist by this route. Not while a move-on
    // is in flight or waiting, when it has finished and choosing it starts it afresh.
    let is_active = model
        .active_playback
        .as_ref()
        .is_some_and(|a| a.episode.id == episode.id)
        && model.advance.is_none()
        && model.advance_retry.is_none();
    if is_active {
        return player::resume_in_context(model, source, route, request.autoplay);
    }
    player::start_episode(model, episode, source, route, request.autoplay)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{PlaylistRule, PlaylistSource, PlaylistSourceEntry, StoredPlaylist};
    use crate::{Pollux, ViewModel};
    use crux_core::App;

    fn stored(id: &str, name: &str, rules: Vec<String>) -> StoredPlaylist {
        StoredPlaylist {
            id: id.to_string(),
            name: name.to_string(),
            sources: vec![PlaylistSourceEntry::new(PlaylistSource::AllShows)],
            rules,
            unread_sources: vec![],
        }
    }

    fn rule_json(rule: &PlaylistRule) -> String {
        serde_json::to_string(rule).expect("a rule should serialize")
    }

    fn view(model: &Model) -> ViewModel {
        Pollux.view(model)
    }

    #[test]
    fn started_asks_storage_for_the_playlists() {
        let mut model = Model::default();
        let mut cmd = Pollux.update(Event::Started, &mut model);
        let asked = cmd.effects().any(|e| {
            matches!(&e, Effect::Storage(r)
                if matches!(r.operation, StorageOperation::LoadAllPlaylists))
        });
        assert!(asked, "expected a LoadAllPlaylists storage effect");
    }

    /// What the library lists for the user's own playlists: name and whether it could be read.
    /// The convenience playlists, which are always there, are left out.
    fn listed_user_playlists(model: &Model) -> Vec<(String, bool)> {
        view(model)
            .library
            .playlists
            .into_iter()
            .filter(|p| !p.system)
            .map(|p| (p.name, p.readable))
            .collect()
    }

    #[test]
    fn loaded_playlists_are_kept_and_listed_alphabetically() {
        let mut model = Model::default();
        let rows = vec![
            stored("a", "Morning", vec![rule_json(&PlaylistRule::Deduplicate)]),
            stored("b", "Commute", vec![]),
        ];
        let _ = Pollux.update(
            Event::PlaylistsLoaded(Box::new(StorageResult::Playlists(rows))),
            &mut model,
        );
        assert!(model.playlists_loaded);
        assert_eq!(model.playlists.len(), 2);
        assert_eq!(model.playlists[0].rules, vec![PlaylistRule::Deduplicate]);
        // Alphabetical, not the order they were saved in.
        assert_eq!(
            listed_user_playlists(&model),
            [("Commute".to_string(), true), ("Morning".to_string(), true)]
        );
    }

    #[test]
    fn a_playlist_with_a_rule_this_build_cannot_read_is_listed_as_unreadable() {
        let mut model = Model::default();
        let rows = vec![
            stored("a", "Morning", vec![]),
            stored("b", "From the future", vec![r#"{"ByMood":{}}"#.to_string()]),
        ];
        let _ = Pollux.update(
            Event::PlaylistsLoaded(Box::new(StorageResult::Playlists(rows))),
            &mut model,
        );
        // Not in the model as a playlist, so nothing resolves or edits it.
        assert_eq!(model.playlists.len(), 1);
        assert_eq!(
            listed_user_playlists(&model),
            [
                ("From the future".to_string(), false),
                ("Morning".to_string(), true)
            ]
        );
    }

    #[test]
    fn a_playlist_with_a_source_this_build_cannot_read_is_unreadable_and_says_so() {
        let mut model = Model::default();
        let mut future = stored("b", "From the future", vec![]);
        future.unread_sources = vec!["tag".to_string()];
        let rows = vec![stored("a", "Morning", vec![]), future];
        let _ = Pollux.update(
            Event::PlaylistsLoaded(Box::new(StorageResult::Playlists(rows))),
            &mut model,
        );
        // Not in the model as a playlist: it would play without the source, and saving it
        // would drop the source for good (ADR-0055).
        assert_eq!(model.playlists.len(), 1);
        let listed = Pollux.view(&model).library.playlists;
        let theirs = listed
            .iter()
            .find(|p| p.name == "From the future")
            .expect("listed");
        assert!(!theirs.readable);
        let reason = theirs.unreadable_reason.as_deref().expect("a reason");
        assert!(reason.contains("a source"), "{reason}");
        let mine = listed.iter().find(|p| p.name == "Morning").expect("listed");
        assert!(mine.readable && mine.unreadable_reason.is_none());
    }

    #[test]
    fn a_playlist_whose_sources_share_an_id_is_unreadable_and_says_it_looks_damaged() {
        let mut model = Model::default();
        let mut damaged = stored("b", "Damaged", vec![]);
        let entry = damaged.sources[0].clone();
        damaged.sources.push(entry);
        let _ = Pollux.update(
            Event::PlaylistsLoaded(Box::new(StorageResult::Playlists(vec![damaged]))),
            &mut model,
        );
        assert!(model.playlists.is_empty());
        let listed = Pollux.view(&model).library.playlists;
        let reason = listed
            .iter()
            .find(|p| p.name == "Damaged")
            .and_then(|p| p.unreadable_reason.clone())
            .expect("a reason");
        assert!(reason.contains("damaged"), "{reason}");
    }

    #[test]
    fn an_unreadable_rule_says_it_is_a_rule() {
        let mut model = Model::default();
        let rows = vec![stored(
            "b",
            "From the future",
            vec![r#"{"ByMood":{}}"#.to_string()],
        )];
        let _ = Pollux.update(
            Event::PlaylistsLoaded(Box::new(StorageResult::Playlists(rows))),
            &mut model,
        );
        let listed = Pollux.view(&model).library.playlists;
        let reason = listed
            .iter()
            .find(|p| p.name == "From the future")
            .and_then(|p| p.unreadable_reason.clone())
            .expect("a reason");
        assert!(
            reason.contains("a rule") && reason.contains("newer version"),
            "{reason}"
        );
    }

    #[test]
    fn a_failed_read_is_reported_and_leaves_playlists_not_loaded() {
        let mut model = Model::default();
        let _ = Pollux.update(
            Event::PlaylistsLoaded(Box::new(StorageResult::Error("db locked".to_string()))),
            &mut model,
        );
        assert!(!model.playlists_loaded);
        assert_eq!(
            view(&model).library.playlists_error.as_deref(),
            Some("db locked")
        );
        // The user's playlists are not known, but the convenience ones do not depend on storage.
        assert!(listed_user_playlists(&model).is_empty());
    }

    #[test]
    fn a_later_good_answer_clears_the_error_and_replaces_the_list() {
        let mut model = Model::default();
        let _ = Pollux.update(
            Event::PlaylistsLoaded(Box::new(StorageResult::Error("db locked".to_string()))),
            &mut model,
        );
        let _ = Pollux.update(
            Event::PlaylistsLoaded(Box::new(StorageResult::Playlists(vec![stored(
                "a",
                "Morning",
                vec![],
            )]))),
            &mut model,
        );
        assert!(model.playlists_loaded);
        assert!(view(&model).library.playlists_error.is_none());
        assert_eq!(listed_user_playlists(&model).len(), 1);
    }

    #[test]
    fn a_failed_read_can_be_tried_again_and_only_after_it_failed() {
        let mut model = Model::default();
        // Nothing failed: nothing to try again.
        let effects: Vec<Effect> = Pollux
            .update(Event::RetryPlaylistsLoad, &mut model)
            .effects()
            .collect();
        assert!(effects.is_empty());

        let _ = Pollux.update(
            Event::PlaylistsLoaded(Box::new(StorageResult::Error("db locked".to_string()))),
            &mut model,
        );
        let effects: Vec<Effect> = Pollux
            .update(Event::RetryPlaylistsLoad, &mut model)
            .effects()
            .collect();
        assert!(effects.iter().any(|e| matches!(
            e,
            Effect::Storage(r) if matches!(r.operation, StorageOperation::LoadAllPlaylists)
        )));
        // The error stays until the new answer, which clears it.
        assert!(view(&model).library.playlists_error.is_some());
        let _ = Pollux.update(
            Event::PlaylistsLoaded(Box::new(StorageResult::Playlists(vec![stored(
                "a",
                "Morning",
                vec![],
            )]))),
            &mut model,
        );
        assert!(view(&model).library.playlists_error.is_none());
        assert_eq!(listed_user_playlists(&model).len(), 1);
    }

    // --- the convenience playlists ---

    #[test]
    fn the_convenience_playlists_are_listed_even_before_anything_has_loaded() {
        let model = Model::default();
        let listed: Vec<(String, bool, bool)> = view(&model)
            .library
            .playlists
            .into_iter()
            .map(|p| (p.name, p.system, p.readable))
            .collect();
        assert_eq!(
            listed,
            [
                ("All subscriptions".to_string(), true, true),
                ("In progress".to_string(), true, true)
            ]
        );
    }

    #[test]
    fn the_convenience_playlists_sit_among_the_users_alphabetically() {
        let mut model = Model::default();
        let _ = Pollux.update(
            Event::PlaylistsLoaded(Box::new(StorageResult::Playlists(vec![
                stored("a", "Zebra", vec![]),
                stored("b", "Beta", vec![]),
            ]))),
            &mut model,
        );
        let names: Vec<String> = view(&model)
            .library
            .playlists
            .into_iter()
            .map(|p| p.name)
            .collect();
        assert_eq!(names, ["All subscriptions", "Beta", "In progress", "Zebra"]);
    }

    #[test]
    fn a_convenience_playlist_can_be_found_like_any_other() {
        let model = Model::default();
        for playlist in system_playlists() {
            assert_eq!(
                find_playlist(&model, &playlist.id).map(|p| p.name.as_str()),
                Some(playlist.name.as_str())
            );
        }
        assert!(find_playlist(&model, "nope").is_none());
    }
}

#[cfg(test)]
mod play_tests;
