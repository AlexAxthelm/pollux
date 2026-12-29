---
type: reference
---
# Pollux Data Model

This document defines the core entities and their relationships. It is the
code-facing complement to [[GLOSSARY]], which covers user-facing terminology.

This is a living document. Entities are added and refined as features are
specced and user stories are walked through. Field-level detail is added when
a feature is being actively implemented, not speculatively in advance.

Where an entity does not yet have a user-facing term settled, that is noted
explicitly.

---

## Status of this document

Entities listed here are at one of three levels of definition:

- **Identified** — we know this entity exists and roughly what it represents;
  fields and relationships not yet defined
- **Sketched** — key fields and relationships defined; detail may be incomplete
- **Defined** — field-level definition complete; ready to implement

---

## Core Entities

### Subscription *(Sketched)*

The app's record of a podcast the user has subscribed to, backed by a feed URI.
One-to-many with Episode.

See also: [[GLOSSARY]] — Subscription.

#### Refresh state

Besides its identity and feed metadata, a Subscription carries the bookkeeping
feed refresh needs (see [[subscription-refresh]], "As built"):

- `last_refreshed` — when the feed was last successfully fetched (a 304 counts).
- `etag`, `last_modified` — validators from the last successful fetch, replayed
  as a conditional GET.
- `last_refresh_error` — why the most recent refresh failed; cleared on success.
- `retry_after_until` — unix time before which *automatic* refresh leaves the
  feed alone. Set from `Retry-After` on a 429, or to a short backoff after any
  other failure. Manual refresh ignores it.

Refresh outcomes that produce no new body (304, 429, failures) are written by
`UpdateRefreshState`; a 200 goes through the normal feed upsert, which overwrites
all of the above from the fresh parse. A 304's write also flags episodes whose
`missing_since` clock has run the grace period, and reports how many.

### Episode *(Sketched)*

The atomic unit of content. Belongs to a Subscription. Has playback status,
download status, and flag state.

See also: [[GLOSSARY]] — Episode, Playback status, Flag.

#### What a refresh preserves

On a conflict, the episode upsert refreshes feed-owned metadata (title,
description, enclosure URL, artwork, pub date, duration) and **keeps** the row's
`id`, playback state, flags, `download_status` and `local_path`. Two fields
need care:

- `file_size_bytes` — for a `Downloaded` episode this is the real on-disk size
  recorded by the download path, so a refresh keeps it rather than overwriting it
  with the feed's advertised `<enclosure length>`. For every other episode the
  feed's value is the freshest available and is written.
- `audio_sha256` and `audio_duration_secs` — *decided, not built yet* ([[ADR-0068 Audio files are compared by hash, and a stream swaps to its download only when durations agree]], draft). Nullable, additive. A SHA-256 of the downloaded file and its decoded duration, computed when the download finishes and cleared with `local_path`. The feed's advertised length is not the served size under dynamic ad insertion, so `file_size_bytes` stays the on-disk size after a download.
- `download_status` — an episode flagged `RemovedFromFeed` that reappears in the
  feed returns to `NotDownloaded`. Episodes that drop out of the feed are flagged
  only after being absent for 48 hours, and only if they are `NotDownloaded` or
  `Failed`; see [[subscription-delisted-episodes]]. That is how it is built. [[ADR-0064 An episode that has left its feed is marked removed separately from its download state]] (accepted, not built yet) changes both rules: removal becomes its own field, a downloaded episode can be marked removed, and a reappearing one keeps its download state.
- `missing_since` — storage-only (the core never sees it): the unix time an
  episode was first missed by a refresh, or NULL while it is present. Every
  refresh with a non-empty feed starts a clock for each of the subscription's
  episodes that doesn't have one, and the upsert clears it for the ones still
  present, so only absent episodes keep it. An episode is flagged once its clock
  is at least `removalGraceSeconds` (48 hours) old.

#### Played and starred are shared, position is not

