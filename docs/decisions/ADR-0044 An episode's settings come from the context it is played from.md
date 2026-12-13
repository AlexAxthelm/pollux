---
type: decision
status: accepted
feature:
  - "[[settings-cascade]]"
related:
  - "[[ADR-0054 Queued playback adds a queue step at the head of its route]]"
  - "[[ADR-0042 A playlist owns an ordered list of hand-picked episodes as a source]]"
  - "[[ADR-0028 A subscription is an implicit single-feed playlist]]"
  - "[[ADR-0029 The active playlist is set by where playback started]]"
  - "[[ADR-0053 Resolution is bounded by the work it does, and playlists have no episode limit]]"
  - "[[US-0167 Playlist settings]]"
  - "[[US-0170 Playlists inherit from show default settings]]"
---
# An episode's settings come from the context it is played from

**Amended by [[ADR-0054 Queued playback adds a queue step at the head of its route]]:** the route definition now includes an optional Queue step at the head of the playback route. The original decision is preserved below; its other rules remain in force through ADR-0054.

## Context

Settings can be set globally, per subscription, per playlist (playlists can include other playlists) and per episode. An episode can belong to a subscription and to many playlists, so "which settings apply" can't be read off the episode alone.

## Decision

Settings resolve along the **context stack**, and the most local set value wins:

`global → subscription → included playlists (deepest first) → active playlist → episode`

The **active playlist** (the one playback was started from) is the most local context. Working up from the episode, the settings are looked up in the active playlist, then each playlist it includes on the route to the episode, then the episode's subscription, then global.

- The **active playlist** is still set by where playback started ([[ADR-0029 The active playlist is set by where playback started]]), and "next up" is whatever is next in it. Each episode it plays inherits its settings through the chain from that context.
- The **context** is the path playback took to reach the episode: the playlist the user started from, then each included playlist down to the one the episode came from. The playlist the user started from is the most local, and the playlists it includes sit above it, so starting from B gives B's values where starting from A gives A's. Starting from a subscription (an implicit playlist, [[ADR-0028 A subscription is an implicit single-feed playlist]]) gives `global → subscription → episode`. Starting from the library (the All subscriptions convenience playlist) gives the same, since convenience playlists have no settings of their own ([[playlists-convenience]]).
- The episode's own subscription is always in the stack, above all the playlists. A playlist value that is set beats the show; an unset playlist value falls through to the next playlist up the route, then the show, then global.
- An episode override beats everything, including explicit playlist values.
- Example: A includes B, A sets skip to 60s and B sets it to 20s. Played from A, the episode skips 60s; played from B, it skips 20s. Where A leaves a value unset, B's (or C's, for episodes via C) applies, so sibling sources in one playlist can give their episodes different effective settings.
- Each occurrence of an episode in a playlist's resolved list uses **its own route**. A playlist's Deduplicate filter is on by default ([[playlists-rules]]), so normally only one occurrence survives: the first at the point where Deduplicate sits in the playlist's rules, which may be a hand-picked copy or one from an included playlist. With Deduplicate off, each copy plays with the settings of its own route. Loops are handled in [[playlists-circular-dependencies]].
- **Identity of a copy.** A route is a list of steps from the active playlist down to the episode's provider, and each step names a playlist and the entry in its Sources list that the episode came through (for example Commute via its News entry, then News via its entry for show S). A source entry is a stored row with its own id, so the ids cost nothing. Show S directly and show S through All shows are different entries, so different routes. Settings read only the playlist in each step; the entry ids identify the copy. Removing a source and adding it again makes a new entry, so the old route no longer exists, and [[ADR-0049 Playback moves on to whatever follows the finished episode in the re-resolved playlist]] treats the playing copy as absent: playback ends after it. **System playlists** (All subscriptions, In progress) do not store their sources, so each app-defined source entry has a fixed, well-known id written in the app next to the playlist's own fixed id (All subscriptions has one entry, for All shows). The ids come from a reserved range that user-created playlists and entries, and anything arriving by sync or import, never use, so they cannot collide. A saved route stays valid across app updates for the entries that still exist; an entry that a later version removes is treated as a missing level, as for a deleted playlist. The exact format of a route and the reserved range are for the build.
- **The route and the resolved values are taken when an episode starts**, and are stored with the play context (so a cold start restores them). *Differs from what is built:* only the route is stored, and the values are resolved from it again on a restore; see "As built" at the end. #needs-decision The player uses that copy and does not re-resolve on its own. Two things can change it while the episode plays:
  - A settings edit at a level **on the playing episode's route** (for example a skip time set on show S while E plays via `[A, S]`) re-resolves along the same route and applies at once.
  - Anything that would change the route itself (reordering sources, removing a source or the playlist, Deduplicate keeping a different occurrence) does not apply until the next episode starts. The playing episode keeps its route. **Live re-resolution works only while every step of the route still exists.** If any step is gone (a playlist on the route was deleted, or its source entry was removed, possibly followed by an app restart), the playing episode stops re-resolving along that route and keeps the values it has until it ends. Other sources of those playlists do not matter, because an episode has one route: the stored copy holds only the final values, not each level's own setting, so a later edit to a surviving level cannot be worked out, and it applies from the next episode. This is a rare combination and avoids storing every level's settings with the play context.
