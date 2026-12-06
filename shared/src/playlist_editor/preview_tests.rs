//! The editor's preview. See `preview.rs`.

use crux_core::App;

use crate::capabilities::storage::{StorageOperation, StorageResult};
use crate::domain::{
    DownloadStatus, Episode, PlaybackStatus, PlaylistRule, PlaylistSource, Polarity,
    ResolverEpisode, RuleKind, SourcePicker,
};
use crate::effect::Effect;
use crate::model::Model;
use crate::view_model::PlaylistViewStatus;
use crate::{Event, Pollux};

fn send(model: &mut Model, event: Event) -> Vec<StorageOperation> {
    Pollux
        .update(event, model)
        .effects()
        .filter_map(|e| match e {
            Effect::Storage(r) => Some(r.operation.clone()),
            _ => None,
        })
        .collect()
}

fn row(id: &str, date: i64, status: PlaybackStatus) -> ResolverEpisode {
    ResolverEpisode {
        id: id.into(),
        subscription_id: "a".into(),
        title: id.into(),
        pub_date: Some(date),
        duration_secs: None,
        playback_status: status,
        playback_position_secs: None,
        download_status: DownloadStatus::NotDownloaded,
    }
}

fn full(id: &str) -> Episode {
    Episode {
        id: id.into(),
        feed_guid: id.into(),
        subscription_id: "a".into(),
        title: format!("Episode {id}"),
        description: None,
        pub_date: Some(1),
        duration_secs: None,
        enclosure_url: String::new(),
        artwork_url: None,
        playback_status: PlaybackStatus::Unplayed,
        playback_position_secs: None,
        download_status: DownloadStatus::NotDownloaded,
        is_flagged: false,
        file_size_bytes: None,
        local_path: None,
    }
}

fn gets(ops: &[StorageOperation]) -> Vec<Vec<String>> {
    ops.iter()
        .filter_map(|op| match op {
            StorageOperation::GetEpisodes { ids } => Some(ids.clone()),
            _ => None,
        })
        .collect()
}

fn preview(model: &Model) -> crate::view_model::PlaylistDetailView {
    super::view(model)
        .expect("an editor is open")
        .preview
        .expect("the preview is open")
}

/// A draft of show "a" with three episodes, the first unplayed and the others played.
fn draft_with_episodes() -> Model {
    let mut model = Model::default();
    send(&mut model, Event::NewPlaylist);
    send(
        &mut model,
        Event::ChoosePlaylistSources {
            picker: SourcePicker::Shows,
            chosen: vec![PlaylistSource::Subscription { id: "a".into() }],
        },
    );
    let seq = model.playlist_editor.as_ref().map_or(0, |e| e.counts_seq);
    send(
        &mut model,
        Event::PlaylistEditorEpisodesRead {
            seq,
            result: Box::new(StorageResult::ResolverEpisodes(vec![
                row("e1", 3, PlaybackStatus::Unplayed),
                row("e2", 2, PlaybackStatus::Played),
                row("e3", 1, PlaybackStatus::Played),
            ])),
        },
    );
    model
}

fn fetched(model: &mut Model, ids: &[&str]) -> Vec<StorageOperation> {
    let (seq, batch) = {
        let preview = model
            .playlist_editor
            .as_ref()
            .and_then(|e| e.preview.as_ref())
            .expect("the preview is open");
        (
            preview.seq,
            preview.in_flight.expect("a batch is being read"),
        )
    };
    send(
        model,
        Event::PlaylistPreviewRowsFetched {
            seq,
            batch: u32::try_from(batch).expect("small"),
            result: Box::new(StorageResult::Episodes(
                ids.iter().map(|id| full(id)).collect(),
            )),
        },
    )
}

#[test]
fn nothing_is_resolved_for_a_preview_nobody_is_showing() {
    let model = draft_with_episodes();
    assert!(super::view(&model).expect("open").preview.is_none());
}

#[test]
fn showing_the_preview_lists_the_draft_and_reads_its_first_rows() {
    let mut model = draft_with_episodes();
    let ops = send(&mut model, Event::ShowPlaylistPreview);
    // The episodes are held, so it is resolved at once: newest first, three rows to read.
    assert_eq!(gets(&ops), vec![vec!["e1", "e2", "e3"]]);
    let view = preview(&model);
    assert_eq!(view.status, PlaylistViewStatus::Ready);
    assert_eq!(view.total, 3);
    assert!(view.rows.is_empty());

    fetched(&mut model, &["e1", "e2", "e3"]);
    let view = preview(&model);
    assert_eq!(
        view.rows
            .iter()
            .map(|r| r.episode_id.as_str())
            .collect::<Vec<_>>(),
        vec!["e1", "e2", "e3"]
    );
    // It is not playable: no play state.
    assert!(!view.is_active && !view.is_playing);
}

#[test]
fn a_change_to_the_rules_resolves_the_preview_again_and_keeps_its_rows_meanwhile() {
    let mut model = draft_with_episodes();
    send(&mut model, Event::ShowPlaylistPreview);
    fetched(&mut model, &["e1", "e2", "e3"]);

    send(
        &mut model,
        Event::AddPlaylistRule {
            kind: RuleKind::PlaybackStatus,
        },
    );
    // Not played only: just the first. What was shown stays until the new rows arrive.
    let view = preview(&model);
    assert_eq!(view.total, 1);
    assert_eq!(view.rows.len(), 3);

    let ops = fetched(&mut model, &["e1"]);
    assert!(gets(&ops).is_empty());
    let view = preview(&model);
    assert_eq!(
        view.rows
            .iter()
            .map(|r| r.episode_id.as_str())
            .collect::<Vec<_>>(),
        vec!["e1"]
    );

    // Excluding them instead leaves the two played.
    send(
        &mut model,
        Event::SetPlaylistRule {
            index: 1,
            rule: PlaylistRule::PlaybackStatus {
                statuses: vec![crate::domain::PlaylistStatus::NotPlayed],
                polarity: Polarity::Exclude,
            },
        },
    );
    // The list follows the pause, not each edit.
    assert_eq!(preview(&model).total, 1);
    send(&mut model, Event::ResolvePlaylistDraft);
    assert_eq!(preview(&model).total, 2);
}

