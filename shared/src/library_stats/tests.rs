//! The numbers on the library's playlist rows. See the module docs in `library_stats.rs`.

use crux_core::App;

use super::*;
use crate::domain::{PlaybackStatus, ALL_SUBSCRIPTIONS_ID, IN_PROGRESS_ID};
use crate::domain::{
    Playlist, PlaylistSource, PlaylistSourceEntry, ResolverEpisode, StoredPlaylist, Subscription,
};
use crate::view_model::PlaylistSummary;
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

fn row(id: &str, show: &str, date: i64, secs: Option<u32>, downloaded: bool) -> ResolverEpisode {
    ResolverEpisode {
        id: id.to_string(),
        subscription_id: show.to_string(),
        title: id.to_string(),
        pub_date: Some(date),
        duration_secs: secs,
        playback_status: PlaybackStatus::Unplayed,
        playback_position_secs: None,
        download_status: if downloaded {
            DownloadStatus::Downloaded
        } else {
            DownloadStatus::NotDownloaded
        },
    }
}

fn user_playlist(id: &str, sources: Vec<PlaylistSourceEntry>) -> Playlist {
    Playlist {
        id: id.to_string(),
        name: format!("Playlist {id}"),
        sources,
        rules: vec![],
    }
}

fn show(id: &str) -> PlaylistSourceEntry {
    PlaylistSourceEntry::new(PlaylistSource::Subscription { id: id.to_string() })
}

