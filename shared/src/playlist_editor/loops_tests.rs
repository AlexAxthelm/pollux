//! The confirmation before a source makes a loop. See `loops.rs`.

use crux_core::App;

use crate::capabilities::storage::StorageResult;
use crate::domain::{Playlist, PlaylistSource, PlaylistSourceEntry, SourcePicker};
use crate::model::Model;
use crate::view_model::PlaylistEditorView;
use crate::{Event, Pollux};

fn send(model: &mut Model, event: Event) {
    let _ = Pollux.update(event, model).effects().count();
}

fn playlist(id: &str, name: &str, includes: &[&str]) -> Playlist {
    Playlist {
        id: id.into(),
        name: name.into(),
        sources: includes
            .iter()
            .map(|i| PlaylistSourceEntry::new(PlaylistSource::Playlist { id: (*i).into() }))
            .collect(),
        rules: vec![],
    }
}

/// P, the one being edited; S, which includes P; T, which includes S (so P through S); and U,
/// which includes nothing.
fn editing_p() -> Model {
    let mut model = Model {
        playlists: vec![
            playlist("p", "Morning", &[]),
            playlist("s", "Shared", &["p"]),
            playlist("t", "Wrapper", &["s"]),
            playlist("u", "Clean", &[]),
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
    model
}

fn choose(model: &mut Model, ids: &[&str]) {
    send(
        model,
        Event::ChoosePlaylistSources {
            picker: SourcePicker::Playlists,
            chosen: ids
                .iter()
                .map(|id| PlaylistSource::Playlist { id: (*id).into() })
                .collect(),
        },
    );
}

fn view(model: &Model) -> PlaylistEditorView {
    super::view(model).expect("an editor is open")
}

fn source_ids(model: &Model) -> Vec<String> {
    view(model)
        .sources
        .into_iter()
        .map(|s| s.target_id)
        .collect()
}

#[test]
fn a_playlist_that_includes_this_one_is_asked_about_and_not_added_yet() {
    let mut model = editing_p();
    choose(&mut model, &["s"]);
    let editor = view(&model);
    assert!(
        editor.sources.is_empty(),
        "nothing is added before the answer"
    );
    let prompt = editor.loop_prompt.expect("a question is asked");
    assert_eq!(prompt.playlist_names, vec!["Shared"]);
    assert_eq!(
        prompt.message,
        "\u{201c}Shared\u{201d} already includes this playlist. Adding it makes a loop, and its \
         copy of this playlist is left out."
    );
    assert!(!editor.dirty, "an unanswered question changes nothing");
}

#[test]
fn confirming_adds_it_as_it_was_chosen() {
    let mut model = editing_p();
    choose(&mut model, &["s"]);
    send(&mut model, Event::ConfirmPlaylistLoop);
    let editor = view(&model);
    assert!(editor.loop_prompt.is_none());
    assert_eq!(source_ids(&model), vec!["s"]);
    assert!(editor.dirty);
}

#[test]
fn cancelling_drops_it_and_leaves_the_draft_as_it_was() {
    let mut model = editing_p();
    choose(&mut model, &["s"]);
    send(&mut model, Event::CancelPlaylistLoop);
    let editor = view(&model);
    assert!(editor.loop_prompt.is_none());
    assert!(editor.sources.is_empty());
    assert!(!editor.dirty);
}

#[test]
fn a_loop_through_other_playlists_is_found_too() {
    let mut model = editing_p();
    // T does not include P itself, but S, which does.
    choose(&mut model, &["t"]);
    let prompt = view(&model).loop_prompt.expect("a question is asked");
    assert_eq!(prompt.playlist_names, vec!["Wrapper"]);
}

#[test]
fn a_playlist_that_does_not_lead_back_is_added_without_a_question() {
    let mut model = editing_p();
    choose(&mut model, &["u"]);
    let editor = view(&model);
    assert!(editor.loop_prompt.is_none());
    assert_eq!(source_ids(&model), vec!["u"]);
}

#[test]
fn a_choice_with_both_is_held_whole_and_names_only_the_loops() {
    let mut model = editing_p();
    choose(&mut model, &["u", "s", "t"]);
    let editor = view(&model);
    assert!(
        editor.sources.is_empty(),
        "the clean one waits with the rest"
    );
    let prompt = editor.loop_prompt.expect("a question is asked");
    assert_eq!(prompt.playlist_names, vec!["Shared", "Wrapper"]);
    assert_eq!(
        prompt.message,
        "\u{201c}Shared\u{201d} and \u{201c}Wrapper\u{201d} already include this playlist. \
         Adding them makes loops, and their copies of this playlist are left out."
    );

    send(&mut model, Event::ConfirmPlaylistLoop);
    assert_eq!(source_ids(&model), vec!["u", "s", "t"]);
}

#[test]
fn a_source_that_is_already_there_is_not_asked_about_again() {
    let mut model = editing_p();
    choose(&mut model, &["s"]);
    send(&mut model, Event::ConfirmPlaylistLoop);
    // The picker is confirmed again with S kept and U added: only U is new, and it is clean.
    choose(&mut model, &["s", "u"]);
    assert!(view(&model).loop_prompt.is_none());
    assert_eq!(source_ids(&model), vec!["s", "u"]);
}

#[test]
fn a_playlist_never_saved_is_in_no_other_so_nothing_loops() {
    let mut model = Model {
        playlists: vec![playlist("s", "Shared", &["p"])],
        playlists_loaded: true,
        ..Model::default()
    };
    send(&mut model, Event::NewPlaylist);
    // S names an id that is not this new playlist's, so adding it makes no loop.
    choose(&mut model, &["s"]);
    assert!(view(&model).loop_prompt.is_none());
    assert_eq!(source_ids(&model), vec!["s"]);
}

#[test]
fn the_shows_picker_never_asks() {
    let mut model = editing_p();
    send(
        &mut model,
        Event::ChoosePlaylistSources {
            picker: SourcePicker::Shows,
            chosen: vec![PlaylistSource::AllShows],
        },
    );
    assert!(view(&model).loop_prompt.is_none());
}

#[test]
fn a_new_choice_replaces_the_one_that_was_held() {
    let mut model = editing_p();
    choose(&mut model, &["s"]);
    choose(&mut model, &["u"]);
    assert!(view(&model).loop_prompt.is_none());
    assert_eq!(source_ids(&model), vec!["u"]);
    // Nothing is left held to be confirmed later.
    send(&mut model, Event::ConfirmPlaylistLoop);
    assert_eq!(source_ids(&model), vec!["u"]);
}

#[test]
fn an_answer_with_nothing_held_does_nothing() {
    let mut model = editing_p();
    send(&mut model, Event::ConfirmPlaylistLoop);
    send(&mut model, Event::CancelPlaylistLoop);
    assert!(view(&model).sources.is_empty());
    assert!(!view(&model).dirty);
    let mut none = Model::default();
    send(&mut none, Event::ConfirmPlaylistLoop);
    send(&mut none, Event::CancelPlaylistLoop);
}

#[test]
fn nothing_can_be_confirmed_while_a_save_is_out() {
    let mut model = editing_p();
    send(&mut model, Event::RenamePlaylistDraft("Evening".into()));
    choose(&mut model, &["s"]);
    send(&mut model, Event::SavePlaylistDraft);
    send(&mut model, Event::ConfirmPlaylistLoop);
    assert!(view(&model).sources.is_empty());
    // The save answers and the editor closes.
    send(
        &mut model,
        Event::PlaylistSaved(Box::new(StorageResult::Success)),
    );
    assert!(model.playlist_editor.is_none());
}

#[test]
fn a_held_choice_goes_with_the_editor_when_it_is_discarded() {
    let mut model = editing_p();
    choose(&mut model, &["s"]);
    send(&mut model, Event::DiscardPlaylistDraft);
    assert!(model.playlist_editor.is_none());
    send(
        &mut model,
        Event::EditPlaylist {
            playlist_id: "p".into(),
        },
    );
    assert!(view(&model).loop_prompt.is_none());
}

#[test]
fn the_resolver_leaves_the_loop_out_so_a_confirmed_loop_still_resolves() {
    use crate::playlist_resolver::{includes_playlist, resolve, Library};
    let mut model = editing_p();
    choose(&mut model, &["s"]);
    send(&mut model, Event::ConfirmPlaylistLoop);
    // P now includes S and S includes P: each includes the other, and resolving ends.
    let draft = model
        .playlist_editor
        .as_ref()
        .map(|e| e.draft.clone())
        .expect("an editor is open");
    let mut playlists: std::collections::HashMap<String, Playlist> = model
        .playlists
        .iter()
        .map(|p| (p.id.clone(), p.clone()))
        .collect();
    playlists.insert("p".into(), draft);
    assert!(includes_playlist(&playlists, "p", "s"));
    assert!(includes_playlist(&playlists, "s", "p"));
    let library = Library {
        playlists,
        subscriptions: vec![],
        episodes: Default::default(),
    };
    assert!(resolve(&library, "p").is_ok());
}
