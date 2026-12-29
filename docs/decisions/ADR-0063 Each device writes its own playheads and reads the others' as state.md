---
type: decision
status: accepted
feature:
  - "[[sync-playback]]"
  - "[[library-recommendations]]"
  - "[[player-progress]]"
related:
  - "[[ADR-0061 Listening is recorded as an append-only log of playback segments]]"
  - "[[ADR-0062 Logged and synced data is keyed by identities that agree across devices]]"
  - "[[ADR-0068 Audio files are compared by hash, and a stream swaps to its download only when durations agree]]"
  - "[[ADR-0065 Played and starred are shared state on the episode row, with pending marks for episodes not yet seen]]"
  - "[[ADR-0002 Played is decided when the listener leaves an episode]]"
  - "[[ADR-0052 Pausing near the end does not mark an episode played]]"
  - "[[ADR-0029 The active playlist is set by where playback started]]"
  - "[[ADR-0044 An episode's settings come from the context it is played from]]"
  - "[[ADR-0054 Queued playback adds a queue step at the head of its route]]"
  - "[[US-0088 Sync playback]]"
  - "[[US-0089 Sync per-device state]]"
  - "[[US-0092 Per-device playhead]]"
  - "[[US-0273 Dismiss a resume offer]]"
---
# Each device writes its own playheads and reads the others' as state

## Context

[[sync-playback]] kept three stories side by side with no way to fit them together: [[US-0088 Sync playback]] (position follows me across devices), [[US-0092 Per-device playhead]] (position points at what I last played on this device) and [[US-0089 Sync per-device state]] (see what is playing on each device and choose). The listener's description, for example: listening on an iPad until 45:31, the phone's library home offers "Resume from iPad: episode E, 45:31"; later at the office the laptop offers "Resume from phone", and the iPad's playhead is available too, perhaps under a "more" menu. They want every episode on every device, or at least whichever episode they are looking at, as each device last left it.

The playback-segment log ([[ADR-0061 Listening is recorded as an append-only log of playback segments]]) was considered as the source and set aside: state that the app needs to work should not depend on a log that is a record for statistics, and keeping them apart leaves room to pause or erase the log later without breaking resume.

## Decision

**Each device has its own playhead per episode.** The position on the episode row (and the saved play context) is this device's. Sync never overwrites it, and resuming here never depends on another device.

**Each device publishes its playheads as state.** A table of playheads, one row per (device, episode), keyed by the device id and the episode's keys ([[ADR-0062 Logged and synced data is keyed by identities that agree across devices]]), holding the position, the duration and, when this device has the file, the hash of the audio file the position was made against ([[ADR-0068 Audio files are compared by hash, and a stream swaps to its download only when durations agree]]), titles as they were (so a row reads without the episode being known here), the **origin route** the episode was played from, and when it was written. The origin route is the route without any Queue step ([[ADR-0054 Queued playback adds a queue step at the head of its route]]), in the same log form as a playback segment ([[ADR-0061 Listening is recorded as an append-only log of playback segments]]): playlist and source-entry ids that are synced with the playlist, the show's key, and names as they were. A device writes only its own rows, so two devices never conflict and merging is a copy. Rows are written on the position cadence ([[ADR-0005 Position persistence cadence and resume rewind]]); how often they actually travel is for the sync design.

**Freshness.** Each row has a revision number that its device raises on every write. A reader keeps the row with the higher revision, so a row delivered late never replaces a newer one.

**Pruning and hiding.** Only the owning device deletes its rows: when the episode is played, and when a row has not changed for 90 days. Deleting the rows of devices that have disappeared for good (after 180 or 365 days) is future work. Everyone else hides, never deletes: a row is hidden when the episode was marked played after the row was written ([[ADR-0065 Played and starred are shared state on the episode row, with pending marks for episodes not yet seen]]), and when its device has been retired or not seen for a long time ([[ADR-0062 Logged and synced data is keyed by identities that agree across devices]]). An owner that is offline or gone cannot be relied on to prune.

