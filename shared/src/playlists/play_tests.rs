//! Starting playback from a playlist: the chain of reads, what each failure leaves alone, and
//! which copy of an episode starts. See the module docs in `playlists.rs`.

use crux_core::App;

use super::*;
use crate::capabilities::player::PlayerOperation;
use crate::domain::{
    DownloadStatus, Episode, PlaybackStatus, PlaylistSource, PlaylistSourceEntry, ResolverEpisode,
};
use crate::Pollux;

fn sub(id: &str, title: &str) -> Subscription {
    Subscription {
        id: id.to_string(),
        feed_url: format!("https://example.com/{id}.rss"),
        title: title.to_string(),
        artwork_url: None,
        description: None,
        last_refreshed: None,
        created_at: 0,
        etag: None,
        last_modified: None,
        last_refresh_error: None,
        retry_after_until: None,
    }
}

fn row(id: &str, show: &str, date: i64) -> ResolverEpisode {
    ResolverEpisode {
        id: id.to_string(),
        subscription_id: show.to_string(),
        title: id.to_string(),
        pub_date: Some(date),
        duration_secs: None,
        playback_status: PlaybackStatus::Unplayed,
        playback_position_secs: None,
        download_status: crate::domain::DownloadStatus::NotDownloaded,
    }
}

fn full(id: &str, show: &str) -> Episode {
    Episode {
        id: id.to_string(),
        feed_guid: format!("{id}-guid"),
        subscription_id: show.to_string(),
        title: format!("Episode {id}"),
        description: None,
        pub_date: Some(1),
        duration_secs: Some(600),
        enclosure_url: format!("https://example.com/{id}.mp3"),
        artwork_url: None,
        playback_status: PlaybackStatus::Unplayed,
        playback_position_secs: None,
        download_status: DownloadStatus::NotDownloaded,
        is_flagged: false,
        file_size_bytes: None,
        local_path: None,
    }
}

fn entry(source: PlaylistSource) -> PlaylistSourceEntry {
    PlaylistSourceEntry::new(source)
}

fn show(id: &str) -> PlaylistSourceEntry {
    entry(PlaylistSource::Subscription { id: id.to_string() })
}

fn playlist(id: &str, sources: Vec<PlaylistSourceEntry>) -> Playlist {
    Playlist {
        id: id.to_string(),
        name: format!("Playlist {id}"),
        sources,
        rules: vec![],
    }
}

fn model_with(playlists: Vec<Playlist>) -> Model {
    Model {
        subscriptions: vec![sub("a", "Alpha"), sub("b", "Beta")],
        playlists,
        ..Model::default()
    }
}

fn send(model: &mut Model, event: Event) -> Vec<Effect> {
    Pollux.update(event, model).effects().collect()
}

fn storage_ops(effects: &[Effect]) -> Vec<StorageOperation> {
    effects
        .iter()
        .filter_map(|e| match e {
            Effect::Storage(r) => Some(r.operation.clone()),
            _ => None,
        })
        .collect()
}

fn player_ops(effects: &[Effect]) -> Vec<PlayerOperation> {
    effects
        .iter()
        .filter_map(|e| match e {
            Effect::Player(r) => Some(r.operation.clone()),
            _ => None,
        })
        .collect()
}

fn press(model: &mut Model, playlist: &str, episode: Option<&str>, route: Option<&str>) -> u32 {
    send(
        model,
        Event::PlayFromPlaylist {
            playlist_id: playlist.to_string(),
            episode_id: episode.map(str::to_string),
            route_json: route.map(str::to_string),
        },
    );
    model.playlist_play_seq
}

fn answer_read(model: &mut Model, seq: u32, rows: Vec<ResolverEpisode>) -> Vec<Effect> {
    send(
        model,
        Event::PlaylistEpisodesRead {
            seq,
            result: Box::new(StorageResult::ResolverEpisodes(rows)),
        },
    )
}

