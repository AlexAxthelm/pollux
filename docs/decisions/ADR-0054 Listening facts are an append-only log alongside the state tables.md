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
  - "[[US-0145 Track listening]]"
---
# Listening facts are an append-only log alongside the state tables

## Context

Before the schema is frozen as 1.0 ([[ADR-0040 The database schema is a single baseline until the first release]]), the question is whether the app's data should be event-sourced: events as the canonical store, every table a projection. The motivations are sync, social features and detailed listening statistics ([[listening-stats]], [[sync]]).

What is true today:

- The Crux `Event` is an input to `update()` (a user action, or the result of an HTTP, storage or engine effect). It is not a domain fact, and replaying it would not reproduce state. It is not the thing to store.
- Most of the data is not history. Subscriptions and episodes are refreshed from a feed that is the source of truth for them. Playlists and settings are definitions the user edits.
- What is history is listening: play, pause, seek, speed change, finish, marked played. Today only the latest result survives, as `playback_status` and `playback_position_secs` on the episode row.
- `PlayHistory` is already a deferred entity in [[DATA_MODEL]], described as a continuous event log.

## Decision

*Proposed, not decided.* Keep the state tables as the authoritative model for the library, and add one append-only **listening log** in the same SQLite file.

- The log records facts: what happened, to which episode, on which device, at what wall time. It is written by the core as a storage effect, in the same transaction as the state change it explains (position, played status), so the two cannot drift apart.
- The state tables are not rebuilt from the log. The log is the record for statistics and for sync of listening facts; the tables are the record for what the library looks like.
- Log **segments**, not ticks: one entry per stretch of listening (started at, stopped at, speed, why it stopped), plus discrete events (marked played, marked unplayed). A pause count comes from the stop reasons.
- Playlists, settings and subscriptions are not event-sourced. When sync is designed they sync as state (last writer wins per field, with tombstones for deletes).

Full event sourcing is not chosen: it would replace schema migrations with permanent event versioning, and most of the data has no history worth keeping.

## Before the schema is frozen as 1.0

The log table itself can be added later as an ordinary append-only migration. What is hard to change later is identity and time:

1. **Cross-device identity for subscriptions and episodes.** `subscriptions.id` and `episodes.id` are random UUIDs minted on the device that first sees the feed (`feed_parser.rs`), so they differ between devices. The natural keys that agree across devices are `feed_url` and `(feed_url, feed_guid)`. Log entries and synced state must refer to those, or the ids must be derived from them. #needs-decision
2. **A device id**, generated once and stored. Nothing has one yet.
3. **An event id and timestamp convention**: a time-sortable unique id per entry (UUIDv7 or ULID) for dedup and ordering, plus the device's wall clock.
4. **Tombstones** for anything that will sync, since a hard delete cannot be merged into another device. Unsubscribe and delete-playlist are the cases.
5. **Episode identity when the feed edits an episode.** A derived guid ([[ADR-0038 A missing guid is replaced by an id derived from the enclosure URL and title]]) changes when the title or enclosure changes, which makes a new row and orphans its history. Decide whether the log tolerates that.

## Consequences

- Statistics ([[US-0145 Track listening]] and the stories drafted with this ADR) need only the log.
- The open question in [[sync-playback]] (shared or per-device playhead) becomes a question about how to read the log: "latest segment on any device" or "latest segment on this device". Both are views over the same data.
- The log grows without bound. Compaction (roll old segments into per-day or per-episode totals) can be added later, but sync needs it coordinated across devices.
- The log is the most sensitive data the app stores. Where it is allowed to sync, and whether the listener can pause or erase it, need deciding before it is built (see the privacy stories).
- Open: whether to keep the log complete enough to rebuild the state tables from it. This ADR says no; revisit if a rebuild would be wanted as a safety net.