/// The shows and the playlists have loaded, as they have by the time the library is on screen.
fn ready_model(playlists: Vec<Playlist>) -> Model {
    Model {
        subscriptions: vec![sub("a", "Alpha"), sub("b", "Beta")],
        subscriptions_loaded: true,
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

fn reads(effects: &[Effect]) -> Vec<Option<Vec<String>>> {
    storage_ops(effects)
        .into_iter()
        .filter_map(|op| match op {
            StorageOperation::ListEpisodesForResolution { subscription_ids } => {
                Some(subscription_ids)
            }
            _ => None,
        })
        .collect()
}

fn answer(model: &mut Model, rows: Vec<ResolverEpisode>) -> Vec<Effect> {
    let seq = model.library_stats_seq;
    send(
        model,
        Event::LibraryEpisodesRead {
            seq,
            result: Box::new(StorageResult::ResolverEpisodes(rows)),
        },
    )
}

fn summary(model: &Model, id: &str) -> PlaylistSummary {
    Pollux
        .view(model)
        .library
        .playlists
        .into_iter()
        .find(|p| p.id == id)
        .expect("the playlist should be listed")
}

fn rows_for_two_shows() -> Vec<ResolverEpisode> {
    vec![
        row("a1", "a", 10, Some(600), true),
        row("a2", "a", 20, Some(300), false),
        row("b1", "b", 15, None, true),
    ]
}

#[test]
fn the_numbers_count_episodes_playtime_and_what_is_ready() {
    let rows = vec![
        row("a1", "a", 10, Some(600), true),
        row("a2", "a", 20, Some(300), false),
        row("a3", "a", 30, None, true),
    ];
    let lib = Library::from_rows(
        vec![user_playlist("p", vec![show("a")])],
        vec!["a".to_string()],
        rows,
    );
    let list = resolve(&lib, "p").expect("resolves");

    let stats = stats_of(&list);

    assert_eq!(stats.episode_count, 3);
    // An episode with no duration counts as zero seconds.
    assert_eq!(stats.total_secs, 900);
    // Ready means downloaded: a1 and a3.
    assert_eq!(stats.ready_count, 2);
    assert_eq!(stats.ready_secs, 600);
}

#[test]
fn an_empty_playlist_counts_zero() {
    let lib = Library::from_rows(
        vec![user_playlist("p", vec![])],
        vec!["a".to_string()],
        vec![],
    );
    let list = resolve(&lib, "p").expect("resolves");
    assert_eq!(stats_of(&list), PlaylistStats::default());
}

#[test]
fn a_row_is_a_placeholder_until_its_numbers_arrive() {
    let model = ready_model(vec![]);
    let all = summary(&model, ALL_SUBSCRIPTIONS_ID);
    assert!(all.stats.is_none());
    assert!(!all.stats_failed);
}

#[test]
fn showing_the_library_sends_one_read_for_every_playlist() {
    let mut model = ready_model(vec![
        user_playlist("p", vec![show("a")]),
        user_playlist("q", vec![show("b")]),
    ]);

    let effects = send(&mut model, Event::LibraryShown);

    // One read, not one per playlist. The convenience playlists have an All shows source, so
    // it is for every show.
    assert_eq!(reads(&effects), vec![None]);
}

#[test]
fn the_answer_fills_every_row_from_that_one_read() {
    let mut model = ready_model(vec![
        user_playlist("p", vec![show("a")]),
        user_playlist("q", vec![show("b")]),
    ]);
    send(&mut model, Event::LibraryShown);

    answer(&mut model, rows_for_two_shows());

    let all = summary(&model, ALL_SUBSCRIPTIONS_ID)
        .stats
        .expect("counted");
    assert_eq!(all.episode_count, 3);
    assert_eq!(all.total_secs, 900);
    assert_eq!(all.ready_count, 2);
    assert_eq!(all.ready_secs, 600);
    let p = summary(&model, "p").stats.expect("counted");
    assert_eq!((p.episode_count, p.total_secs, p.ready_count), (2, 900, 1));
    let q = summary(&model, "q").stats.expect("counted");
    assert_eq!((q.episode_count, q.total_secs, q.ready_count), (1, 0, 1));
}

#[test]
fn in_progress_counts_only_the_started_episodes() {
    let mut model = ready_model(vec![]);
    send(&mut model, Event::LibraryShown);
    let mut rows = rows_for_two_shows();
    rows[1].playback_status = PlaybackStatus::InProgress;
    rows[1].playback_position_secs = Some(120);

    answer(&mut model, rows);

    let in_progress = summary(&model, IN_PROGRESS_ID).stats.expect("counted");
    assert_eq!(in_progress.episode_count, 1);
    assert_eq!(in_progress.total_secs, 300);
}

#[test]
fn started_does_not_count_the_rows_only_showing_the_library_does() {
    let mut model = Model::default();
    let effects = send(&mut model, Event::Started);
    assert!(reads(&effects).is_empty());
}

#[test]
fn nothing_is_read_until_the_shows_have_loaded() {
    let mut model = ready_model(vec![]);
    model.subscriptions_loaded = false;

    let effects = send(&mut model, Event::LibraryShown);
    assert!(reads(&effects).is_empty());

    // When the shows arrive, the wanted read goes out.
    let effects = send(
        &mut model,
        Event::SubscriptionsLoaded(Box::new(StorageResult::Subscriptions(vec![sub(
            "a", "Alpha",
        )]))),
    );
    assert_eq!(reads(&effects), vec![None]);
}

#[test]
fn nothing_is_read_until_the_playlists_have_loaded() {
    let mut model = ready_model(vec![]);
    model.playlists_loaded = false;
    model.playlists_loading = true;

    let effects = send(&mut model, Event::LibraryShown);
    assert!(reads(&effects).is_empty());

    // Their arrival sends it, and the user's own are counted.
    let stored = StoredPlaylist {
        id: "p".into(),
        name: "Mine".into(),
        sources: vec![show("a")],
        rules: vec![],
        unread_sources: vec![],
    };
    let effects = send(
        &mut model,
        Event::PlaylistsLoaded(Box::new(StorageResult::Playlists(vec![stored]))),
    );
    assert_eq!(reads(&effects).len(), 1);
    answer(&mut model, rows_for_two_shows());
    assert!(summary(&model, "p").stats.is_some());
}

#[test]
fn a_failed_playlists_read_does_not_hold_the_convenience_rows_back() {
    let mut model = ready_model(vec![]);
    model.playlists_loaded = false;
    model.playlists_loading = true;
    send(&mut model, Event::LibraryShown);

    let effects = send(
        &mut model,
        Event::PlaylistsLoaded(Box::new(StorageResult::Error("db locked".into()))),
    );

    assert_eq!(reads(&effects).len(), 1);
}

#[test]
fn a_second_request_supersedes_the_first() {
    let mut model = ready_model(vec![]);
    send(&mut model, Event::LibraryShown);
    let first = model.library_stats_seq;
    send(&mut model, Event::LibraryShown);
    assert_ne!(model.library_stats_seq, first);

    // The answer to the first is dropped.
    send(
        &mut model,
        Event::LibraryEpisodesRead {
            seq: first,
            result: Box::new(StorageResult::ResolverEpisodes(rows_for_two_shows())),
        },
    );
    assert!(summary(&model, ALL_SUBSCRIPTIONS_ID).stats.is_none());

    answer(&mut model, rows_for_two_shows());
    assert!(summary(&model, ALL_SUBSCRIPTIONS_ID).stats.is_some());
}

#[test]
fn a_row_keeps_its_numbers_while_it_recounts() {
    let mut model = ready_model(vec![]);
    send(&mut model, Event::LibraryShown);
    answer(&mut model, rows_for_two_shows());
    let before = summary(&model, ALL_SUBSCRIPTIONS_ID)
        .stats
        .expect("counted");

    send(&mut model, Event::LibraryShown);

    // Nothing flickers back to a placeholder while the new read is out.
    assert_eq!(summary(&model, ALL_SUBSCRIPTIONS_ID).stats, Some(before));
    // And the new answer replaces it.
    let mut rows = rows_for_two_shows();
    rows.push(row("a3", "a", 30, Some(100), false));
    answer(&mut model, rows);
    assert_eq!(
        summary(&model, ALL_SUBSCRIPTIONS_ID)
            .stats
            .expect("counted")
            .episode_count,
        4
    );
}

#[test]
fn a_failed_read_marks_every_row_failed_and_the_next_showing_tries_again() {
    let mut model = ready_model(vec![user_playlist("p", vec![show("a")])]);
    send(&mut model, Event::LibraryShown);
    let seq = model.library_stats_seq;
    send(
        &mut model,
        Event::LibraryEpisodesRead {
            seq,
            result: Box::new(StorageResult::Error("db locked".into())),
        },
    );
    for id in [ALL_SUBSCRIPTIONS_ID, IN_PROGRESS_ID, "p"] {
        let row = summary(&model, id);
        assert!(row.stats_failed, "{id}");
        assert!(row.stats.is_none(), "{id}");
    }

    // Shown again: it asks again, and a good answer clears the failures.
    let effects = send(&mut model, Event::LibraryShown);
    assert_eq!(reads(&effects).len(), 1);
    answer(&mut model, rows_for_two_shows());
    assert!(!summary(&model, "p").stats_failed);
    assert!(summary(&model, "p").stats.is_some());
}

#[test]
fn a_playlist_that_cannot_be_resolved_fails_its_own_row_only() {
    // A chain nested past the limit: the first cannot be resolved; the rest, and the
    // convenience playlists, can.
    let depth = crate::playlist_resolver::MAX_NESTING + 1;
    let playlists = (0..depth)
        .map(|i| {
            let source = if i + 1 < depth {
                PlaylistSourceEntry::new(PlaylistSource::Playlist {
                    id: format!("p{}", i + 1),
                })
            } else {
                show("a")
            };
            user_playlist(&format!("p{i}"), vec![source])
        })
        .collect();
    let mut model = ready_model(playlists);
    send(&mut model, Event::LibraryShown);

    answer(&mut model, rows_for_two_shows());

    assert!(summary(&model, "p0").stats_failed);
    assert!(summary(&model, "p1").stats.is_some());
    assert!(summary(&model, ALL_SUBSCRIPTIONS_ID).stats.is_some());
}

#[test]
fn an_unreadable_playlist_has_no_numbers_and_is_not_marked_failed() {
    let mut model = ready_model(vec![]);
    model
        .unreadable_playlists
        .push(crate::playlists::UnreadablePlaylist {
            id: "future".into(),
            name: "From the future".into(),
            reason: "Can't be loaded.".into(),
        });
    send(&mut model, Event::LibraryShown);
    answer(&mut model, rows_for_two_shows());

    let future = summary(&model, "future");
    assert!(!future.readable);
    assert!(future.stats.is_none());
    assert!(!future.stats_failed);
}

#[test]
fn subscribing_to_a_feed_counts_the_rows_again_without_the_library_reappearing() {
    // The library is on screen when a feed is added, so nothing else would trigger a recount.
    let mut model = ready_model(vec![]);
    send(&mut model, Event::LibraryShown);
    answer(&mut model, rows_for_two_shows());

    let effects = send(
        &mut model,
        Event::FeedSaved(Box::new(StorageResult::Subscription(sub("c", "Gamma")))),
    );

    assert_eq!(reads(&effects), vec![None]);
}

#[test]
fn a_feed_that_failed_to_save_does_not_trigger_a_recount() {
    let mut model = ready_model(vec![]);
    let effects = send(
        &mut model,
        Event::FeedSaved(Box::new(StorageResult::Error("db locked".into()))),
    );
    assert!(reads(&effects).is_empty());
}

#[test]
fn the_list_loads_in_one_go() {
    // US-0241: the library is loading until the shows and the playlists have both answered.
    let mut model = Model::default();
    send(&mut model, Event::Started);
    assert!(Pollux.view(&model).library.loading);

    send(
        &mut model,
        Event::SubscriptionsLoaded(Box::new(StorageResult::Subscriptions(vec![]))),
    );
    assert!(
        Pollux.view(&model).library.loading,
        "still waiting for the playlists"
    );

    send(
        &mut model,
        Event::PlaylistsLoaded(Box::new(StorageResult::Playlists(vec![]))),
    );
    assert!(!Pollux.view(&model).library.loading);
}

#[test]
fn a_failed_playlists_read_does_not_leave_the_library_loading() {
    let mut model = Model::default();
    send(&mut model, Event::Started);
    send(
        &mut model,
        Event::SubscriptionsLoaded(Box::new(StorageResult::Subscriptions(vec![]))),
    );
    send(
        &mut model,
        Event::PlaylistsLoaded(Box::new(StorageResult::Error("db locked".into()))),
    );
    assert!(!Pollux.view(&model).library.loading);
}

/// Timing for recounting the library's rows on the worst-case library of ADR-0053 (200 shows
/// with 500 episodes each) with the two convenience playlists and ten of the user's, some
/// nested: the work of one `LibraryShown`, once its read has come back. Not pass/fail: run with
/// `cargo test -p shared --release -- --ignored --nocapture measure_` and read the time. It is
/// here for ADR-0058's tuning.
#[test]
#[ignore = "measurement, run by hand"]
fn measure_the_library_recount() {
    let shows: Vec<Subscription> = (0..200)
        .map(|s| sub(&format!("show{s:03}"), &format!("Show {s:03}")))
        .collect();
    let rows: Vec<ResolverEpisode> = (0..200)
        .flat_map(|s| {
            (0..500).map(move |e| {
                row(
                    &format!("show{s:03}-ep{e:03}"),
                    &format!("show{s:03}"),
                    e * 7 + s,
                    Some(1800),
                    e % 5 == 0,
                )
            })
        })
        .collect();
    let mut playlists = Vec::new();
    for i in 0..10 {
        let mut sources = vec![
            show(&format!("show{:03}", i * 3)),
            show(&format!("show{:03}", i * 3 + 1)),
        ];
        if i > 0 {
            sources.push(PlaylistSourceEntry::new(PlaylistSource::Playlist {
                id: format!("p{}", i - 1),
            }));
        }
        playlists.push(user_playlist(&format!("p{i}"), sources));
    }
    let mut model = ready_model(playlists);
    model.subscriptions = shows;

    send(&mut model, Event::LibraryShown);
    let seq = model.library_stats_seq;
    let start = std::time::Instant::now();
    send(
        &mut model,
        Event::LibraryEpisodesRead {
            seq,
            result: Box::new(StorageResult::ResolverEpisodes(rows)),
        },
    );
    let elapsed = start.elapsed();
    let all = summary(&model, ALL_SUBSCRIPTIONS_ID);
    println!(
        "recounting 12 playlists over 100,000 episodes: {elapsed:?} ({} episodes in All subscriptions)",
        all.stats.map_or(0, |s| s.episode_count)
    );
    assert!(all.stats.is_some());
}
