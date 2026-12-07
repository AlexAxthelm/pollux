//! The playlist's Next episode setting in the editor. See `set_next_episode` in the parent.

use crux_core::App;

use crate::capabilities::storage::{StorageOperation, StorageResult};
use crate::domain::{Playlist, PlaylistRule};
use crate::effect::Effect;
use crate::model::Model;
use crate::settings::{NextEpisode, SettingChange, Settings, SettingsScope};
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
    let setting = view(&model).settings.next_episode;
    assert_eq!(setting.value, NextEpisode::PlayNext);
    assert_eq!(setting.reset_value, NextEpisode::PlayNext);
    assert!(!setting.is_set);

    // The global value is what it follows, and what a reset gives.
    model.global_settings = from_the_top();
    let setting = view(&model).settings.next_episode;
    assert_eq!(setting.value, NextEpisode::FromTheTop);
    assert_eq!(setting.reset_value, NextEpisode::FromTheTop);
    assert!(!setting.is_set);

    send(
        &mut model,
        Event::SetPlaylistDraftSetting(SettingChange::NextEpisode(Some(NextEpisode::PlayNext))),
    );
    let setting = view(&model).settings.next_episode;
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
    assert_eq!(editor.settings.next_episode.value, NextEpisode::FromTheTop);
    assert!(editor.settings.next_episode.is_set);
    assert!(!editor.dirty);
}

#[test]
fn changing_the_setting_is_a_change_and_putting_it_back_is_not() {
    let mut model = with_saved_playlist();
    assert!(!view(&model).dirty);
    send(
        &mut model,
        Event::SetPlaylistDraftSetting(SettingChange::NextEpisode(Some(NextEpisode::FromTheTop))),
    );
    let editor = view(&model);
    assert!(editor.dirty && editor.can_save);
    send(
        &mut model,
        Event::SetPlaylistDraftSetting(SettingChange::NextEpisode(None)),
    );
    assert!(!view(&model).dirty);
}

#[test]
fn the_setting_is_written_after_the_playlist_is_saved_and_not_with_it() {
    let mut model = with_saved_playlist();
    send(
        &mut model,
        Event::SetPlaylistDraftSetting(SettingChange::NextEpisode(Some(NextEpisode::FromTheTop))),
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
        Event::SetPlaylistDraftSetting(SettingChange::NextEpisode(Some(NextEpisode::FromTheTop))),
    );
    send(&mut model, Event::SavePlaylistDraft);
    let ops = send(
        &mut model,
        Event::PlaylistSaved(Box::new(StorageResult::Error("db locked".into()))),
    );
    assert!(setting_writes(&ops).is_empty());
    assert!(!model.playlist_settings.contains_key("p"));
    // The draft keeps what was chosen, and saving again writes it.
    assert_eq!(
        view(&model).settings.next_episode.value,
        NextEpisode::FromTheTop
    );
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
    send(
        &mut model,
        Event::SetPlaylistDraftSetting(SettingChange::NextEpisode(None)),
    );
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
        Event::SetPlaylistDraftSetting(SettingChange::NextEpisode(Some(NextEpisode::FromTheTop))),
    );
    assert!(!view(&model).settings.next_episode.is_set);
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

// --- The playback settings (skip and rewind) ---

#[test]
fn skip_and_rewind_are_set_in_the_draft_and_follow_each_source_until_then() {
    let mut model = with_saved_playlist();
    model.global_settings = Settings {
        skip_forward_secs: Some(45),
        ..Settings::default()
    };
    let settings = view(&model).settings;
    // Unset: what is shown is what the sources without their own would get, the global value.
    assert_eq!(settings.skip_forward_secs.value, 45);
    assert!(!settings.skip_forward_secs.is_set);
    assert_eq!(settings.skip_forward_secs.reset_value, 45);

    send(
        &mut model,
        Event::SetPlaylistDraftSetting(SettingChange::SkipForwardSecs(Some(60))),
    );
    let settings = view(&model).settings;
    assert_eq!(settings.skip_forward_secs.value, 60);
    assert!(settings.skip_forward_secs.is_set);
    assert_eq!(settings.skip_forward_secs.reset_value, 45);
    assert!(view(&model).dirty);

    send(
        &mut model,
        Event::SetPlaylistDraftSetting(SettingChange::SkipForwardSecs(None)),
    );
    assert!(!view(&model).settings.skip_forward_secs.is_set);
    assert!(!view(&model).dirty);
}

#[test]
fn a_value_the_setting_does_not_accept_is_ignored() {
    let mut model = with_saved_playlist();
    send(
        &mut model,
        Event::SetPlaylistDraftSetting(SettingChange::SkipBackSecs(Some(0))),
    );
    send(
        &mut model,
        Event::SetPlaylistDraftSetting(SettingChange::ResumeRewindSecs(Some(9999))),
    );
    let settings = view(&model).settings;
    assert!(!settings.skip_back_secs.is_set && !settings.resume_rewind_secs.is_set);
    assert!(!view(&model).dirty);
}

