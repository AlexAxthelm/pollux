use facet::Facet;
use serde::{Deserialize, Serialize};

/// A playlist: a query over an ordered list of sources, with one ordered stack of rules
/// applied. It stores no episodes; `playlist_resolver::resolve` produces the list at query
/// time. See `docs/DATA_MODEL.md` — Playlist, and ADR-0027.
///
/// Only the parts the resolver reads are here. Hand-picked episodes and pins are later
/// (ADR-0042, ADR-0051).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    /// In the order of the editor's Sources section; "by source" reads this order. No
    /// sources is an empty playlist (ADR-0050).
    pub sources: Vec<PlaylistSourceEntry>,
    /// One ordered stack, applied top to bottom (ADR-0047).
    pub rules: Vec<PlaylistRule>,
}

/// One entry in a playlist's Sources section: what it points at, and an id of its own.
///
/// The id is what a playback route names (ADR-0044, ADR-0054), not the target and not the
/// position, so that reordering keeps the identity of the occurrence that is playing and
/// removing a source and adding it again makes a new one. It is minted once, when the
/// entry is added, and saved with the playlist from then on.
///
/// An id is unique within its playlist, not across playlists, because a route names both.
/// So duplicating a playlist may copy its entries as they are, or mint new ids; either is
/// valid. Only the editor mints ids (never the resolver or loading).
#[derive(Facet, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PlaylistSourceEntry {
    pub id: String,
    pub source: PlaylistSource,
}

impl PlaylistSourceEntry {
    /// A new entry for `source`, with a fresh id. Use this when the user adds a source;
    /// keep the existing entry when one is only moved.
    pub fn new(source: PlaylistSource) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            source,
        }
    }
}

#[derive(Facet, Serialize, Deserialize, Clone, Debug, PartialEq)]
#[repr(C)]
pub enum PlaylistSource {
    Subscription {
        id: String,
    },
    Playlist {
        id: String,
    },
    /// The convenience **All shows** source: every subscription, following the library
    /// (ADR-0050). It counts as one source for each show in the per-source rules.
    AllShows,
}

/// Which of the editor's two pickers a choice of sources came from. Each owns the entries of
/// its own kind: the shows picker the shows and All shows, the playlists picker the playlists.
#[derive(Facet, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub enum SourcePicker {
    Shows,
    Playlists,
}

impl SourcePicker {
    /// Whether `source` is one this picker chooses.
    pub fn owns(self, source: &PlaylistSource) -> bool {
        match source {
            PlaylistSource::Subscription { .. } | PlaylistSource::AllShows => self == Self::Shows,
            PlaylistSource::Playlist { .. } => self == Self::Playlists,
        }
    }
}

/// Whether a filter keeps what it matches or removes it (ADR-0043).
#[derive(Facet, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub enum Polarity {
    Include,
    Exclude,
}

#[derive(Facet, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub enum SortDirection {
    Asc,
    Desc,
}

/// Which end of a source's release dates "N per source" counts from.
#[derive(Facet, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub enum AgeEnd {
    Newest,
    Oldest,
}

/// The statuses the Playback status filter offers. Not the stored `PlaybackStatus`:
/// these overlap, because **not played** means not marked played, started or not, and
/// **in progress** is derived (not played, with the position not at the start).
#[derive(Facet, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub enum PlaylistStatus {
    NotPlayed,
    InProgress,
    Played,
}

