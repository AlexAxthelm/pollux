use facet::Facet;
use serde::{Deserialize, Serialize};

/// Where a run of episodes comes from: the thing playback was started *from*, and what
/// "From: …" names and navigates back to. See `docs/DATA_MODEL.md` — EpisodeSource.
///
/// A subscription behaves as an implicit single-feed playlist. A playlist is the other
/// variant. Which entries of it the episode came through is the route (`PlaybackRoute`),
/// kept beside the source in the play context, not part of it.
///
/// An internal abstraction, never user-facing copy. The name is a placeholder, per the
/// data model.
#[derive(Facet, Serialize, Deserialize, Clone, Debug, PartialEq)]
#[repr(C)]
pub enum EpisodeSource {
    Subscription { id: String },
    Playlist { id: String },
}