**Tapping "Resume from [device]"** starts the episode here at that position and makes it this device's playhead. It is a start of playback like any other, and it follows the origin route in the row: if every playlist on the route exists here and the episode is in its resolved list, playback starts inside that playlist, with its settings, as if it had been started from it ([[ADR-0029 The active playlist is set by where playback started]], [[ADR-0044 An episode's settings come from the context it is played from]]). Otherwise the episode plays from its show. The queue is not carried. If this device does not know the episode yet it refreshes the show first. If the feed no longer has the episode, the offer is shown as unavailable and does nothing. If this device is not subscribed to the show the offer is not shown.

**An offer is a playhead row from another device.** It shows the episode, where it was played from, the position and its age from the write time, for example "Episode E, from: playlist P, 34:56, 3 days ago". The origin is the playlist, or the show when there was no playlist. Device clocks are trusted: if one is wrong, an offer can be shown or hidden wrongly, and nothing here tries to correct for it.

**Which offers exist.** For another device's row on an episode, compared with this device's own row for the same episode:

1. If the other device wrote it **later** than this device wrote its own (or this device has none), it is a candidate for the library home. Positions do not decide this: if the listener went back on purpose, the later write still wins.
2. If it was written **earlier** but its position is **ahead** of this device's, it is offered under "more" only.
3. If it was written earlier and is not ahead, it is not offered.

An offer is not shown at all when its position is within a few seconds of this device's, or when the episode was marked played after the row was written ([[ADR-0065 Played and starred are shared state on the episode row, with pending marks for episodes not yet seen]]). A row is current for as long as its device has not written a newer one, which is automatic, since a device replaces its own row.

**A position may not line up.** Dynamic ad insertion can serve different audio under one episode, so an offer is labelled "may not line up" when its file differs from this device's, by hash, or by duration when a hash is missing. It still resumes at the position. The rule is in [[ADR-0068 Audio files are compared by hash, and a stream swaps to its download only when durations agree]] (draft).

**Home and "more".** The library home shows one offer: the most recently written candidate from any device. Every other offer, from any device, is under "more", newest first. An episode's page can show each device's playhead for it.

Example: the laptop was at 60:00 yesterday, then the listener restarted the episode on the phone and is at 5:00 now (a rewind). On the phone, the laptop's 60:00 is an older write and ahead, so it is under "more" beside the phone's own place. On the laptop, the phone's 5:00 is the later write and is the home offer. The laptop's own 60:00 is just its own place, shown as it always is, and is not an offer. #needs-decision (how the two places are best shown together is for the UI design)

**Dismissing an offer** is wanted ([[US-0273 Dismiss a resume offer]]); how it works is for the UI design.

## Consequences

- This ADR settles the question in [[sync-playback]] of whether the playhead is shared or per device. The three stories each describe part of it.
- The playheads table is a later migration, added with sync (the baseline rule is in [[ADR-0062 Logged and synced data is keyed by identities that agree across devices]]); the episode row's position column is unchanged. Until sync exists there are no other devices' rows, and nothing here is built.
- A playhead is only as fresh as the last time its device wrote and synced it, so a device that is killed or offline shows a slightly old position.
- This device's own position is on the episode row and in its own playhead row, written in the same transaction. The playhead row exists to be sent to other devices and for the write-time comparison here, so other devices may lag a little behind, which is acceptable.
- Rows are coalesced when they travel; they are not sent every 10 seconds. How is for the sync design.
- An offer for a show this device is not subscribed to is hidden, so [[US-0089 Sync per-device state]] cannot show an episode from such a show.
- [[US-0258 Pick up each playlist where I left it]] (not built) asks for a remembered position per playlist and show. That is a different stored position from a device's playhead for an episode, and whether it is per device or syncs is for when it is built. The offer here uses only the origin route in the playhead row, not a playlist's remembered position.
- Tapping an offer starts playback from the first playlist on the origin route, which becomes the active source ([[ADR-0029 The active playlist is set by where playback started]]).
- Pausing or erasing listening history, if it is ever added ([[US-0269 Pause or erase my listening history]]), does not affect playheads.
