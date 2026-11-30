---
type: decision
status: draft
feature:
  - "[[sync]]"
  - "[[listening-stats]]"
related:
  - "[[ADR-0055 Listening is recorded as an append-only log of playback segments]]"
  - "[[ADR-0038 A missing guid is replaced by an id derived from the enclosure URL and title]]"
  - "[[ADR-0039 Duplicate guids collapse to the first occurrence before storage]]"
  - "[[ADR-0040 The database schema is a single baseline until the first release]]"
---
# Logged and synced data is keyed by identities that agree across devices

## Context

Anything that is logged or synced is created on one device and read on another. Today `subscriptions.id` and `episodes.id` are random UUIDs minted by the device that first parses the feed (`feed_parser.rs`), so the same show has a different id on each device. Resubscribing to a show on the same device mints a new id too, which would split that show's history in two. This is not only a sync problem.

What the schema already has: `subscriptions.feed_url` is unique, and an episode is unique on `(subscription_id, feed_guid)`, where `feed_guid` is the feed's `<guid>` or, when it is missing, an id derived from the enclosure URL and title ([[ADR-0038 A missing guid is replaced by an id derived from the enclosure URL and title]]). Those natural keys already agree across devices.

## Decision

*Proposed, not decided.*

**Keys.**

- A show is identified, outside the device, by its feed URL. An episode is identified by the feed URL and its `feed_guid`. The local UUID stays as the local row id for foreign keys and is never written to the log or synced.
- The playback-segment log ([[ADR-0055 Listening is recorded as an append-only log of playback segments]]) refers to shows and episodes by these keys. Resubscribing then rejoins the history.
- A feed that moves to a new URL becomes a different show under this rule. The Podcasting 2.0 `podcast:guid` tag is a more stable key where a feed has one. Which to use, or both, is open. #needs-decision
- Playlists need no special rule: a user playlist is created on one device and synced as an object, so a UUID minted once is enough. System playlists keep their fixed ids.

**Device id.** Generated once on first launch and stored in the database, with a name the listener can edit. Every log row carries the device id. The Device entity in [[DATA_MODEL]] gets defined when sync is, but the id has to exist before the first log row.

**Row ids and time.** A log row has a time-sortable unique id (UUIDv7 or ULID), so a row that arrives twice is stored once. Times are UTC, with the offset recorded where days matter. Device clocks are not trusted to agree: ids give an approximate order, and the row's own start and end times are what statistics use.

**Deletes.** Anything that syncs and can be deleted (an unsubscribe, a deleted playlist) leaves a tombstone: what was deleted, when, and by which device. For a subscription the soft-delete time is the tombstone ([[subscription-soft-delete]]). Erasing listening history is deferred; when it is built it will need its own marker.

## Consequences

- With the log narrowed to playback segments, the frozen 1.0 baseline does not have to change for this: the natural keys are already there, and the log tables, device table and tombstones are additive migrations. The device id and the key choice should be settled before the log is built, not before 1.0.
- The same episode edited by its feed still gets a new id when its guid or, for a guid-less episode, its title changes, and its history and played status stay with the old one ([[ADR-0038 A missing guid is replaced by an id derived from the enclosure URL and title]] accepts this). Keeping them together would need an alias from the old key to the new, which is not decided here. [[US-0267 Keep my listening history when an episode is edited in its feed]] depends on it.
- Two devices that subscribe to the same feed independently end up with two rows that agree on the key, so sync merges them by it instead of creating a duplicate show.
