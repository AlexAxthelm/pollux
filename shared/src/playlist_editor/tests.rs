//! The playlist editor's draft. See the module docs in `playlist_editor.rs`.

use crux_core::App;

use super::*;
use crate::domain::{PlaylistSource, PlaylistSourceEntry};
use crate::Pollux;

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

fn saves(effects: &[Effect]) -> Vec<crate::domain::StoredPlaylist> {
    storage_ops(effects)
        .into_iter()
        .filter_map(|op| match op {
            StorageOperation::SavePlaylist(p) => Some(p),
            _ => None,
        })
        .collect()
}

fn saved_ok(model: &mut Model) -> Vec<Effect> {
    send(
        model,
        Event::PlaylistSaved(Box::new(StorageResult::Success)),
    )
}

fn editor(model: &Model) -> PlaylistEditorView {
    Pollux
        .view(model)
        .playlist_editor
        .expect("the editor is open")
}

fn saved_playlist(id: &str, name: &str) -> Playlist {
    Playlist {
        id: id.to_string(),
        name: name.to_string(),
        sources: vec![PlaylistSourceEntry::new(PlaylistSource::AllShows)],
        rules: vec![PlaylistRule::Deduplicate, PlaylistRule::SortBySource],
    }
}

fn model_with(playlists: Vec<Playlist>) -> Model {
    Model {
        playlists,
        playlists_loaded: true,
        subscriptions_loaded: true,
        ..Model::default()
    }
}

#[test]
fn with_nothing_started_there_is_no_editor() {
    assert!(Pollux.view(&Model::default()).playlist_editor.is_none());
}

#[test]
fn a_blank_playlist_has_no_name_no_sources_and_deduplicate_on_top() {
    let mut model = model_with(vec![]);
    send(&mut model, Event::NewPlaylist);
    let draft = &model.playlist_editor.as_ref().expect("open").draft;
    assert!(draft.name.is_empty() && draft.sources.is_empty());
    assert_eq!(draft.rules, vec![PlaylistRule::Deduplicate]);
    let view = editor(&model);
    assert!(view.is_new && view.dirty);
    assert!(!view.can_save, "Save waits for a name");
}

#[test]
fn each_blank_playlist_gets_its_own_id() {
    let mut model = model_with(vec![]);
    send(&mut model, Event::NewPlaylist);
    let first = editor(&model).playlist_id;
    send(&mut model, Event::NewPlaylist);
    assert_ne!(first, editor(&model).playlist_id);
}

#[test]
fn a_name_of_only_spaces_is_not_a_name() {
    let mut model = model_with(vec![]);
    send(&mut model, Event::NewPlaylist);
    send(&mut model, Event::RenamePlaylistDraft("   ".into()));
    assert!(!editor(&model).can_save);
    let effects = send(&mut model, Event::SavePlaylistDraft);
    assert!(saves(&effects).is_empty());
}

