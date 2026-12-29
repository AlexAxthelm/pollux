---
type: decision
status: accepted
feature:
  - "[[sync-playback]]"
  - "[[episode]]"
related:
  - "[[ADR-0063 Each device writes its own playheads and reads the others' as state]]"
  - "[[ADR-0062 Logged and synced data is keyed by identities that agree across devices]]"
  - "[[ADR-0002 Played is decided when the listener leaves an episode]]"
  - "[[ADR-0052 Pausing near the end does not mark an episode played]]"
  - "[[ADR-0066 Unsubscribing is soft, and a resubscribe within 30 days restores everything]]"
  - "[[US-0060 Mark as played]]"
  - "[[US-0072 Star episodes]]"
  - "[[US-0074 Mark as unplayed]]"
---
# Played and starred are shared state on the episode row, with pending marks for episodes not yet seen

## Context

Whether an episode is played, and whether it is starred, are the listener's own marks and should be the same on every device. Position and download state are not: each device has its own ([[ADR-0063 Each device writes its own playheads and reads the others' as state]], [[ADR-0037 Audio files are re-downloaded on each device, not synced]]). A mark can also reach a device before the device has refreshed that episode's feed.

## Decision

**Played is a count.** An episode has a `play_count`, a whole number from 0, with the time it last changed and the device that changed it. Played means the count is above 0.

- Reaching the end adds 1, under the conditions of [[ADR-0002 Played is decided when the listener leaves an episode]] as changed by [[ADR-0052 Pausing near the end does not mark an episode played]].
- Marking an unplayed episode played sets the count to 1. Marking a played one played changes nothing.
- Marking an episode unplayed sets the count to 0.
- Playing a played episode again changes nothing. Finishing it again adds 1.

**Starred stays a single flag.** `is_flagged` stays a boolean, with the time it last changed and the device that changed it. Other kinds of flag come later, with a table when they do. The eviction effect of a star is decided when eviction is built.

**The latest change to each field wins**, and the field is compared on its own: played, starred. A change from another device is applied only if it is newer than the row's own. When two times are equal the device id decides, which is why the changing device is kept with each field. Device clocks can disagree; that is accepted ([[ADR-0062 Logged and synced data is keyed by identities that agree across devices]]). The count is replaced as a whole, so two devices that each finish an episode while offline leave a count one short. That is accepted: played stays true, and the count is not an audit.

**The episode row stays authoritative for reading.** Nothing replays a log to know whether an episode is played or starred, and the segment log is not involved ([[ADR-0061 Listening is recorded as an append-only log of playback segments]]).

**Sync never changes this device's position.** A remote played or unplayed leaves `playback_position_secs` alone, and the episode keeps the position and play context this device has for it. Reaching the end on this device resets the position as before.

**The status shown is derived.** An episode is in progress when this device has a position for it, otherwise played when the count is above 0, otherwise unplayed. `playback_status` is no longer the authority for played. So after a remote played, an episode this device had started stays in progress here until it is finished here or marked unplayed.

**Pending marks.** A mark for an episode this device has no row for is kept in a small table of pending marks, keyed by the show and the feed guid ([[ADR-0062 Logged and synced data is keyed by identities that agree across devices]]), holding the same fields as the row: count, star, and for each its time and device. When a refresh brings the episode in, the normal upsert fills in the feed's fields and merges the pending mark into the row (the newer change to each field wins), then deletes the pending entry.

- Pending marks do not expire. A mark is the listener's own record and cannot be fetched again, and an episode may already have left its feed. Rows are small.
- A mark for an episode of a soft-deleted show is applied to its kept row if there is one, and is otherwise pending. It survives a restore ([[ADR-0066 Unsubscribing is soft, and a resubscribe within 30 days restores everything]]).
- Pending marks for a show are dropped when the show is hard-deleted on this device.
- Which shows' marks a device is sent is for the sync design.

## Consequences

- Nothing here goes into the 1.0 baseline. `play_count`, the changed-at and changed-by fields and the pending table are additive migrations when sync is built (the baseline rule is in [[ADR-0062 Logged and synced data is keyed by identities that agree across devices]]). Until then the local app keeps using `playback_status`.
- The playlist resolver and the In progress convenience playlist read the stored `playback_status` (`playlist_resolver.rs`: the Played test and the playback-status rule). When played becomes a count the status they read has to be computed the way this ADR derives it (in progress when this device has a position, otherwise played when the count is above 0), so that a replayed episode is still in progress and a remotely played one is played.
- Replay needs no special case: a played episode that is played again stays played, and the count records another finish.
- Stars per month and similar statistics are not possible from this; they wait for [[US-0271 See other app events in my listening statistics]].
- A remote played does not clear what this device has in progress, which is the cost of not overwriting position. Revisit if that looks wrong in use.
