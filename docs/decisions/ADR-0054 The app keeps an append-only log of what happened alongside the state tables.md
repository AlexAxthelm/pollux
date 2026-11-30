---
type: decision
status: draft
feature:
  - "[[listening-stats]]"
  - "[[sync]]"
  - "[[sync-playback]]"
related:
  - "[[ADR-0040 The database schema is a single baseline until the first release]]"
  - "[[ADR-0037 Audio files are re-downloaded on each device, not synced]]"
  - "[[ADR-0002 Played is decided when the listener leaves an episode]]"
  - "[[ADR-0005 Position persistence cadence and resume rewind]]"
  - "[[ADR-0044 An episode's settings come from the context it is played from]]"
  - "[[ADR-0046 Queued episodes play before the active playlist resumes]]"
  - "[[US-0145 Track listening]]"
---
# The app keeps an append-only log of what happened alongside the state tables

## Context

Before the schema is frozen as 1.0 ([[ADR-0040 The database schema is a single baseline until the first release]]), the question is whether the app's data should be event-sourced: events as the canonical store, every table a projection. The motivations are sync, social features and detailed statistics ([[listening-stats]], [[sync]]).

What is true today:

- The Crux `Event` is an input to `update()` (a user action, or the result of an HTTP, storage or engine effect). It is not a domain fact, and replaying it would not reproduce state. It is not the thing to store.
- Most of the data is not history. Subscriptions and episodes are refreshed from a feed that is the source of truth for them. Playlists and settings are definitions the user edits.
- What is history is what the listener did: listening, and the actions around it (subscribing, downloading, queueing, creating playlists). Today only the latest result survives, for example `playback_status` and `playback_position_secs` on the episode row.
- `PlayHistory` is already a deferred entity in [[DATA_MODEL]], described as a continuous event log.

## Decision

*Proposed, not decided.* Keep the state tables as the authoritative model for the library, and add an append-only **app log** in the same SQLite file. It is a general record of what happened, not only of listening. It is not meant to rebuild the state tables, but it should give a good idea of how they got to where they are.

The log has two shapes, in two tables:

**Playback segments.** One row per stretch of listening to one episode.

- Written when playback stops or pauses, with the **reason** it ended (`paused`, `episode finished`, `switched episode`, `interrupted`, and so on).
- A segment is written **while it is open**, not only when it ends. It is inserted when playback starts and updated on the position-persistence cadence ([[ADR-0005 Position persistence cadence and resume rewind]]), in the same write as the position, so the cost is one extra row update at most every 10s. It is closed, with its reason, when playback stops.
- An open segment found at launch means the app was killed. It is closed at its last update with the reason `interrupted`.
- This makes a segment mutable until it is closed. After that it never changes, and only closed segments are candidates for sync.
- A segment has one playback speed: a speed change closes the segment and opens the next. Each segment records the start and end positions in episode time, the start and end in wall time, and the device.
- It also records where the episode was played from: the **route** (the context it started from, as in [[ADR-0044 An episode's settings come from the context it is played from]]) and **whether it came from the queue**. These are kept as two fields, not by making the queue the first step of the route. A queued entry already carries the route it was queued from ([[ADR-0046 Queued episodes play before the active playlist resumes]]), and that route still decides which settings applied, so "from the queue" says how it started and the route says which context's values it used. Both are copied into the segment as they were at the start, with the names as they were then, because the playlist may be deleted later.

**Point events.** One row per thing that happened at an instant: playlist created or deleted, subscription added or removed, episode downloaded or deleted, episode queued, marked played or unplayed, and similar. Each has an id, the device, the time, a `kind`, what it was about, a JSON payload, and a version for the payload's shape. A `cause` (the listener, or an automatic rule such as auto-download) is part of the payload where it matters, so statistics can tell them apart.

What goes in the log is things the listener did or that changed their library. Routine machinery (refreshes, retries, position writes) does not, except where it ends in something the listener would call an event, such as a new episode arriving.

Log rows refer to subscriptions, episodes and playlists with a copy of a readable name and an id, and no foreign key, so removing the thing does not remove its history.

Playlists, settings and subscriptions are not event-sourced. When sync is designed they sync as state (last writer wins per field, with tombstones for deletes). Full event sourcing is not chosen: it would replace schema migrations with permanent event versioning, and most of the data has no history worth keeping.

## Before the schema is frozen as 1.0

The log tables themselves can be added later as ordinary migrations. What is hard to change later is identity and time:

1. **Cross-device identity for subscriptions and episodes.** `subscriptions.id` and `episodes.id` are random UUIDs minted on the device that first sees the feed (`feed_parser.rs`), so they differ between devices. The natural keys that agree across devices are `feed_url` and `(feed_url, feed_guid)`. Log entries and synced state must refer to those, or the ids must be derived from them. #needs-decision
2. **A device id**, generated once and stored. Nothing has one yet.
3. **An event id and timestamp convention**: a time-sortable unique id per entry (UUIDv7 or ULID) for dedup and ordering, plus the device's wall clock.
4. **Tombstones** for anything that will sync, since a hard delete cannot be merged into another device. Unsubscribe and delete-playlist are the cases.
5. **Episode identity when the feed edits an episode.** A derived guid ([[ADR-0038 A missing guid is replaced by an id derived from the enclosure URL and title]]) changes when the title or enclosure changes, which makes a new row and orphans its history. Decide whether the log tolerates that.
6. **Playlist ids.** The route and the playlist events name playlists, so they need ids that mean the same on every device (system playlists already have fixed ids).

## Consequences

- Statistics ([[US-0145 Track listening]] and the stories drafted with this ADR) need only the log.
- The open question in [[sync-playback]] (shared or per-device playhead) becomes a question about how to read the log: "latest segment on any device" or "latest segment on this device". Both are views over the same data.
- The log grows without bound. Point events are small; segments are the bulk. Compaction (roll old segments into per-day or per-episode totals) can be added later, but sync needs it coordinated across devices.
- The log is the most sensitive data the app stores, and a general app log makes it wider than a listening log. Where it is allowed to sync, and whether the listener can pause, export or erase it, need deciding before it is built ([[US-0266 Pause or erase my listening history]]).
- The running segment adds a write to the playback path. Check it against the position write's cost before building ([[ADR-0005 Position persistence cadence and resume rewind]]).
- Point-event payloads are versioned, so the log carries a small versioning burden even though the tables do not.
- Open: whether to keep the log complete enough to rebuild the state tables from it. This ADR says no; revisit if a rebuild would be wanted as a safety net.
