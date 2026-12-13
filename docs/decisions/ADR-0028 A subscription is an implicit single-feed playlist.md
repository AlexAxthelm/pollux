---
type: decision
status: accepted
feature:
  - "[[playlists]]"
related:
  - "[[ADR-0007 Playback source is separate from the episode's feed]]"
---
# A subscription is an implicit single-feed playlist

## Context

Playback logic should only have to understand playlists, not whether the source is a subscription or a user-created playlist.

## Decision

A feed subscription behaves as an implicit single-feed playlist. It responds to the same play and queue actions as any other playlist. Pressing play on a row in the library plays that playlist or show, All subscriptions included ([[playlists-convenience]]).

- A subscription's implicit playlist has no filters, so advancing from it goes down its list, played episodes included. Better behavior for it (and for All subscriptions), probably only when it is the active context, is to follow up on later ([[playlists-convenience]]).
- A subscription's implicit playlist has **one built-in rule, its Sort** (Newest first, Oldest first, Title A–Z, as on the show page). When the show is the active context, advancing follows it, so what the listener sees is what plays. When the show is a **source of another playlist**, its sort does not travel: it contributes its natural order, newest first, so a display choice on the show page cannot reorder someone's playlists ([[ADR-0047 A playlist's rules are one ordered stack of operations on the list]]).

## Consequences

- **Episode order is a stored per-show setting.** The visible sort is the playlist's order, not a display preference, so it is stored as the setting "Episode order" in the settings cascade ([[ADR-0044 An episode's settings come from the context it is played from]]): a global default of Newest first and a per-show override, saved and synced like the other settings. A change takes effect at the next advance. Title A–Z is allowed as an order to play in.
- **It applies to shows only.** A user-made playlist does not have this setting: its order comes from the sorts in its own rules, and one control would conflict with the other.
- *As built:* the Sort is the stored Episode order setting (`episode_order`); the show page's Sort menu writes the show's value. Advancing from a show by it is built (`playlist_advance.rs`, `show_successor`): a read of the show's episodes, ordered by Episode order, played episodes included; the show's Next episode, else the global one. It is a dedicated path, not the playlist resolver; unifying it with the resolver is open work ([[ADR-0060 A show's move-on may later go through the playlist resolver]]).
- This is already reflected in the code: `EpisodeSource` (`shared/src/domain/episode_source.rs`) has only the subscription variant today, and a `Playlist { id }` variant is added when playlists exist.
- Playback started from a subscription's episode list activates that subscription; see [[ADR-0029 The active playlist is set by where playback started]].