fn answer_fetch(model: &mut Model, seq: u32, episode: Episode) -> Vec<Effect> {
    send(
        model,
        Event::PlaylistEpisodeFetched {
            seq,
            result: Box::new(StorageResult::Episode(episode)),
        },
    )
}

/// Presses play on `playlist` and answers both reads, so that `episode` is playing from it.
fn playing(
    model: &mut Model,
    playlist: &str,
    episode: &str,
    show: &str,
    rows: Vec<ResolverEpisode>,
) {
    let seq = press(model, playlist, Some(episode), None);
    answer_read(model, seq, rows);
    answer_fetch(model, seq, full(episode, show));
}

fn notice(model: &Model) -> Option<String> {
    Pollux
        .view(model)
        .library
        .playlist_notice
        .map(|n| n.message)
}

fn active_id(model: &Model) -> Option<&str> {
    model
        .active_playback
        .as_ref()
        .map(|a| a.episode.id.as_str())
}

#[test]
fn a_request_reads_only_the_shows_the_playlist_reaches() {
    let mut model = model_with(vec![playlist("p", vec![show("a")])]);

    let effects = send(
        &mut model,
        Event::PlayFromPlaylist {
            playlist_id: "p".into(),
            episode_id: None,
            route_json: None,
        },
    );

    let reads: Vec<_> = storage_ops(&effects)
        .into_iter()
        .filter_map(|op| match op {
            StorageOperation::ListEpisodesForResolution { subscription_ids } => subscription_ids,
            _ => None,
        })
        .collect();
    assert_eq!(reads, vec![vec!["a".to_string()]]);
    // Nothing has started or stopped yet.
    assert!(model.active_playback.is_none());
}

#[test]
fn an_all_shows_source_reads_every_show() {
    let mut model = model_with(vec![playlist("p", vec![entry(PlaylistSource::AllShows)])]);
    let effects = send(
        &mut model,
        Event::PlayFromPlaylist {
            playlist_id: "p".into(),
            episode_id: None,
            route_json: None,
        },
    );
    assert!(storage_ops(&effects).iter().any(|op| matches!(
        op,
        StorageOperation::ListEpisodesForResolution {
            subscription_ids: None
        }
    )));
}

#[test]
fn resolving_picks_the_first_episode_and_reads_it_whole() {
    let mut model = model_with(vec![playlist("p", vec![show("a")])]);
    let seq = press(&mut model, "p", None, None);

    // Newest first within a show: a2 is first.
    let effects = answer_read(
        &mut model,
        seq,
        vec![row("a1", "a", 10), row("a2", "a", 20)],
    );

    assert!(storage_ops(&effects)
        .iter()
        .any(|op| matches!(op, StorageOperation::GetEpisode { id } if id == "a2")));
    // Still nothing playing: the episode has not been read yet.
    assert!(model.active_playback.is_none());
}

#[test]
fn the_chosen_episode_starts_from_the_playlist_with_its_route_saved() {
    let p = playlist("p", vec![show("a")]);
    let entry_id = p.sources[0].id.clone();
    let mut model = model_with(vec![p]);
    let seq = press(&mut model, "p", None, None);
    answer_read(&mut model, seq, vec![row("a2", "a", 20)]);

    let effects = answer_fetch(&mut model, seq, full("a2", "a"));

    let active = model
        .active_playback
        .as_ref()
        .expect("a2 should be playing");
    assert_eq!(active.episode.id, "a2");
    assert_eq!(active.source, EpisodeSource::Playlist { id: "p".into() });
    assert_eq!(active.route.steps().len(), 1);
    assert!(active.is_playing);
    // The context a relaunch restores names the playlist and carries the route.
    let saved = storage_ops(&effects).into_iter().find_map(|op| match op {
        StorageOperation::SavePlayContext {
            source, route_json, ..
        } => Some((source, route_json)),
        _ => None,
    });
    let (source, route_json) = saved.expect("the play context should be saved");
    assert_eq!(source, EpisodeSource::Playlist { id: "p".into() });
    assert!(route_json.contains(&entry_id), "{route_json}");
    assert!(player_ops(&effects)
        .iter()
        .any(|op| matches!(op, PlayerOperation::Load { .. })));
    assert!(notice(&model).is_none());
}