As decided in [[ADR-0065 Played and starred are shared state on the episode row, with pending marks for episodes not yet seen]]: played is a count (`play_count`, above 0 means played) and starred stays a boolean, each with the time and device of its last change so two devices can be merged. The position (`playback_position_secs`) and download state are this device's own, and sync never changes the position. A mark for an episode not seen here yet waits in a pending-marks table. *Not built yet.*

#### Removed from the feed

Decided in [[ADR-0064 An episode that has left its feed is marked removed separately from its download state]] (accepted): removal is its own nullable `removed_from_feed_at` time, not a download state, so a downloaded episode can be marked removed and kept as an archive copy. `RemovedFromFeed` leaves the `DownloadStatus` enum, and a storage-only column keeps the publication time of the first feed version that lacked the episode, beside `missing_since`. Removal is per device and is not synced. It goes into the 1.0 baseline ([[ADR-0062 Logged and synced data is keyed by identities that agree across devices]]). *Not built yet.*

#### Schema baseline

See [[ADR-0040 The database schema is a single baseline until the first release]]. What is still open before the freeze: [[BASELINE_CHECKLIST]].

#### Identity across refreshes

An Episode is matched to its existing row by `(subscription_id, feed_guid)`,
where `feed_guid` is the feed's `<guid>` when present. This key decides whether a
refresh **updates** an episode or **inserts a new one**, so it also decides
whether playback position, played status, and flags survive a refresh.

**Identity when `<guid>` is absent.** Resolved for RSS: see [[ADR-0038 A missing guid is replaced by an id derived from the enclosure URL and title]]. It also records the residual failure modes.

**Duplicate guids.** Collapsed to the first occurrence before storage: see [[ADR-0039 Duplicate guids collapse to the first occurrence before storage]].

### Playlist *(Identified)*

A query definition: an ordered list of sources (possibly none, which is an empty playlist), with an ordered stack of rules applied.
Produces an ordered Episode list at query time — it is not a stored list of
episodes (apart from the hand-picked list below, which stores episode ids).

One-to-many with PlaylistSource, PlaylistRule and PlaylistPin. A **system** playlist (a convenience playlist, [[playlists-convenience]]) is a real row with a fixed id from a reserved range, flagged as system (its app-defined source entries have fixed ids too; as built the flag is the reserved range itself, `system:`, and the playlists are constructed in code, never stored); its sources and rules come from the app and are not stored, so the resolver reads a playlist's definition either from storage (a user playlist) or from the app (a system playlist).

See also: [[GLOSSARY]] — Playlist.

### PlaylistSource *(Identified)*

