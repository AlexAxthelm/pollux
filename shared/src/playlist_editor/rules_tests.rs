//! The rule stack of the editor's draft. See `rules.rs`.

use crux_core::App;

use crate::capabilities::storage::StorageResult;
use crate::domain::{
    AgeEnd, Playlist, PlaylistRule, PlaylistStatus, Polarity, RuleKind, SortDirection,
};
use crate::model::Model;
use crate::view_model::PlaylistEditorView;
use crate::{Event, Pollux};

fn send(model: &mut Model, event: Event) {
    let _ = Pollux.update(event, model).effects().count();
}

fn open_blank() -> Model {
    let mut model = Model::default();
    send(&mut model, Event::NewPlaylist);
    model
}

fn view(model: &Model) -> PlaylistEditorView {
    super::view(model).expect("an editor is open")
}

fn rules(model: &Model) -> Vec<PlaylistRule> {
    view(model).rules.into_iter().map(|r| r.rule).collect()
}

fn summaries(model: &Model) -> Vec<String> {
    view(model).rules.into_iter().map(|r| r.summary).collect()
}

fn add(model: &mut Model, kind: RuleKind) {
    send(model, Event::AddPlaylistRule { kind });
}

#[test]
fn a_blank_playlist_shows_deduplicate_as_its_only_rule() {
    let model = open_blank();
    assert_eq!(rules(&model), vec![PlaylistRule::Deduplicate]);
    assert_eq!(summaries(&model), vec!["Remove duplicates"]);
}

#[test]
fn a_rule_is_added_at_the_bottom_with_its_starting_values() {
    let mut model = open_blank();
    add(&mut model, RuleKind::PlaybackStatus);
    add(&mut model, RuleKind::SortByAge);
    add(&mut model, RuleKind::FirstN);
    assert_eq!(
        rules(&model),
        vec![
            PlaylistRule::Deduplicate,
            PlaylistRule::PlaybackStatus {
                statuses: vec![PlaylistStatus::NotPlayed],
                polarity: Polarity::Include
            },
            PlaylistRule::SortByAge {
                direction: SortDirection::Desc
            },
            PlaylistRule::FirstN {
                count: 20,
                polarity: Polarity::Include
            },
        ]
    );
    assert!(view(&model).dirty);
}

#[test]
fn there_is_at_most_one_deduplicate_and_it_can_be_added_again_after_removal() {
    let mut model = open_blank();
    add(&mut model, RuleKind::Deduplicate);
    assert_eq!(rules(&model).len(), 1);
    send(&mut model, Event::RemovePlaylistRule { index: 0 });
    assert!(rules(&model).is_empty());
    add(&mut model, RuleKind::Deduplicate);
    assert_eq!(rules(&model), vec![PlaylistRule::Deduplicate]);
}

#[test]
fn removing_and_moving_work_on_places_and_out_of_range_does_nothing() {
    let mut model = open_blank();
    add(&mut model, RuleKind::SortBySource);
    add(&mut model, RuleKind::FirstN);
    // Dedup, by source, first N  ->  first N, dedup, by source.
    send(&mut model, Event::MovePlaylistRule { index: 2, to: 0 });
    assert_eq!(
        summaries(&model),
        vec![
            "Include · first 20 episodes",
            "Remove duplicates",
            "Sort · by source"
        ]
    );
    // Moving past the end puts it last.
    send(&mut model, Event::MovePlaylistRule { index: 0, to: 99 });
    assert_eq!(summaries(&model)[2], "Include · first 20 episodes");
    send(&mut model, Event::MovePlaylistRule { index: 7, to: 0 });
    send(&mut model, Event::RemovePlaylistRule { index: 7 });
    assert_eq!(rules(&model).len(), 3);
    send(&mut model, Event::RemovePlaylistRule { index: 1 });
    assert_eq!(
        summaries(&model),
        vec!["Remove duplicates", "Include · first 20 episodes"]
    );
}

