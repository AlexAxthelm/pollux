//! Moving on when a playlist episode ends. See the module docs in `playlist_advance.rs`.

use crux_core::App;

use super::*;
use crate::capabilities::player::PlayerOperation;
use crate::domain::EpisodeSortOrder;
use crate::domain::{
    DownloadStatus, Episode, PlaybackStatus, Playlist, PlaylistRule, PlaylistSource,
    PlaylistSourceEntry, PlaylistStatus, Polarity, ResolverEpisode, Subscription,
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

fn show(id: &str) -> PlaylistSourceEntry {
    PlaylistSourceEntry::new(PlaylistSource::Subscription { id: id.to_string() })
}

fn playlist(id: &str, sources: Vec<PlaylistSourceEntry>, rules: Vec<PlaylistRule>) -> Playlist {
    Playlist {
        id: id.to_string(),
        name: format!("Playlist {id}"),
        sources,
        rules,
    }
}

fn model_with(playlists: Vec<Playlist>) -> Model {
    Model {
        subscriptions: vec![sub("a", "Alpha"), sub("b", "Beta")],
        playlists,
        playlists_loaded: true,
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

fn marks_played(effects: &[Effect], episode: &str) -> bool {
    storage_ops(effects).iter().any(|op| {
        matches!(op, StorageOperation::UpdatePlaybackStatus {
            episode_id, status: PlaybackStatus::Played, position_secs: Some(0),
        } if episode_id == episode)
    })
}

fn clears_context(effects: &[Effect]) -> bool {
    storage_ops(effects)
        .iter()
        .any(|op| matches!(op, StorageOperation::ClearPlayContext))
}

fn requests_read(effects: &[Effect]) -> Option<Option<Vec<String>>> {
    storage_ops(effects).into_iter().find_map(|op| match op {
        StorageOperation::ListEpisodesForResolution { subscription_ids } => Some(subscription_ids),
        _ => None,
    })
}

fn requests_episode(effects: &[Effect]) -> Option<String> {
    storage_ops(effects).into_iter().find_map(|op| match op {
        StorageOperation::GetEpisode { id } => Some(id),
        _ => None,
    })
}

/// Plays `episode` from `playlist` through the real start, with the reads answered by `rows`.
fn playing(model: &mut Model, playlist: &str, episode: &str, show: &str, rows: &[ResolverEpisode]) {
    playing_by(model, playlist, episode, show, rows, None);
}

fn playing_by(
    model: &mut Model,
    playlist: &str,
    episode: &str,
    show: &str,
    rows: &[ResolverEpisode],
    route: Option<&PlaybackRoute>,
) {
    let route_json = route.map(|r| serde_json::to_string(r).expect("a route serializes"));
    send(
        model,
        Event::PlayFromPlaylist {
            playlist_id: playlist.to_string(),
            episode_id: Some(episode.to_string()),
            route_json,
        },
    );
    let seq = model.playlist_play_seq;
    send(
        model,
        Event::PlaylistEpisodesRead {
            seq,
            result: Box::new(StorageResult::ResolverEpisodes(rows.to_vec())),
        },
    );
    send(
        model,
        Event::PlaylistEpisodeFetched {
            seq,
            result: Box::new(StorageResult::Episode(full(episode, show))),
        },
    );
}

fn ended(model: &mut Model) -> Vec<Effect> {
    let session = model.active_playback.as_ref().expect("playing").session;
    send(model, Event::PlayerEnded { session })
}

fn read(model: &mut Model, rows: Vec<ResolverEpisode>) -> Vec<Effect> {
    let seq = model.playlist_play_seq;
    send(
        model,
        Event::AdvanceEpisodesRead {
            seq,
            result: Box::new(StorageResult::ResolverEpisodes(rows)),
        },
    )
}

fn fetched(model: &mut Model, episode: Episode) -> Vec<Effect> {
    let seq = model.playlist_play_seq;
    send(
        model,
        Event::AdvanceEpisodeFetched {
            seq,
            result: Box::new(StorageResult::Episode(episode)),
        },
    )
}

fn active_id(model: &Model) -> Option<&str> {
    model
        .active_playback
        .as_ref()
        .map(|a| a.episode.id.as_str())
}

/// Show `a` with a1 (oldest), a2 and a3 (newest): in a playlist of it, a3 comes first.
fn three() -> Vec<ResolverEpisode> {
    vec![row("a1", "a", 10), row("a2", "a", 20), row("a3", "a", 30)]
}

fn plain() -> Model {
    model_with(vec![playlist("p", vec![show("a")], vec![])])
}

#[test]
fn a_show_episode_with_nothing_after_it_ends_playback() {
    let mut model = Model {
        subscriptions: vec![sub("a", "Alpha")],
        episodes: vec![full("e1", "a")],
        ..Model::default()
    };
    send(&mut model, Event::PlayEpisode("e1".into()));

    let effects = ended(&mut model);
    // It reads the show first, and nothing is marked played yet.
    assert_eq!(requests_read(&effects), Some(Some(vec!["a".to_string()])));
    assert!(model.active_playback.is_some());
    assert!(!marks_played(&effects, "e1"));

    let effects = read(&mut model, vec![row("e1", "a", 10)]);

    assert!(model.active_playback.is_none());
    assert!(marks_played(&effects, "e1"));
    assert!(clears_context(&effects));
}

#[test]
fn the_end_of_a_playlist_episode_reads_before_anything_is_marked_played() {
    let mut model = plain();
    playing(&mut model, "p", "a3", "a", &three());

    let effects = ended(&mut model);

    assert_eq!(requests_read(&effects), Some(Some(vec!["a".to_string()])));
    // The list is read while the finished episode is still in its place.
    assert!(!marks_played(&effects, "a3"));
    assert_eq!(active_id(&model), Some("a3"));
    assert!(model.advance.is_some());
}

#[test]
fn the_episode_that_follows_is_read_whole_before_it_starts() {
    let mut model = plain();
    playing(&mut model, "p", "a3", "a", &three());
    ended(&mut model);

    let effects = read(&mut model, three());

    assert_eq!(requests_episode(&effects).as_deref(), Some("a2"));
    assert_eq!(active_id(&model), Some("a3"));
}

#[test]
fn the_successor_starts_from_the_same_playlist_and_the_finished_one_is_marked_played() {
    let mut model = plain();
    playing(&mut model, "p", "a3", "a", &three());
    let entry_id = model.playlists[0].sources[0].id.clone();
    ended(&mut model);
    read(&mut model, three());

    let effects = fetched(&mut model, full("a2", "a"));

    assert!(marks_played(&effects, "a3"));
    let active = model
        .active_playback
        .as_ref()
        .expect("a2 should be playing");
    assert_eq!(active.episode.id, "a2");
    assert!(active.is_playing);
    assert_eq!(active.source, EpisodeSource::Playlist { id: "p".into() });
    assert!(format!("{:?}", active.route).contains(&entry_id));
    assert!(player_ops(&effects)
        .iter()
        .any(|op| matches!(op, PlayerOperation::Load { autoplay: true, .. })));
    // The context a relaunch restores is the new episode's.
    assert!(storage_ops(&effects).iter().any(|op| matches!(op,
        StorageOperation::SavePlayContext { episode_id, .. } if episode_id == "a2")));
    assert!(model.advance.is_none());
}

#[test]
fn the_last_episode_ends_playback_when_nothing_follows() {
    let mut model = plain();
    playing(&mut model, "p", "a1", "a", &three());
    ended(&mut model);

    let effects = read(&mut model, three());

    assert!(model.active_playback.is_none());
    assert!(marks_played(&effects, "a1"));
    assert!(clears_context(&effects));
    assert!(requests_episode(&effects).is_none());
}

#[test]
fn an_episode_that_has_left_the_list_ends_playback_after_it() {
    let mut model = plain();
    playing(&mut model, "p", "a3", "a", &three());
    ended(&mut model);

    // a3 is gone from the show's rows (a refresh removed it): nothing follows it.
    let effects = read(&mut model, vec![row("a1", "a", 10), row("a2", "a", 20)]);

    assert!(model.active_playback.is_none());
    assert!(clears_context(&effects));
}

#[test]
fn episodes_added_while_it_played_are_in_the_list_it_moves_on_in() {
    let mut model = plain();
    playing(&mut model, "p", "a2", "a", &three());
    ended(&mut model);

    // A newer episode arrived meanwhile and sorts ahead; what follows a2 is still a1.
    let mut rows = three();
    rows.push(row("a4", "a", 40));
    let effects = read(&mut model, rows);

    assert_eq!(requests_episode(&effects).as_deref(), Some("a1"));
}

#[test]
fn a_status_filter_does_not_drop_the_finished_episode_from_its_own_list() {
    // "Not played" playlist; the finished episode is marked played in the rows (by hand, or
    // saved as played already), and it still holds its place, so what follows is chosen.
    let not_played = PlaylistRule::PlaybackStatus {
        statuses: vec![PlaylistStatus::NotPlayed],
        polarity: Polarity::Include,
    };
    let mut model = model_with(vec![playlist("p", vec![show("a")], vec![not_played])]);
    playing(&mut model, "p", "a3", "a", &three());
    ended(&mut model);

    let mut rows = three();
    rows[2].playback_status = PlaybackStatus::Played;
    let effects = read(&mut model, rows);

    assert_eq!(requests_episode(&effects).as_deref(), Some("a2"));
}

#[test]
fn a_status_filter_edited_while_it_played_still_holds_it() {
    // ADR-0049's example: the playlist was "not played" when a3 started, and became "include
    // Played" while it played.
    let not_played = PlaylistRule::PlaybackStatus {
        statuses: vec![PlaylistStatus::NotPlayed],
        polarity: Polarity::Include,
    };
    let mut model = model_with(vec![playlist("p", vec![show("a")], vec![not_played])]);
    playing(&mut model, "p", "a3", "a", &three());
    model.playlists[0].rules = vec![PlaylistRule::PlaybackStatus {
        statuses: vec![PlaylistStatus::Played],
        polarity: Polarity::Include,
    }];
    ended(&mut model);

    // a3 is not played yet; a2 is.
    let mut rows = three();
    rows[1].playback_status = PlaybackStatus::Played;
    let effects = read(&mut model, rows);

    assert_eq!(requests_episode(&effects).as_deref(), Some("a2"));
}

#[test]
fn a_stored_position_that_was_never_saved_does_not_cost_the_episode_its_place() {
    // "In progress" playlist. a3 started with a saved position, but by the time it ended the
    // stored row reads as not started (position zero), which that filter would drop. The
    // anchor holds it.
    let in_progress = PlaylistRule::PlaybackStatus {
        statuses: vec![PlaylistStatus::InProgress],
        polarity: Polarity::Include,
    };
    let mut model = model_with(vec![playlist("p", vec![show("a")], vec![in_progress])]);
    let mut start_rows = three();
    for r in &mut start_rows {
        r.playback_status = PlaybackStatus::InProgress;
        r.playback_position_secs = Some(30);
    }
    playing(&mut model, "p", "a3", "a", &start_rows);
    ended(&mut model);

    let mut rows = start_rows.clone();
    rows[2].playback_position_secs = Some(0); // a3: not started, as stored
    let effects = read(&mut model, rows);

    assert_eq!(requests_episode(&effects).as_deref(), Some("a2"));
}

fn two_copies() -> (Model, Vec<ResolverEpisode>) {
    // The same show twice, so every episode occurs twice: [a2, a1] via the first entry, then
    // [a2, a1] via the second (Deduplicate is not on).
    let p = playlist("p", vec![show("a"), show("a")], vec![]);
    (
        model_with(vec![p]),
        vec![row("a1", "a", 10), row("a2", "a", 20)],
    )
}

fn route_via(model: &Model, entry: usize) -> PlaybackRoute {
    PlaybackRoute::from_playlist_steps([(
        "p".to_string(),
        model.playlists[0].sources[entry].id.clone(),
    )])
}

#[test]
fn it_moves_on_from_the_copy_that_was_playing_and_not_from_another() {
    let (mut model, rows) = two_copies();
    let second = route_via(&model, 1);
    playing_by(&mut model, "p", "a2", "a", &rows, Some(&second));
    assert_eq!(
        model.active_playback.as_ref().expect("playing").route,
        second
    );
    ended(&mut model);

    let effects = read(&mut model, rows);
    assert_eq!(requests_episode(&effects).as_deref(), Some("a1"));
    fetched(&mut model, full("a1", "a"));

    // a1 after the second copy of a2 is the second copy of a1, not the first.
    assert_eq!(
        model.active_playback.as_ref().expect("a1 playing").route,
        second
    );
}

#[test]
fn when_the_playing_copys_route_is_gone_playback_ends_even_if_another_copy_remains() {
    let (mut model, rows) = two_copies();
    let second = route_via(&model, 1);
    playing_by(&mut model, "p", "a2", "a", &rows, Some(&second));
    ended(&mut model);

    // The second entry was removed while the episode played; the first copy is still there.
    model.playlists[0].sources.truncate(1);
    let effects = read(&mut model, rows);

    assert!(model.active_playback.is_none());
    assert!(requests_episode(&effects).is_none());
}

#[test]
fn a_failed_read_completes_the_episode_and_waits_on_the_playlist() {
    let mut model = plain();
    playing(&mut model, "p", "a3", "a", &three());
    ended(&mut model);
    let seq = model.playlist_play_seq;

    let effects = send(
        &mut model,
        Event::AdvanceEpisodesRead {
            seq,
            result: Box::new(StorageResult::Error("db locked".into())),
        },
    );

    // Completed as usual...
    assert!(marks_played(&effects, "a3"));
    assert!(clears_context(&effects));
    assert!(player_ops(&effects)
        .iter()
        .any(|op| matches!(op, PlayerOperation::Stop)));
    // ...but the player stays on it, stopped, with the message.
    let player = Pollux.view(&model).player.expect("the player stays");
    assert_eq!(player.episode_id, "a3");
    assert!(!player.is_playing);
    assert_eq!(player.error.as_deref(), Some("Couldn't load the playlist"));
    assert!(model.advance_retry.is_some());
    assert!(model.advance.is_none());
}

#[test]
fn a_failed_episode_read_waits_too() {
    let mut model = plain();
    playing(&mut model, "p", "a3", "a", &three());
    ended(&mut model);
    read(&mut model, three());
    let seq = model.playlist_play_seq;

    send(
        &mut model,
        Event::AdvanceEpisodeFetched {
            seq,
            result: Box::new(StorageResult::NotFound),
        },
    );

    assert!(model.advance_retry.is_some());
    assert_eq!(active_id(&model), Some("a3"));
}

fn waiting() -> Model {
    let mut model = plain();
    playing(&mut model, "p", "a3", "a", &three());
    ended(&mut model);
    let seq = model.playlist_play_seq;
    send(
        &mut model,
        Event::AdvanceEpisodesRead {
            seq,
            result: Box::new(StorageResult::Error("db locked".into())),
        },
    );
    model
}

#[test]
fn play_after_a_failure_resolves_again_and_does_not_replay_the_finished_episode() {
    let mut model = waiting();

    let effects = send(&mut model, Event::Play);

    assert!(requests_read(&effects).is_some());
    assert!(player_ops(&effects).is_empty(), "a3 is not loaded again");

    // The finished episode is marked played in storage now; the anchor still finds it.
    let mut rows = three();
    rows[2].playback_status = PlaybackStatus::Played;
    let effects = read(&mut model, rows);
    assert_eq!(requests_episode(&effects).as_deref(), Some("a2"));
    fetched(&mut model, full("a2", "a"));

    assert_eq!(active_id(&model), Some("a2"));
    assert!(model.advance_retry.is_none());
    assert!(model.active_playback.as_ref().expect("a2").error.is_none());
}

#[test]
fn a_retry_that_fails_again_keeps_waiting() {
    let mut model = waiting();
    send(&mut model, Event::Play);
    let seq = model.playlist_play_seq;
    send(
        &mut model,
        Event::AdvanceEpisodesRead {
            seq,
            result: Box::new(StorageResult::Error("still locked".into())),
        },
    );
    assert!(model.advance_retry.is_some());
    assert_eq!(active_id(&model), Some("a3"));
}

#[test]
fn a_retry_with_nothing_following_ends_playback() {
    let mut model = plain();
    playing(&mut model, "p", "a1", "a", &three());
    ended(&mut model);
    let seq = model.playlist_play_seq;
    send(
        &mut model,
        Event::AdvanceEpisodesRead {
            seq,
            result: Box::new(StorageResult::Error("db locked".into())),
        },
    );

    send(&mut model, Event::Play);
    read(&mut model, three());

    assert!(model.active_playback.is_none());
    assert!(model.advance_retry.is_none());
}

#[test]
fn the_wait_is_not_saved_and_nothing_undoes_the_completion() {
    let mut model = waiting();

    // Backgrounding would normally save the position as in progress and re-send the context.
    let effects = send(&mut model, Event::AppBackgrounded);
    assert!(storage_ops(&effects).is_empty());

    // Scrubbing or skipping a stopped, finished episode does nothing.
    let effects = send(&mut model, Event::SeekTo(10));
    assert!(player_ops(&effects).is_empty());
    assert!(storage_ops(&effects).is_empty());
}

#[test]
fn a_playlist_that_has_been_deleted_ends_playback_when_its_episode_finishes() {
    let mut model = plain();
    playing(&mut model, "p", "a3", "a", &three());
    model.playlists.clear();

    let effects = ended(&mut model);

    assert!(model.active_playback.is_none());
    assert!(requests_read(&effects).is_none());
    assert!(marks_played(&effects, "a3"));
}

#[test]
fn before_the_playlists_have_loaded_a_missing_one_is_a_wait_and_not_an_end() {
    let mut model = plain();
    playing(&mut model, "p", "a3", "a", &three());
    model.playlists.clear();
    model.playlists_loaded = false;

    ended(&mut model);

    assert!(model.advance_retry.is_some());
    assert_eq!(active_id(&model), Some("a3"));
}

#[test]
fn starting_something_else_while_it_reads_drops_the_move_on() {
    let mut model = plain();
    model.episodes = vec![full("x1", "a")];
    playing(&mut model, "p", "a3", "a", &three());
    ended(&mut model);

    send(&mut model, Event::PlayEpisode("x1".into()));
    assert_eq!(active_id(&model), Some("x1"));

    let effects = read(&mut model, three());
    assert!(storage_ops(&effects).is_empty());
    assert_eq!(active_id(&model), Some("x1"));
}

#[test]
fn an_answer_to_an_older_move_on_is_ignored() {
    // A failed move-on, then Play starts a new one. A late answer to the first, which carries
    // the old number, must not be taken for the answer to the second.
    let mut model = waiting();
    let old = model.playlist_play_seq;
    send(&mut model, Event::Play);
    assert_ne!(model.playlist_play_seq, old);

    let late = send(
        &mut model,
        Event::AdvanceEpisodesRead {
            seq: old,
            result: Box::new(StorageResult::ResolverEpisodes(three())),
        },
    );
    assert!(storage_ops(&late).is_empty());
    assert_eq!(active_id(&model), Some("a3"));

    // The answer to the current one still works.
    let current = read(&mut model, three());
    assert!(requests_episode(&current).is_some());
}

#[test]
fn scrubbing_to_the_very_end_moves_on_like_a_natural_end() {
    let mut model = plain();
    playing(&mut model, "p", "a3", "a", &three());

    // The feed's duration is 600 seconds.
    let effects = send(&mut model, Event::SeekTo(600));

    assert!(requests_read(&effects).is_some());
    assert_eq!(active_id(&model), Some("a3"));
}

#[test]
fn a_restored_playlist_episode_moves_on_too() {
    let mut model = plain();
    let route = PlaybackRoute::from_playlist_steps([(
        "p".to_string(),
        model.playlists[0].sources[0].id.clone(),
    )]);
    let mut episode = full("a3", "a");
    episode.playback_status = PlaybackStatus::InProgress;
    episode.playback_position_secs = Some(30);
    send(
        &mut model,
        Event::PlayContextLoaded(Box::new(StorageResult::PlayContext {
            episode,
            source: EpisodeSource::Playlist { id: "p".into() },
            route_json: serde_json::to_string(&route).expect("a route serializes"),
        })),
    );
    send(&mut model, Event::Play);

    let effects = ended(&mut model);

    assert!(requests_read(&effects).is_some());
    let effects = read(&mut model, three());
    assert_eq!(requests_episode(&effects).as_deref(), Some("a2"));
}

// --- review 03: starts that race, the same episode in a new context, the play control ---

fn load_ops(effects: &[Effect]) -> Vec<PlayerOperation> {
    player_ops(effects)
        .into_iter()
        .filter(|op| matches!(op, PlayerOperation::Load { .. }))
        .collect()
}

fn saved_source(effects: &[Effect]) -> Option<EpisodeSource> {
    storage_ops(effects).into_iter().find_map(|op| match op {
        StorageOperation::SavePlayContext { source, .. } => Some(source),
        _ => None,
    })
}

#[test]
fn an_explicit_show_start_cancels_a_playlist_start_still_reading() {
    let mut model = plain();
    model.episodes = vec![full("x1", "a")];
    send(
        &mut model,
        Event::PlayFromPlaylist {
            playlist_id: "p".into(),
            episode_id: None,
            route_json: None,
        },
    );
    let seq = model.playlist_play_seq;
    send(
        &mut model,
        Event::PlaylistEpisodesRead {
            seq,
            result: Box::new(StorageResult::ResolverEpisodes(three())),
        },
    );

    send(&mut model, Event::PlayEpisode("x1".into()));
    assert_eq!(active_id(&model), Some("x1"));

    // The late answer must not take the listener back to the playlist.
    send(
        &mut model,
        Event::PlaylistEpisodeFetched {
            seq,
            result: Box::new(StorageResult::Episode(full("a3", "a"))),
        },
    );
    assert_eq!(active_id(&model), Some("x1"));
}

#[test]
fn a_move_on_does_not_cancel_a_playlist_the_listener_just_chose() {
    let mut model = model_with(vec![
        playlist("p", vec![show("a")], vec![]),
        playlist("q", vec![show("b")], vec![]),
    ]);
    playing(&mut model, "p", "a3", "a", &three());
    ended(&mut model);
    let advance_seq = model.playlist_play_seq;
    read(&mut model, three()); // the move-on now waits to read a2

    // Meanwhile the listener chooses playlist q and its read comes back.
    send(
        &mut model,
        Event::PlayFromPlaylist {
            playlist_id: "q".into(),
            episode_id: None,
            route_json: None,
        },
    );
    let q_seq = model.playlist_play_seq;
    send(
        &mut model,
        Event::PlaylistEpisodesRead {
            seq: q_seq,
            result: Box::new(StorageResult::ResolverEpisodes(vec![row("b1", "b", 10)])),
        },
    );

    // The automatic move-on lands first and starts a2; the listener's choice then lands last.
    send(
        &mut model,
        Event::AdvanceEpisodeFetched {
            seq: advance_seq,
            result: Box::new(StorageResult::Episode(full("a2", "a"))),
        },
    );
    assert_eq!(active_id(&model), Some("a2"));
    send(
        &mut model,
        Event::PlaylistEpisodeFetched {
            seq: q_seq,
            result: Box::new(StorageResult::Episode(full("b1", "b"))),
        },
    );
    assert_eq!(active_id(&model), Some("b1"));
    assert_eq!(
        model.active_playback.as_ref().expect("b1").source,
        EpisodeSource::Playlist { id: "q".into() }
    );
}

#[test]
fn playing_the_current_episode_from_its_show_makes_the_show_the_context() {
    let mut model = plain();
    model.episodes = vec![full("a3", "a")];
    playing(&mut model, "p", "a3", "a", &three());

    let effects = send(&mut model, Event::PlayEpisode("a3".into()));

    let active = model.active_playback.as_ref().expect("still playing");
    assert_eq!(
        active.source,
        EpisodeSource::Subscription { id: "a".into() }
    );
    assert!(active.route.steps().is_empty());
    assert_eq!(
        saved_source(&effects),
        Some(EpisodeSource::Subscription { id: "a".into() })
    );
    // The episode keeps playing; nothing is loaded again.
    assert!(load_ops(&effects).is_empty());
    assert!(active.is_playing);
}

#[test]
fn a_paused_episode_chosen_from_its_show_resumes_and_changes_context() {
    let mut model = plain();
    model.episodes = vec![full("a3", "a")];
    playing(&mut model, "p", "a3", "a", &three());
    send(&mut model, Event::Pause);

    let effects = send(&mut model, Event::PlayEpisode("a3".into()));

    let active = model.active_playback.as_ref().expect("still active");
    assert!(active.is_playing);
    assert_eq!(
        active.source,
        EpisodeSource::Subscription { id: "a".into() }
    );
    assert!(player_ops(&effects)
        .iter()
        .any(|op| matches!(op, PlayerOperation::Play)));
    assert!(load_ops(&effects).is_empty());
}

#[test]
fn the_same_episode_chosen_from_another_playlist_changes_context_without_a_reload() {
    let mut model = model_with(vec![
        playlist("p", vec![show("a")], vec![]),
        playlist("q", vec![show("a")], vec![]),
    ]);
    playing(&mut model, "p", "a3", "a", &three());

    send(
        &mut model,
        Event::PlayFromPlaylist {
            playlist_id: "q".into(),
            episode_id: Some("a3".into()),
            route_json: None,
        },
    );
    let seq = model.playlist_play_seq;
    send(
        &mut model,
        Event::PlaylistEpisodesRead {
            seq,
            result: Box::new(StorageResult::ResolverEpisodes(three())),
        },
    );
    let effects = send(
        &mut model,
        Event::PlaylistEpisodeFetched {
            seq,
            result: Box::new(StorageResult::Episode(full("a3", "a"))),
        },
    );

    let active = model.active_playback.as_ref().expect("still playing");
    assert_eq!(active.source, EpisodeSource::Playlist { id: "q".into() });
    assert_eq!(
        saved_source(&effects),
        Some(EpisodeSource::Playlist { id: "q".into() })
    );
    assert!(load_ops(&effects).is_empty());
    assert!(active.is_playing);
}

#[test]
fn the_play_control_of_the_active_playlist_resumes_it_and_reads_nothing() {
    // ADR-0029: pressing play on a playlist that is already active resumes it.
    let mut model = plain();
    playing(&mut model, "p", "a2", "a", &three());
    send(&mut model, Event::Pause);

    let effects = send(
        &mut model,
        Event::PlayFromPlaylist {
            playlist_id: "p".into(),
            episode_id: None,
            route_json: None,
        },
    );

    assert!(requests_read(&effects).is_none());
    assert!(player_ops(&effects)
        .iter()
        .any(|op| matches!(op, PlayerOperation::Play)));
    assert_eq!(active_id(&model), Some("a2"));
    assert!(model.active_playback.as_ref().expect("active").is_playing);
}

#[test]
fn the_play_control_of_the_active_playlist_retries_after_a_failed_move_on() {
    let mut model = waiting();

    let effects = send(
        &mut model,
        Event::PlayFromPlaylist {
            playlist_id: "p".into(),
            episode_id: None,
            route_json: None,
        },
    );

    // The move-on is resolved again (the advance read), not a fresh start at the first episode.
    assert!(requests_read(&effects).is_some());
    assert!(model.advance.is_some());
    assert!(model.playlist_play.is_none());
}

#[test]
fn the_play_control_of_a_playlist_that_is_not_active_still_starts_at_its_first_episode() {
    let mut model = model_with(vec![
        playlist("p", vec![show("a")], vec![]),
        playlist("q", vec![show("b")], vec![]),
    ]);
    playing(&mut model, "p", "a3", "a", &three());

    let effects = send(
        &mut model,
        Event::PlayFromPlaylist {
            playlist_id: "q".into(),
            episode_id: None,
            route_json: None,
        },
    );

    assert_eq!(requests_read(&effects), Some(Some(vec!["b".to_string()])));
    assert!(model.playlist_play.is_some());
}

#[test]
fn a_successor_that_is_another_copy_of_the_finished_episode_starts_from_the_top() {
    // The same one-episode show twice, so the episode occurs twice (no Deduplicate).
    let p = playlist("p", vec![show("a"), show("a")], vec![]);
    let mut model = model_with(vec![p]);
    let first = PlaybackRoute::from_playlist_steps([(
        "p".to_string(),
        model.playlists[0].sources[0].id.clone(),
    )]);
    let rows = vec![row("a1", "a", 10)];
    playing_by(&mut model, "p", "a1", "a", &rows, Some(&first));
    ended(&mut model);
    let effects = read(&mut model, rows);
    assert_eq!(requests_episode(&effects).as_deref(), Some("a1"));

    // What storage returns for the successor is the old state: in progress, near the end.
    let mut stale = full("a1", "a");
    stale.playback_status = PlaybackStatus::InProgress;
    stale.playback_position_secs = Some(590);
    let effects = fetched(&mut model, stale);

    assert!(marks_played(&effects, "a1"));
    let starts: Vec<u32> = player_ops(&effects)
        .into_iter()
        .filter_map(|op| match op {
            PlayerOperation::Load { start_secs, .. } => Some(start_secs),
            _ => None,
        })
        .collect();
    assert_eq!(starts, vec![0], "the second copy starts again from the top");
    let active = model.active_playback.as_ref().expect("a1 playing again");
    assert_ne!(active.route, first, "and by its own route");
}

// --- review 03: the listener's pause during a move-on ---

fn cued_not_started(model: &Model, effects: &[Effect], episode: &str) {
    let active = model
        .active_playback
        .as_ref()
        .expect("the successor is active");
    assert_eq!(active.episode.id, episode);
    assert!(!active.is_playing, "it is cued, paused");
    assert!(player_ops(effects).iter().any(|op| matches!(
        op,
        PlayerOperation::Load {
            autoplay: false,
            ..
        }
    )));
    assert!(!player_ops(effects)
        .iter()
        .any(|op| matches!(op, PlayerOperation::Load { autoplay: true, .. })));
}

#[test]
fn a_pause_while_the_list_is_being_read_cues_the_successor_paused() {
    let mut model = plain();
    playing(&mut model, "p", "a3", "a", &three());
    ended(&mut model);

    send(&mut model, Event::Pause);
    read(&mut model, three());
    let effects = fetched(&mut model, full("a2", "a"));

    cued_not_started(&model, &effects, "a2");
    // The finished episode is still marked played, and the move-on is not abandoned.
    assert!(marks_played(&effects, "a3"));
    assert!(model.advance.is_none());
}

#[test]
fn a_pause_while_the_successor_is_being_read_cues_it_paused() {
    let mut model = plain();
    playing(&mut model, "p", "a3", "a", &three());
    ended(&mut model);
    read(&mut model, three());

    let effects = send(&mut model, Event::Pause);
    // Nothing is sent to the engine: the item has ended, so there is nothing to pause.
    assert!(player_ops(&effects).is_empty());
    let effects = fetched(&mut model, full("a2", "a"));

    cued_not_started(&model, &effects, "a2");
}

#[test]
fn a_system_interruption_during_a_move_on_cues_the_successor_paused_too() {
    for resumable in [true, false] {
        let mut model = plain();
        playing(&mut model, "p", "a3", "a", &three());
        ended(&mut model);
        read(&mut model, three());

        send(&mut model, Event::Interrupted { resumable });
        let effects = fetched(&mut model, full("a2", "a"));

        cued_not_started(&model, &effects, "a2");
    }
}

#[test]
fn a_cued_successor_plays_when_the_listener_presses_play() {
    let mut model = plain();
    playing(&mut model, "p", "a3", "a", &three());
    ended(&mut model);
    send(&mut model, Event::Pause);
    read(&mut model, three());
    fetched(&mut model, full("a2", "a"));

    let effects = send(&mut model, Event::Play);

    assert!(model.active_playback.as_ref().expect("a2").is_playing);
    assert!(player_ops(&effects)
        .iter()
        .any(|op| matches!(op, PlayerOperation::Play)));
}

#[test]
fn without_a_pause_the_successor_still_starts_playing() {
    let mut model = plain();
    playing(&mut model, "p", "a3", "a", &three());
    ended(&mut model);
    read(&mut model, three());

    let effects = fetched(&mut model, full("a2", "a"));

    assert!(model.active_playback.as_ref().expect("a2").is_playing);
    assert!(player_ops(&effects)
        .iter()
        .any(|op| matches!(op, PlayerOperation::Load { autoplay: true, .. })));
}

#[test]
fn seeking_and_skipping_while_a_move_on_is_reading_do_nothing() {
    let mut model = plain();
    playing(&mut model, "p", "a3", "a", &three());
    ended(&mut model);

    for event in [Event::SeekTo(10), Event::SkipBack, Event::SkipForward] {
        let effects = send(&mut model, event);
        assert!(player_ops(&effects).is_empty());
        assert!(storage_ops(&effects).is_empty());
    }
    assert!(model.advance.is_some());
}

// --- review 03: an unreadable route on restore ---

fn restored_with_route(route_json: &str) -> Model {
    let mut model = plain();
    let mut episode = full("a3", "a");
    episode.playback_status = PlaybackStatus::InProgress;
    episode.playback_position_secs = Some(30);
    send(
        &mut model,
        Event::PlayContextLoaded(Box::new(StorageResult::PlayContext {
            episode,
            source: EpisodeSource::Playlist { id: "p".into() },
            route_json: route_json.to_string(),
        })),
    );
    send(&mut model, Event::Play);
    model
}

#[test]
fn an_episode_restored_with_an_unreadable_route_still_moves_on_after_its_first_copy() {
    for damaged in [
        "not json",
        r#"[{"Playlist":{"playlist_id":"p","entry_id":"x"}},"Queue"]"#,
    ] {
        let mut model = restored_with_route(damaged);
        assert!(model
            .active_playback
            .as_ref()
            .expect("restored")
            .route
            .steps()
            .is_empty());

        ended(&mut model);
        let effects = read(&mut model, three());

        assert_eq!(
            requests_episode(&effects).as_deref(),
            Some("a2"),
            "route {damaged}"
        );
    }
}

#[test]
fn an_unreadable_route_still_ends_playback_when_the_episode_is_not_in_the_playlist() {
    let mut model = restored_with_route("not json");
    ended(&mut model);

    let effects = read(&mut model, vec![row("a1", "a", 10), row("a2", "a", 20)]);

    assert!(model.active_playback.is_none());
    assert!(requests_episode(&effects).is_none());
}

#[test]
fn an_unreadable_route_still_holds_the_episode_against_a_status_filter() {
    let not_played = PlaylistRule::PlaybackStatus {
        statuses: vec![PlaylistStatus::NotPlayed],
        polarity: Polarity::Include,
    };
    let mut model = model_with(vec![playlist("p", vec![show("a")], vec![not_played])]);
    let mut episode = full("a3", "a");
    episode.playback_status = PlaybackStatus::InProgress;
    send(
        &mut model,
        Event::PlayContextLoaded(Box::new(StorageResult::PlayContext {
            episode,
            source: EpisodeSource::Playlist { id: "p".into() },
            route_json: "not json".into(),
        })),
    );
    send(&mut model, Event::Play);
    ended(&mut model);

    // a3 is marked played in the rows; the anchor, with no route, still finds and holds it.
    let mut rows = three();
    rows[2].playback_status = PlaybackStatus::Played;
    let effects = read(&mut model, rows);

    assert_eq!(requests_episode(&effects).as_deref(), Some("a2"));
}

// --- the convenience playlists, through the real start and advance ---

use crate::domain::{ALL_SUBSCRIPTIONS_ID, IN_PROGRESS_ID};

fn press_system(model: &mut Model, id: &str, rows: Vec<ResolverEpisode>) -> Vec<Effect> {
    send(
        model,
        Event::PlayFromPlaylist {
            playlist_id: id.to_string(),
            episode_id: None,
            route_json: None,
        },
    );
    let seq = model.playlist_play_seq;
    send(
        model,
        Event::PlaylistEpisodesRead {
            seq,
            result: Box::new(StorageResult::ResolverEpisodes(rows)),
        },
    )
}

fn two_shows_rows() -> Vec<ResolverEpisode> {
    vec![row("a1", "a", 10), row("b1", "b", 15), row("a2", "a", 20)]
}

#[test]
fn all_subscriptions_reads_every_show_and_starts_with_the_newest_episode() {
    let mut model = model_with(vec![]);
    let effects = send(
        &mut model,
        Event::PlayFromPlaylist {
            playlist_id: ALL_SUBSCRIPTIONS_ID.into(),
            episode_id: None,
            route_json: None,
        },
    );
    // An All shows source needs every show.
    assert_eq!(requests_read(&effects), Some(None));
    let seq = model.playlist_play_seq;
    let effects = send(
        &mut model,
        Event::PlaylistEpisodesRead {
            seq,
            result: Box::new(StorageResult::ResolverEpisodes(two_shows_rows())),
        },
    );
    // Newest first across shows: a2 (20), then b1 (15), then a1 (10).
    assert_eq!(requests_episode(&effects).as_deref(), Some("a2"));
}

#[test]
fn an_episode_played_from_a_convenience_playlist_carries_its_fixed_route() {
    let mut model = model_with(vec![]);
    press_system(&mut model, ALL_SUBSCRIPTIONS_ID, two_shows_rows());
    let seq = model.playlist_play_seq;
    let effects = send(
        &mut model,
        Event::PlaylistEpisodeFetched {
            seq,
            result: Box::new(StorageResult::Episode(full("a2", "a"))),
        },
    );

    let active = model.active_playback.as_ref().expect("a2 playing");
    assert_eq!(
        active.source,
        EpisodeSource::Playlist {
            id: ALL_SUBSCRIPTIONS_ID.into()
        }
    );
    // The entry is the playlist's fixed one, so the route means the same after a restart.
    let saved = storage_ops(&effects).into_iter().find_map(|op| match op {
        StorageOperation::SavePlayContext { route_json, .. } => Some(route_json),
        _ => None,
    });
    assert!(saved
        .expect("the context is saved")
        .contains("system:all-subscriptions:all-shows"));
    // The player names it as it is.
    let player = Pollux.view(&model).player.expect("a player");
    assert_eq!(player.source_title, "All subscriptions");
}

#[test]
fn all_subscriptions_goes_down_the_list_played_or_not() {
    // "Next" is whatever follows the finished episode, played or not (playlists-convenience).
    let mut model = model_with(vec![]);
    press_system(&mut model, ALL_SUBSCRIPTIONS_ID, two_shows_rows());
    let seq = model.playlist_play_seq;
    send(
        &mut model,
        Event::PlaylistEpisodeFetched {
            seq,
            result: Box::new(StorageResult::Episode(full("a2", "a"))),
        },
    );
    ended(&mut model);

    // b1, the next one down, has already been played.
    let mut rows = two_shows_rows();
    rows[1].playback_status = PlaybackStatus::Played;
    let effects = read(&mut model, rows);

    assert_eq!(requests_episode(&effects).as_deref(), Some("b1"));
}

#[test]
fn in_progress_lists_only_started_episodes_and_moves_on_through_them() {
    let mut model = model_with(vec![]);
    let mut rows = two_shows_rows();
    rows[0].playback_status = PlaybackStatus::InProgress; // a1
    rows[0].playback_position_secs = Some(40);
    rows[2].playback_status = PlaybackStatus::InProgress; // a2
    rows[2].playback_position_secs = Some(90);
    // b1 has not been started, so it is not in the list.

    let effects = press_system(&mut model, IN_PROGRESS_ID, rows.clone());
    assert_eq!(requests_episode(&effects).as_deref(), Some("a2"));
    let seq = model.playlist_play_seq;
    send(
        &mut model,
        Event::PlaylistEpisodeFetched {
            seq,
            result: Box::new(StorageResult::Episode(full("a2", "a"))),
        },
    );
    ended(&mut model);

    // a2 has been marked played by the time the list is read: the anchor holds its place, and
    // what follows is a1, skipping b1.
    rows[2].playback_status = PlaybackStatus::Played;
    let effects = read(&mut model, rows);
    assert_eq!(requests_episode(&effects).as_deref(), Some("a1"));
}

// The listener's transport intent while a move-on reads (review 05-01): Pause and Play act on
// what is going to start, not on the finished episode, whichever read it is waiting for.

fn plays_audio(effects: &[Effect]) -> bool {
    player_ops(effects).iter().any(|op| {
        matches!(
            op,
            PlayerOperation::Play | PlayerOperation::Load { autoplay: true, .. }
        )
    })
}

fn is_playing(model: &Model) -> bool {
    model.active_playback.as_ref().is_some_and(|a| a.is_playing)
}

#[test]
fn pausing_during_a_retry_cues_the_successor_instead_of_starting_it() {
    let mut model = waiting();
    send(&mut model, Event::Play);
    // The retry is reading; the listener changes their mind.
    send(&mut model, Event::Pause);
    assert!(!is_playing(&model));

    let mut rows = three();
    rows[2].playback_status = PlaybackStatus::Played;
    read(&mut model, rows);
    let effects = fetched(&mut model, full("a2", "a"));

    assert_eq!(active_id(&model), Some("a2"));
    assert!(!plays_audio(&effects), "a2 is cued, not started");
    assert!(!is_playing(&model));
}

#[test]
fn pausing_at_either_read_of_a_retry_is_honoured() {
    let mut model = waiting();
    send(&mut model, Event::Play);
    let mut rows = three();
    rows[2].playback_status = PlaybackStatus::Played;
    read(&mut model, rows);
    // Now the successor is being read whole.
    send(&mut model, Event::Pause);
    let effects = fetched(&mut model, full("a2", "a"));
    assert_eq!(active_id(&model), Some("a2"));
    assert!(!plays_audio(&effects));
}

#[test]
fn an_interruption_during_a_retry_is_honoured_too() {
    let mut model = waiting();
    send(&mut model, Event::Play);
    send(&mut model, Event::Interrupted { resumable: false });
    let mut rows = three();
    rows[2].playback_status = PlaybackStatus::Played;
    read(&mut model, rows);
    let effects = fetched(&mut model, full("a2", "a"));
    assert!(!plays_audio(&effects));
}

#[test]
fn play_after_pausing_a_move_on_starts_the_successor_and_does_not_replay_the_finished_one() {
    let mut model = plain();
    playing(&mut model, "p", "a3", "a", &three());
    ended(&mut model);
    send(&mut model, Event::Pause);
    assert!(!is_playing(&model));

    // Play before the read finishes: the successor is to start, a3 is not played again.
    let effects = send(&mut model, Event::Play);
    assert!(
        player_ops(&effects).is_empty(),
        "a3 is not sought or played"
    );
    assert!(is_playing(&model));

    read(&mut model, three());
    let effects = fetched(&mut model, full("a2", "a"));
    assert_eq!(active_id(&model), Some("a2"));
    assert!(plays_audio(&effects));
}

#[test]
fn a_second_play_during_a_retry_changes_nothing() {
    let mut model = waiting();
    send(&mut model, Event::Play);
    let effects = send(&mut model, Event::Play);
    assert!(
        storage_ops(&effects).is_empty(),
        "no second read is asked for"
    );
    assert!(model.advance.as_ref().is_some_and(|a| a.autoplay));
}

// --- "From the top" (the playlist's next-episode setting) ---

use crate::settings::{NextEpisode, Settings};

fn from_the_top() -> Settings {
    Settings {
        next_episode: Some(NextEpisode::FromTheTop),
        ..Settings::default()
    }
}

fn play_next() -> Settings {
    Settings {
        next_episode: Some(NextEpisode::PlayNext),
        ..Settings::default()
    }
}

/// a3 (newest, first in the list), a2 and a1, with a2 playing; `statuses` are those of a3, a2
/// and a1 as storage has them when the list is read.
fn finishing_a2(model: &mut Model, statuses: [PlaybackStatus; 3]) -> Vec<Effect> {
    playing(model, "p", "a2", "a", &three());
    ended(model);
    let mut rows = three();
    for (row, status) in rows.iter_mut().rev().zip(statuses) {
        row.playback_status = status;
    }
    read(model, rows)
}

#[test]
fn play_next_is_the_default_and_takes_what_follows() {
    let mut model = plain();
    let effects = finishing_a2(
        &mut model,
        [
            PlaybackStatus::Unplayed,
            PlaybackStatus::Unplayed,
            PlaybackStatus::Unplayed,
        ],
    );
    // The list is [a3, a2, a1]: a1 follows a2.
    assert_eq!(requests_episode(&effects).as_deref(), Some("a1"));
}

#[test]
fn from_the_top_takes_the_first_episode_not_played_and_counts_the_finished_one_as_played() {
    let mut model = plain();
    model.playlist_settings.insert("p".into(), from_the_top());
    let effects = finishing_a2(
        &mut model,
        [
            PlaybackStatus::Unplayed,
            PlaybackStatus::Unplayed,
            PlaybackStatus::Unplayed,
        ],
    );
    // a3 is first in the list and not played; a2 (finished) is skipped though not marked yet.
    assert_eq!(requests_episode(&effects).as_deref(), Some("a3"));
    fetched(&mut model, full("a3", "a"));
    assert_eq!(active_id(&model), Some("a3"));
}

#[test]
fn from_the_top_skips_what_is_played_and_ends_when_every_episode_is() {
    let mut model = plain();
    model.playlist_settings.insert("p".into(), from_the_top());
    // a3 is played, so the first not played is a1.
    let effects = finishing_a2(
        &mut model,
        [
            PlaybackStatus::Played,
            PlaybackStatus::Unplayed,
            PlaybackStatus::Unplayed,
        ],
    );
    assert_eq!(requests_episode(&effects).as_deref(), Some("a1"));

    let mut all_played = plain();
    all_played
        .playlist_settings
        .insert("p".into(), from_the_top());
    let effects = finishing_a2(
        &mut all_played,
        [
            PlaybackStatus::Played,
            PlaybackStatus::Unplayed,
            PlaybackStatus::Played,
        ],
    );
    assert!(requests_episode(&effects).is_none());
    assert!(all_played.active_playback.is_none(), "playback ends");
}

#[test]
fn from_the_top_still_ends_when_the_finished_episode_has_left_the_list() {
    let mut model = plain();
    model.playlist_settings.insert("p".into(), from_the_top());
    playing(&mut model, "p", "a2", "a", &three());
    ended(&mut model);
    // a2 is no longer in the list (say its source was removed): nothing is picked, however many
    // episodes are not played.
    let effects = read(&mut model, vec![row("a1", "a", 10), row("a3", "a", 30)]);
    assert!(requests_episode(&effects).is_none());
    assert!(model.active_playback.is_none());
}

#[test]
fn the_playlists_own_value_wins_over_the_global_one() {
    let unplayed = [
        PlaybackStatus::Unplayed,
        PlaybackStatus::Unplayed,
        PlaybackStatus::Unplayed,
    ];
    // Global from the top, nothing set on the playlist: from the top.
    let mut model = plain();
    model.global_settings = from_the_top();
    let effects = finishing_a2(&mut model, unplayed.clone());
    assert_eq!(requests_episode(&effects).as_deref(), Some("a3"));

    // The playlist says play next: that wins.
    let mut model = plain();
    model.global_settings = from_the_top();
    model.playlist_settings.insert("p".into(), play_next());
    let effects = finishing_a2(&mut model, unplayed);
    assert_eq!(requests_episode(&effects).as_deref(), Some("a1"));
}

// --- Settings along the route the episode is played by (ADR-0044) ---

use crate::domain::PlaylistSourceEntry as Entry;
use crate::settings::{SettingChange, SettingsScope};

fn settings_with_skip(secs: u32) -> Settings {
    Settings {
        skip_forward_secs: Some(secs),
        ..Settings::default()
    }
}

/// A includes B and B has show a. Returns the model and the route of an episode of `a` played
/// from A (through A's entry for B and B's entry for the show), and that of one played from B.
fn a_includes_b() -> (Model, PlaybackRoute, PlaybackRoute) {
    let b = playlist("b", vec![show("a")], vec![]);
    let a_entry = Entry::new(PlaylistSource::Playlist { id: "b".into() });
    let from_a = PlaybackRoute::from_playlist_steps([
        ("a".to_string(), a_entry.id.clone()),
        ("b".to_string(), b.sources[0].id.clone()),
    ]);
    let from_b = PlaybackRoute::from_playlist_steps([("b".to_string(), b.sources[0].id.clone())]);
    let a = playlist("a", vec![a_entry], vec![]);
    (model_with(vec![a, b]), from_a, from_b)
}

fn skip_in_effect(model: &Model) -> u32 {
    model
        .active_playback
        .as_ref()
        .expect("something is playing")
        .settings
        .skip_forward_secs
}

#[test]
fn an_episode_uses_the_settings_of_the_route_it_was_played_by() {
    let (mut model, from_a, from_b) = a_includes_b();
    model
        .playlist_settings
        .insert("a".into(), settings_with_skip(60));
    model
        .playlist_settings
        .insert("b".into(), settings_with_skip(20));

    playing_by(&mut model, "a", "a2", "a", &three(), Some(&from_a));
    assert_eq!(skip_in_effect(&model), 60);
    // The skip button really jumps by it.
    send(&mut model, Event::SkipForward);
    assert_eq!(
        model.active_playback.as_ref().map(|a| a.position_secs),
        Some(60)
    );

    // From B, B is the most local.
    playing_by(&mut model, "b", "a2", "a", &three(), Some(&from_b));
    assert_eq!(skip_in_effect(&model), 20);
}

#[test]
fn a_show_started_episode_does_not_take_a_playlists_settings() {
    let (mut model, _, _) = a_includes_b();
    model
        .playlist_settings
        .insert("a".into(), settings_with_skip(60));
    model
        .playlist_settings
        .insert("b".into(), settings_with_skip(20));
    model.global_settings = settings_with_skip(75);
    // Playing it from its show: no route, so the show, then global.
    send(&mut model, Event::SelectSubscription("a".into()));
    model.episodes = vec![full("a2", "a")];
    send(&mut model, Event::PlayEpisode("a2".into()));
    assert_eq!(skip_in_effect(&model), 75);
}

#[test]
fn a_setting_edited_at_a_level_on_the_route_applies_at_once() {
    let (mut model, from_a, _) = a_includes_b();
    model
        .playlist_settings
        .insert("a".into(), settings_with_skip(60));
    playing_by(&mut model, "a", "a2", "a", &three(), Some(&from_a));
    assert_eq!(skip_in_effect(&model), 60);

    let _ = crate::settings::set(
        &mut model,
        SettingsScope::Playlist("a".into()),
        SettingChange::SkipForwardSecs(Some(45)),
    );
    assert_eq!(skip_in_effect(&model), 45);
    // Resetting it falls through to the next level up the route, then the app default.
    let _ = crate::settings::set(
        &mut model,
        SettingsScope::Playlist("a".into()),
        SettingChange::SkipForwardSecs(None),
    );
    assert_eq!(skip_in_effect(&model), crate::defaults::SKIP_FORWARD_SECS);
}

#[test]
fn with_a_step_of_the_route_gone_the_episode_keeps_the_values_it_has() {
    let (mut model, from_a, _) = a_includes_b();
    model
        .playlist_settings
        .insert("a".into(), settings_with_skip(60));
    playing_by(&mut model, "a", "a2", "a", &three(), Some(&from_a));
    assert_eq!(skip_in_effect(&model), 60);

    // B is deleted while the episode plays, through the real event.
    send(
        &mut model,
        Event::PlaylistDeleted {
            playlist_id: "b".into(),
            result: Box::new(StorageResult::Success),
        },
    );
    assert_eq!(skip_in_effect(&model), 60, "the values are kept");

    // A later edit at a level that still exists cannot be worked out along the broken route, so it
    // applies from the next episode.
    let _ = crate::settings::set(
        &mut model,
        SettingsScope::Playlist("a".into()),
        SettingChange::SkipForwardSecs(Some(45)),
    );
    assert_eq!(skip_in_effect(&model), 60);
}

#[test]
fn settings_that_arrive_after_the_episode_was_restored_reach_it() {
    let (mut model, from_a, _) = a_includes_b();
    playing_by(&mut model, "a", "a2", "a", &three(), Some(&from_a));
    assert_eq!(skip_in_effect(&model), crate::defaults::SKIP_FORWARD_SECS);

    // The saved settings are read after the play context was restored.
    model.settings_loaded = false;
    send(
        &mut model,
        Event::SettingsLoaded(Box::new(StorageResult::AllSettings(vec![
            crate::settings::SavedSettings {
                scope: SettingsScope::Playlist("a".into()),
                json: r#"{"skip_forward_secs":60}"#.into(),
            },
        ]))),
    );
    assert_eq!(skip_in_effect(&model), 60);
}

// --- Moving on from a show: its implicit playlist (ADR-0028) ---

/// A model with show "a" and its three episodes (a1 oldest, a3 newest), the first one playing.
fn show_model(playing: &str) -> Model {
    let mut model = Model {
        subscriptions: vec![sub("a", "Alpha")],
        episodes: vec![full("a1", "a"), full("a2", "a"), full("a3", "a")],
        ..Model::default()
    };
    send(&mut model, Event::PlayEpisode(playing.into()));
    model
}

fn set_show(model: &mut Model, settings: Settings) {
    model.subscription_settings.insert("a".into(), settings);
}

/// Ends the playing episode, answers the read of the show's episodes, and returns the episode
/// the move-on asked for, if any.
fn next_after_end(model: &mut Model, rows: Vec<ResolverEpisode>) -> Option<String> {
    let started = ended(model);
    assert_eq!(requests_read(&started), Some(Some(vec!["a".to_string()])));
    requests_episode(&read(model, rows))
}

#[test]
fn a_show_goes_down_its_list_newest_first_by_default() {
    let mut model = show_model("a3");
    assert_eq!(next_after_end(&mut model, three()), Some("a2".to_string()));
}

#[test]
fn a_show_does_not_skip_played_episodes() {
    let mut model = show_model("a3");
    let mut rows = three();
    rows[1].playback_status = PlaybackStatus::Played;
    assert_eq!(next_after_end(&mut model, rows), Some("a2".to_string()));
}

#[test]
fn a_show_follows_its_own_episode_order() {
    for (order, playing, expected) in [
        (EpisodeSortOrder::PubDateAsc, "a1", "a2"),
        (EpisodeSortOrder::PubDateAsc, "a2", "a3"),
        (EpisodeSortOrder::TitleAsc, "a1", "a2"),
        (EpisodeSortOrder::PubDateDesc, "a1", "none"),
    ] {
        let mut model = show_model(playing);
        set_show(
            &mut model,
            Settings {
                episode_order: Some(order),
                ..Settings::default()
            },
        );
        let next = next_after_end(&mut model, three()).unwrap_or_else(|| "none".to_string());
        assert_eq!(next, expected, "{order:?} from {playing}");
    }
}

#[test]
fn the_global_episode_order_applies_to_a_show_that_sets_none() {
    let mut model = show_model("a1");
    model.global_settings.episode_order = Some(EpisodeSortOrder::PubDateAsc);
    assert_eq!(next_after_end(&mut model, three()), Some("a2".to_string()));
}

#[test]
fn another_shows_episodes_in_the_answer_are_not_part_of_the_list() {
    let mut model = show_model("a3");
    let mut rows = three();
    rows.push(row("b9", "b", 25));
    assert_eq!(next_after_end(&mut model, rows), Some("a2".to_string()));
}

#[test]
fn the_end_of_the_list_ends_playback() {
    let mut model = show_model("a1");
    let started = ended(&mut model);
    assert!(requests_read(&started).is_some());
    let effects = read(&mut model, three());
    assert!(requests_episode(&effects).is_none());
    assert!(model.active_playback.is_none());
    assert!(marks_played(&effects, "a1"));
}

#[test]
fn an_episode_that_has_left_the_show_ends_playback() {
    let mut model = show_model("a2");
    ended(&mut model);
    let effects = read(&mut model, vec![row("a1", "a", 10), row("a3", "a", 30)]);
    assert!(requests_episode(&effects).is_none());
    assert!(model.active_playback.is_none());
}

#[test]
fn from_the_top_takes_the_first_unplayed_episode_of_the_show() {
    let mut model = show_model("a2");
    model.global_settings.next_episode = Some(NextEpisode::FromTheTop);
    let mut rows = three();
    rows[2].playback_status = PlaybackStatus::Played; // a3, the top, is played
                                                      // a2 (finished) counts as played too, so the first unplayed is a1.
    assert_eq!(next_after_end(&mut model, rows), Some("a1".to_string()));
}

#[test]
fn from_the_top_ends_when_everything_is_played() {
    let mut model = show_model("a2");
    model.global_settings.next_episode = Some(NextEpisode::FromTheTop);
    let mut rows = three();
    rows[0].playback_status = PlaybackStatus::Played;
    rows[2].playback_status = PlaybackStatus::Played;
    assert_eq!(next_after_end(&mut model, rows), None);
    assert!(model.active_playback.is_none());
}

#[test]
fn a_shows_next_episode_setting_beats_the_global_one() {
    let mut model = show_model("a3");
    model.global_settings.next_episode = Some(NextEpisode::FromTheTop);
    set_show(
        &mut model,
        Settings {
            next_episode: Some(NextEpisode::PlayNext),
            ..Settings::default()
        },
    );
    let mut rows = three();
    rows[1].playback_status = PlaybackStatus::Played; // From the top would skip a2
    assert_eq!(next_after_end(&mut model, rows), Some("a2".to_string()));
}

#[test]
fn the_successor_plays_from_the_show_and_the_finished_one_is_marked_played() {
    let mut model = show_model("a3");
    next_after_end(&mut model, three());

    let effects = fetched(&mut model, full("a2", "a"));

    assert!(marks_played(&effects, "a3"));
    let active = model.active_playback.as_ref().expect("a2 is playing");
    assert_eq!(active.episode.id, "a2");
    assert!(active.is_playing);
    assert_eq!(
        active.source,
        EpisodeSource::Subscription { id: "a".into() }
    );
    assert_eq!(
        saved_source(&effects),
        Some(EpisodeSource::Subscription { id: "a".into() })
    );
    assert!(model.advance.is_none());
}

#[test]
fn a_failed_read_of_a_show_waits_and_play_tries_again() {
    let mut model = show_model("a3");
    ended(&mut model);
    let seq = model.playlist_play_seq;
    let effects = send(
        &mut model,
        Event::AdvanceEpisodesRead {
            seq,
            result: Box::new(StorageResult::Error("db locked".into())),
        },
    );
    assert!(marks_played(&effects, "a3"));
    let player = Pollux.view(&model).player.expect("the player stays");
    assert_eq!(player.error.as_deref(), Some("Couldn't load the playlist"));

    let effects = send(&mut model, Event::Play);
    assert_eq!(requests_read(&effects), Some(Some(vec!["a".to_string()])));
    assert_eq!(
        requests_episode(&read(&mut model, three())),
        Some("a2".to_string())
    );
}

/// An episode for the ordering test: id, title, date.
fn dated(id: &str, title: &str, date: Option<i64>) -> Episode {
    Episode {
        title: title.to_string(),
        pub_date: date,
        ..full(id, "a")
    }
}

fn resolver_row(e: &Episode) -> ResolverEpisode {
    ResolverEpisode {
        id: e.id.clone(),
        subscription_id: e.subscription_id.clone(),
        title: e.title.clone(),
        pub_date: e.pub_date,
        duration_secs: None,
        playback_status: PlaybackStatus::Unplayed,
        playback_position_secs: None,
        download_status: DownloadStatus::NotDownloaded,
    }
}

#[test]
fn what_plays_after_an_episode_is_the_row_below_it_on_the_page_for_every_order() {
    // Ties on date, on title (ignoring case) and on a missing date, in an arbitrary storage
    // order: the page and playback must put them in the same order (ADR-0028, 06-03).
    let episodes = vec![
        dated("e", "Same", Some(50)),
        dated("b", "same", Some(50)),
        dated("d", "Other", None),
        dated("a", "SAME", Some(50)),
        dated("c", "Third", None),
        dated("f", "Alpha", Some(10)),
    ];
    let make = |order: EpisodeSortOrder| {
        let mut model = Model {
            subscriptions: vec![sub("a", "Alpha")],
            episodes: episodes.clone(),
            selected_subscription: Some(sub("a", "Alpha")),
            ..Model::default()
        };
        model.subscription_settings.insert(
            "a".into(),
            Settings {
                episode_order: Some(order),
                ..Settings::default()
            },
        );
        model
    };
    for order in [
        EpisodeSortOrder::PubDateDesc,
        EpisodeSortOrder::PubDateAsc,
        EpisodeSortOrder::TitleAsc,
    ] {
        let shown: Vec<String> = Pollux
            .view(&make(order))
            .subscription_detail
            .episodes
            .iter()
            .map(|e| e.id.clone())
            .collect();
        assert_eq!(shown.len(), episodes.len());
        for pair in shown.windows(2) {
            let mut model = make(order);
            send(&mut model, Event::PlayEpisode(pair[0].clone()));
            ended(&mut model);
            // Read back in the opposite order: the answer's order must not matter.
            let rows: Vec<ResolverEpisode> = episodes.iter().rev().map(resolver_row).collect();
            let next = requests_episode(&read(&mut model, rows));
            assert_eq!(
                next.as_deref(),
                Some(pair[1].as_str()),
                "{order:?}: after {} the page shows {} (page: {shown:?})",
                pair[0],
                pair[1]
            );
        }
    }
}

// --- A move-on starts from what the listener last asked for (06-02) ---

fn pause_effects(model: &mut Model) -> Vec<Effect> {
    send(model, Event::Pause)
}

fn load_autoplay(effects: &[Effect]) -> Vec<bool> {
    player_ops(effects)
        .into_iter()
        .filter_map(|op| match op {
            PlayerOperation::Load { autoplay, .. } => Some(autoplay),
            _ => None,
        })
        .collect()
}

/// A model with a playlist episode playing, then paused, then scrubbed to its end.
fn paused_then_seeked_to_the_end_of_a_playlist_episode() -> Model {
    let mut model = plain();
    playing(&mut model, "p", "a3", "a", &three());
    // The engine reported the real length.
    model
        .active_playback
        .as_mut()
        .expect("playing")
        .episode
        .duration_secs = Some(600);
    pause_effects(&mut model);
    send(&mut model, Event::SeekTo(600));
    model
}

#[test]
fn finishing_a_paused_playlist_episode_cues_its_successor_paused() {
    let mut model = paused_then_seeked_to_the_end_of_a_playlist_episode();
    assert!(model.advance.as_ref().is_some_and(|a| !a.autoplay));
    read(&mut model, three());
    let effects = fetched(&mut model, full("a2", "a"));
    assert_eq!(load_autoplay(&effects), vec![false]);
    assert!(!model.active_playback.as_ref().expect("a2").is_playing);
}

#[test]
fn a_second_pause_during_the_read_changes_nothing() {
    let mut model = paused_then_seeked_to_the_end_of_a_playlist_episode();
    pause_effects(&mut model);
    read(&mut model, three());
    let effects = fetched(&mut model, full("a2", "a"));
    assert_eq!(load_autoplay(&effects), vec![false]);
}

#[test]
fn a_play_during_the_read_asks_for_sound() {
    let mut model = paused_then_seeked_to_the_end_of_a_playlist_episode();
    send(&mut model, Event::Play);
    read(&mut model, three());
    let effects = fetched(&mut model, full("a2", "a"));
    assert_eq!(load_autoplay(&effects), vec![true]);
}

#[test]
fn skipping_forward_to_the_end_of_a_paused_episode_cues_the_successor_paused() {
    let mut model = plain();
    playing(&mut model, "p", "a3", "a", &three());
    {
        let active = model.active_playback.as_mut().expect("playing");
        active.episode.duration_secs = Some(600);
        active.position_secs = 590;
    }
    pause_effects(&mut model);
    send(&mut model, Event::SkipForward);
    assert!(model.advance.as_ref().is_some_and(|a| !a.autoplay));
    read(&mut model, three());
    let effects = fetched(&mut model, full("a2", "a"));
    assert_eq!(load_autoplay(&effects), vec![false]);
}

#[test]
fn finishing_a_restored_paused_episode_cues_its_successor_paused() {
    let mut model = plain();
    playing(&mut model, "p", "a3", "a", &three());
    {
        let active = model.active_playback.as_mut().expect("playing");
        active.episode.duration_secs = Some(600);
        // As after a cold start: restored paused, nothing loaded into the engine yet.
        active.is_playing = false;
        active.loaded = false;
    }
    send(&mut model, Event::SeekTo(600));
    read(&mut model, three());
    let effects = fetched(&mut model, full("a2", "a"));
    assert_eq!(load_autoplay(&effects), vec![false]);
}

#[test]
fn a_show_episode_finished_while_paused_cues_its_successor_paused() {
    let mut model = show_model("a3");
    model
        .active_playback
        .as_mut()
        .expect("playing")
        .episode
        .duration_secs = Some(600);
    pause_effects(&mut model);
    send(&mut model, Event::SeekTo(600));
    read(&mut model, three());
    let effects = fetched(&mut model, full("a2", "a"));
    assert_eq!(load_autoplay(&effects), vec![false]);
}

#[test]
fn an_episode_that_ends_while_playing_still_starts_its_successor_playing() {
    let mut model = plain();
    playing(&mut model, "p", "a3", "a", &three());
    ended(&mut model);
    read(&mut model, three());
    let effects = fetched(&mut model, full("a2", "a"));
    assert_eq!(load_autoplay(&effects), vec![true]);
}