#[test]
fn the_pressed_episode_starts_at_its_own_place_in_the_list() {
    let mut model = model_with(vec![playlist("p", vec![show("a")])]);
    let seq = press(&mut model, "p", Some("a1"), None);
    let effects = answer_read(
        &mut model,
        seq,
        vec![row("a1", "a", 10), row("a2", "a", 20)],
    );
    assert!(storage_ops(&effects)
        .iter()
        .any(|op| matches!(op, StorageOperation::GetEpisode { id } if id == "a1")));
}

#[test]
fn the_route_of_the_pressed_row_picks_the_exact_copy() {
    // The same episode twice (no Deduplicate): through the show entry and through All shows.
    let p = playlist("p", vec![show("a"), entry(PlaylistSource::AllShows)]);
    let all_shows_entry = p.sources[1].id.clone();
    let route = PlaybackRoute::from_playlist_steps([("p".to_string(), all_shows_entry.clone())]);
    let route_json = serde_json::to_string(&route).expect("a route serializes");
    let mut model = model_with(vec![p]);

    let seq = press(&mut model, "p", Some("a1"), Some(&route_json));
    answer_read(&mut model, seq, vec![row("a1", "a", 10)]);
    answer_fetch(&mut model, seq, full("a1", "a"));

    let chosen = &model.active_playback.as_ref().expect("a1 playing").route;
    assert_eq!(chosen.steps(), route.steps());
}

#[test]
fn without_a_route_the_first_copy_of_the_episode_starts() {
    let p = playlist("p", vec![show("a"), entry(PlaylistSource::AllShows)]);
    let show_entry = p.sources[0].id.clone();
    let mut model = model_with(vec![p]);

    let seq = press(&mut model, "p", Some("a1"), None);
    answer_read(&mut model, seq, vec![row("a1", "a", 10)]);
    answer_fetch(&mut model, seq, full("a1", "a"));

    let route = &model.active_playback.as_ref().expect("a1 playing").route;
    assert!(matches!(
        route.steps(),
        [crate::domain::RouteStep::Playlist { entry_id, .. }] if *entry_id == show_entry
    ));
}

#[test]
fn a_route_that_will_not_read_is_treated_as_not_sent() {
    let mut model = model_with(vec![playlist("p", vec![show("a")])]);
    let seq = press(&mut model, "p", Some("a1"), Some("not json"));
    let effects = answer_read(&mut model, seq, vec![row("a1", "a", 10)]);
    assert!(storage_ops(&effects)
        .iter()
        .any(|op| matches!(op, StorageOperation::GetEpisode { id } if id == "a1")));
}

#[test]
fn an_empty_playlist_is_not_started_and_leaves_the_current_playback_alone() {
    let mut model = model_with(vec![
        playlist("p", vec![show("a")]),
        playlist("empty", vec![]),
    ]);
    playing(&mut model, "p", "a1", "a", vec![row("a1", "a", 10)]);

    let seq = press(&mut model, "empty", None, None);
    let effects = answer_read(&mut model, seq, vec![]);

    assert_eq!(notice(&model).as_deref(), Some("This playlist is empty"));
    assert_eq!(active_id(&model), Some("a1"));
    assert!(player_ops(&effects).is_empty());
    assert!(!storage_ops(&effects)
        .iter()
        .any(|op| matches!(op, StorageOperation::UpdatePlaybackStatus { .. })));
}