#[test]
fn every_changed_setting_is_saved_together_in_one_write() {
    let mut model = with_saved_playlist();
    for change in [
        SettingChange::SkipForwardSecs(Some(60)),
        SettingChange::SkipBackSecs(Some(10)),
        SettingChange::ResumeRewindSecs(Some(0)),
        SettingChange::NextEpisode(Some(NextEpisode::FromTheTop)),
    ] {
        send(&mut model, Event::SetPlaylistDraftSetting(change));
    }
    send(&mut model, Event::SavePlaylistDraft);
    let writes = setting_writes(&saved_ok(&mut model));
    assert_eq!(writes.len(), 1, "one document, one write");
    let (scope, json) = &writes[0];
    assert_eq!(*scope, SettingsScope::Playlist("p".into()));
    let saved: serde_json::Value = serde_json::from_str(json).expect("valid JSON");
    assert_eq!(
        saved,
        serde_json::json!({
            "skip_forward_secs": 60,
            "skip_back_secs": 10,
            "resume_rewind_secs": 0,
            "next_episode": "from_the_top"
        })
    );
    let level = &model.playlist_settings["p"];
    assert_eq!(level.skip_forward_secs, Some(60));
    assert_eq!(level.resume_rewind_secs, Some(0));
}

#[test]
fn only_the_settings_that_changed_are_sent_and_the_rest_are_kept() {
    let mut model = with_saved_playlist();
    model.playlist_settings.insert(
        "p".into(),
        Settings {
            skip_forward_secs: Some(60),
            skip_back_secs: Some(10),
            ..Settings::default()
        },
    );
    send(
        &mut model,
        Event::EditPlaylist {
            playlist_id: "p".into(),
        },
    );
    assert!(view(&model).settings.skip_forward_secs.is_set);
    send(
        &mut model,
        Event::SetPlaylistDraftSetting(SettingChange::SkipBackSecs(None)),
    );
    send(&mut model, Event::SavePlaylistDraft);
    let writes = setting_writes(&saved_ok(&mut model));
    assert_eq!(writes.len(), 1);
    let saved: serde_json::Value = serde_json::from_str(&writes[0].1).expect("valid JSON");
    assert_eq!(saved, serde_json::json!({ "skip_forward_secs": 60 }));
}

#[test]
fn the_skip_and_rewind_settings_are_behind_the_advanced_switch_and_next_episode_is_not() {
    let model = with_saved_playlist();
    let editor = view(&model);
    assert!(editor.settings.skip_forward_secs.advanced);
    assert!(editor.settings.skip_back_secs.advanced);
    assert!(editor.settings.resume_rewind_secs.advanced);
    assert!(!editor.settings.next_episode.advanced);
}

#[test]
fn a_settings_write_that_fails_after_the_playlist_saved_tells_the_user() {
    let mut model = with_saved_playlist();
    send(
        &mut model,
        Event::SetPlaylistDraftSetting(SettingChange::SkipForwardSecs(Some(60))),
    );
    send(&mut model, Event::SavePlaylistDraft);
    let writes = setting_writes(&saved_ok(&mut model));
    assert_eq!(writes.len(), 1);
    // The editor has closed; the playlist is saved but its settings document is not.
    assert!(model.playlist_editor.is_none());
    send(
        &mut model,
        Event::SettingsSaved {
            scope: SettingsScope::Playlist("p".into()),
            result: Box::new(StorageResult::Error("disk full".into())),
        },
    );
    assert!(crate::settings::save_error(&model).is_some());
    // The value is in effect, and trying again writes it.
    assert_eq!(model.playlist_settings["p"].skip_forward_secs, Some(60));
    let retry = setting_writes(&send(&mut model, Event::RetrySettingsSave));
    assert_eq!(retry.len(), 1);
    assert_eq!(retry[0].0, SettingsScope::Playlist("p".into()));
}

#[test]
fn deleting_the_playlist_clears_a_failed_write_of_its_settings() {
    let mut model = with_saved_playlist();
    send(&mut model, Event::DiscardPlaylistDraft);
    model.playlist_settings.insert("p".into(), from_the_top());
    send(
        &mut model,
        Event::SettingsSaved {
            scope: SettingsScope::Playlist("p".into()),
            result: Box::new(StorageResult::Error("disk full".into())),
        },
    );
    assert!(crate::settings::save_error(&model).is_some());
    send(
        &mut model,
        Event::PlaylistDeleted {
            playlist_id: "p".into(),
            result: Box::new(StorageResult::Success),
        },
    );
    assert!(crate::settings::save_error(&model).is_none());
}