#[test]
fn saving_stores_the_whole_playlist_with_the_name_trimmed() {
    let mut model = model_with(vec![]);
    send(&mut model, Event::NewPlaylist);
    send(&mut model, Event::RenamePlaylistDraft("  Morning ".into()));
    assert!(editor(&model).can_save);

    let effects = send(&mut model, Event::SavePlaylistDraft);
    let stored = saves(&effects);
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].name, "Morning");
    assert_eq!(stored[0].rules, vec![r#""Deduplicate""#.to_string()]);
    // The save is out: no second one, and no more changes.
    assert!(editor(&model).saving && !editor(&model).can_save);
    assert!(saves(&send(&mut model, Event::SavePlaylistDraft)).is_empty());
    send(&mut model, Event::RenamePlaylistDraft("Other".into()));
    assert_eq!(editor(&model).name, "Morning");
}

#[test]
fn when_storage_confirms_the_playlist_is_saved_the_editor_closes_and_the_library_recounts() {
    let mut model = model_with(vec![]);
    send(&mut model, Event::NewPlaylist);
    send(&mut model, Event::RenamePlaylistDraft("Morning".into()));
    send(&mut model, Event::SavePlaylistDraft);

    let effects = saved_ok(&mut model);
    assert!(Pollux.view(&model).playlist_editor.is_none());
    assert_eq!(model.playlists.len(), 1);
    assert_eq!(model.playlists[0].name, "Morning");
    let summaries = Pollux.view(&model).library.playlists;
    assert!(summaries.iter().any(|p| p.name == "Morning"));
    // The numbers on the library's rows are asked for again.
    assert!(storage_ops(&effects)
        .iter()
        .any(|op| matches!(op, StorageOperation::ListEpisodesForResolution { .. })));
}

#[test]
fn a_failed_save_keeps_the_draft_says_so_and_can_be_tried_again() {
    let mut model = model_with(vec![]);
    send(&mut model, Event::NewPlaylist);
    send(&mut model, Event::RenamePlaylistDraft("Morning".into()));
    send(&mut model, Event::SavePlaylistDraft);
    send(
        &mut model,
        Event::PlaylistSaved(Box::new(StorageResult::Error("disk full".into()))),
    );
    assert!(model.playlists.is_empty());
    let view = editor(&model);
    assert_eq!(view.error.as_deref(), Some(COULDNT_SAVE));
    assert!(view.can_save && !view.saving);

    assert_eq!(saves(&send(&mut model, Event::SavePlaylistDraft)).len(), 1);
    // Typing clears the message.
    send(
        &mut model,
        Event::PlaylistSaved(Box::new(StorageResult::Error("x".into()))),
    );
    send(&mut model, Event::RenamePlaylistDraft("Evening".into()));
    assert!(editor(&model).error.is_none());
}

#[test]
fn editing_a_saved_playlist_opens_a_copy_that_is_clean_until_changed() {
    let mut model = model_with(vec![saved_playlist("p", "Mix")]);
    send(
        &mut model,
        Event::EditPlaylist {
            playlist_id: "p".into(),
        },
    );
    let view = editor(&model);
    assert!(!view.is_new && !view.dirty && !view.can_save);
    assert_eq!(view.name, "Mix");

    send(&mut model, Event::RenamePlaylistDraft("Mix 2".into()));
    assert!(editor(&model).dirty && editor(&model).can_save);
    // The saved playlist has not changed yet.
    assert_eq!(model.playlists[0].name, "Mix");
    // Typing the old name back is no change.
    send(&mut model, Event::RenamePlaylistDraft("Mix".into()));
    assert!(!editor(&model).dirty);
}

#[test]
fn renaming_keeps_the_sources_and_rules_and_replaces_the_saved_playlist_in_place() {
    let mut model = model_with(vec![saved_playlist("a", "A"), saved_playlist("b", "B")]);
    let before = model.playlists[0].clone();
    send(
        &mut model,
        Event::EditPlaylist {
            playlist_id: "a".into(),
        },
    );
    send(&mut model, Event::RenamePlaylistDraft("Z".into()));
    let effects = send(&mut model, Event::SavePlaylistDraft);
    let stored = saves(&effects);
    assert_eq!(stored[0].sources, before.sources);
    assert_eq!(stored[0].rules.len(), before.rules.len());
    saved_ok(&mut model);
    let names: Vec<&str> = model.playlists.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Z", "B"]);
    assert_eq!(model.playlists[0].sources, before.sources);
}

#[test]
fn what_cannot_be_edited_does_not_open() {
    let mut model = model_with(vec![saved_playlist("p", "Mix")]);
    for id in ["system:all-subscriptions", "missing"] {
        send(
            &mut model,
            Event::EditPlaylist {
                playlist_id: id.into(),
            },
        );
        assert!(model.playlist_editor.is_none(), "{id}");
    }
    // Before the playlists have loaded there is nothing to open.
    let mut early = Model::default();
    send(
        &mut early,
        Event::EditPlaylist {
            playlist_id: "p".into(),
        },
    );
    assert!(early.playlist_editor.is_none());
}

#[test]
fn discarding_drops_the_draft_and_changes_nothing_saved() {
    let mut model = model_with(vec![saved_playlist("p", "Mix")]);
    send(
        &mut model,
        Event::EditPlaylist {
            playlist_id: "p".into(),
        },
    );
    send(&mut model, Event::RenamePlaylistDraft("Changed".into()));
    send(&mut model, Event::DiscardPlaylistDraft);
    assert!(model.playlist_editor.is_none());
    assert_eq!(model.playlists[0].name, "Mix");
}

#[test]
fn nothing_can_replace_or_discard_the_draft_while_it_is_being_saved() {
    let mut model = model_with(vec![saved_playlist("p", "Mix")]);
    send(&mut model, Event::NewPlaylist);
    send(&mut model, Event::RenamePlaylistDraft("Morning".into()));
    send(&mut model, Event::SavePlaylistDraft);
    let id = editor(&model).playlist_id;

    send(&mut model, Event::DiscardPlaylistDraft);
    send(&mut model, Event::NewPlaylist);
    send(
        &mut model,
        Event::EditPlaylist {
            playlist_id: "p".into(),
        },
    );
    assert_eq!(editor(&model).playlist_id, id);
    assert!(editor(&model).saving);
}

#[test]
fn an_answer_with_no_save_out_is_ignored() {
    let mut model = model_with(vec![]);
    saved_ok(&mut model);
    assert!(model.playlists.is_empty());
    send(&mut model, Event::NewPlaylist);
    saved_ok(&mut model);
    assert!(model.playlist_editor.is_some());
}

#[test]
fn an_open_playlist_page_is_resolved_again_after_a_save() {
    let mut model = model_with(vec![saved_playlist("p", "Mix")]);
    send(
        &mut model,
        Event::OpenPlaylist {
            playlist_id: "p".into(),
        },
    );
    send(
        &mut model,
        Event::EditPlaylist {
            playlist_id: "p".into(),
        },
    );
    send(&mut model, Event::RenamePlaylistDraft("Mix 2".into()));
    send(&mut model, Event::SavePlaylistDraft);
    let effects = saved_ok(&mut model);
    // One read for the page and one for the library's recount.
    let reads = storage_ops(&effects)
        .into_iter()
        .filter(|op| matches!(op, StorageOperation::ListEpisodesForResolution { .. }))
        .count();
    assert_eq!(reads, 2);
}

// --- deleting ---

fn deletes(effects: &[Effect]) -> Vec<String> {
    storage_ops(effects)
        .into_iter()
        .filter_map(|op| match op {
            StorageOperation::DeletePlaylist { id } => Some(id),
            _ => None,
        })
        .collect()
}

fn deleted_ok(model: &mut Model, id: &str) -> Vec<Effect> {
    send(
        model,
        Event::PlaylistDeleted {
            playlist_id: id.into(),
            result: Box::new(StorageResult::Success),
        },
    )
}

fn including(id: &str, name: &str, included: &str) -> Playlist {
    Playlist {
        id: id.to_string(),
        name: name.to_string(),
        sources: vec![
            PlaylistSourceEntry::new(PlaylistSource::AllShows),
            PlaylistSourceEntry::new(PlaylistSource::Playlist {
                id: included.to_string(),
            }),
        ],
        rules: vec![],
    }
}

#[test]
fn deleting_asks_storage_and_changes_nothing_until_it_answers() {
    let mut model = model_with(vec![saved_playlist("p", "Mix")]);
    let effects = send(
        &mut model,
        Event::DeletePlaylist {
            playlist_id: "p".into(),
        },
    );
    assert_eq!(deletes(&effects), ["p"]);
    assert_eq!(model.playlists.len(), 1);
}

#[test]
fn only_the_users_own_playlists_can_be_deleted() {
    let mut model = model_with(vec![saved_playlist("p", "Mix")]);
    for id in ["system:in-progress", "missing"] {
        let effects = send(
            &mut model,
            Event::DeletePlaylist {
                playlist_id: id.into(),
            },
        );
        assert!(deletes(&effects).is_empty(), "{id}");
    }
}

#[test]
fn a_confirmed_delete_removes_it_and_drops_it_as_a_source_of_the_others() {
    let mut model = model_with(vec![
        saved_playlist("p", "Mix"),
        including("q", "Q", "p"),
        including("r", "R", "q"),
    ]);
    let effects = deleted_ok(&mut model, "p");
    assert_eq!(model.playlists.len(), 2);
    let q = model.playlists.iter().find(|p| p.id == "q").expect("q");
    assert_eq!(q.sources.len(), 1);
    assert!(matches!(q.sources[0].source, PlaylistSource::AllShows));
    // A source of something else is left alone.
    let r = model.playlists.iter().find(|p| p.id == "r").expect("r");
    assert_eq!(r.sources.len(), 2);
    // The library's numbers are counted again.
    assert!(storage_ops(&effects)
        .iter()
        .any(|op| matches!(op, StorageOperation::ListEpisodesForResolution { .. })));
    assert!(!Pollux
        .view(&model)
        .library
        .playlists
        .iter()
        .any(|p| p.id == "p"));
}

#[test]
fn a_failed_delete_leaves_everything_and_says_so_on_the_playlist() {
    let mut model = model_with(vec![saved_playlist("p", "Mix")]);
    send(
        &mut model,
        Event::PlaylistDeleted {
            playlist_id: "p".into(),
            result: Box::new(StorageResult::Error("locked".into())),
        },
    );
    assert_eq!(model.playlists.len(), 1);
    let notice = Pollux
        .view(&model)
        .library
        .playlist_notice
        .expect("a notice");
    assert_eq!(notice.playlist_id, "p");
    assert_eq!(notice.message, "This playlist could not be deleted");
}

#[test]
fn deleting_the_open_page_closes_it_and_deleting_one_it_included_resolves_it_again() {
    let mut model = model_with(vec![saved_playlist("p", "Mix"), including("q", "Q", "p")]);
    send(
        &mut model,
        Event::OpenPlaylist {
            playlist_id: "p".into(),
        },
    );
    deleted_ok(&mut model, "p");
    assert!(model.playlist_view.is_none());

    let mut model = model_with(vec![saved_playlist("p", "Mix"), including("q", "Q", "p")]);
    send(
        &mut model,
        Event::OpenPlaylist {
            playlist_id: "q".into(),
        },
    );
    let effects = deleted_ok(&mut model, "p");
    // The page's read, and the library's recount.
    let reads = storage_ops(&effects)
        .into_iter()
        .filter(|op| matches!(op, StorageOperation::ListEpisodesForResolution { .. }))
        .count();
    assert_eq!(reads, 2);
}

#[test]
fn a_draft_of_the_deleted_playlist_goes_and_other_drafts_lose_it_as_a_source() {
    let mut model = model_with(vec![saved_playlist("p", "Mix"), including("q", "Q", "p")]);
    send(
        &mut model,
        Event::EditPlaylist {
            playlist_id: "p".into(),
        },
    );
    deleted_ok(&mut model, "p");
    assert!(model.playlist_editor.is_none());

    let mut model = model_with(vec![saved_playlist("p", "Mix"), including("q", "Q", "p")]);
    send(
        &mut model,
        Event::EditPlaylist {
            playlist_id: "q".into(),
        },
    );
    deleted_ok(&mut model, "p");
    let view = editor(&model);
    assert!(
        !view.dirty,
        "the saved copy lost it too, so nothing is unsaved"
    );
    let draft = &model.playlist_editor.as_ref().expect("open").draft;
    assert_eq!(draft.sources.len(), 1);
}

// --- sources ---

fn show_source(id: &str) -> PlaylistSource {
    PlaylistSource::Subscription { id: id.to_string() }
}

fn playlist_source(id: &str) -> PlaylistSource {
    PlaylistSource::Playlist { id: id.to_string() }
}

fn subscription(id: &str, title: &str) -> crate::domain::Subscription {
    crate::domain::Subscription {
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

fn choose(model: &mut Model, picker: SourcePicker, chosen: Vec<PlaylistSource>) {
    send(model, Event::ChoosePlaylistSources { picker, chosen });
}

fn targets(model: &Model) -> Vec<String> {
    editor(model)
        .sources
        .iter()
        .map(|s| {
            if s.target_id.is_empty() {
                s.title.clone()
            } else {
                s.target_id.clone()
            }
        })
        .collect()
}

fn blank_with_shows() -> Model {
    let mut model = model_with(vec![saved_playlist("q", "Q")]);
    model.subscriptions = vec![subscription("a", "Alpha"), subscription("b", "Beta")];
    send(&mut model, Event::NewPlaylist);
    model
}

#[test]
fn choosing_shows_adds_them_in_order_each_with_its_own_entry_id() {
    let mut model = blank_with_shows();
    choose(
        &mut model,
        SourcePicker::Shows,
        vec![show_source("b"), PlaylistSource::AllShows, show_source("a")],
    );
    assert_eq!(targets(&model), ["b", "All shows", "a"]);
    let ids: std::collections::HashSet<_> = editor(&model)
        .sources
        .iter()
        .map(|s| s.entry_id.clone())
        .collect();
    assert_eq!(ids.len(), 3);
    let view = editor(&model);
    assert_eq!(view.sources[0].title, "Beta");
    assert_eq!(view.sources[0].kind, EditorSourceKind::Show);
    assert_eq!(view.sources[1].kind, EditorSourceKind::AllShows);
    assert!(view.dirty);
}

#[test]
fn choosing_again_keeps_what_stays_with_its_id_and_place_and_adds_the_new_at_the_end() {
    let mut model = blank_with_shows();
    choose(
        &mut model,
        SourcePicker::Shows,
        vec![show_source("a"), show_source("b")],
    );
    let before = editor(&model).sources;
    // Unchecking a, leaving b, and checking All shows.
    choose(
        &mut model,
        SourcePicker::Shows,
        vec![PlaylistSource::AllShows, show_source("b")],
    );
    let after = editor(&model).sources;
    assert_eq!(targets(&model), ["b", "All shows"]);
    assert_eq!(after[0].entry_id, before[1].entry_id, "b kept its entry");
}

#[test]
fn each_picker_changes_only_its_own_kind_of_source() {
    let mut model = blank_with_shows();
    choose(&mut model, SourcePicker::Shows, vec![show_source("a")]);
    choose(
        &mut model,
        SourcePicker::Playlists,
        vec![playlist_source("q")],
    );
    assert_eq!(targets(&model), ["a", "q"]);
    // Clearing the playlists leaves the shows.
    choose(&mut model, SourcePicker::Playlists, vec![]);
    assert_eq!(targets(&model), ["a"]);
    // A choice that does not belong to the picker is ignored.
    choose(
        &mut model,
        SourcePicker::Shows,
        vec![show_source("a"), playlist_source("q")],
    );
    assert_eq!(targets(&model), ["a"]);
}

#[test]
fn a_playlist_is_not_offered_to_itself() {
    let mut model = blank_with_shows();
    let own = editor(&model).playlist_id;
    choose(
        &mut model,
        SourcePicker::Playlists,
        vec![playlist_source(&own)],
    );
    assert!(editor(&model).sources.is_empty());
}

#[test]
fn the_same_source_chosen_twice_in_one_choice_is_added_once() {
    let mut model = blank_with_shows();
    choose(
        &mut model,
        SourcePicker::Shows,
        vec![show_source("a"), show_source("a")],
    );
    assert_eq!(targets(&model), ["a"]);
}

#[test]
fn removing_a_source_drops_that_entry_only() {
    let mut model = blank_with_shows();
    choose(
        &mut model,
        SourcePicker::Shows,
        vec![show_source("a"), show_source("b")],
    );
    let first = editor(&model).sources[0].entry_id.clone();
    send(&mut model, Event::RemovePlaylistSource { entry_id: first });
    assert_eq!(targets(&model), ["b"]);
    send(
        &mut model,
        Event::RemovePlaylistSource {
            entry_id: "nope".into(),
        },
    );
    assert_eq!(targets(&model), ["b"]);
}

#[test]
fn moving_a_source_puts_it_at_the_place_and_keeps_its_id() {
    let mut model = blank_with_shows();
    choose(
        &mut model,
        SourcePicker::Shows,
        vec![show_source("a"), show_source("b"), PlaylistSource::AllShows],
    );
    let ids: Vec<String> = editor(&model)
        .sources
        .iter()
        .map(|s| s.entry_id.clone())
        .collect();
    send(
        &mut model,
        Event::MovePlaylistSource {
            entry_id: ids[0].clone(),
            to: 2,
        },
    );
    assert_eq!(targets(&model), ["b", "All shows", "a"]);
    assert_eq!(editor(&model).sources[2].entry_id, ids[0]);
    send(
        &mut model,
        Event::MovePlaylistSource {
            entry_id: ids[0].clone(),
            to: 0,
        },
    );
    assert_eq!(targets(&model), ["a", "b", "All shows"]);
    // Past the end is the end.
    send(
        &mut model,
        Event::MovePlaylistSource {
            entry_id: ids[0].clone(),
            to: 99,
        },
    );
    assert_eq!(targets(&model), ["b", "All shows", "a"]);
}

#[test]
fn a_reorder_is_a_change_and_putting_it_back_is_not() {
    let mut model = model_with(vec![saved_playlist("p", "Mix")]);
    let mut two = model.playlists[0].clone();
    two.sources.push(PlaylistSourceEntry::new(show_source("a")));
    model.playlists[0] = two;
    send(
        &mut model,
        Event::EditPlaylist {
            playlist_id: "p".into(),
        },
    );
    let first = editor(&model).sources[0].entry_id.clone();
    send(
        &mut model,
        Event::MovePlaylistSource {
            entry_id: first.clone(),
            to: 1,
        },
    );
    assert!(editor(&model).dirty);
    send(
        &mut model,
        Event::MovePlaylistSource {
            entry_id: first,
            to: 0,
        },
    );
    assert!(!editor(&model).dirty);
}

#[test]
fn a_source_that_has_gone_stays_as_a_row_marked_missing() {
    let mut model = blank_with_shows();
    choose(&mut model, SourcePicker::Shows, vec![show_source("a")]);
    choose(
        &mut model,
        SourcePicker::Playlists,
        vec![playlist_source("q")],
    );
    model.subscriptions.clear();
    model.playlists.clear();
    let view = editor(&model);
    assert!(view.sources.iter().all(|s| s.missing));
    assert_eq!(view.sources[0].title, "Unknown show");
    assert_eq!(view.sources[1].title, "Unknown playlist");
}

#[test]
fn a_convenience_playlist_can_be_a_source_and_is_named() {
    let mut model = blank_with_shows();
    choose(
        &mut model,
        SourcePicker::Playlists,
        vec![playlist_source("system:in-progress")],
    );
    let view = editor(&model);
    assert_eq!(view.sources[0].title, "In progress");
    assert!(!view.sources[0].missing);
}

#[test]
fn sources_cannot_change_while_a_save_is_out_and_are_saved_with_the_playlist() {
    let mut model = blank_with_shows();
    send(&mut model, Event::RenamePlaylistDraft("Mix".into()));
    choose(
        &mut model,
        SourcePicker::Shows,
        vec![show_source("a"), show_source("b")],
    );
    let effects = send(&mut model, Event::SavePlaylistDraft);
    let stored = saves(&effects);
    assert_eq!(stored[0].sources.len(), 2);
    choose(&mut model, SourcePicker::Shows, vec![]);
    assert_eq!(editor(&model).sources.len(), 2);
    saved_ok(&mut model);
    assert_eq!(model.playlists.last().expect("saved").sources.len(), 2);
}

#[test]
fn an_edit_clears_the_message_about_a_failed_save() {
    let mut model = blank_with_shows();
    send(&mut model, Event::RenamePlaylistDraft("Mix".into()));
    send(&mut model, Event::SavePlaylistDraft);
    send(
        &mut model,
        Event::PlaylistSaved(Box::new(StorageResult::Error("x".into()))),
    );
    assert!(editor(&model).error.is_some());
    choose(&mut model, SourcePicker::Shows, vec![show_source("a")]);
    assert!(editor(&model).error.is_none());
}
