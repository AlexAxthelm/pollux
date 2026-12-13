//! Undo and redo in the editor. See `history.rs`.

use crux_core::App;

use crate::capabilities::storage::StorageResult;
use crate::domain::{Playlist, PlaylistRule, PlaylistSource, Polarity, RuleKind, SourcePicker};
use crate::model::Model;
use crate::settings::{NextEpisode, SettingChange};
use crate::view_model::PlaylistEditorView;
use crate::{Event, Pollux};

fn send(model: &mut Model, event: Event) {
    let _ = Pollux.update(event, model).effects().count();
}

fn view(model: &Model) -> PlaylistEditorView {
    super::view(model).expect("an editor is open")
}

fn blank() -> Model {
    let mut model = Model::default();
    send(&mut model, Event::NewPlaylist);
    model
}

fn saved(id: &str, name: &str) -> Playlist {
    Playlist {
        id: id.into(),
        name: name.into(),
        sources: vec![],
        rules: vec![PlaylistRule::Deduplicate],
    }
}

fn rename(model: &mut Model, name: &str) {
    send(model, Event::RenamePlaylistDraft(name.into()));
}

fn show(id: &str) -> PlaylistSource {
    PlaylistSource::Subscription { id: id.into() }
}

fn choose_shows(model: &mut Model, ids: &[&str]) {
    send(
        model,
        Event::ChoosePlaylistSources {
            picker: SourcePicker::Shows,
            chosen: ids.iter().map(|id| show(id)).collect(),
        },
    );
}

fn undo(model: &mut Model) {
    send(model, Event::UndoPlaylistEdit);
}

fn redo(model: &mut Model) {
    send(model, Event::RedoPlaylistEdit);
}

fn targets(model: &Model) -> Vec<String> {
    view(model)
        .sources
        .into_iter()
        .map(|s| s.target_id)
        .collect()
}

#[test]
fn a_new_editor_has_nothing_to_undo_or_redo() {
    let model = blank();
    assert!(!view(&model).can_undo && !view(&model).can_redo);
}

#[test]
fn typing_a_name_is_one_step_and_undo_and_redo_go_back_and_forth() {
    let mut model = blank();
    for typed in ["M", "Mo", "Mor", "Morning"] {
        rename(&mut model, typed);
    }
    assert!(view(&model).can_undo && !view(&model).can_redo);

    undo(&mut model);
    assert_eq!(
        view(&model).name,
        "",
        "all the typing is taken back at once"
    );
    assert!(!view(&model).can_undo && view(&model).can_redo);

    redo(&mut model);
    assert_eq!(view(&model).name, "Morning");
    assert!(view(&model).can_undo && !view(&model).can_redo);
}

#[test]
fn another_edit_in_between_ends_the_run_of_typing() {
    let mut model = blank();
    rename(&mut model, "A");
    choose_shows(&mut model, &["a"]);
    rename(&mut model, "AB");
    // Three steps: the name, the source, the name again.
    undo(&mut model);
    assert_eq!(view(&model).name, "A");
    assert_eq!(targets(&model), vec!["a"]);
    undo(&mut model);
    assert!(view(&model).sources.is_empty());
    assert_eq!(view(&model).name, "A");
    undo(&mut model);
    assert_eq!(view(&model).name, "");
    assert!(!view(&model).can_undo);
}