A join entity between a Playlist and one of its sources. A source may be a
Subscription, another Playlist (enabling meta-playlists), or the convenience **All shows** source that follows the library. Carries an ordering
so that "by source" sorts are deterministic, and an **id of its own**, minted when the entry is added and kept when it is moved, which a playback route names ([[ADR-0044 An episode's settings come from the context it is played from]]). Removing a source and adding it again makes a new entry. The id is unique within its playlist, not across playlists, because a route names both. Queue is not an allowed PlaylistSource;
its playback-route step does not make it available to playlist resolution ([[ADR-0054 Queued playback adds a queue step at the head of its route]]).

A further kind of source is the playlist's own **hand-picked list**: single episode ids,
each with the time it was added (the list's natural order, oldest first). It exists only
inside the playlist that owns it and cannot be used as a source by another playlist. Filters
apply to its episodes as normal. See [[ADR-0042 A playlist owns an ordered list of hand-picked episodes as a source]]. *Not MVP.*

### PlaylistPin *(Identified)*

An episode that the user has moved to the top or the end of a playlist: the playlist, the episode id, a group (top or end) and its place in that group. It is keyed by the episode, not by the source it came through, so a pin works on an episode from a show, an included playlist or the hand-picked list. The Manual ordering sort uses the pins. See [[ADR-0051 Pinned episodes are a per-playlist list that the Manual ordering sort uses]]. *Not MVP.*

### PlaylistRule *(Identified)*

One row of a playlist's rule stack ([[ADR-0047 A playlist's rules are one ordered stack of operations on the list]]). Filters, sorts, Deduplicate and Manual ordering are all rules in the same stack, so there is one entity and one `position` that is unique within the playlist. Reordering is one update.

- `kind` and `type`: a filter (for example playback status, "First N episodes", "N per source", Title), a sort (by age, by source), Deduplicate, or Manual ordering.
- `parameters`: the rule's own values, stored as JSON. The shape depends on the type and is checked in code, as with the settings objects below. In Rust the rule is an enum with a variant per type.
- `polarity` (include or exclude): filters only, except Deduplicate, which is on or off ([[ADR-0043 Every filter can include or exclude]]).
- `direction` (asc or desc): sorts that have one.
- `position`: its place in the stack; how the rules combine is in [[ADR-0047 A playlist's rules are one ordered stack of operations on the list]].

*As built:* the row stores `position` and one JSON string holding the whole rule (its kind, parameters, polarity and direction), so the columns above are fields of that JSON and a new rule needs no schema change.

A playlist has at most one Deduplicate and at most one Manual ordering (which exists while the playlist has pins, PlaylistPin above). The Sources section is a different ordered list: PlaylistSource keeps its own order, which the "by source" sort and Deduplicate's "first" read.

### PlayContext *(Identified)*

Represents the currently active playback state: which Playlist or Subscription
is active, which Episode is current, and the position within that episode.
Persists across app restarts so the mini-player can be restored on cold start.

User-facing term not yet settled — "Now Playing" is used informally in the
specs but has not been adopted as a formal term. Do not use "PlayContext" in
user-facing copy until this is resolved.

Relationships: references a Playlist or Subscription (via EpisodeSource), and
an Episode.

When an episode starts, the context also holds its route and the resolved settings values, so the player keeps one consistent copy (see [[ADR-0044 An episode's settings come from the context it is played from]]). The playback route may start with a Queue step; settings use its origin route, with that prefix removed ([[ADR-0054 Queued playback adds a queue step at the head of its route]]). Only the final values are stored, not each level's own setting, so if any step of the origin route is gone (a playlist deleted, or a source entry removed) the playing episode keeps its values until it ends. *Not built yet:* the resolved settings values. *Built:* the route (below).

The queue ([[ADR-0046 Queued episodes play before the active playlist resumes]]) also persists
with the play context: pending entries each store an episode id and the origin route they were
queued from, without a Queue prefix. Starting an entry removes it from the pending queue and
prepends Queue to the playing episode's route; that prefix survives a restart without being
added again. Queue provenance is derived from it, with no separate `from_queue` field.
The active source and resume anchor remain separate: the anchor is the interrupted playlist's
episode id plus its origin route, never replaced by a queued play's origin. The playing
episode also keeps its origin source's name as it was when it started, so the player can
still label it if the playlist is deleted. See [[ADR-0054 Queued playback adds a queue step at the head of its route]]. *Not built yet.*

Stored in the single-row `play_context` table as the episode id plus the source as
a kind and an id (`Subscription` or `Playlist`), and the route as one JSON string (`route_json`, written and read by the core and opaque to the shell, `[]` for an episode played from a show). A route that will not read on restore (damaged, or written by a newer build) restores as no route and does not cost the listener the episode. Position is not stored here: it lives on
the episode row, so the two can never disagree.

---

## Deferred Entities

The following entities are identified but intentionally not defined yet.

### PlaybackSegment

One continuous stretch of listening to one episode: the show and episode keys,
device, start and end time, start and end position, speed, listened time, the
playback route, and why it ended. The route keeps its optional leading Queue step,
so queued-versus-direct is derived from it and not stored separately
([[ADR-0054 Queued playback adds a queue step at the head of its route]]).
An append-only log for [[listening-stats]]; position and played status stay on the
episode. The segment in progress is kept in `play_context` and moved into the log
when it closes. Shape and rules: [[ADR-0061 Listening is recorded as an append-only log of playback segments]];
the keys it uses: [[ADR-0062 Logged and synced data is keyed by identities that agree across devices]].
*Not built yet.*

### DevicePlayhead

A device's position in one episode: the device id, the episode's keys, position,
duration, the hash of the file it was made against when this device has one ([[ADR-0068 Audio files are compared by hash, and a stream swaps to its download only when durations agree]]), titles as they were, the origin route it was played from and when it was written. Each device writes only its
own rows and reads the others'. Used for "Resume from [device]"
([[ADR-0063 Each device writes its own playheads and reads the others' as state]]). *Not built yet.*

### Bookmark

A user-set timestamp on an episode, with an optional text note. Referenced in
[[bookmarks]]. Detail deferred.

### Device

Represents a physical device the app runs on. Required for per-device storage
rules and sync, and a device id is needed on every playback segment
([[ADR-0062 Logged and synced data is keyed by identities that agree across devices]]).
Detail deferred until sync is scoped.

See also: [[storage-sync]], [[sync-downloads]], [[sync]].

---

## Internal Abstractions

### EpisodeSource *(placeholder name)*

The internal abstraction representing either a Subscription or a Playlist. Used
by the playback engine, rules engine, and playlist editor, which need to operate
on both without caring which kind they have.

This is a Rust trait or enum, not a database entity. The name is a placeholder —
the final name will be settled during implementation. Do not use in
user-facing copy.

Implemented as the `EpisodeSource` enum (`shared/src/domain/episode_source.rs`),
with one variant today, `Subscription { id }`, since a subscription is an implicit
single-feed playlist. A `Playlist { id }` variant joins when playlists exist. The
player already carries an `EpisodeSource` (not a bare subscription id) through its
state, the saved play context, and the "From:" row, so adding the variant needs no
schema or event change; only the places that resolve a source (its title, its
episode order) gain a case. The name is kept for now.

See also: [[GLOSSARY]] — EpisodeSource.

---

## Settings

Settings follow the cascading defaults pattern (global → subscription →
playlist(s) → episode) documented in [[DESIGN_PRINCIPLES]] §3 and [[GLOSSARY]]. The chain
an episode uses is the context it is played from: see
[[ADR-0044 An episode's settings come from the context it is played from]].

**Resolved: settings are structured config objects, not key-value rows.**

Each level of the hierarchy holds a settings object of a shared shape. At the
app-default level all fields are concrete (with baked-in defaults). At every other
level, fields are optional — `None` means "inherit from the level above." The
cascade resolves a concrete value for every field by walking up the chain until
a non-None value is found, falling back to the global default.

Conceptually:

```
AppDefaultSettings      — all fields concrete; the authoritative defaults
GlobalSettings      — Same fields, all optional; overrides app defaults
SubscriptionSettings — same fields, all optional; overrides global
PlaylistSettings    — same fields, all optional; overrides subscription (a playlist
                      may span many subscriptions, so an unset value follows each
                      episode's own subscription). Playlists can nest: the playlist
                      playback started from is the most local, and the playlists it
                      includes sit above it, closer to the subscription
EpisodeSettings     — same fields, all optional; overrides everything above
```

These names are placeholders. The final names and the Rust representation
(trait, generic struct, or otherwise) will be settled during implementation.
The key constraint is that all levels share the same field shape so that the
cascade logic is uniform.

Which levels a setting applies to is declared per setting ([[ADR-0044 An episode's settings come from the context it is played from]]). For example "Episode order" is a field that is meaningful only at the global and subscription levels, so the shared shape does not mean every field applies at every level ([[ADR-0028 A subscription is an implicit single-feed playlist]]).

See also: [[settings]], [[DESIGN_PRINCIPLES]] §3.
