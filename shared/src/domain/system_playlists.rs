//! The convenience playlists (`docs/features/playlists-convenience.md`): ready-made, with
//! nothing to configure.
//!
//! They are real playlists, so everything that works for a playlist works for them: other
//! playlists can include them, playback and the queue can point at them, and they are listed
//! in the library. They differ in being **built here, not stored**: each has a fixed id in a
//! reserved range, and so does each of its source entries, so that a route that names one is
//! the same in every session. They are never saved, edited or deleted, and have no settings of
//! their own (`DATA_MODEL`: Playlist).

use std::sync::OnceLock;

use super::{
    Playlist, PlaylistRule, PlaylistSource, PlaylistSourceEntry, PlaylistStatus, Polarity,
};

/// The reserved range: an id that starts with this is a system playlist (or one of its
/// entries). The core mints a user playlist's id as a UUID, so the two cannot meet.
pub const SYSTEM_ID_PREFIX: &str = "system:";

/// All the episodes of all subscribed shows, newest first, no filters.
pub const ALL_SUBSCRIPTIONS_ID: &str = "system:all-subscriptions";

/// Episodes that are in progress, from every show: a playback status filter. With no sorts it
/// is in source order, newest release first, since the first version has no "last played"
/// sort.
pub const IN_PROGRESS_ID: &str = "system:in-progress";

/// Whether `id` is in the reserved range.
pub fn is_system_id(id: &str) -> bool {
    id.starts_with(SYSTEM_ID_PREFIX)
}

fn all_shows_entry(playlist_id: &str) -> PlaylistSourceEntry {
    PlaylistSourceEntry {
        id: format!("{playlist_id}:all-shows"),
        source: PlaylistSource::AllShows,
    }
}

fn build() -> Vec<Playlist> {
    vec![
        Playlist {
            id: ALL_SUBSCRIPTIONS_ID.to_string(),
            name: "All subscriptions".to_string(),
            sources: vec![all_shows_entry(ALL_SUBSCRIPTIONS_ID)],
            rules: vec![],
        },
        Playlist {
            id: IN_PROGRESS_ID.to_string(),
            name: "In progress".to_string(),
            sources: vec![all_shows_entry(IN_PROGRESS_ID)],
            rules: vec![PlaylistRule::PlaybackStatus {
                statuses: vec![PlaylistStatus::InProgress],
                polarity: Polarity::Include,
            }],
        },
    ]
}

/// The convenience playlists, the same every time.
pub fn system_playlists() -> &'static [Playlist] {
    static PLAYLISTS: OnceLock<Vec<Playlist>> = OnceLock::new();
    PLAYLISTS.get_or_init(build)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_convenience_playlists_have_fixed_ids_in_the_reserved_range() {
        let all = system_playlists();
        let ids: Vec<&str> = all.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, [ALL_SUBSCRIPTIONS_ID, IN_PROGRESS_ID]);
        for playlist in all {
            assert!(is_system_id(&playlist.id));
            assert!(playlist.is_system());
            // Their entries have fixed ids too, so a route naming one survives a restart.
            for entry in &playlist.sources {
                assert!(is_system_id(&entry.id), "{}", entry.id);
            }
        }
    }

    #[test]
    fn they_are_the_same_every_time() {
        assert_eq!(system_playlists(), system_playlists());
        assert_eq!(build(), build());
    }

    #[test]
    fn all_subscriptions_has_only_the_all_shows_source_and_no_rules() {
        let all = &system_playlists()[0];
        assert!(matches!(
            all.sources.as_slice(),
            [PlaylistSourceEntry {
                source: PlaylistSource::AllShows,
                ..
            }]
        ));
        assert!(all.rules.is_empty());
    }

    #[test]
    fn in_progress_filters_on_the_in_progress_status() {
        let in_progress = &system_playlists()[1];
        assert_eq!(
            in_progress.rules,
            vec![PlaylistRule::PlaybackStatus {
                statuses: vec![PlaylistStatus::InProgress],
                polarity: Polarity::Include,
            }]
        );
    }

    #[test]
    fn a_user_playlist_id_is_not_in_the_reserved_range() {
        assert!(!is_system_id(&uuid::Uuid::new_v4().to_string()));
    }
}