#[test]
fn every_kind_of_edit_is_a_step_that_can_be_taken_back() {
    let mut model = blank();
    choose_shows(&mut model, &["a", "b"]);
    let moved = view(&model).sources[1].entry_id.clone();
    send(
        &mut model,
        Event::MovePlaylistSource {
            entry_id: moved,
            to: 0,
        },
    );
    let first = view(&model).sources[0].entry_id.clone();
    send(&mut model, Event::RemovePlaylistSource { entry_id: first });
    send(
        &mut model,
        Event::AddPlaylistRule {
            kind: RuleKind::SortBySource,
        },
    );
    send(&mut model, Event::MovePlaylistRule { index: 1, to: 0 });
    send(&mut model, Event::RemovePlaylistRule { index: 0 });
    send(
        &mut model,
        Event::SetPlaylistDraftSetting(SettingChange::NextEpisode(Some(NextEpisode::FromTheTop))),
    );
    assert_eq!(targets(&model), vec!["a"]);
    assert_eq!(view(&model).rules.len(), 1);

    // Back through all seven, in the other order.
    undo(&mut model);
    assert!(!view(&model).settings.next_episode.is_set);
    undo(&mut model);
    assert_eq!(view(&model).rules.len(), 2);
    undo(&mut model);
    assert_eq!(view(&model).rules[0].summary, "Remove duplicates");
    undo(&mut model);
    assert_eq!(view(&model).rules.len(), 1);
    undo(&mut model);
    assert_eq!(targets(&model), vec!["b", "a"]);
    undo(&mut model);
    assert_eq!(targets(&model), vec!["a", "b"]);
    undo(&mut model);
    assert!(view(&model).sources.is_empty());
    assert!(!view(&model).can_undo);

    // And forward again to where it was.
    for _ in 0..7 {
        redo(&mut model);
    }
    assert_eq!(targets(&model), vec!["a"]);
    assert!(view(&model).settings.next_episode.is_set);
    assert!(!view(&model).can_redo);
}

#[test]
fn stepping_one_rules_values_is_one_step_and_another_rule_starts_a_new_one() {
    let mut model = blank();
    send(
        &mut model,
        Event::AddPlaylistRule {
            kind: RuleKind::FirstN,
        },
    );
    send(
        &mut model,
        Event::AddPlaylistRule {
            kind: RuleKind::NPerSource,
        },
    );
    for count in [21, 22, 23] {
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
    }
    send(
        &mut model,
        Event::SetPlaylistRule {
            index: 2,
            rule: PlaylistRule::NPerSource {
                count: 3,
                direction: crate::domain::AgeEnd::Oldest,
                polarity: Polarity::Include,
            },
        },
    );
    undo(&mut model);
    assert_eq!(
        view(&model).rules[2].summary,
        "Include · newest 1 per source"
    );
    assert_eq!(view(&model).rules[1].summary, "Include · first 23 episodes");
    undo(&mut model);
    assert_eq!(view(&model).rules[1].summary, "Include · first 20 episodes");
}

#[test]
fn undoing_to_where_it_started_is_clean() {
    let mut model = blank();
    model.playlists.push(saved("p", "Morning"));
    send(
        &mut model,
        Event::EditPlaylist {
            playlist_id: "p".into(),
        },
    );
    assert!(!view(&model).dirty);
    rename(&mut model, "Evening");
    choose_shows(&mut model, &["a"]);
    assert!(view(&model).dirty);
    undo(&mut model);
    undo(&mut model);
    assert!(!view(&model).dirty, "back to what is saved");
    assert!(!view(&model).can_undo);
}

#[test]
fn a_new_edit_after_an_undo_ends_what_could_be_redone() {
    let mut model = blank();
    choose_shows(&mut model, &["a"]);
    undo(&mut model);
    assert!(view(&model).can_redo);
    choose_shows(&mut model, &["b"]);
    assert!(!view(&model).can_redo);
    redo(&mut model);
    assert_eq!(targets(&model), vec!["b"], "redo changes nothing");
}

#[test]
fn an_edit_that_changes_nothing_is_not_a_step() {
    let mut model = blank();
    send(&mut model, Event::RemovePlaylistRule { index: 9 });
    send(&mut model, Event::MovePlaylistRule { index: 9, to: 0 });
    send(
        &mut model,
        Event::RemovePlaylistSource {
            entry_id: "nope".into(),
        },
    );
    send(
        &mut model,
        Event::SetPlaylistDraftSetting(SettingChange::NextEpisode(None)),
    );
    send(
        &mut model,
        Event::AddPlaylistRule {
            kind: RuleKind::Deduplicate,
        },
    );
    assert!(!view(&model).can_undo);
    // Undo and redo with nothing there do nothing.
    undo(&mut model);
    redo(&mut model);
    assert!(!view(&model).dirty || view(&model).is_new);
}

