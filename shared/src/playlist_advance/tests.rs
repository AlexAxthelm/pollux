//! Moving on when a playlist episode ends. See the module docs in `playlist_advance.rs`.

use crux_core::App;

use super::*;
use crate::capabilities::player::PlayerOperation;
use crate::domain::{
    DownloadStatus, Episode, PlaybackStatus, PlaylistRule, PlaylistSource, PlaylistSourceEntry,
    PlaylistStatus, Polarity, ResolverEpisode, Subscription,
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
        playback_status: PlaybackStatus::Unplayed,
        playback_position_secs: None,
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
fn a_show_episode_still_ends_playback_when_it_finishes() {
    let mut model = Model {
        subscriptions: vec![sub("a", "Alpha")],
        episodes: vec![full("e1", "a")],
        ..Model::default()
    };
    send(&mut model, Event::PlayEpisode("e1".into()));

    let effects = ended(&mut model);

    assert!(model.active_playback.is_none());
    assert!(requests_read(&effects).is_none());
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