#[test]
fn a_playlist_has_no_episode_order_and_ignores_the_global_preferences() {
    let mut model = with_saved_playlist();
    send(
        &mut model,
        Event::SetPlaylistDraftSetting(SettingChange::EpisodeOrder(Some(
            crate::domain::EpisodeSortOrder::TitleAsc,
        ))),
    );
    send(
        &mut model,
        Event::SetPlaylistDraftSetting(SettingChange::ShowAdvanced(Some(true))),
    );
    assert!(!view(&model).dirty);
    send(&mut model, Event::SavePlaylistDraft);
    // Nothing changed, so the draft is not even saved as changed and no settings are written.
    assert!(setting_writes(&saved_ok(&mut model)).is_empty());
}

// --- Settings that are read after the editor has opened (06-04) ---

/// A model whose launch read of the settings failed, with P's editor open.
fn editor_opened_before_the_settings_were_read() -> Model {
    let mut model = with_saved_playlist();
    model.settings_loaded = false;
    send(&mut model, Event::DiscardPlaylistDraft);
    send(
        &mut model,
        Event::EditPlaylist {
            playlist_id: "p".into(),
        },
    );
    model
}

/// What the retry of the read brings: P's skip forward set to 60 seconds.
fn recovered() -> Event {
    Event::SettingsLoaded(Box::new(StorageResult::AllSettings(vec![
        crate::settings::SavedSettings {
            scope: SettingsScope::Playlist("p".into()),
            json: r#"{"skip_forward_secs":60}"#.to_string(),
        },
    ])))
}

#[test]
fn an_editor_opened_before_the_settings_were_read_cannot_edit_them_yet() {
    let mut model = editor_opened_before_the_settings_were_read();
    assert!(!view(&model).settings_known);
    send(
        &mut model,
        Event::SetPlaylistDraftSetting(SettingChange::SkipForwardSecs(Some(45))),
    );
    assert!(!view(&model).dirty);
    assert_eq!(view(&model).settings.skip_forward_secs.value, 30);
}

#[test]
fn settings_that_arrive_while_the_editor_is_open_are_what_it_shows_and_measures_against() {
    let mut model = editor_opened_before_the_settings_were_read();
    send(&mut model, recovered());

    let shown = view(&model);
    assert!(shown.settings_known);
    assert_eq!(shown.settings.skip_forward_secs.value, 60);
    assert!(shown.settings.skip_forward_secs.is_set);
    // Nothing was changed, so there is nothing to save.
    assert!(!shown.dirty);

    // The reviewer's sequence: set 45, reset to follow each source, rename, save. The reset is a
    // real change from the stored 60 and is written, so the override does not survive it.
    send(
        &mut model,
        Event::SetPlaylistDraftSetting(SettingChange::SkipForwardSecs(Some(45))),
    );
    send(
        &mut model,
        Event::SetPlaylistDraftSetting(SettingChange::SkipForwardSecs(None)),
    );
    send(&mut model, Event::RenamePlaylistDraft("Evening".into()));
    send(&mut model, Event::SavePlaylistDraft);
    let writes = setting_writes(&saved_ok(&mut model));
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].0, SettingsScope::Playlist("p".into()));
    assert!(
        !writes[0].1.contains("skip_forward_secs"),
        "{}",
        writes[0].1
    );
    assert_eq!(model.playlist_settings["p"].skip_forward_secs, None);
}

#[test]
fn an_edit_made_before_the_settings_arrive_and_its_undo_use_the_recovered_settings() {
    let mut model = editor_opened_before_the_settings_were_read();
    send(&mut model, Event::RenamePlaylistDraft("Evening".into()));
    send(&mut model, recovered());

    // Undo goes back to the state before the rename, which has the recovered settings in it
    // and not the guess the editor opened with.
    send(&mut model, Event::UndoPlaylistEdit);
    assert_eq!(view(&model).name, "Morning");
    assert_eq!(view(&model).settings.skip_forward_secs.value, 60);
    assert!(!view(&model).dirty);
    send(&mut model, Event::RedoPlaylistEdit);
    assert_eq!(view(&model).settings.skip_forward_secs.value, 60);
}

#[test]
fn a_settings_read_that_keeps_failing_leaves_the_editor_locked_and_writes_nothing() {
    let mut model = editor_opened_before_the_settings_were_read();
    send(
        &mut model,
        Event::SettingsLoaded(Box::new(StorageResult::Error("db locked".into()))),
    );
    assert!(!view(&model).settings_known);
    send(&mut model, Event::RenamePlaylistDraft("Evening".into()));
    send(&mut model, Event::SavePlaylistDraft);
    // The playlist saves and its settings document is left alone.
    assert!(setting_writes(&saved_ok(&mut model)).is_empty());
}

#[test]
fn an_editor_opened_after_the_settings_were_read_is_not_locked() {
    let model = with_saved_playlist();
    assert!(view(&model).settings_known);
    let mut model = Model::default();
    send(&mut model, Event::NewPlaylist);
    // A new playlist has no saved settings to wait for.
    assert!(view(&model).settings_known);
}