#[test]
fn an_answer_for_an_older_list_is_dropped() {
    let mut model = draft_with_episodes();
    send(&mut model, Event::ShowPlaylistPreview);
    let stale = model
        .playlist_editor
        .as_ref()
        .and_then(|e| e.preview.as_ref())
        .map_or(0, |p| p.seq);
    send(
        &mut model,
        Event::AddPlaylistRule {
            kind: RuleKind::SortByAge,
        },
    );
    send(
        &mut model,
        Event::PlaylistPreviewRowsFetched {
            seq: stale,
            batch: 0,
            result: Box::new(StorageResult::Episodes(vec![full("e1")])),
        },
    );
    assert!(preview(&model).rows.is_empty());
}

#[test]
fn hiding_the_preview_closes_it_and_late_rows_are_dropped() {
    let mut model = draft_with_episodes();
    send(&mut model, Event::ShowPlaylistPreview);
    let seq = model
        .playlist_editor
        .as_ref()
        .and_then(|e| e.preview.as_ref())
        .map_or(0, |p| p.seq);
    send(&mut model, Event::HidePlaylistPreview);
    assert!(super::view(&model).expect("open").preview.is_none());
    let ops = send(
        &mut model,
        Event::PlaylistPreviewRowsFetched {
            seq,
            batch: 0,
            result: Box::new(StorageResult::Episodes(vec![full("e1")])),
        },
    );
    assert!(ops.is_empty());
    // A change no longer resolves a list for it.
    send(
        &mut model,
        Event::AddPlaylistRule {
            kind: RuleKind::SortByAge,
        },
    );
    assert!(model
        .playlist_editor
        .as_ref()
        .is_some_and(|e| e.preview.is_none()));
}

#[test]
fn a_preview_of_a_draft_with_no_sources_is_empty_and_ready() {
    let mut model = Model::default();
    send(&mut model, Event::NewPlaylist);
    send(&mut model, Event::ShowPlaylistPreview);
    let view = preview(&model);
    assert_eq!(view.status, PlaylistViewStatus::Ready);
    assert_eq!(view.total, 0);
}

#[test]
fn scrolling_asks_for_the_batch_that_holds_the_rows() {
    let mut model = Model::default();
    send(&mut model, Event::NewPlaylist);
    send(
        &mut model,
        Event::ChoosePlaylistSources {
            picker: SourcePicker::Shows,
            chosen: vec![PlaylistSource::Subscription { id: "a".into() }],
        },
    );
    let seq = model.playlist_editor.as_ref().map_or(0, |e| e.counts_seq);
    let many: Vec<ResolverEpisode> = (0..350)
        .map(|i| row(&format!("e{i:03}"), i, PlaybackStatus::Unplayed))
        .collect();
    send(
        &mut model,
        Event::PlaylistEditorEpisodesRead {
            seq,
            result: Box::new(StorageResult::ResolverEpisodes(many)),
        },
    );
    send(&mut model, Event::ShowPlaylistPreview);
    // Batch 0 is being read; ask for rows in batch 3 and it is read next.
    send(
        &mut model,
        Event::PlaylistPreviewRowsNeeded { from: 300, to: 320 },
    );
    let wanted = model
        .playlist_editor
        .as_ref()
        .and_then(|e| e.preview.as_ref())
        .map(|p| p.wanted.front().copied());
    assert_eq!(wanted, Some(Some(3)));
}

#[test]
fn a_preview_waiting_for_a_read_that_fails_says_so_and_the_editor_works_on() {
    let mut model = Model::default();
    send(&mut model, Event::NewPlaylist);
    send(
        &mut model,
        Event::ChoosePlaylistSources {
            picker: SourcePicker::Shows,
            chosen: vec![PlaylistSource::Subscription { id: "a".into() }],
        },
    );
    send(&mut model, Event::ShowPlaylistPreview);
    assert_eq!(preview(&model).status, PlaylistViewStatus::Loading);

    let seq = model.playlist_editor.as_ref().map_or(0, |e| e.counts_seq);
    send(
        &mut model,
        Event::PlaylistEditorEpisodesRead {
            seq,
            result: Box::new(StorageResult::Error("db locked".into())),
        },
    );
    let view = preview(&model);
    assert_eq!(view.status, PlaylistViewStatus::Failed);
    assert_eq!(
        view.message.as_deref(),
        Some("This playlist could not be loaded")
    );

    // The editor still works, and the next change asks for the episodes again.
    send(&mut model, Event::RenamePlaylistDraft("Still works".into()));
    assert!(super::view(&model).is_some_and(|v| v.can_save));
    let ops = send(
        &mut model,
        Event::AddPlaylistRule {
            kind: RuleKind::SortByAge,
        },
    );
    assert!(ops
        .iter()
        .any(|op| matches!(op, StorageOperation::ListEpisodesForResolution { .. })));
}
