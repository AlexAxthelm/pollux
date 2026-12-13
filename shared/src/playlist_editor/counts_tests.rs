//! The counts under the editor's rules. See `counts.rs`.

use crux_core::App;

use crate::capabilities::storage::{StorageOperation, StorageResult};
use crate::domain::{
    DownloadStatus, PlaybackStatus, PlaylistRule, PlaylistSource, Polarity, ResolverEpisode,
    RuleKind, SourcePicker,
};
use crate::effect::Effect;
use crate::model::Model;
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

fn reads(ops: &[StorageOperation]) -> Vec<Option<Vec<String>>> {
    ops.iter()
        .filter_map(|op| match op {
            StorageOperation::ListEpisodesForResolution { subscription_ids } => {
                Some(subscription_ids.clone())
            }
            _ => None,
        })
        .collect()
}

fn row(id: &str, show: &str, date: i64) -> ResolverEpisode {
    ResolverEpisode {
        id: id.into(),
        subscription_id: show.into(),
        title: id.into(),
        pub_date: Some(date),
        duration_secs: None,
        playback_status: PlaybackStatus::Unplayed,
        playback_position_secs: None,
        download_status: DownloadStatus::NotDownloaded,
    }
}

fn answer(model: &mut Model, rows: Vec<ResolverEpisode>) {
    let seq = model.playlist_editor.as_ref().map_or(0, |e| e.counts_seq);
    send(
        model,
        Event::PlaylistEditorEpisodesRead {
            seq,
            result: Box::new(StorageResult::ResolverEpisodes(rows)),
        },
    );
}

fn counts(model: &Model) -> (Option<u32>, Vec<Option<u32>>) {
    let view = super::view(model).expect("an editor is open");
    (
        view.sources_count,
        view.rules.iter().map(|r| r.count).collect(),
    )
}

fn choose(model: &mut Model, shows: &[&str]) -> Vec<StorageOperation> {
    send(
        model,
        Event::ChoosePlaylistSources {
            picker: SourcePicker::Shows,
            chosen: shows
                .iter()
                .map(|id| PlaylistSource::Subscription { id: (*id).into() })
                .collect(),
        },
    )
}

#[test]
fn a_blank_playlist_has_nothing_to_read_and_counts_zero() {
    let mut model = Model::default();
    let ops = send(&mut model, Event::NewPlaylist);
    assert!(reads(&ops).is_empty());
    assert_eq!(counts(&model), (Some(0), vec![Some(0)]));
}

#[test]
fn choosing_a_show_reads_its_episodes_and_the_counts_follow_each_rule() {
    let mut model = Model::default();
    send(&mut model, Event::NewPlaylist);
    let ops = choose(&mut model, &["a"]);
    assert_eq!(reads(&ops), vec![Some(vec!["a".to_string()])]);
    // Until the answer there are no numbers.
    assert_eq!(counts(&model), (None, vec![None]));

    answer(
        &mut model,
        vec![row("a1", "a", 3), row("a2", "a", 2), row("a3", "a", 1)],
    );
    assert_eq!(counts(&model), (Some(3), vec![Some(3)]));

    // A rule is counted without reading again: the episodes are held.
    let ops = send(
        &mut model,
        Event::AddPlaylistRule {
            kind: RuleKind::FirstN,
        },
    );
    assert!(reads(&ops).is_empty());
    assert_eq!(counts(&model), (Some(3), vec![Some(3), Some(3)]));
    send(
        &mut model,
        Event::SetPlaylistRule {
            index: 1,
            rule: PlaylistRule::FirstN {
                count: 2,
                polarity: Polarity::Include,
            },
        },
    );
    // A value edit does not count: the numbers wait for the listener to pause.
    assert_eq!(counts(&model), (None, vec![None, None]));
    send(&mut model, Event::ResolvePlaylistDraft);
    assert_eq!(counts(&model), (Some(3), vec![Some(3), Some(2)]));
    // Moving it above Deduplicate changes nothing here, and removing it restores the count.
    send(&mut model, Event::MovePlaylistRule { index: 1, to: 0 });
    assert_eq!(counts(&model), (Some(3), vec![Some(2), Some(2)]));
    send(&mut model, Event::RemovePlaylistRule { index: 0 });
    assert_eq!(counts(&model), (Some(3), vec![Some(3)]));
}

#[test]
fn only_shows_not_yet_read_are_read_and_removing_one_reads_nothing() {
    let mut model = Model::default();
    send(&mut model, Event::NewPlaylist);
    choose(&mut model, &["a"]);
    answer(&mut model, vec![row("a1", "a", 3)]);

    let ops = choose(&mut model, &["a", "b"]);
    assert_eq!(reads(&ops).len(), 1);
    answer(&mut model, vec![row("a1", "a", 3), row("b1", "b", 2)]);
    assert_eq!(counts(&model).0, Some(2));

    let ops = choose(&mut model, &["b"]);
    assert!(reads(&ops).is_empty());
    assert_eq!(counts(&model).0, Some(1));
}

