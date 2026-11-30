---
type: decision
status: draft
feature:
  - "[[sync-playback]]"
  - "[[library-recommendations]]"
  - "[[player-progress]]"
related:
  - "[[ADR-0055 Listening is recorded as an append-only log of playback segments]]"
  - "[[ADR-0056 Logged and synced data is keyed by identities that agree across devices]]"
  - "[[ADR-0059 Played and starred are shared state on the episode row, with placeholders for episodes not yet seen]]"
  - "[[ADR-0002 Played is decided when the listener leaves an episode]]"
  - "[[ADR-0052 Pausing near the end does not mark an episode played]]"
  - "[[US-0088 Sync playback]]"
  - "[[US-0089 Sync per-device state]]"
  - "[[US-0092 Per-device playhead]]"
---
# Each device writes its own playheads and reads the others' as state

## Context

[[sync-playback]] kept three stories side by side with no way to fit them together: [[US-0088 Sync playback]] (position follows me across devices), [[US-0092 Per-device playhead]] (position points at what I last played on this device) and [[US-0089 Sync per-device state]] (see what is playing on each device and choose). The listener's description, for example: listening on an iPad until 45:31, the phone's library home offers "Resume from iPad: episode E, 45:31"; later at the office the laptop offers "Resume from phone", and the iPad's playhead is available too, perhaps under a "more" menu. They want every episode on every device, or at least whichever episode they are looking at, as each device last left it.

The playback-segment log ([[ADR-0055 Listening is recorded as an append-only log of playback segments]]) was considered as the source and set aside: state that the app needs to work should not depend on a log that is a record for statistics, and keeping them apart leaves room to pause or erase the log later without breaking resume.

## Decision

*Proposed, not decided.*

**Each device has its own playhead per episode.** The position on the episode row (and the saved play context) is this device's. Sync never overwrites it, and resuming here never depends on another device.

**Each device publishes its playheads as state.** A table of playheads, one row per (device, episode), keyed by the device id and the episode's keys ([[ADR-0056 Logged and synced data is keyed by identities that agree across devices]]), holding the position, the episode's duration, titles as they were (so a row reads without the episode being known here) and when it was written. A device writes only its own rows, so two devices never conflict and merging is a copy. Rows are written on the position cadence ([[ADR-0005 Position persistence cadence and resume rewind]]); how often they actually travel is for the sync design.

**Pruning.** A playhead row is dropped when its episode is played, and when it has not changed for a long time (proposed: 90 days). #needs-decision

**Tapping "Resume from [device]"** starts the episode here at that position and makes it this device's playhead. It is a start of playback like any other. If this device does not know the episode yet it refreshes the show first; if it is not subscribed to the show the offer is not shown.

**The offer is shown on the library home** for each other device's most recently written playhead, with the rest under a "more" menu, and an episode's page can show each device's playhead for it. An offer is dropped when:

- this device has already played past that point in the same episode;
- the episode is now played, on any device ([[ADR-0059 Played and starred are shared state on the episode row, with placeholders for episodes not yet seen]]);
- the other device's playhead is stale (older than a cutoff, proposed as one day; #needs-decision).

## Consequences

- The `#needs-decision` in [[sync-playback]] is settled by this ADR once accepted. The three stories each describe part of it.
- A new table is added to the baseline or a later migration; the episode row's position column is unchanged. Until sync exists there are no other devices' rows, and nothing here is built.
- A playhead is only as fresh as the last time its device wrote and synced it, so a device that is killed or offline shows a slightly old position.
- Pausing or erasing listening history, if it is ever added ([[US-0266 Pause or erase my listening history]]), does not affect playheads.
