//! The playlists the user has made, as the core holds them: read at launch, kept in the
//! model, and listed in the view. Resolving them into episodes (`playlist_resolver`) and
//! playing them come later; this only gets the definitions in.

use crux_core::{render::render, Command};

use crate::capabilities::storage::{StorageOperation, StorageResult};
use crate::domain::Playlist;
use crate::effect::Effect;
use crate::model::Model;
use crate::view_model::PlaylistSummary;
use crate::Event;

type Cmd = Command<Effect, Event>;

/// A saved playlist this build could not read (for example one with a rule written by a
/// newer build). Kept by name so it still shows, and is not played or edited; what to do
/// about it for good is open in ADR-0055.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnreadablePlaylist {
    pub id: String,
    pub name: String,
}

/// Asks storage for every saved playlist. A metadata read, safe on a background launch.
pub(crate) fn load_all() -> Cmd {
    Command::request_from_shell(StorageOperation::LoadAllPlaylists)
        .then_send(|r| Event::PlaylistsLoaded(Box::new(r)))
}

pub(crate) fn on_loaded(model: &mut Model, result: StorageResult) -> Cmd {
    match result {
        StorageResult::Playlists(stored) => {
            model.playlists.clear();
            model.unreadable_playlists.clear();
            for row in &stored {
                match Playlist::from_stored(row) {
                    Ok(playlist) => model.playlists.push(playlist),
                    Err(_) => model.unreadable_playlists.push(UnreadablePlaylist {
                        id: row.id.clone(),
                        name: row.name.clone(),
                    }),
                }
            }
            model.playlists_loaded = true;
            model.playlists_error = None;
        }
        StorageResult::Error(e) => model.playlists_error = Some(e),
        unexpected => {
            model.playlists_error = Some(format!("unexpected storage result: {unexpected:?}"))
        }
    }
    render()
}

/// The playlists as the library lists them: the readable ones in the order they were first
/// saved, then the unreadable ones. (Putting them in an order of the user's own is a later
/// feature.)
pub(crate) fn summaries(model: &Model) -> Vec<PlaylistSummary> {
    let readable = model.playlists.iter().map(|p| PlaylistSummary {
        id: p.id.clone(),
        name: p.name.clone(),
        readable: true,
    });
    let unreadable = model.unreadable_playlists.iter().map(|p| PlaylistSummary {
        id: p.id.clone(),
        name: p.name.clone(),
        readable: false,
    });
    readable.chain(unreadable).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{PlaylistRule, PlaylistSource, PlaylistSourceEntry, StoredPlaylist};
    use crate::{Pollux, ViewModel};
    use crux_core::App;

    fn stored(id: &str, name: &str, rules: Vec<String>) -> StoredPlaylist {
        StoredPlaylist {
            id: id.to_string(),
            name: name.to_string(),
            sources: vec![PlaylistSourceEntry::new(PlaylistSource::AllShows)],
            rules,
        }
    }

    fn rule_json(rule: &PlaylistRule) -> String {
        serde_json::to_string(rule).expect("a rule should serialize")
    }

    fn view(model: &Model) -> ViewModel {
        Pollux.view(model)
    }

    #[test]
    fn started_asks_storage_for_the_playlists() {
        let mut model = Model::default();
        let mut cmd = Pollux.update(Event::Started, &mut model);
        let asked = cmd.effects().any(|e| {
            matches!(&e, Effect::Storage(r)
                if matches!(r.operation, StorageOperation::LoadAllPlaylists))
        });
        assert!(asked, "expected a LoadAllPlaylists storage effect");
    }

    #[test]
    fn loaded_playlists_are_kept_and_listed() {
        let mut model = Model::default();
        let rows = vec![
            stored("a", "Morning", vec![rule_json(&PlaylistRule::Deduplicate)]),
            stored("b", "Commute", vec![]),
        ];
        let _ = Pollux.update(
            Event::PlaylistsLoaded(Box::new(StorageResult::Playlists(rows))),
            &mut model,
        );
        assert!(model.playlists_loaded);
        assert_eq!(model.playlists.len(), 2);
        assert_eq!(model.playlists[0].rules, vec![PlaylistRule::Deduplicate]);
        let listed: Vec<(String, bool)> = view(&model)
            .library
            .playlists
            .into_iter()
            .map(|p| (p.name, p.readable))
            .collect();
        assert_eq!(
            listed,
            [("Morning".to_string(), true), ("Commute".to_string(), true)]
        );
    }

    #[test]
    fn a_playlist_with_a_rule_this_build_cannot_read_is_listed_as_unreadable() {
        let mut model = Model::default();
        let rows = vec![
            stored("a", "Morning", vec![]),
            stored("b", "From the future", vec![r#"{"ByMood":{}}"#.to_string()]),
        ];
        let _ = Pollux.update(
            Event::PlaylistsLoaded(Box::new(StorageResult::Playlists(rows))),
            &mut model,
        );
        // Not in the model as a playlist, so nothing resolves or edits it.
        assert_eq!(model.playlists.len(), 1);
        let listed: Vec<(String, bool)> = view(&model)
            .library
            .playlists
            .into_iter()
            .map(|p| (p.name, p.readable))
            .collect();
        assert_eq!(
            listed,
            [
                ("Morning".to_string(), true),
                ("From the future".to_string(), false)
            ]
        );
    }

    #[test]
    fn a_failed_read_is_reported_and_leaves_playlists_not_loaded() {
        let mut model = Model::default();
        let _ = Pollux.update(
            Event::PlaylistsLoaded(Box::new(StorageResult::Error("db locked".to_string()))),
            &mut model,
        );
        assert!(!model.playlists_loaded);
        assert_eq!(
            view(&model).library.playlists_error.as_deref(),
            Some("db locked")
        );
        assert!(view(&model).library.playlists.is_empty());
    }

    #[test]
    fn a_later_good_answer_clears_the_error_and_replaces_the_list() {
        let mut model = Model::default();
        let _ = Pollux.update(
            Event::PlaylistsLoaded(Box::new(StorageResult::Error("db locked".to_string()))),
            &mut model,
        );
        let _ = Pollux.update(
            Event::PlaylistsLoaded(Box::new(StorageResult::Playlists(vec![stored(
                "a",
                "Morning",
                vec![],
            )]))),
            &mut model,
        );
        assert!(model.playlists_loaded);
        assert!(view(&model).library.playlists_error.is_none());
        assert_eq!(view(&model).library.playlists.len(), 1);
    }
}