#[test]
fn an_answer_for_a_draft_that_has_changed_since_is_dropped() {
    let mut model = Model::default();
    send(&mut model, Event::NewPlaylist);
    choose(&mut model, &["a"]);
    let stale = model.playlist_editor.as_ref().map_or(0, |e| e.counts_seq);
    choose(&mut model, &["a", "b"]);
    send(
        &mut model,
        Event::PlaylistEditorEpisodesRead {
            seq: stale,
            result: Box::new(StorageResult::ResolverEpisodes(vec![row("a1", "a", 1)])),
        },
    );
    assert_eq!(counts(&model).0, None);
}

#[test]
fn a_failed_read_leaves_the_counts_blank_and_the_editor_working() {
    let mut model = Model::default();
    send(&mut model, Event::NewPlaylist);
    choose(&mut model, &["a"]);
    let seq = model.playlist_editor.as_ref().map_or(0, |e| e.counts_seq);
    send(
        &mut model,
        Event::PlaylistEditorEpisodesRead {
            seq,
            result: Box::new(StorageResult::Error("no".into())),
        },
    );
    assert_eq!(counts(&model), (None, vec![None]));
    send(&mut model, Event::RenamePlaylistDraft("Still works".into()));
    assert!(super::view(&model).is_some_and(|v| v.can_save));
}

#[test]
fn renaming_does_not_ask_for_new_counts() {
    let mut model = Model::default();
    send(&mut model, Event::NewPlaylist);
    choose(&mut model, &["a"]);
    answer(&mut model, vec![row("a1", "a", 3)]);
    let ops = send(&mut model, Event::RenamePlaylistDraft("Name".into()));
    assert!(reads(&ops).is_empty());
    assert_eq!(counts(&model).0, Some(1));
}

#[test]
fn quick_value_edits_are_not_counted_until_the_listener_pauses() {
    let mut model = Model::default();
    send(&mut model, Event::NewPlaylist);
    choose(&mut model, &["a"]);
    answer(
        &mut model,
        vec![row("a1", "a", 3), row("a2", "a", 2), row("a3", "a", 1)],
    );
    send(
        &mut model,
        Event::AddPlaylistRule {
            kind: RuleKind::FirstN,
        },
    );

    // Stepping the count up and down, as a thumb on a stepper does.
    for count in [4, 3, 2, 1] {
        send(
            &mut model,
            Event::SetPlaylistRule {
                index: 1,
                rule: PlaylistRule::FirstN {
                    count,
                    polarity: Polarity::Include,
                },
            },
        );
        assert_eq!(counts(&model), (None, vec![None, None]));
    }
    // The draft itself is current throughout: what is typed is what would be saved.
    let view = super::view(&model).expect("an editor is open");
    assert_eq!(view.rules[1].summary, "Include · first 1 episode");

    // One pause, one count, for the last value.
    send(&mut model, Event::ResolvePlaylistDraft);
    assert_eq!(counts(&model), (Some(3), vec![Some(3), Some(1)]));
    // A spare one costs nothing and changes nothing.
    let ops = send(&mut model, Event::ResolvePlaylistDraft);
    assert!(ops.is_empty());
    assert_eq!(counts(&model), (Some(3), vec![Some(3), Some(1)]));
}

#[test]
fn a_structural_change_after_value_edits_counts_all_of_them() {
    let mut model = Model::default();
    send(&mut model, Event::NewPlaylist);
    choose(&mut model, &["a"]);
    answer(&mut model, vec![row("a1", "a", 3), row("a2", "a", 2)]);
    send(
        &mut model,
        Event::AddPlaylistRule {
            kind: RuleKind::FirstN,
        },
    );
    send(
        &mut model,
        Event::SetPlaylistRule {
            index: 1,
            rule: PlaylistRule::FirstN {
                count: 1,
                polarity: Polarity::Include,
            },
        },
    );
    send(
        &mut model,
        Event::AddPlaylistRule {
            kind: RuleKind::SortByAge,
        },
    );
    assert_eq!(counts(&model), (Some(2), vec![Some(2), Some(1), Some(1)]));
}

#[test]
fn a_pause_with_no_editor_open_does_nothing() {
    let mut model = Model::default();
    assert!(send(&mut model, Event::ResolvePlaylistDraft).is_empty());
}

#[test]
fn an_answer_meant_for_an_editor_that_was_closed_is_not_taken_by_the_next_one() {
    let mut model = Model::default();
    // The first editor asks for show a and is discarded before the answer comes.
    send(&mut model, Event::NewPlaylist);
    choose(&mut model, &["a"]);
    let first = model.playlist_editor.as_ref().map_or(0, |e| e.counts_seq);
    send(&mut model, Event::DiscardPlaylistDraft);
    // The second asks for show b.
    send(&mut model, Event::NewPlaylist);
    choose(&mut model, &["b"]);
    let second = model.playlist_editor.as_ref().map_or(0, |e| e.counts_seq);
    assert_ne!(first, second);

    // The first one's answer arrives late, then the second's.
    send(
        &mut model,
        Event::PlaylistEditorEpisodesRead {
            seq: first,
            result: Box::new(StorageResult::ResolverEpisodes(vec![row("a1", "a", 1)])),
        },
    );
    assert_eq!(counts(&model).0, None);
    send(
        &mut model,
        Event::PlaylistEditorEpisodesRead {
            seq: second,
            result: Box::new(StorageResult::ResolverEpisodes(vec![
                row("b1", "b", 2),
                row("b2", "b", 1),
            ])),
        },
    );
    assert_eq!(counts(&model).0, Some(2));
}