#[test]
fn a_failed_read_leaves_the_current_playback_alone_and_says_so() {
    let mut model = model_with(vec![
        playlist("p", vec![show("a")]),
        playlist("q", vec![show("b")]),
    ]);
    playing(&mut model, "p", "a1", "a", vec![row("a1", "a", 10)]);

    let seq = press(&mut model, "q", None, None);
    let effects = send(
        &mut model,
        Event::PlaylistEpisodesRead {
            seq,
            result: Box::new(StorageResult::Error("db locked".into())),
        },
    );

    assert_eq!(
        notice(&model).as_deref(),
        Some("This playlist could not be loaded")
    );
    assert_eq!(
        Pollux
            .view(&model)
            .library
            .playlist_notice
            .map(|n| n.playlist_id),
        Some("q".to_string())
    );
    assert_eq!(active_id(&model), Some("a1"));
    assert!(player_ops(&effects).is_empty());
}

#[test]
fn a_playlist_that_cannot_be_resolved_is_not_started() {
    // Nested past the limit, so resolution fails (as it would passing the work bound).
    let depth = crate::playlist_resolver::MAX_NESTING + 1;
    let playlists = (0..depth)
        .map(|i| {
            let source = if i + 1 < depth {
                entry(PlaylistSource::Playlist {
                    id: format!("p{}", i + 1),
                })
            } else {
                show("a")
            };
            playlist(&format!("p{i}"), vec![source])
        })
        .collect();
    let mut model = model_with(playlists);

    let seq = press(&mut model, "p0", None, None);
    answer_read(&mut model, seq, vec![row("a1", "a", 10)]);

    assert_eq!(
        notice(&model).as_deref(),
        Some("This playlist could not be loaded")
    );
    assert!(model.active_playback.is_none());
}

#[test]
fn an_unknown_playlist_is_not_started_and_reads_nothing() {
    let mut model = model_with(vec![]);
    let effects = send(
        &mut model,
        Event::PlayFromPlaylist {
            playlist_id: "gone".into(),
            episode_id: None,
            route_json: None,
        },
    );
    assert_eq!(
        notice(&model).as_deref(),
        Some("This playlist could not be loaded")
    );
    assert!(storage_ops(&effects).is_empty());
}

#[test]
fn a_playlist_this_build_cannot_read_is_not_started() {
    let mut model = model_with(vec![]);
    model.unreadable_playlists.push(UnreadablePlaylist {
        id: "future".into(),
        name: "From the future".into(),
        reason: "Can't be loaded.".into(),
    });
    let effects = send(
        &mut model,
        Event::PlayFromPlaylist {
            playlist_id: "future".into(),
            episode_id: None,
            route_json: None,
        },
    );
    assert_eq!(
        notice(&model).as_deref(),
        Some("This playlist could not be loaded")
    );
    assert!(storage_ops(&effects).is_empty());
}

#[test]
fn an_episode_that_has_left_the_playlist_is_not_started() {
    let mut model = model_with(vec![playlist("p", vec![show("a")])]);
    let seq = press(&mut model, "p", Some("gone"), None);
    answer_read(&mut model, seq, vec![row("a1", "a", 10)]);
    assert_eq!(
        notice(&model).as_deref(),
        Some("That episode is no longer in this playlist")
    );
    assert!(model.active_playback.is_none());
}

#[test]
fn a_failed_episode_read_is_a_failed_load() {
    let mut model = model_with(vec![playlist("p", vec![show("a")])]);
    let seq = press(&mut model, "p", None, None);
    answer_read(&mut model, seq, vec![row("a1", "a", 10)]);
    send(
        &mut model,
        Event::PlaylistEpisodeFetched {
            seq,
            result: Box::new(StorageResult::NotFound),
        },
    );
    assert_eq!(
        notice(&model).as_deref(),
        Some("This playlist could not be loaded")
    );
    assert!(model.active_playback.is_none());
}