- **Next-episode behavior is not resolved along the route.** "Play next" or "From the top" belongs to the context playback started from, because "next" is defined by that playlist ([[ADR-0029 The active playlist is set by where playback started]], [[ADR-0049 Playback moves on to whatever follows the finished episode in the re-resolved playlist]]). It resolves as the active playlist's value (or the active subscription's), else global. It skips included playlists and, for a playlist, the show level.
- A playlist's settings page cannot show one inherited value, since it varies by source. It shows "Follows each source" for an unset value, and a reset affordance for a set one. A later improvement: when every source agrees, show the one value with an inherited indicator.

Which settings exist at which level is declared per setting. Playback-time settings (skip, speed, rewind, next-episode behavior) apply to playlists and subscriptions. Storage, download and refresh settings are also valid on playlists, not only subscriptions, and are combined by storage rather than by the context stack (see Consequences) (for example: a show keeps 1 episode, but a playlist makes everything available before a trip). Very few settings are not applicable to a playlist.

## Consequences

- Playback must carry the path, not just the active playlist id ([[ADR-0029 The active playlist is set by where playback started]]): resolution has to return, for each episode, the route it was reached by. This is more work than entry-point-only and is the main cost of this decision.
- The resolver is one function over the stack, and an unset value is `None` at every level, as [[DATA_MODEL]] already says; [[DATA_MODEL]] has been updated to match (the subscription sits under the playlist).
- Storage, download and refresh settings are **requests, not context lookups**. A playlist is evaluated like a subscription: each one that contains an episode can request that it be downloaded or retained, and the storage rules combine those requests (default: retain), as in [[storage-eviction]] and [[US-0044 Retention rules interactions]]. They don't resolve along the context stack, because there's no playback context for them. The setting values themselves (the "keep 1" or "keep all" fields) still follow the cascade at each owner.
- Changing speed or skip from the player affects the current player session only for now; saving it to the episode or context is deferred.
- Revisit if the full-path cost proves too high; entry-point-only is the cheaper fallback.

## As built

- **The resolved values are not stored with the play context.** The saved context is the episode id, the source and the route (`SavePlayContext`, `play_context`; [[DATA_MODEL]]). The values are resolved from the route when the episode starts and again on a cold start (`resolve_for_route`), and the playing episode holds them in memory. This differs from "stored with the play context" above, and the decision keeps the behaviour: a cold start restores the same values as long as the settings have not changed.
- **A playlist that is gone contributes nothing; a removed source entry does not stop its playlist.** Resolving from a route (on a restore, or a start from an old route) looks each step up by its playlist id only (`resolve_for_route`). A deleted playlist adds no level, so an unset value falls to the next level up (the show, then global). If the playlist still exists, its settings still apply even when the source entry the route names has been removed. The entry matters only to `route_intact`: a settings edit re-resolves the playing episode only while every playlist and entry on its route still exists, and otherwise the episode keeps the values it has until it ends, as the decision says.
- **Settings read before they exist.** If the saved settings have not arrived when an episode starts, the values come from the defaults and are resolved again when they do (`settings::on_loaded`).
- **Open if it matters:** a restore that needs values the settings no longer give (for example after a level was reset) would be the reason to store them. Nothing has needed it yet.