/// One row of the rule stack. Each rule is applied to the list the rules above it left
/// (ADR-0047). A field this build does not know inside a rule fails to read, like a rule it
/// does not know: loading it and saving it again would drop the field ([[ADR-0055]]).
#[derive(Facet, Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
#[repr(C)]
pub enum PlaylistRule {
    /// Keeps the first occurrence of each episode, in the order the list has at this
    /// point. No polarity: it is on or off.
    Deduplicate,
    /// Include keeps the first `count` episodes of the list as it stands; exclude drops
    /// them.
    FirstN { count: u32, polarity: Polarity },
    /// Keeps (or with exclude, drops) the `count` newest or oldest episodes of each source
    /// by release time, undated last. An included playlist is one source; All shows is
    /// one source per show (ADR-0050). The list keeps its order.
    NPerSource {
        count: u32,
        direction: AgeEnd,
        polarity: Polarity,
    },
    /// Matches episodes whose status is any of `statuses`.
    PlaybackStatus {
        statuses: Vec<PlaylistStatus>,
        polarity: Polarity,
    },
    /// Matches episodes whose title contains `text`.
    Title {
        text: String,
        case_sensitive: bool,
        polarity: Polarity,
    },
    /// Chronological (`Asc`) or reverse (`Desc`) by release time. Undated episodes sort
    /// last in both directions.
    SortByAge { direction: SortDirection },
    /// Groups episodes in the order of the Sources section; shows from All shows follow
    /// the library's order.
    SortBySource,
}

/// The kinds of rule the editor can add. Each is added with a starting value that the listener
/// then edits (`SetPlaylistRule`).
#[derive(Facet, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub enum RuleKind {
    Deduplicate,
    FirstN,
    NPerSource,
    PlaybackStatus,
    Title,
    SortByAge,
    SortBySource,
}

impl RuleKind {
    /// The rule as first added: the most common setting of its kind.
    pub fn starting_rule(self) -> PlaylistRule {
        match self {
            Self::Deduplicate => PlaylistRule::Deduplicate,
            Self::FirstN => PlaylistRule::FirstN {
                count: 20,
                polarity: Polarity::Include,
            },
            Self::NPerSource => PlaylistRule::NPerSource {
                count: 1,
                direction: AgeEnd::Newest,
                polarity: Polarity::Include,
            },
            Self::PlaybackStatus => PlaylistRule::PlaybackStatus {
                statuses: vec![PlaylistStatus::NotPlayed],
                polarity: Polarity::Include,
            },
            Self::Title => PlaylistRule::Title {
                text: String::new(),
                case_sensitive: false,
                polarity: Polarity::Include,
            },
            Self::SortByAge => PlaylistRule::SortByAge {
                direction: SortDirection::Desc,
            },
            Self::SortBySource => PlaylistRule::SortBySource,
        }
    }
}

impl PlaylistRule {
    pub fn kind(&self) -> RuleKind {
        match self {
            Self::Deduplicate => RuleKind::Deduplicate,
            Self::FirstN { .. } => RuleKind::FirstN,
            Self::NPerSource { .. } => RuleKind::NPerSource,
            Self::PlaybackStatus { .. } => RuleKind::PlaybackStatus,
            Self::Title { .. } => RuleKind::Title,
            Self::SortByAge { .. } => RuleKind::SortByAge,
            Self::SortBySource => RuleKind::SortBySource,
        }
    }
}

/// A playlist as the shell stores it: the name and the sources as typed values, the rules
/// as one JSON string each, in stack order. The JSON is the core's and opaque to the shell
/// (as in ADR-0045), so a new rule type or parameter needs no schema change and no Swift.
#[derive(Facet, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct StoredPlaylist {
    pub id: String,
    pub name: String,
    pub sources: Vec<PlaylistSourceEntry>,
    pub rules: Vec<String>,
    /// The kinds of any sources the shell found stored but did not know (written by a newer
    /// build). Empty for a playlist this build wrote. A playlist with any of these is not
    /// loaded as a playlist ([[ADR-0055]]): reading it and saving it again would drop them.
    pub unread_sources: Vec<String>,
}

/// What a stored playlist holds that this build does not understand.
#[derive(Debug)]
pub enum Unreadable {
    /// A rule whose JSON does not read.
    Rule(serde_json::Error),
    /// A source of a kind this build does not know.
    Source(String),
    /// Two sources share an id, which a playback route could not tell apart. The database's
    /// primary key rules this out, so it means damaged data, but it is checked on loading as it is
    /// on saving (`to_stored`) rather than left to fail at the next save.
    DuplicateSourceId(String),
}

