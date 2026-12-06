//! The playlist's Next episode setting in the editor. See `set_next_episode` in the parent.

use crux_core::App;

use crate::capabilities::storage::{StorageOperation, StorageResult};
use crate::domain::{Playlist, PlaylistRule};
use crate::effect::Effect;
use crate::model::Model;
use crate::settings::{NextEpisode, Settings, SettingsScope};
use crate::view_model::PlaylistEditorView;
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

fn view(model: &Model) -> PlaylistEditorView {
    super::view(model).expect("an editor is open")
}

fn with_saved_playlist() -> Model {
    let mut model = Model {
        playlists: vec![Playlist {
            id: "p".into(),
            name: "Morning".into(),
            sources: vec![],
            rules: vec![PlaylistRule::Deduplicate],
        }],
        playlists_loaded: true,
        settings_loaded: true,
        ..Model::default()
    };
    send(
        &mut model,
        Event::EditPlaylist {
            playlist_id: "p".into(),
        },
    );
    model
}

fn from_the_top() -> Settings {
    Settings {
        next_episode: Some(NextEpisode::FromTheTop),
        ..Settings::default()
    }
}

fn saved_ok(model: &mut Model) -> Vec<StorageOperation> {
    send(
        model,
        Event::PlaylistSaved(Box::new(StorageResult::Success)),
    )
}

fn setting_writes(ops: &[StorageOperation]) -> Vec<(SettingsScope, String)> {
    ops.iter()
        .filter_map(|op| match op {
            StorageOperation::SaveSettings { scope, json } => Some((scope.clone(), json.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn a_playlist_follows_the_global_value_until_one_is_set() {
    let mut model = Model::default();
    send(&mut model, Event::NewPlaylist);
    let setting = view(&model).next_episode;
    assert_eq!(setting.value, NextEpisode::PlayNext);
    assert_eq!(setting.reset_value, NextEpisode::PlayNext);
    assert!(!setting.is_set);

    // The global value is what it follows, and what a reset gives.
    model.global_settings = from_the_top();
    let setting = view(&model).next_episode;
    assert_eq!(setting.value, NextEpisode::FromTheTop);
    assert_eq!(setting.reset_value, NextEpisode::FromTheTop);
    assert!(!setting.is_set);

    send(
        &mut model,
        Event::SetPlaylistDraftNextEpisode(Some(NextEpisode::PlayNext)),
    );
    let setting = view(&model).next_episode;
    assert_eq!(setting.value, NextEpisode::PlayNext);
    assert_eq!(setting.reset_value, NextEpisode::FromTheTop);
    assert!(
        setting.is_set,
        "set to the same value as the default still counts as set"
    );
}

#[test]
fn opening_a_saved_playlist_shows_its_setting_and_is_clean() {
    let mut model = Model::default();
    model.playlists.push(Playlist {
        id: "p".into(),
        name: "Morning".into(),
        sources: vec![],
        rules: vec![],
    });
    model.playlist_settings.insert("p".into(), from_the_top());
    send(
        &mut model,
        Event::EditPlaylist {
            playlist_id: "p".into(),
        },
    );
    let editor = view(&model);
    assert_eq!(editor.next_episode.value, NextEpisode::FromTheTop);
    assert!(editor.next_episode.is_set);
    assert!(!editor.dirty);
}

#[test]
fn changing_the_setting_is_a_change_and_putting_it_back_is_not() {
    let mut model = with_saved_playlist();
    assert!(!view(&model).dirty);
    send(
        &mut model,
        Event::SetPlaylistDraftNextEpisode(Some(NextEpisode::FromTheTop)),
    );
    let editor = view(&model);
    assert!(editor.dirty && editor.can_save);
    send(&mut model, Event::SetPlaylistDraftNextEpisode(None));
    assert!(!view(&model).dirty);
}

#[test]
fn the_setting_is_written_after_the_playlist_is_saved_and_not_with_it() {
    let mut model = with_saved_playlist();
    send(
        &mut model,
        Event::SetPlaylistDraftNextEpisode(Some(NextEpisode::FromTheTop)),
    );
    let ops = send(&mut model, Event::SavePlaylistDraft);
    assert!(ops
        .iter()
        .any(|op| matches!(op, StorageOperation::SavePlaylist(_))));
    assert!(
        setting_writes(&ops).is_empty(),
        "not before the playlist is stored"
    );
    assert!(!model.playlist_settings.contains_key("p"));

    let ops = saved_ok(&mut model);
    assert_eq!(
        setting_writes(&ops),
        vec![(
            SettingsScope::Playlist("p".into()),
            r#"{"next_episode":"from_the_top"}"#.to_string()
        )]
    );
    assert_eq!(
        model.playlist_settings["p"].next_episode,
        Some(NextEpisode::FromTheTop)
    );
}

#[test]
fn a_playlist_that_did_not_save_leaves_no_settings_behind() {
    let mut model = with_saved_playlist();
    send(
        &mut model,
        Event::SetPlaylistDraftNextEpisode(Some(NextEpisode::FromTheTop)),
    );
    send(&mut model, Event::SavePlaylistDraft);
    let ops = send(
        &mut model,
        Event::PlaylistSaved(Box::new(StorageResult::Error("db locked".into()))),
    );
    assert!(setting_writes(&ops).is_empty());
    assert!(!model.playlist_settings.contains_key("p"));
    // The draft keeps what was chosen, and saving again writes it.
    assert_eq!(view(&model).next_episode.value, NextEpisode::FromTheTop);
    send(&mut model, Event::SavePlaylistDraft);
    assert_eq!(setting_writes(&saved_ok(&mut model)).len(), 1);
}

#[test]
fn saving_without_changing_the_setting_writes_no_settings() {
    let mut model = with_saved_playlist();
    send(&mut model, Event::RenamePlaylistDraft("Evening".into()));
    send(&mut model, Event::SavePlaylistDraft);
    assert!(setting_writes(&saved_ok(&mut model)).is_empty());
}

#[test]
fn resetting_a_saved_setting_saves_a_document_without_it() {
    let mut model = with_saved_playlist();
    model.playlist_settings.insert("p".into(), from_the_top());
    send(
        &mut model,
        Event::EditPlaylist {
            playlist_id: "p".into(),
        },
    );
    send(&mut model, Event::SetPlaylistDraftNextEpisode(None));
    send(&mut model, Event::SavePlaylistDraft);
    let ops = saved_ok(&mut model);
    assert_eq!(
        setting_writes(&ops),
        vec![(SettingsScope::Playlist("p".into()), "{}".to_string())]
    );
    assert_eq!(model.playlist_settings["p"].next_episode, None);
}

#[test]
fn the_setting_cannot_change_while_a_save_is_out() {
    let mut model = with_saved_playlist();
    send(&mut model, Event::RenamePlaylistDraft("Evening".into()));
    send(&mut model, Event::SavePlaylistDraft);
    send(
        &mut model,
        Event::SetPlaylistDraftNextEpisode(Some(NextEpisode::FromTheTop)),
    );
    assert!(!view(&model).next_episode.is_set);
}

#[test]
fn deleting_a_playlist_drops_its_settings() {
    let mut model = with_saved_playlist();
    send(&mut model, Event::DiscardPlaylistDraft);
    model.playlist_settings.insert("p".into(), from_the_top());
    send(
        &mut model,
        Event::PlaylistDeleted {
            playlist_id: "p".into(),
            result: Box::new(StorageResult::Success),
        },
    );
    assert!(!model.playlist_settings.contains_key("p"));
}
