//! An open playlist's page. See the module docs in `playlist_view.rs`.

use crux_core::App;

use super::*;
use crate::domain::{
    DownloadStatus, Episode, Playlist, PlaylistSource, PlaylistSourceEntry, ResolverEpisode,
    Subscription, ALL_SUBSCRIPTIONS_ID,
};
use crate::model::DownloadProgress;
use crate::Pollux;

fn sub(id: &str, title: &str, art: Option<&str>) -> Subscription {
    Subscription {
        id: id.to_string(),
        feed_url: format!("https://example.com/{id}.rss"),
        title: title.to_string(),
        artwork_url: art.map(str::to_string),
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
        duration_secs: Some(600),
        playback_status: PlaybackStatus::Unplayed,
        playback_position_secs: None,
        download_status: DownloadStatus::NotDownloaded,
    }
}

fn full(id: &str, show: &str) -> Episode {
    Episode {
        id: id.to_string(),
        feed_guid: format!("{id}-guid"),
        subscription_id: show.to_string(),
        title: format!("Episode {id}"),
        description: Some("<p>Long show notes that the row never shows</p>".to_string()),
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

fn model_with(playlists: Vec<Playlist>) -> Model {
    Model {
        subscriptions: vec![
            sub("a", "Alpha", Some("https://example.com/alpha.jpg")),
            sub("b", "Beta", None),
        ],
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

fn resolution_reads(effects: &[Effect]) -> Vec<Option<Vec<String>>> {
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

fn row_reads(effects: &[Effect]) -> Vec<Vec<String>> {
    storage_ops(effects)
        .into_iter()
        .filter_map(|op| match op {
            StorageOperation::GetEpisodes { ids } => Some(ids),
            _ => None,
        })
        .collect()
}

fn page(model: &Model) -> PlaylistDetailView {
    Pollux.view(model).playlist_detail
}

fn open_page(model: &mut Model, id: &str) -> Vec<Effect> {
    send(
        model,
        Event::OpenPlaylist {
            playlist_id: id.to_string(),
        },
    )
}

fn seq(model: &Model) -> u32 {
    model.playlist_view.as_ref().expect("a page is open").seq
}

fn resolved(model: &mut Model, rows: Vec<ResolverEpisode>) -> Vec<Effect> {
    let seq = seq(model);
    send(
        model,
        Event::PlaylistViewEpisodesRead {
            seq,
            result: Box::new(StorageResult::ResolverEpisodes(rows)),
        },
    )
}

fn batch_read(model: &mut Model, batch: u32, ids: &[String]) -> Vec<Effect> {
    let seq = seq(model);
    let episodes = ids.iter().map(|id| full(id, "a")).collect();
    send(
        model,
        Event::PlaylistViewRowsFetched {
            seq,
            batch,
            result: Box::new(StorageResult::Episodes(episodes)),
        },
    )
}

/// `n` episodes of show `a`, so that a playlist of the show lists them newest first:
/// `ep{n-1}` down to `ep0`, each id padded so it sorts as it is read.
fn episodes_of_a(n: usize) -> Vec<ResolverEpisode> {
    (0..n)
        .map(|i| row(&format!("ep{i:05}"), "a", i64::try_from(i).expect("small")))
        .collect()
}

fn newest_first(n: usize) -> Vec<String> {
    (0..n).rev().map(|i| format!("ep{i:05}")).collect()
}

fn page_of_a(n: usize) -> Model {
    let mut model = model_with(vec![user_playlist("p", vec![show("a")])]);
    open_page(&mut model, "p");
    resolved(&mut model, episodes_of_a(n));
    model
}

/// Answers every row read the page asks for, until it asks for no more: what the shell would
/// do over time. Returns the batches read, in order.
fn load_everything_asked(model: &mut Model) -> Vec<usize> {
    let mut read = Vec::new();
    while let Some(open) = model.playlist_view.as_ref() {
        let Some(batch) = open.in_flight else { break };
        let start = batch * BATCH;
        let end = (start + BATCH).min(open.list.len());
        let ids: Vec<String> = open.list[start..end]
            .iter()
            .map(|e| e.episode_id.clone())
            .collect();
        read.push(batch);
        batch_read(model, u32::try_from(batch).expect("small"), &ids);
    }
    read
}

#[test]
fn with_no_page_open_the_view_is_closed() {
    let model = model_with(vec![]);
    let view = page(&model);
    assert_eq!(view.status, PlaylistViewStatus::Closed);
    assert!(view.rows.is_empty());
    assert!(view.playlist_id.is_none());
}

#[test]
fn opening_a_playlist_reads_the_shows_it_reaches_and_waits() {
    let mut model = model_with(vec![user_playlist("p", vec![show("a")])]);

    let effects = open_page(&mut model, "p");

    assert_eq!(
        resolution_reads(&effects),
        vec![Some(vec!["a".to_string()])]
    );
    let view = page(&model);
    assert_eq!(view.status, PlaylistViewStatus::Loading);
    assert_eq!(view.title, "Playlist p");
    assert_eq!(view.total, 0);
    assert!(view.stats.is_none());
}

#[test]
fn opening_the_page_that_is_already_open_refreshes_it_and_keeps_its_rows() {
    let mut model = page_of_a(3);
    batch_read(&mut model, 0, &newest_first(3));
    assert_eq!(page(&model).rows.len(), 3);

    let effects = open_page(&mut model, "p");

    // Read again, with what was on the page left in place.
    assert_eq!(resolution_reads(&effects).len(), 1);
    let view = page(&model);
    assert_eq!(view.status, PlaylistViewStatus::Ready);
    assert_eq!(view.rows.len(), 3);
    assert_eq!(view.total, 3);
}

#[test]
fn a_convenience_playlist_opens_too() {
    let mut model = model_with(vec![]);
    let effects = open_page(&mut model, ALL_SUBSCRIPTIONS_ID);
    assert_eq!(resolution_reads(&effects), vec![None]);
    let view = page(&model);
    assert_eq!(view.title, "All subscriptions");
    assert!(view.system);
}

#[test]
fn an_unknown_playlist_fails_at_once() {
    let mut model = model_with(vec![]);
    let effects = open_page(&mut model, "gone");
    assert!(resolution_reads(&effects).is_empty());
    let view = page(&model);
    assert_eq!(view.status, PlaylistViewStatus::Failed);
    assert_eq!(
        view.message.as_deref(),
        Some("This playlist could not be loaded")
    );
}

#[test]
fn resolving_gives_the_total_and_the_numbers_and_asks_for_the_first_batch() {
    let mut model = model_with(vec![user_playlist("p", vec![show("a")])]);
    open_page(&mut model, "p");

    let effects = resolved(&mut model, episodes_of_a(250));

    let view = page(&model);
    assert_eq!(view.status, PlaylistViewStatus::Ready);
    assert_eq!(view.total, 250);
    assert_eq!(view.stats.expect("numbers").episode_count, 250);
    // The total is known and no row is yet: the shell draws placeholders.
    assert!(view.rows.is_empty());
    // The first batch, newest first.
    let reads = row_reads(&effects);
    assert_eq!(reads.len(), 1);
    assert_eq!(reads[0], newest_first(250)[..100].to_vec());
}

#[test]
fn a_batch_becomes_rows_with_their_index_show_and_route() {
    let mut model = page_of_a(3);
    let ids = newest_first(3);

    batch_read(&mut model, 0, &ids);

    let view = page(&model);
    assert_eq!(view.rows.len(), 3);
    let first = &view.rows[0];
    assert_eq!(first.index, 0);
    assert_eq!(first.episode_id, "ep00002");
    assert_eq!(first.show_title, "Alpha");
    assert_eq!(first.subscription_id, "a");
    // No art of its own, so it takes the show's.
    assert_eq!(
        first.artwork_url.as_deref(),
        Some("https://example.com/alpha.jpg")
    );
    // The route is an opaque value that reads back as the route of that row.
    let route: PlaybackRoute = serde_json::from_str(&first.route_json).expect("a route");
    assert_eq!(route.steps().len(), 1);
    assert_eq!(view.rows[2].index, 2);
}

#[test]
fn rows_are_slim_and_carry_no_show_notes() {
    let mut model = page_of_a(1);
    batch_read(&mut model, 0, &newest_first(1));
    let kept = &model.playlist_view.as_ref().expect("open").batches[&0][0];
    // The whole episode is dropped once the row is built; only what the page shows stays.
    assert_eq!(kept.title, "Episode ep00000");
    let view = page(&model);
    assert_eq!(view.rows.len(), 1);
}

#[test]
fn the_next_batch_is_read_in_the_background_as_soon_as_one_lands() {
    let mut model = page_of_a(250);

    let effects = batch_read(&mut model, 0, &newest_first(250)[..100]);

    let reads = row_reads(&effects);
    assert_eq!(reads.len(), 1);
    assert_eq!(reads[0], newest_first(250)[100..200].to_vec());
}

#[test]
fn background_reading_stops_after_the_first_thousand_rows() {
    let mut model = page_of_a(1500);

    let read = load_everything_asked(&mut model);

    // Batches 0..=9 (a thousand rows), and no more until the shell asks.
    assert_eq!(read, (0..=BACKGROUND_BATCHES).collect::<Vec<_>>());
    assert_eq!(page(&model).rows.len(), 1000);
    assert_eq!(page(&model).total, 1500);
}

#[test]
fn a_short_list_is_read_whole_in_the_background() {
    let mut model = page_of_a(250);
    let read = load_everything_asked(&mut model);
    assert_eq!(read, vec![0, 1, 2]);
    assert_eq!(page(&model).rows.len(), 250);
}

#[test]
fn scrolling_to_unloaded_rows_reads_their_batch_ahead_of_the_background() {
    let mut model = page_of_a(1500);
    // Batch 0 is being read. The shell jumps to row 1200 (batch 12).
    send(
        &mut model,
        Event::PlaylistRowsNeeded {
            from: 1200,
            to: 1230,
        },
    );

    let effects = batch_read(&mut model, 0, &newest_first(1500)[..100]);

    let reads = row_reads(&effects);
    assert_eq!(reads.len(), 1);
    // The next read is batch 12, not batch 1.
    assert_eq!(reads[0], newest_first(1500)[1200..1300].to_vec());
}

#[test]
fn a_request_for_rows_spanning_two_batches_reads_both_nearest_first() {
    let mut model = page_of_a(1500);
    batch_read(&mut model, 0, &newest_first(1500)[..100]);
    // Batch 1 is now being read in the background; ask for rows across batches 12 and 13.
    send(
        &mut model,
        Event::PlaylistRowsNeeded {
            from: 1290,
            to: 1310,
        },
    );
    let in_flight = model.playlist_view.as_ref().expect("open").in_flight;
    assert_eq!(in_flight, Some(1));
    let wanted: Vec<usize> = model
        .playlist_view
        .as_ref()
        .expect("open")
        .wanted
        .iter()
        .take(2)
        .copied()
        .collect();
    assert_eq!(wanted, vec![12, 13]);
}

#[test]
fn asking_again_for_rows_already_loaded_or_on_their_way_reads_nothing_more() {
    let mut model = page_of_a(1500);
    batch_read(&mut model, 0, &newest_first(1500)[..100]);

    // Rows 0..50 are loaded, and rows 100..150 are in flight (batch 1).
    let loaded = send(&mut model, Event::PlaylistRowsNeeded { from: 0, to: 50 });
    assert!(row_reads(&loaded).is_empty());
    let in_flight = send(&mut model, Event::PlaylistRowsNeeded { from: 100, to: 150 });
    assert!(row_reads(&in_flight).is_empty());
    assert_eq!(
        model.playlist_view.as_ref().expect("open").in_flight,
        Some(1)
    );
}

#[test]
fn asking_for_rows_past_the_end_is_clamped_to_the_last_batch() {
    let mut model = page_of_a(150);
    batch_read(&mut model, 0, &newest_first(150)[..100]);
    batch_read(&mut model, 1, &newest_first(150)[100..]);
    let effects = send(
        &mut model,
        Event::PlaylistRowsNeeded {
            from: 9000,
            to: 9100,
        },
    );
    assert!(
        row_reads(&effects).is_empty(),
        "the last batch is already loaded"
    );
}

#[test]
fn an_empty_playlist_is_ready_with_nothing_to_read() {
    let mut model = model_with(vec![user_playlist("p", vec![])]);
    open_page(&mut model, "p");

    let effects = resolved(&mut model, vec![]);

    let view = page(&model);
    assert_eq!(view.status, PlaylistViewStatus::Ready);
    assert_eq!(view.total, 0);
    assert_eq!(view.stats.expect("numbers"), PlaylistStats::default());
    assert!(row_reads(&effects).is_empty());
}

#[test]
fn a_failed_read_fails_the_page() {
    let mut model = model_with(vec![user_playlist("p", vec![show("a")])]);
    open_page(&mut model, "p");
    let seq = seq(&model);

    send(
        &mut model,
        Event::PlaylistViewEpisodesRead {
            seq,
            result: Box::new(StorageResult::Error("db locked".into())),
        },
    );

    let view = page(&model);
    assert_eq!(view.status, PlaylistViewStatus::Failed);
    assert_eq!(
        view.message.as_deref(),
        Some("This playlist could not be loaded")
    );
}

#[test]
fn a_playlist_that_cannot_be_resolved_fails_the_page() {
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
    let mut model = model_with(playlists);
    open_page(&mut model, "p0");
    resolved(&mut model, episodes_of_a(3));
    assert_eq!(page(&model).status, PlaylistViewStatus::Failed);
}

#[test]
fn closing_drops_a_late_answer() {
    let mut model = model_with(vec![user_playlist("p", vec![show("a")])]);
    open_page(&mut model, "p");
    let seq = seq(&model);
    send(&mut model, Event::ClosePlaylist);
    assert_eq!(page(&model).status, PlaylistViewStatus::Closed);

    let effects = send(
        &mut model,
        Event::PlaylistViewEpisodesRead {
            seq,
            result: Box::new(StorageResult::ResolverEpisodes(episodes_of_a(5))),
        },
    );

    assert!(row_reads(&effects).is_empty());
    assert_eq!(page(&model).status, PlaylistViewStatus::Closed);
}

#[test]
fn opening_another_playlist_drops_answers_for_the_first() {
    let mut model = model_with(vec![
        user_playlist("p", vec![show("a")]),
        user_playlist("q", vec![show("b")]),
    ]);
    open_page(&mut model, "p");
    let first = seq(&model);
    open_page(&mut model, "q");

    let effects = send(
        &mut model,
        Event::PlaylistViewEpisodesRead {
            seq: first,
            result: Box::new(StorageResult::ResolverEpisodes(episodes_of_a(5))),
        },
    );

    assert!(row_reads(&effects).is_empty());
    assert_eq!(page(&model).playlist_id.as_deref(), Some("q"));
    assert_eq!(page(&model).status, PlaylistViewStatus::Loading);
}

#[test]
fn a_failed_batch_is_left_unloaded_and_the_page_moves_on_and_can_ask_again() {
    let mut model = page_of_a(250);
    let seq = seq(&model);

    // Batch 0 fails; the page carries on with batch 1.
    let effects = send(
        &mut model,
        Event::PlaylistViewRowsFetched {
            seq,
            batch: 0,
            result: Box::new(StorageResult::Error("db locked".into())),
        },
    );
    assert_eq!(row_reads(&effects).len(), 1);
    assert!(page(&model).rows.is_empty());
    assert_eq!(
        model.playlist_view.as_ref().expect("open").in_flight,
        Some(1)
    );

    // The shell scrolling to batch 0 asks for it again.
    batch_read(&mut model, 1, &newest_first(250)[100..200]);
    load_everything_asked(&mut model);
    let effects = send(&mut model, Event::PlaylistRowsNeeded { from: 0, to: 10 });
    assert_eq!(row_reads(&effects).len(), 1);
}

#[test]
fn an_episode_deleted_since_the_list_was_resolved_is_not_shown() {
    let mut model = page_of_a(3);
    let ids = newest_first(3);
    // Storage returns only two of the three.
    let seq = seq(&model);
    send(
        &mut model,
        Event::PlaylistViewRowsFetched {
            seq,
            batch: 0,
            result: Box::new(StorageResult::Episodes(vec![
                full(&ids[0], "a"),
                full(&ids[2], "a"),
            ])),
        },
    );
    let view = page(&model);
    assert_eq!(view.total, 3);
    let indices: Vec<u32> = view.rows.iter().map(|r| r.index).collect();
    assert_eq!(indices, vec![0, 2]);
}

// --- keeping the page true ---

#[test]
fn a_download_changing_resolves_the_open_page_again_and_keeps_its_rows_meanwhile() {
    let mut model = page_of_a(3);
    batch_read(&mut model, 0, &newest_first(3));
    assert_eq!(page(&model).rows.len(), 3);

    let effects = send(
        &mut model,
        Event::DownloadStatePersisted {
            episode_id: "ep00001".into(),
            result: Box::new(StorageResult::Success),
        },
    );

    assert_eq!(resolution_reads(&effects).len(), 1);
    // Nothing flickers: the rows stay while the new list is read.
    assert_eq!(page(&model).rows.len(), 3);
    assert_eq!(page(&model).status, PlaylistViewStatus::Ready);
}

#[test]
fn the_new_list_replaces_the_old_and_the_loaded_batches_are_read_again() {
    let mut model = page_of_a(3);
    batch_read(&mut model, 0, &newest_first(3));
    send(
        &mut model,
        Event::DownloadStatePersisted {
            episode_id: "ep00001".into(),
            result: Box::new(StorageResult::Success),
        },
    );

    // A new episode arrived: the list is one longer and a new episode leads it.
    let mut rows = episodes_of_a(3);
    rows.push(row("ep00003", "a", 3));
    let effects = resolved(&mut model, rows);

    let view = page(&model);
    assert_eq!(view.total, 4);
    assert_eq!(view.stats.expect("numbers").episode_count, 4);
    // The first batch is read again, and the rows are replaced when it lands.
    assert_eq!(row_reads(&effects).len(), 1);
    batch_read(&mut model, 0, &newest_first(4));
    assert_eq!(page(&model).rows.len(), 4);
    assert_eq!(page(&model).rows[0].episode_id, "ep00003");
}

#[test]
fn a_shorter_list_drops_the_batches_past_its_end() {
    let mut model = page_of_a(250);
    load_everything_asked(&mut model);
    assert_eq!(page(&model).rows.len(), 250);
    send(
        &mut model,
        Event::DownloadStatePersisted {
            episode_id: "x".into(),
            result: Box::new(StorageResult::Success),
        },
    );

    resolved(&mut model, episodes_of_a(120));

    assert_eq!(page(&model).total, 120);
    let open = model.playlist_view.as_ref().expect("open");
    assert_eq!(open.batches.keys().copied().collect::<Vec<_>>(), vec![0, 1]);
}

#[test]
fn a_refresh_that_fails_keeps_what_is_shown() {
    let mut model = page_of_a(3);
    batch_read(&mut model, 0, &newest_first(3));
    send(
        &mut model,
        Event::DownloadStatePersisted {
            episode_id: "ep00001".into(),
            result: Box::new(StorageResult::Success),
        },
    );
    let seq = seq(&model);

    send(
        &mut model,
        Event::PlaylistViewEpisodesRead {
            seq,
            result: Box::new(StorageResult::Error("db locked".into())),
        },
    );

    let view = page(&model);
    assert_eq!(view.status, PlaylistViewStatus::Ready);
    assert_eq!(view.total, 3);
    assert_eq!(view.rows.len(), 3);
}

#[test]
fn a_refresh_that_fails_while_a_batch_was_out_does_not_block_reading_rows() {
    let mut model = page_of_a(300);
    // Batch 0 lands and batch 1 is asked for: it is out when the page is refreshed.
    batch_read(&mut model, 0, &newest_first(300)[..100]);
    assert_eq!(
        model.playlist_view.as_ref().and_then(|o| o.in_flight),
        Some(1)
    );
    let old = seq(&model);
    send(
        &mut model,
        Event::DownloadStatePersisted {
            episode_id: "ep00001".into(),
            result: Box::new(StorageResult::Success),
        },
    );
    // The old batch's answer comes back under the old number and is dropped; the new
    // resolution then fails and leaves the page as it was.
    send(
        &mut model,
        Event::PlaylistViewRowsFetched {
            seq: old,
            batch: 1,
            result: Box::new(StorageResult::Episodes(vec![])),
        },
    );
    let new = seq(&model);
    send(
        &mut model,
        Event::PlaylistViewEpisodesRead {
            seq: new,
            result: Box::new(StorageResult::Error("db locked".into())),
        },
    );

    // Scrolling still reads: nothing is left waiting for an answer that was dropped.
    let effects = send(&mut model, Event::PlaylistRowsNeeded { from: 200, to: 250 });
    assert_eq!(row_reads(&effects).len(), 1);
}

#[test]
fn nothing_is_read_for_a_page_that_is_not_open() {
    let mut model = model_with(vec![user_playlist("p", vec![show("a")])]);
    let effects = send(
        &mut model,
        Event::DownloadStatePersisted {
            episode_id: "ep".into(),
            result: Box::new(StorageResult::Success),
        },
    );
    assert!(resolution_reads(&effects).is_empty());
}

#[test]
fn a_new_feed_saved_resolves_the_open_page_again() {
    let mut model = page_of_a(3);
    let effects = send(
        &mut model,
        Event::FeedSaved(Box::new(StorageResult::Subscription(sub(
            "c", "Gamma", None,
        )))),
    );
    // One read for the open page, and one for the library's recount (a new feed changes what
    // every playlist holds).
    assert_eq!(resolution_reads(&effects).len(), 2);
}

#[test]
fn an_episode_that_ends_resolves_the_open_page_once_storage_has_confirmed_the_write() {
    // A show episode plays and ends; the open playlist lists it and should now see it played.
    let mut model = page_of_a(3);
    model.episodes = vec![full("ep00001", "a")];
    batch_read(&mut model, 0, &newest_first(3));
    send(&mut model, Event::PlayEpisode("ep00001".into()));
    // Starting it was a write too: take that confirmation first.
    send(
        &mut model,
        Event::PlaybackPersisted(Box::new(StorageResult::Success)),
    );
    let session = model.active_playback.as_ref().expect("playing").session;

    let ended = send(&mut model, Event::PlayerEnded { session });
    // The end first reads the show to see what follows; that is not a read of the open page.
    assert_eq!(resolution_reads(&ended), vec![Some(vec!["a".to_string()])]);
    let ended = answer_advance_with_nothing_after(&mut model, "ep00001");
    // Not before the write lands: the played mark has only been asked for.
    assert!(resolution_reads(&ended).is_empty());

    let confirmed = send(
        &mut model,
        Event::PlaybackPersisted(Box::new(StorageResult::Success)),
    );
    assert_eq!(resolution_reads(&confirmed).len(), 1);
    // And once only: a later confirmation with nothing new does not read again.
    let again = send(
        &mut model,
        Event::PlaybackPersisted(Box::new(StorageResult::Success)),
    );
    assert!(resolution_reads(&again).is_empty());
}

/// The end of a show episode asks for the show's episodes to see what follows it (ADR-0028).
/// This answers with the episode alone, so nothing follows and playback ends; returns what the
/// ending then asks storage for (the played mark).
fn answer_advance_with_nothing_after(model: &mut Model, finished: &str) -> Vec<Effect> {
    let seq = model.playlist_play_seq;
    send(
        model,
        Event::AdvanceEpisodesRead {
            seq,
            result: Box::new(StorageResult::ResolverEpisodes(
                episodes_of_a(3)
                    .into_iter()
                    .filter(|r| r.id == finished)
                    .collect(),
            )),
        },
    )
}

/// A store that does what the shell does with storage operations: one at a time, in the order
/// they were asked for. Only the operations these tests need.
struct FakeStore {
    rows: Vec<ResolverEpisode>,
    /// Every operation seen, in order, as a short label.
    log: Vec<String>,
}

impl FakeStore {
    /// Runs the operations in `effects`, in order. Returns the rows each resolution read saw.
    fn run(&mut self, effects: &[Effect]) -> Vec<Vec<ResolverEpisode>> {
        let mut reads = Vec::new();
        for op in storage_ops(effects) {
            match op {
                StorageOperation::UpdatePlaybackStatus {
                    episode_id,
                    status,
                    position_secs,
                } => {
                    self.log.push(format!("write {episode_id} {status:?}"));
                    if let Some(row) = self.rows.iter_mut().find(|r| r.id == episode_id) {
                        row.playback_status = status;
                        row.playback_position_secs = position_secs;
                    }
                }
                StorageOperation::ListEpisodesForResolution { .. } => {
                    self.log.push("read".to_string());
                    reads.push(self.rows.clone());
                }
                _ => {}
            }
        }
        reads
    }
}

#[test]
fn a_confirmation_for_an_earlier_write_still_leads_to_a_read_that_sees_the_played_mark() {
    // The listener pauses, and while that write is out the episode ends. The pause's
    // confirmation arrives after the end has asked for the played mark, and it is the one that
    // triggers the re-read. Storage runs operations in order, so the read comes after the
    // played write and the page must end up showing the episode played, not as it stood.
    let mut model = page_of_a(3);
    model.episodes = vec![full("ep00001", "a")];
    batch_read(&mut model, 0, &newest_first(3));
    let mut store = FakeStore {
        rows: episodes_of_a(3),
        log: Vec::new(),
    };

    let started = send(&mut model, Event::PlayEpisode("ep00001".into()));
    store.run(&started);
    send(
        &mut model,
        Event::PlaybackPersisted(Box::new(StorageResult::Success)),
    );
    let session = model.active_playback.as_ref().expect("playing").session;
    send(
        &mut model,
        Event::PlayerTick {
            session,
            position_secs: 30,
        },
    );

    // The pause writes the place and its confirmation is still on its way...
    let paused = send(&mut model, Event::Pause);
    store.run(&paused);
    // ...when the episode ends and asks for the played mark.
    let ended = send(&mut model, Event::PlayerEnded { session });
    assert_eq!(resolution_reads(&ended), vec![Some(vec!["a".to_string()])]);
    let ended = answer_advance_with_nothing_after(&mut model, "ep00001");
    assert!(resolution_reads(&ended).is_empty());
    store.run(&ended);

    // Now the pause's confirmation lands.
    let confirmed = send(
        &mut model,
        Event::PlaybackPersisted(Box::new(StorageResult::Success)),
    );
    let reads = store.run(&confirmed);
    assert_eq!(
        reads.len(),
        1,
        "one re-resolve, from the first confirmation"
    );

    let played_at = store
        .log
        .iter()
        .position(|l| l == "write ep00001 Played")
        .expect("the played mark was written");
    let read_at = store.log.iter().position(|l| l == "read").expect("a read");
    assert!(played_at < read_at, "log: {:?}", store.log);

    // And what that read saw has the episode played.
    let seen = reads
        .into_iter()
        .next()
        .expect("one read")
        .into_iter()
        .find(|r| r.id == "ep00001")
        .expect("the episode");
    assert_eq!(seen.playback_status, PlaybackStatus::Played);
    resolved(&mut model, vec![seen]);
    let row_status = page(&model)
        .rows
        .iter()
        .find(|r| r.episode_id == "ep00001")
        .map(|r| r.playback_status.clone());
    assert_eq!(row_status, Some(PlaybackStatus::Played));
}

#[test]
fn a_row_shows_a_play_state_change_at_once() {
    let mut model = page_of_a(3);
    model.episodes = vec![full("ep00001", "a")];
    batch_read(&mut model, 0, &newest_first(3));

    send(&mut model, Event::PlayEpisode("ep00001".into()));

    let row = page(&model)
        .rows
        .into_iter()
        .find(|r| r.episode_id == "ep00001")
        .expect("the row");
    assert_eq!(row.playback_status, PlaybackStatus::InProgress);
}

#[test]
fn the_page_says_when_its_playlist_is_the_one_playing_and_which_episode() {
    let mut model = page_of_a(3);
    batch_read(&mut model, 0, &newest_first(3));
    assert!(!page(&model).is_active);

    // Play from this playlist through the real start.
    send(
        &mut model,
        Event::PlayFromPlaylist {
            playlist_id: "p".into(),
            episode_id: Some("ep00001".into()),
            route_json: None,
        },
    );
    let play_seq = model.playlist_play_seq;
    send(
        &mut model,
        Event::PlaylistEpisodesRead {
            seq: play_seq,
            result: Box::new(StorageResult::ResolverEpisodes(episodes_of_a(3))),
        },
    );
    send(
        &mut model,
        Event::PlaylistEpisodeFetched {
            seq: play_seq,
            result: Box::new(StorageResult::Episode(full("ep00001", "a"))),
        },
    );

    let view = page(&model);
    assert!(view.is_active);
    assert!(view.is_playing);
    assert_eq!(view.playing_episode_id.as_deref(), Some("ep00001"));

    send(&mut model, Event::Pause);
    assert!(page(&model).is_active);
    assert!(!page(&model).is_playing);
}

#[test]
fn the_download_in_flight_shows_its_progress_and_failures_show_their_reason() {
    let mut model = page_of_a(3);
    batch_read(&mut model, 0, &newest_first(3));
    model.active_download_progress = Some(DownloadProgress {
        episode_id: "ep00002".into(),
        received_bytes: 500,
        total_bytes: Some(1000),
    });
    model
        .download_errors
        .insert("ep00000".into(), "disk full".into());

    let view = page(&model);

    let busy = view
        .rows
        .iter()
        .find(|r| r.episode_id == "ep00002")
        .expect("row");
    assert_eq!(busy.download_received_bytes, Some(500));
    assert_eq!(busy.download_total_bytes, Some(1000));
    let failed = view
        .rows
        .iter()
        .find(|r| r.episode_id == "ep00000")
        .expect("row");
    assert_eq!(failed.download_error.as_deref(), Some("disk full"));
    let idle = view
        .rows
        .iter()
        .find(|r| r.episode_id == "ep00001")
        .expect("row");
    assert!(idle.download_received_bytes.is_none());
}

/// What an open page with a thousand loaded rows costs on every render, since the whole view is
/// built and sent to the shell each time, position ticks included: the time to build it and its
/// size once serialized (JSON here, which is larger than the binary encoding the shell uses, so
/// an upper bound). Not pass/fail: run with
/// `cargo test -p shared --release -- --ignored --nocapture measure_` and read the numbers.
#[test]
#[ignore = "measurement, run by hand"]
fn measure_the_open_page_view() {
    let mut model = page_of_a(1500);
    load_everything_asked(&mut model);
    assert_eq!(page(&model).rows.len(), 1000);

    let runs = 200;
    let start = std::time::Instant::now();
    for _ in 0..runs {
        std::hint::black_box(Pollux.view(&model));
    }
    let build = start.elapsed() / runs;
    let json = serde_json::to_string(&page(&model)).expect("serializes");
    println!(
        "view with a 1,000-row page: {build:?} to build, {} KB as JSON ({} bytes per row)",
        json.len() / 1024,
        json.len() / 1000
    );
}

/// A playlist of show `a` twice (so every episode is in the list twice, Deduplicate off) with the
/// copy of `episode` reached through source entry `entry` playing, and its page open and read.
fn two_copies_with_one_playing(episode: &str, entry: usize) -> Model {
    let mut model = model_with(vec![user_playlist("p", vec![show("a"), show("a")])]);
    let route = crate::domain::PlaybackRoute::from_playlist_steps([(
        "p".to_string(),
        model.playlists[0].sources[entry].id.clone(),
    )]);
    send(
        &mut model,
        Event::PlayFromPlaylist {
            playlist_id: "p".into(),
            episode_id: Some(episode.into()),
            route_json: Some(serde_json::to_string(&route).expect("a route serializes")),
        },
    );
    let play_seq = model.playlist_play_seq;
    let rows = vec![row("a1", "a", 10), row("a2", "a", 20)];
    send(
        &mut model,
        Event::PlaylistEpisodesRead {
            seq: play_seq,
            result: Box::new(StorageResult::ResolverEpisodes(rows.clone())),
        },
    );
    send(
        &mut model,
        Event::PlaylistEpisodeFetched {
            seq: play_seq,
            result: Box::new(StorageResult::Episode(full(episode, "a"))),
        },
    );
    open_page(&mut model, "p");
    resolved(&mut model, rows);
    // [a2, a1] through the first entry, then [a2, a1] through the second.
    let ids: Vec<String> = ["a2", "a1", "a2", "a1"].map(String::from).to_vec();
    batch_read(&mut model, 0, &ids);
    model
}

#[test]
fn only_the_copy_that_was_started_is_current() {
    let model = two_copies_with_one_playing("a2", 1);
    let view = page(&model);
    let current: Vec<(u32, bool)> = view.rows.iter().map(|r| (r.index, r.is_current)).collect();
    // The second copy of a2 (index 2) is current; the first (index 0) is not, though it is the
    // same episode.
    assert_eq!(current, vec![(0, false), (1, false), (2, true), (3, false)]);
}

#[test]
fn starting_the_first_copy_marks_the_first_row_and_not_the_second() {
    let model = two_copies_with_one_playing("a2", 0);
    let current: Vec<bool> = page(&model).rows.iter().map(|r| r.is_current).collect();
    assert_eq!(current, vec![true, false, false, false]);
}

#[test]
fn an_episode_not_from_this_playlist_marks_nothing() {
    let mut model = model_with(vec![
        user_playlist("p", vec![show("a")]),
        user_playlist("q", vec![show("a")]),
    ]);
    send(
        &mut model,
        Event::PlayFromPlaylist {
            playlist_id: "q".into(),
            episode_id: Some("a2".into()),
            route_json: None,
        },
    );
    let play_seq = model.playlist_play_seq;
    let rows = vec![row("a1", "a", 10), row("a2", "a", 20)];
    send(
        &mut model,
        Event::PlaylistEpisodesRead {
            seq: play_seq,
            result: Box::new(StorageResult::ResolverEpisodes(rows.clone())),
        },
    );
    send(
        &mut model,
        Event::PlaylistEpisodeFetched {
            seq: play_seq,
            result: Box::new(StorageResult::Episode(full("a2", "a"))),
        },
    );
    open_page(&mut model, "p");
    resolved(&mut model, rows);
    batch_read(&mut model, 0, &["a2".to_string(), "a1".to_string()]);
    assert!(page(&model).rows.iter().all(|r| !r.is_current));
}