impl Unreadable {
    /// What to tell the listener, in words: the problem, and that a newer version may help.
    pub fn message(&self) -> String {
        let part = match self {
            Unreadable::Rule(_) => "a rule",
            Unreadable::Source(_) => "a source",
            Unreadable::DuplicateSourceId(_) => {
                return "Can't be loaded: two of its sources share an id, so it looks damaged."
                    .to_string();
            }
        };
        format!(
            "Can't be loaded: it has {part} this version of Pollux doesn't know. A newer version may open it."
        )
    }
}

/// Why a playlist could not be turned into its stored form.
#[derive(Debug)]
pub enum PlaylistError {
    /// A rule could not be written as JSON.
    Rule(serde_json::Error),
    /// Two entries in the playlist's Sources section share an id. A route names the
    /// playlist and the entry, so an id only has to be unique within its playlist, but
    /// it has to be that.
    DuplicateSourceEntryId(String),
    /// A convenience playlist is built by the app and never stored.
    SystemPlaylist,
}

impl Playlist {
    /// A convenience playlist: built by the app, never stored, edited or deleted
    /// (`system_playlists`). Told by its id being in the reserved range.
    pub fn is_system(&self) -> bool {
        super::system_playlists::is_system_id(&self.id)
    }

    /// The shell's form of this playlist. Fails if two source entries share an id, so a
    /// bad playlist is caught here and not as a constraint error from storage, and for a
    /// convenience playlist, which is never stored.
    pub fn to_stored(&self) -> Result<StoredPlaylist, PlaylistError> {
        if self.is_system() {
            return Err(PlaylistError::SystemPlaylist);
        }
        let mut seen = std::collections::HashSet::new();
        for entry in &self.sources {
            if !seen.insert(entry.id.as_str()) {
                return Err(PlaylistError::DuplicateSourceEntryId(entry.id.clone()));
            }
        }
        Ok(StoredPlaylist {
            id: self.id.clone(),
            name: self.name.clone(),
            sources: self.sources.clone(),
            rules: self
                .rules
                .iter()
                .map(serde_json::to_string)
                .collect::<Result<_, _>>()
                .map_err(PlaylistError::Rule)?,
            unread_sources: Vec::new(),
        })
    }

