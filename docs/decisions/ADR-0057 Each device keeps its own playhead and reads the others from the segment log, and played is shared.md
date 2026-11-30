---
type: decision
status: draft
feature:
  - "[[sync-playback]]"
  - "[[listening-stats]]"
  - "[[library-recommendations]]"
  - "[[player-progress]]"
related:
  - "[[ADR-0055 Listening is recorded as an append-only log of playback segments]]"
  - "[[ADR-0056 Logged and synced data is keyed by identities that agree across devices]]"
  - "[[ADR-0002 Played is decided when the listener leaves an episode]]"
  - "[[ADR-0052 Pausing near the end does not mark an episode played]]"
  - "[[US-0088 Sync playback]]"
  - "[[US-0089 Sync per-device state]]"
  - "[[US-0092 Per-device playhead]]"
  - "[[US-0266 Pause or erase my listening history]]"
---
# Each device keeps its own playhead and reads the others from the segment log, and played is shared

## Context

[[sync-playback]] kept three stories side by side with no way to fit them together: [[US-0088 Sync playback]] (position follows me across devices), [[US-0092 Per-device playhead]] (position points at what I last played on this device) and [[US-0089 Sync per-device state]] (see what is playing on each device and choose). The listener's description, for example: listening on an iPad until 45:31, the phone's library home offers "Resume from iPad: episode E, 45:31"; later at the office the laptop offers "Resume from phone", and the iPad's playhead is available too, perhaps under a "more" menu.

[[ADR-0055 Listening is recorded as an append-only log of playback segments]] had said the log is never read to resume. That was written to keep pausing or erasing the log from changing behaviour. The listener accepts that erasing history also takes away other devices' playheads, which removes the main reason for the rule.

## Decision

*Proposed, not decided.*

**Each device has its own playhead.** The position on the episode row (and the saved play context) is this device's. Sync never overwrites it. Resuming on this device never depends on the log.

**Other devices' playheads come from the segment log.** A device's playhead for an episode is the end position of that device's most recent segment for it. This covers "the episode I'm looking at, as each device last left it", and the device's current episode is its latest segment overall. No separate playhead table or sync stream is added, and segments are append-only, so merging two devices is a union.

**Tapping "Resume from device"** starts the episode here at that position and makes it this device's playhead. It is a start of playback like any other and writes segments as usual.

**The offer is shown on the library home** for the other devices' current episodes, with the others under a "more" menu, and an episode's page can show each device's playhead. It is dropped when:

- this device has already played past that point in the same episode;
- the episode is now played, on any device;
- the other device's playhead is stale (older than a cutoff, proposed as one day; #needs-decision).

**Played is shared.** Marking an episode played or unplayed, on any device, applies on all of them, the latest change winning. An episode carries when its played state last changed, so two devices can be merged. In progress stays local: it follows this device's position. A played episode's position is reset as in [[ADR-0002 Played is decided when the listener leaves an episode]] and [[ADR-0052 Pausing near the end does not mark an episode played]], and the offer disappears with it. Played is not derived from the log, because marking it by hand writes no segment.

## What this requires of the log

These change [[ADR-0055 Listening is recorded as an append-only log of playback segments]]:

- **A segment is only in the log once closed.** If a device is killed mid-listen, others do not learn its playhead until it relaunches and closes the open segment as `app killed`. If that matters, sync publishes the open segment in `play_context` as a provisional entry that the closed segment replaces.
- **Compaction must keep the latest segment per (device, episode)**, or the playheads are lost. Rolling old segments into totals is only for the rest.
- **Segments under the minimum length are not written**, so a very short listen leaves no playhead. A seek made while paused makes no segment either, so it does not move the playhead others see.
- **Erasing or pausing the log affects other devices' playheads.** That is accepted. Pausing the log stops the playhead from updating for others, so this needs saying where pausing is offered ([[US-0266 Pause or erase my listening history]]).
- A segment already carries the keys, device, end position and time this needs.

## Consequences

- The `#needs-decision` in [[sync-playback]] is settled by this ADR once accepted. The three stories each describe part of it.
- No table is added to the baseline for this. A baseline column for when played last changed is (see [[DATA_MODEL]]); the playback status column stays.
- Until sync exists there are no other devices' playheads, and nothing here is built.
- If playheads must outlive the log (privacy controls that should not break resume, or a log that is trimmed), fall back to one playhead row per device as state. The decision is cheap to reverse because the local playhead does not change.
