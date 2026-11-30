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
    pub sources: Vec<PlaylistSource>,
    /// One ordered stack, applied top to bottom (ADR-0047).
    pub rules: Vec<PlaylistRule>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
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

/// Whether a filter keeps what it matches or removes it (ADR-0043).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Polarity {
    Include,
    Exclude,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortDirection {
    Asc,
    Desc,
}

/// One row of the rule stack. Each rule is applied to the list the rules above it left
/// (ADR-0047).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum PlaylistRule {
    /// Keeps the first occurrence of each episode, in the order the list has at this
    /// point. No polarity: it is on or off.
    Deduplicate,
    /// Include keeps the first `count` episodes of the list as it stands; exclude drops
    /// them.
    FirstN { count: u32, polarity: Polarity },
    /// Chronological (`Asc`) or reverse (`Desc`) by release time. Undated episodes sort
    /// last in both directions.
    SortByAge { direction: SortDirection },
    /// Groups episodes in the order of the Sources section; shows from All shows follow
    /// the library's order.
    SortBySource,
}