#[test]
fn a_confirmed_loop_is_one_step() {
    let mut model = Model {
        playlists: vec![
            Playlist {
                id: "p".into(),
                name: "Morning".into(),
                sources: vec![],
                rules: vec![],
            },
            Playlist {
                id: "s".into(),
                name: "Shared".into(),
                sources: vec![crate::domain::PlaylistSourceEntry::new(
                    PlaylistSource::Playlist { id: "p".into() },
                )],
                rules: vec![],
            },
        ],
        playlists_loaded: true,
        ..Model::default()
    };
    send(
        &mut model,
        Event::EditPlaylist {
            playlist_id: "p".into(),
        },
    );
    send(
        &mut model,
        Event::ChoosePlaylistSources {
            picker: SourcePicker::Playlists,
            chosen: vec![PlaylistSource::Playlist { id: "s".into() }],
        },
    );
    assert!(!view(&model).can_undo, "a held question is not an edit");
    send(&mut model, Event::ConfirmPlaylistLoop);
    assert_eq!(targets(&model), vec!["s"]);
    undo(&mut model);
    assert!(view(&model).sources.is_empty());
    assert!(!view(&model).can_undo);
}

#[test]
fn undo_drops_a_held_loop_question() {
    let mut model = Model {
        playlists: vec![
            Playlist {
                id: "p".into(),
                name: "Morning".into(),
                sources: vec![],
                rules: vec![],
            },
            Playlist {
                id: "s".into(),
                name: "Shared".into(),
                sources: vec![crate::domain::PlaylistSourceEntry::new(
                    PlaylistSource::Playlist { id: "p".into() },
                )],
                rules: vec![],
            },
        ],
        playlists_loaded: true,
        ..Model::default()
    };
    send(
        &mut model,
        Event::EditPlaylist {
            playlist_id: "p".into(),
        },
    );
    rename(&mut model, "Evening");
    send(
        &mut model,
        Event::ChoosePlaylistSources {
            picker: SourcePicker::Playlists,
            chosen: vec![PlaylistSource::Playlist { id: "s".into() }],
        },
    );
    assert!(view(&model).loop_prompt.is_some());
    undo(&mut model);
    assert!(view(&model).loop_prompt.is_none());
    send(&mut model, Event::ConfirmPlaylistLoop);
    assert!(
        view(&model).sources.is_empty(),
        "nothing was left to confirm"
    );
}

#[test]
fn nothing_is_undone_or_redone_while_a_save_is_out() {
    let mut model = blank();
    rename(&mut model, "Named");
    choose_shows(&mut model, &["a"]);
    send(&mut model, Event::SavePlaylistDraft);
    undo(&mut model);
    assert_eq!(targets(&model), vec!["a"]);
    // The save fails: the draft is as it was, and undo works again.
    send(
        &mut model,
        Event::PlaylistSaved(Box::new(StorageResult::Error("db locked".into()))),
    );
    undo(&mut model);
    assert!(view(&model).sources.is_empty());
}

#[test]
fn a_new_editor_starts_with_its_own_history() {
    let mut model = blank();
    choose_shows(&mut model, &["a"]);
    send(&mut model, Event::DiscardPlaylistDraft);
    send(&mut model, Event::NewPlaylist);
    assert!(!view(&model).can_undo);
}

#[test]
fn undo_works_the_counts_out_again_for_the_draft_it_goes_back_to() {
    let mut model = blank();
    send(
        &mut model,
        Event::AddPlaylistRule {
            kind: RuleKind::SortBySource,
        },
    );
    assert_eq!(view(&model).rules.len(), 2);
    undo(&mut model);
    let editor = view(&model);
    assert_eq!(editor.rules.len(), 1);
    // The draft has no shows to read, so its counts are known at once for the one rule left.
    assert_eq!(editor.rules[0].count, Some(0));
}

#[test]
fn only_the_last_hundred_steps_are_kept() {
    let mut model = blank();
    for _ in 0..150 {
        send(
            &mut model,
            Event::AddPlaylistRule {
                kind: RuleKind::SortBySource,
            },
        );
    }
    assert_eq!(view(&model).rules.len(), 151);
    let mut undone = 0;
    while view(&model).can_undo {
        undo(&mut model);
        undone += 1;
    }
    assert_eq!(undone, 100);
    assert_eq!(view(&model).rules.len(), 51);
}
