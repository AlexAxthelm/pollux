---
type: decision
status: accepted
feature:
  - "[[sync]]"
  - "[[listening-stats]]"
related:
  - "[[US-0270 Keep my listening history when an episode is edited in its feed]]"
  - "[[US-0272 Keep my listening history when I unsubscribe and resubscribe]]"
  - "[[ADR-0061 Listening is recorded as an append-only log of playback segments]]"
  - "[[ADR-0038 A missing guid is replaced by an id derived from the enclosure URL and title]]"
  - "[[ADR-0039 Duplicate guids collapse to the first occurrence before storage]]"
  - "[[ADR-0040 The database schema is a single baseline until the first release]]"
---
# Logged and synced data is keyed by identities that agree across devices

## Context

Anything that is logged or synced is created on one device and read on another. Today `subscriptions.id` and `episodes.id` are random UUIDs minted by the device that first parses the feed (`feed_parser.rs`), so the same show has a different id on each device. Resubscribing to a show on the same device mints a new id too, which would split that show's history in two. This is not only a sync problem.

What the schema already has: `subscriptions.feed_url` is unique, and an episode is unique on `(subscription_id, feed_guid)`, where `feed_guid` is the feed's `<guid>` or, when it is missing, an id derived from the enclosure URL and title ([[ADR-0038 A missing guid is replaced by an id derived from the enclosure URL and title]]). Those natural keys already agree across devices.

## Decision

**Keys.**

- A show is identified, outside the device, by its `podcast:guid` when the feed has one, and otherwise by a hash of its normalised feed URL (scheme and host in lower case, no fragment, no trailing slash; the exact rules are written and tested when it is built). An episode is identified by its show's key and its `feed_guid`. The local UUID stays as the local row id for foreign keys and is never written to the log or synced.
- **No feed URL, and no secret, leaves the device.** Private and paid feeds put a per-listener secret in the URL, so the segment log, playhead rows, synced marks and any export carry the key and never the URL. The hash is a fixed, specified cryptographic hash, not the 64-bit hash of [[ADR-0038 A missing guid is replaced by an id derived from the enclosure URL and title]]. An episode guid that is itself a URL is hashed the same way. The local database keeps the real URL.
- The show key is computed once, when the show is first subscribed, and stored on the subscription. It is never recomputed from a later refresh, so a feed that moves to a new URL, or gains or loses a `podcast:guid`, keeps its key. When two keys turn out to name the same audio (a redirect seen from another device, a rotated private-feed token, an edited episode guid, one show subscribed by two URLs), one additive alias table maps the other key to the kept one. It is resolved at read time and the log is never rewritten. It is not built yet and the baseline does not need it. This is the same question as [[US-0270 Keep my listening history when an episode is edited in its feed]]. Related but different audio (a public and a private version) is not an alias: [[US-0274 Link related feeds and versions of an episode]].
- The segment log ([[ADR-0061 Listening is recorded as an append-only log of playback segments]]) refers to shows and episodes by these keys. Resubscribing then rejoins the history.
- A playlist's own id needs no special rule: a user playlist is created on one device and synced as an object, so the UUID minted once is enough (its source entries' ids likewise). System playlists keep their fixed `system:` ids.
- **What a playlist refers to is another matter.** A playlist's source entries, a saved play context's source, a subscription's or playlist's settings level (`scope_id`), the hand-picked members and the pins ([[ADR-0042 A playlist owns an ordered list of hand-picked episodes as a source]], [[ADR-0051 Pinned episodes are a per-playlist list that the Manual ordering sort uses]]) all hold this device's local ids for subscriptions and episodes (`playlist_sources.source_id`, `settings.scope_id`, and so on). When one of these leaves the device, those ids are translated to the show key and the episode key, and translated back on arrival. Nothing is dropped for want of a match:
  - A source entry for a show this device is not subscribed to is kept. It resolves to no episodes and shows as the show, "not subscribed here", under the title it carried. Subscribing later makes it resolve.
  - A pin, a hand-picked member or a per-show setting for a show or episode not present here waits, keyed by show key and episode guid, and applies when it appears, like a pending mark ([[ADR-0065 Played and starred are shared state on the episode row, with pending marks for episodes not yet seen]]).
  - Unsubscribing removes that show's source entries on this device only. The removal is not synced, so unsubscribing on one device does not edit the playlist on another. The entry can arrive again from another device, as a "not subscribed here" row.
  - A subscription row also stores its show key (an additive column), so translating needs no lookup by feed URL.

**Device id.** Generated once on first launch and stored in the database, with a name the listener can edit. Every log row carries the device id. The Device entity in [[DATA_MODEL]] gets defined when sync is, but the id has to exist before the first log row.

**Row ids and time.** A log row has a time-sortable unique id (UUIDv7 or ULID), so a row that arrives twice is stored once. Times are UTC, with the offset recorded where days matter. Device clocks are not trusted to agree: ids give an approximate order, and the row's own start and end times are what statistics use.

**Devices.** A reinstalled app is a new device with a new id. The old one stays in the device list until the listener retires it, or until it has not been seen for a long time (proposed: 90 days); readers then hide its playhead rows, and its statistics stay under its name. Deleting the rows of devices that have disappeared for good (after 180 or 365 days) is future work.

**Deletes.** Anything that syncs and can be deleted (an unsubscribe, a deleted playlist) leaves a tombstone: what was deleted, when, and by which device. For a subscription, the soft-delete time is the tombstone while the show is kept ([[subscription-soft-delete]]). At hard delete the subscription and its data are dropped, but a small tombstone (the show's key and the time) is kept for good, so a device that was offline for longer than the grace period cannot bring the show back. A subscribe, and a resubscribe, carries its time, and the later of the subscribe and the tombstone wins. See [[ADR-0066 Unsubscribing is soft, and a resubscribe within 30 days restores everything]]. Erasing listening history is deferred; when it is built it will need its own marker.

## Consequences

- With the log narrowed to playback segments, the frozen 1.0 baseline does not have to change for this: the natural keys are already there, and the log tables, device table and tombstones are additive migrations. The device id and the key choice should be settled before the log is built, not before 1.0.
- The same episode edited by its feed still gets a new id when its guid or, for a guid-less episode, its title changes, and its history and played status stay with the old one ([[ADR-0038 A missing guid is replaced by an id derived from the enclosure URL and title]] accepts this). Keeping them together would need an alias from the old key to the new, which is not decided here. [[US-0270 Keep my listening history when an episode is edited in its feed]] depends on it.
- Two devices that subscribe to the same feed independently end up with two rows that agree on the key, so sync merges them by it instead of creating a duplicate show.
- **Baseline rule.** Only changes that would be destructive to make later go into the 1.0 baseline: for example the removed-from-feed field and the dropped download state in [[ADR-0064 An episode that has left its feed is marked removed separately from its download state]]. Everything shaped by the log or by sync is an additive migration when its feature is built: the device id and table, the log tables, the playheads table, the changed-at and count columns, pending marks and tombstones.