    /// Fails if any part is one this build does not understand (a rule's JSON that does not
    /// read, or a source of an unknown kind, for example written by a newer build): nothing
    /// is guessed or dropped, so saving it again cannot lose anything (ADR-0055). The caller
    /// lists such a playlist as unreadable.
    pub fn from_stored(stored: &StoredPlaylist) -> Result<Playlist, Unreadable> {
        if let Some(kind) = stored.unread_sources.first() {
            return Err(Unreadable::Source(kind.clone()));
        }
        let mut seen = std::collections::HashSet::new();
        for entry in &stored.sources {
            if !seen.insert(entry.id.as_str()) {
                return Err(Unreadable::DuplicateSourceId(entry.id.clone()));
            }
        }
        Ok(Playlist {
            id: stored.id.clone(),
            name: stored.name.clone(),
            sources: stored.sources.clone(),
            rules: stored
                .rules
                .iter()
                .map(|json| serde_json::from_str(json))
                .collect::<Result<_, _>>()
                .map_err(Unreadable::Rule)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Playlist {
        Playlist {
            id: "p".to_string(),
            name: "Morning".to_string(),
            sources: vec![
                PlaylistSourceEntry::new(PlaylistSource::Subscription {
                    id: "a".to_string(),
                }),
                PlaylistSourceEntry::new(PlaylistSource::Playlist {
                    id: "q".to_string(),
                }),
                PlaylistSourceEntry::new(PlaylistSource::AllShows),
            ],
            rules: vec![
                PlaylistRule::Deduplicate,
                PlaylistRule::NPerSource {
                    count: 2,
                    direction: AgeEnd::Newest,
                    polarity: Polarity::Exclude,
                },
                PlaylistRule::PlaybackStatus {
                    statuses: vec![PlaylistStatus::NotPlayed, PlaylistStatus::InProgress],
                    polarity: Polarity::Include,
                },
                PlaylistRule::Title {
                    text: "news".to_string(),
                    case_sensitive: false,
                    polarity: Polarity::Include,
                },
                PlaylistRule::SortByAge {
                    direction: SortDirection::Asc,
                },
                PlaylistRule::SortBySource,
            ],
        }
    }

    #[test]
    fn a_playlist_survives_storing_and_loading() {
        let playlist = sample();
        let stored = playlist.to_stored().expect("rules should serialize");
        assert_eq!(stored.rules.len(), playlist.rules.len());
        let loaded = Playlist::from_stored(&stored).expect("rules should parse");
        assert_eq!(loaded, playlist);
    }

    #[test]
    fn a_rule_this_build_does_not_know_fails_to_load() {
        let mut stored = sample().to_stored().expect("rules should serialize");
        stored
            .rules
            .push(r#"{"ByMood":{"mood":"calm"}}"#.to_string());
        assert!(Playlist::from_stored(&stored).is_err());
    }

    #[test]
    fn a_field_this_build_does_not_know_in_a_known_rule_fails_to_load() {
        for rule in [
            r#"{"FirstN":{"count":5,"polarity":"Include","future_parameter":true}}"#,
            r#"{"NPerSource":{"count":1,"direction":"Newest","polarity":"Include","x":1}}"#,
            r#"{"PlaybackStatus":{"statuses":["Played"],"polarity":"Include","x":1}}"#,
            r#"{"Title":{"text":"a","case_sensitive":false,"polarity":"Include","x":1}}"#,
            r#"{"SortByAge":{"direction":"Asc","x":1}}"#,
            r#"{"Deduplicate":{"x":1}}"#,
            r#"{"SortBySource":{"x":1}}"#,
        ] {
            let mut stored = sample().to_stored().expect("rules should serialize");
            stored.rules.push(rule.to_string());
            assert!(
                matches!(Playlist::from_stored(&stored), Err(Unreadable::Rule(_))),
                "{rule} should not load"
            );
        }
    }

    #[test]
    fn every_rule_this_build_writes_still_loads() {
        let mut playlist = sample();
        playlist.rules = [
            RuleKind::Deduplicate,
            RuleKind::FirstN,
            RuleKind::NPerSource,
            RuleKind::PlaybackStatus,
            RuleKind::Title,
            RuleKind::SortByAge,
            RuleKind::SortBySource,
        ]
        .map(RuleKind::starting_rule)
        .to_vec();
        let stored = playlist.to_stored().expect("rules should serialize");
        assert_eq!(Playlist::from_stored(&stored).expect("loads"), playlist);
    }

    #[test]
    fn each_new_entry_gets_its_own_id_even_for_the_same_source() {
        let a = PlaylistSourceEntry::new(PlaylistSource::AllShows);
        let b = PlaylistSourceEntry::new(PlaylistSource::AllShows);
        assert_ne!(a.id, b.id);
    }

    #[test]
    fn entry_ids_survive_storing_and_loading_and_a_reorder() {
        let mut playlist = sample();
        let ids: Vec<String> = playlist.sources.iter().map(|e| e.id.clone()).collect();
        // Moving an entry keeps the entry itself, so the id goes with it.
        playlist.sources.reverse();
        let stored = playlist.to_stored().expect("rules should serialize");
        let loaded = Playlist::from_stored(&stored).expect("rules should parse");
        let loaded_ids: Vec<&str> = loaded.sources.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(
            loaded_ids,
            [ids[2].as_str(), ids[1].as_str(), ids[0].as_str()]
        );
    }

    #[test]
    fn two_entries_with_the_same_id_in_one_playlist_cannot_be_stored() {
        let mut playlist = sample();
        playlist.sources[1].id = playlist.sources[0].id.clone();
        assert!(matches!(
            playlist.to_stored(),
            Err(PlaylistError::DuplicateSourceEntryId(_))
        ));
    }

    #[test]
    fn a_copy_of_a_playlist_may_keep_its_entry_ids() {
        let original = sample();
        let mut copy = original.clone();
        copy.id = "copy".to_string();
        assert!(original.to_stored().is_ok());
        assert!(copy.to_stored().is_ok());
    }

    #[test]
    fn a_convenience_playlist_cannot_be_stored() {
        let system = crate::domain::system_playlists()[0].clone();
        assert!(matches!(
            system.to_stored(),
            Err(PlaylistError::SystemPlaylist)
        ));
    }
}