#[test]
fn a_rules_values_are_replaced_whole_and_its_kind_is_kept() {
    let mut model = open_blank();
    add(&mut model, RuleKind::FirstN);
    send(
        &mut model,
        Event::SetPlaylistRule {
            index: 1,
            rule: PlaylistRule::FirstN {
                count: 5,
                polarity: Polarity::Exclude,
            },
        },
    );
    assert_eq!(summaries(&model)[1], "Exclude · first 5 episodes");
    // A rule of another kind does not replace it; neither does an index out of range.
    send(
        &mut model,
        Event::SetPlaylistRule {
            index: 1,
            rule: PlaylistRule::SortBySource,
        },
    );
    send(
        &mut model,
        Event::SetPlaylistRule {
            index: 9,
            rule: PlaylistRule::Deduplicate,
        },
    );
    assert_eq!(summaries(&model)[1], "Exclude · first 5 episodes");
    // A count is at least 1.
    send(
        &mut model,
        Event::SetPlaylistRule {
            index: 1,
            rule: PlaylistRule::FirstN {
                count: 0,
                polarity: Polarity::Include,
            },
        },
    );
    assert_eq!(summaries(&model)[1], "Include · first 1 episode");
}

#[test]
fn every_kind_says_in_words_what_it_does() {
    let mut model = open_blank();
    for kind in [
        RuleKind::NPerSource,
        RuleKind::PlaybackStatus,
        RuleKind::Title,
        RuleKind::SortByAge,
    ] {
        add(&mut model, kind);
    }
    send(
        &mut model,
        Event::SetPlaylistRule {
            index: 1,
            rule: PlaylistRule::NPerSource {
                count: 2,
                direction: AgeEnd::Oldest,
                polarity: Polarity::Exclude,
            },
        },
    );
    send(
        &mut model,
        Event::SetPlaylistRule {
            index: 2,
            rule: PlaylistRule::PlaybackStatus {
                statuses: vec![PlaylistStatus::NotPlayed, PlaylistStatus::InProgress],
                polarity: Polarity::Include,
            },
        },
    );
    send(
        &mut model,
        Event::SetPlaylistRule {
            index: 3,
            rule: PlaylistRule::Title {
                text: "news".into(),
                case_sensitive: true,
                polarity: Polarity::Exclude,
            },
        },
    );
    assert_eq!(
        summaries(&model),
        vec![
            "Remove duplicates",
            "Exclude · oldest 2 per source",
            "Include · playback status · not played, in progress",
            "Exclude · title contains \"news\" (match case)",
            "Sort · newest first",
        ]
    );
}

#[test]
fn rules_are_saved_with_the_playlist_and_a_move_back_is_clean() {
    let mut model = Model::default();
    let saved = Playlist {
        id: "p".into(),
        name: "Morning".into(),
        sources: vec![],
        rules: vec![PlaylistRule::Deduplicate, PlaylistRule::SortBySource],
    };
    model.playlists.push(saved);
    send(
        &mut model,
        Event::EditPlaylist {
            playlist_id: "p".into(),
        },
    );
    assert!(!view(&model).dirty);
    send(&mut model, Event::MovePlaylistRule { index: 0, to: 1 });
    assert!(view(&model).dirty);
    send(&mut model, Event::MovePlaylistRule { index: 1, to: 0 });
    assert!(!view(&model).dirty);

    add(&mut model, RuleKind::Title);
    send(&mut model, Event::SavePlaylistDraft);
    send(
        &mut model,
        Event::PlaylistSaved(Box::new(StorageResult::Success)),
    );
    assert_eq!(model.playlists[0].rules.len(), 3);
}

#[test]
fn rules_cannot_change_while_a_save_is_out() {
    let mut model = open_blank();
    send(&mut model, Event::RenamePlaylistDraft("Named".into()));
    send(&mut model, Event::SavePlaylistDraft);
    add(&mut model, RuleKind::SortBySource);
    send(&mut model, Event::RemovePlaylistRule { index: 0 });
    assert_eq!(rules(&model), vec![PlaylistRule::Deduplicate]);
}
