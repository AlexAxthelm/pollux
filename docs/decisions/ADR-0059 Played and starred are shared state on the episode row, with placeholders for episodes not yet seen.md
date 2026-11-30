---
type: decision
status: draft
feature:
  - "[[sync-playback]]"
  - "[[episode]]"
related:
  - "[[ADR-0057 Each device writes its own playheads and reads the others' as state]]"
  - "[[ADR-0056 Logged and synced data is keyed by identities that agree across devices]]"
  - "[[ADR-0002 Played is decided when the listener leaves an episode]]"
  - "[[ADR-0052 Pausing near the end does not mark an episode played]]"
  - "[[US-0060 Mark as played]]"
  - "[[US-0072 Star episodes]]"
  - "[[US-0074 Mark as unplayed]]"
---
# Played and starred are shared state on the episode row, with placeholders for episodes not yet seen

## Context

Whether an episode is played, and whether it is starred, are the listener's own marks and should be the same on every device. Position and download state are not: each device has its own ([[ADR-0057 Each device writes its own playheads and reads the others' as state]], [[ADR-0037 Audio files are re-downloaded on each device, not synced]]). A mark can also reach a device before the device has refreshed that episode's feed.

## Decision

*Proposed, not decided.*

- **Played and starred are shared; the latest change wins.** Each carries the time it last changed: `played_changed_at` and `flagged_changed_at` on the episode row. A change from another device is applied only if it is newer than the row's own. Device clocks can disagree and a tie is broken by device id; that is accepted ([[ADR-0056 Logged and synced data is keyed by identities that agree across devices]]).
- **The episode row stays authoritative for reading.** Nothing replays a log to know whether an episode is played or starred, and the segment log is not involved ([[ADR-0055 Listening is recorded as an append-only log of playback segments]]).
- **Starred stays a single flag for now.** `is_flagged` stays a boolean; other kinds of flag come later, with a table when they do. The eviction effect of a star is decided when eviction is built.
- **In progress stays local.** `playback_status` remains the view on this device, derived with this device's position. Marking an episode played resets the position and clears the offer from other devices ([[ADR-0002 Played is decided when the listener leaves an episode]], [[ADR-0052 Pausing near the end does not mark an episode played]]). A remote "played" for the episode that is playing here is left to the build.
- **A mark for an episode this device has not seen is kept on a placeholder row.** The row is keyed like any episode, by the show and the feed guid, and holds only the mark and its time. When a refresh brings the episode in, the normal upsert fills in the feed's fields and keeps the mark, as it already keeps playback state and flags ([[DATA_MODEL]], "What a refresh preserves"). A placeholder whose episode never arrives is dropped after a while (proposed: 30 days). The show itself must be known here; if it is not, the mark waits in the incoming sync until it is.

## Consequences

- The baseline gains `played_changed_at` and `flagged_changed_at`.
- #needs-decision **A placeholder cannot be a plain episode row today.** `title` and `enclosure_url` are `NOT NULL`, and every list, count, playlist resolution and download would have to skip placeholders, which is easy to forget. Options: a flag on the row, with the not-null columns left empty; relaxing the constraints, which makes the fields optional in the core's `Episode`; or a small separate table of pending marks that the upsert merges, which keeps the episode table strict. The last is the least likely to leak into queries.
- Marks for the same episode on two devices that are subscribed independently merge by key, so no duplicate is made.
- Stars per month and similar statistics are not possible from this; they wait for [[US-0268 See other app events in my listening statistics]].