#[test]
fn a_newer_request_overtakes_an_older_one() {
    let mut model = model_with(vec![
        playlist("p", vec![show("a")]),
        playlist("q", vec![show("b")]),
    ]);
    let first = press(&mut model, "p", None, None);
    let second = press(&mut model, "q", None, None);

    // The answer to the first is ignored: nothing is read, nothing starts.
    let stale = answer_read(&mut model, first, vec![row("a1", "a", 10)]);
    assert!(storage_ops(&stale).is_empty());

    let current = answer_read(&mut model, second, vec![row("b1", "b", 10)]);
    assert!(storage_ops(&current)
        .iter()
        .any(|op| matches!(op, StorageOperation::GetEpisode { id } if id == "b1")));
}

#[test]
fn a_new_request_clears_the_last_notice() {
    let mut model = model_with(vec![
        playlist("empty", vec![]),
        playlist("p", vec![show("a")]),
    ]);
    let seq = press(&mut model, "empty", None, None);
    answer_read(&mut model, seq, vec![]);
    assert!(notice(&model).is_some());

    press(&mut model, "p", None, None);
    assert!(notice(&model).is_none());
}

#[test]
fn pressing_play_on_the_playing_occurrence_resumes_it_instead_of_restarting() {
    let mut model = model_with(vec![playlist("p", vec![show("a")])]);
    playing(&mut model, "p", "a1", "a", vec![row("a1", "a", 10)]);
    let session = model.active_playback.as_ref().expect("playing").session;
    send(&mut model, Event::Pause);
    assert!(!model.active_playback.as_ref().expect("paused").is_playing);

    let seq = press(&mut model, "p", Some("a1"), None);
    answer_read(&mut model, seq, vec![row("a1", "a", 10)]);
    let effects = answer_fetch(&mut model, seq, full("a1", "a"));

    let active = model.active_playback.as_ref().expect("still active");
    assert!(active.is_playing);
    assert_eq!(active.session, session, "the same load, not a new one");
    assert!(!player_ops(&effects)
        .iter()
        .any(|op| matches!(op, PlayerOperation::Load { .. })));
}

#[test]
fn a_different_playlist_replaces_the_playing_episode_only_after_it_has_resolved() {
    let mut model = model_with(vec![
        playlist("p", vec![show("a")]),
        playlist("q", vec![show("b")]),
    ]);
    playing(&mut model, "p", "a1", "a", vec![row("a1", "a", 10)]);

    let seq = press(&mut model, "q", None, None);
    // After the request, and after the read: a1 is still what is playing.
    assert_eq!(active_id(&model), Some("a1"));
    answer_read(&mut model, seq, vec![row("b1", "b", 10)]);
    assert_eq!(active_id(&model), Some("a1"));

    answer_fetch(&mut model, seq, full("b1", "b"));
    assert_eq!(active_id(&model), Some("b1"));
    assert_eq!(
        model.active_playback.as_ref().expect("b1 playing").source,
        EpisodeSource::Playlist { id: "q".into() }
    );
}

#[test]
fn a_press_made_while_the_settings_load_is_pending_waits_for_it() {
    // As for PlayEpisode: the first start must use the saved skip and rewind.
    let mut model = model_with(vec![playlist("p", vec![show("a")])]);
    model.settings_load_pending = true;

    let effects = send(
        &mut model,
        Event::PlayFromPlaylist {
            playlist_id: "p".into(),
            episode_id: None,
            route_json: None,
        },
    );

    assert!(storage_ops(&effects).is_empty());
    assert_eq!(model.deferred_playback.len(), 1);
}

// --- The listener's play/pause intent while a start is still reading (06-01) ---

fn is_playing(model: &Model) -> bool {
    model.active_playback.as_ref().is_some_and(|a| a.is_playing)
}

fn loads_with_autoplay(effects: &[Effect]) -> Vec<bool> {
    player_ops(effects)
        .into_iter()
        .filter_map(|op| match op {
            PlayerOperation::Load { autoplay, .. } => Some(autoplay),
            _ => None,
        })
        .collect()
}

#[test]
fn a_pause_while_a_playlist_start_is_reading_cues_it_paused_after_the_resolution() {
    let mut model = model_with(vec![
        playlist("p", vec![show("a")]),
        playlist("q", vec![show("b")]),
    ]);
    playing(&mut model, "p", "a1", "a", vec![row("a1", "a", 10)]);
    let seq = press(&mut model, "q", None, None);

    send(&mut model, Event::Pause);
    answer_read(&mut model, seq, vec![row("b1", "b", 10)]);
    let effects = answer_fetch(&mut model, seq, full("b1", "b"));

    assert_eq!(active_id(&model), Some("b1"));
    assert!(!is_playing(&model));
    assert_eq!(loads_with_autoplay(&effects), vec![false]);
}

#[test]
fn a_pause_between_the_two_reads_cues_it_paused_too() {
    let mut model = model_with(vec![
        playlist("p", vec![show("a")]),
        playlist("q", vec![show("b")]),
    ]);
    playing(&mut model, "p", "a1", "a", vec![row("a1", "a", 10)]);
    let seq = press(&mut model, "q", None, None);
    answer_read(&mut model, seq, vec![row("b1", "b", 10)]);

    send(&mut model, Event::Pause);
    let effects = answer_fetch(&mut model, seq, full("b1", "b"));

    assert_eq!(loads_with_autoplay(&effects), vec![false]);
    assert!(!is_playing(&model));
}

#[test]
fn a_system_interruption_while_a_start_is_reading_cues_it_paused() {
    let mut model = model_with(vec![
        playlist("p", vec![show("a")]),
        playlist("q", vec![show("b")]),
    ]);
    playing(&mut model, "p", "a1", "a", vec![row("a1", "a", 10)]);
    let seq = press(&mut model, "q", None, None);

    send(&mut model, Event::Interrupted { resumable: true });
    answer_read(&mut model, seq, vec![row("b1", "b", 10)]);
    let effects = answer_fetch(&mut model, seq, full("b1", "b"));

    assert_eq!(loads_with_autoplay(&effects), vec![false]);
    // The interruption ending does not start what the listener did not choose to hear.
    send(
        &mut model,
        Event::InterruptionEnded {
            should_resume: true,
        },
    );
    assert!(!is_playing(&model));
}

#[test]
fn a_pause_with_nothing_playing_still_cues_the_start_paused() {
    let mut model = model_with(vec![playlist("q", vec![show("b")])]);
    let seq = press(&mut model, "q", None, None);

    send(&mut model, Event::Pause);
    send(&mut model, Event::Interrupted { resumable: false });
    answer_read(&mut model, seq, vec![row("b1", "b", 10)]);
    let effects = answer_fetch(&mut model, seq, full("b1", "b"));

    assert_eq!(loads_with_autoplay(&effects), vec![false]);
}

#[test]
fn a_play_after_the_pause_takes_back_the_request_for_silence() {
    let mut model = model_with(vec![
        playlist("p", vec![show("a")]),
        playlist("q", vec![show("b")]),
    ]);
    playing(&mut model, "p", "a1", "a", vec![row("a1", "a", 10)]);
    let seq = press(&mut model, "q", None, None);

    send(&mut model, Event::Pause);
    send(&mut model, Event::Play);
    answer_read(&mut model, seq, vec![row("b1", "b", 10)]);
    let effects = answer_fetch(&mut model, seq, full("b1", "b"));

    assert_eq!(loads_with_autoplay(&effects), vec![true]);
    assert!(is_playing(&model));
}

#[test]
fn a_start_nobody_interrupts_still_plays() {
    let mut model = model_with(vec![playlist("q", vec![show("b")])]);
    let seq = press(&mut model, "q", None, None);
    answer_read(&mut model, seq, vec![row("b1", "b", 10)]);
    let effects = answer_fetch(&mut model, seq, full("b1", "b"));
    assert_eq!(loads_with_autoplay(&effects), vec![true]);
    assert!(is_playing(&model));
}

#[test]
fn a_pause_does_not_carry_over_to_the_next_request() {
    let mut model = model_with(vec![playlist("q", vec![show("b")])]);
    let first = press(&mut model, "q", None, None);
    send(&mut model, Event::Pause);
    // The listener asks again: that is a new request for sound.
    let second = press(&mut model, "q", None, None);
    assert_ne!(first, second);
    answer_read(&mut model, second, vec![row("b1", "b", 10)]);
    let effects = answer_fetch(&mut model, second, full("b1", "b"));
    assert_eq!(loads_with_autoplay(&effects), vec![true]);
}

// --- The same intent, when the episode asked for is the one already playing (07-01) ---

/// "a1" playing from "p"; the listener asks for it from "q" (a different playlist, so a new
/// context), and the reads are still to come.
fn requesting_the_playing_episode_from_another_playlist() -> (Model, u32) {
    let mut model = model_with(vec![
        playlist("p", vec![show("a")]),
        playlist("q", vec![show("a")]),
    ]);
    playing(&mut model, "p", "a1", "a", vec![row("a1", "a", 10)]);
    let seq = press(&mut model, "q", Some("a1"), None);
    (model, seq)
}

#[test]
fn a_pause_while_the_playing_episode_is_requested_again_keeps_it_paused() {
    let (mut model, seq) = requesting_the_playing_episode_from_another_playlist();

    send(&mut model, Event::Pause);
    answer_read(&mut model, seq, vec![row("a1", "a", 10)]);
    let effects = answer_fetch(&mut model, seq, full("a1", "a"));

    let active = model.active_playback.as_ref().expect("still active");
    assert!(!active.is_playing);
    // The context moved to the playlist it was asked from, and nothing started.
    assert_eq!(active.source, EpisodeSource::Playlist { id: "q".into() });
    assert!(!player_ops(&effects)
        .iter()
        .any(|op| matches!(op, PlayerOperation::Play | PlayerOperation::Load { .. })));
}

#[test]
fn a_pause_between_the_two_reads_keeps_the_playing_episode_paused() {
    let (mut model, seq) = requesting_the_playing_episode_from_another_playlist();
    answer_read(&mut model, seq, vec![row("a1", "a", 10)]);

    send(&mut model, Event::Pause);
    let effects = answer_fetch(&mut model, seq, full("a1", "a"));

    assert!(!is_playing(&model));
    assert!(!player_ops(&effects)
        .iter()
        .any(|op| matches!(op, PlayerOperation::Play)));
}

#[test]
fn an_interruption_while_the_playing_episode_is_requested_again_is_not_overridden() {
    let (mut model, seq) = requesting_the_playing_episode_from_another_playlist();

    send(&mut model, Event::Interrupted { resumable: false });
    answer_read(&mut model, seq, vec![row("a1", "a", 10)]);
    answer_fetch(&mut model, seq, full("a1", "a"));

    assert!(!is_playing(&model));
}

#[test]
fn a_play_after_the_pause_resumes_the_playing_episode_requested_again() {
    let (mut model, seq) = requesting_the_playing_episode_from_another_playlist();

    send(&mut model, Event::Pause);
    send(&mut model, Event::Play);
    answer_read(&mut model, seq, vec![row("a1", "a", 10)]);
    answer_fetch(&mut model, seq, full("a1", "a"));

    assert!(is_playing(&model));
}

#[test]
fn requesting_the_playing_episode_again_without_a_pause_leaves_it_playing() {
    let (mut model, seq) = requesting_the_playing_episode_from_another_playlist();
    answer_read(&mut model, seq, vec![row("a1", "a", 10)]);
    answer_fetch(&mut model, seq, full("a1", "a"));
    assert!(is_playing(&model));
}
