---
type: decision
status: accepted
feature:
  - "[[listening-stats]]"
  - "[[sync-playback]]"
related:
  - "[[ADR-0063 Each device writes its own playheads and reads the others' as state]]"
  - "[[ADR-0062 Logged and synced data is keyed by identities that agree across devices]]"
  - "[[ADR-0040 The database schema is a single baseline until the first release]]"
  - "[[ADR-0002 Played is decided when the listener leaves an episode]]"
  - "[[ADR-0052 Pausing near the end does not mark an episode played]]"
  - "[[ADR-0005 Position persistence cadence and resume rewind]]"
  - "[[ADR-0011 Playback errors pause playback and retry on play]]"
  - "[[ADR-0044 An episode's settings come from the context it is played from]]"
  - "[[ADR-0054 Queued playback adds a queue step at the head of its route]]"
  - "[[ADR-0046 Queued episodes play before the active playlist resumes]]"
  - "[[ADR-0037 Audio files are re-downloaded on each device, not synced]]"
  - "[[US-0145 Track listening]]"
  - "[[US-0269 Pause or erase my listening history]]"
  - "[[US-0271 See other app events in my listening statistics]]"
---
# Listening is recorded as an append-only log of playback segments

## Context

Before the schema is frozen as 1.0 ([[ADR-0040 The database schema is a single baseline until the first release]]), the question was whether the app's data should be event-sourced: events as the canonical store, every table a projection. The motivations are sync, social features and listening statistics ([[listening-stats]]).

What is true today:

- The Crux `Event` is an input to `update()`. It is not a domain fact, and replaying it would not reproduce state. It is not the thing to store.
- Most of the data is not history. Subscriptions and episodes are refreshed from a feed that is the source of truth for them. Playlists and settings are definitions the user edits.
- What is history is listening. Today only the latest result survives, as `playback_status` and `playback_position_secs` on the episode row.

Two reviews of the first draft of this note (and the discussion before them) narrowed it: the log should start with playback and nothing else, and the playhead must not depend on it.

## Decision

Keep the state tables as the authoritative model for the library. Add one append-only table of **playback segments** in the same SQLite file, for listening statistics.

**State stays state.** Playback position, playback status and flags stay on the episode row. The log is never read to resume an episode, to decide what is played, or to show another device's playhead. Playheads and shared marks are state of their own ([[ADR-0063 Each device writes its own playheads and reads the others' as state]], [[ADR-0065 Played and starred are shared state on the episode row, with pending marks for episodes not yet seen]]). The "listening events" that [[ADR-0054 Queued playback adds a queue step at the head of its route]] and [[listening-stats]] mention are these playback segments. The log is for statistics.

**A segment is one continuous stretch of listening to one episode.** It closes, and a new one opens if playback continues, when:

- playback pauses or stops, with a reason;
- the episode reaches its end, or another episode starts;
- the playback speed changes, or the silence-trimming setting does, so a segment has one speed and one trimming setting;
- the listener seeks or skips, since a jump is not listening;
- the route changes (for example a queued episode starts, which adds the Queue step).

A resume rewind ([[ADR-0005 Position persistence cadence and resume rewind]]) is not a jump: the next segment simply starts at the rewound position.

**Reasons.** The reason a segment ended is one of: `paused` (by the listener), `seek`, `skip` (forward or back), `reached end`, `switched episode`, `speed changed`, `setting changed` (silence trimming), `route changed`, `interrupted` (the system paused it: a call, unplugged headphones, another app), `error` ([[ADR-0011 Playback errors pause playback and retry on play]]) and `app killed`. "Reached end" follows [[GLOSSARY]]'s wording rather than "finished". The list is open; keep user pauses and system pauses apart so pause counts mean what they say.

**What a segment records.**

- The episode and show, by the keys that agree across devices ([[ADR-0062 Logged and synced data is keyed by identities that agree across devices]]), plus their titles as they were, so history still reads after the show is removed. There is no foreign key into the state tables. **No feed URL, and no secret, is written to the log**: only the keys.
- The device, the start and end in UTC, and the device's UTC offset at the start, so days and years bucket in the listener's own time.
- The start and end position in episode time, and the speed.
- **Listened time**: the wall time the engine actually played, excluding paused time and buffering. This is measured, not taken from the difference between two positions or two clocks. Content covered is listened time × speed.
- The silence-trimming setting, which holds for the whole segment. Time saved by trimming needs the engine to report the audio it skipped; if it cannot, the saving by trimming is not measurable and [[US-0265 See time saved by speed and silence trimming]] only gets the speed part.
- The route the episode was played from, as it was at the start, with names as they were then. In the log the route has no local ids: a playlist step carries the playlist's id and its source entry's id (both synced with the playlist, and minted once, so they mean the same on every device). A route has no step for the show: the episode's show is the provider at the end and is named by the episode, so the segment's show key covers it. When the episode came from the queue the route has a leading Queue step, and queued-versus-direct is derived from it, with no separate field ([[ADR-0054 Queued playback adds a queue step at the head of its route]]). The origin route, the route without that step, decides which settings applied ([[ADR-0044 An episode's settings come from the context it is played from]]) and is what "by source" statistics group on.
- The reason it ended.

**The open segment lives in `play_context`.** The single-row `play_context` table (already written on the position cadence) gains the columns for the segment in progress: its start, start position, speed, trimming setting, route (with any Queue step), the titles and names as they were at the start, the listened time so far, and the position and time of the last checkpoint. The cadence write updates them with the position, in the same transaction. When the segment closes, one row is inserted into the log and the open columns are cleared. So the log only ever has closed rows, is never updated, and has nothing to say about "open" when it syncs.

**A killed app.** If `play_context` holds an open segment at launch, the app was killed. The segment is closed with the reason `app killed`, using the values persisted at the last checkpoint: its end position and time, and the names saved at the start. The launch time and any refreshed names are not used.

**Short segments.** Every segment is written, however short, so a run of quick skips leaves a skip each in the log. Statistics apply the noise filter where it matters: time totals leave out segments under about 2 seconds of listened time, and counts of pauses, seeks and skips include them all. The threshold is for the statistics, not for writing.

**Played is not recorded twice.** Whether an episode is played stays decided by [[ADR-0002 Played is decided when the listener leaves an episode]] as changed by [[ADR-0052 Pausing near the end does not mark an episode played]]. A segment that `reached end` is a fact about the segment. The segment row and the played status are written in the same transaction as the state change, so they cannot disagree.

**Seeks while paused** make no segment, so a count of seeks from the log misses them. That is accepted for [[US-0267 See counts of my listening actions]].

**Pause, export and erase** ([[US-0269 Pause or erase my listening history]]) are deferred. Nothing in the baseline is needed for them, and because the log feeds statistics only, adding them later touches nothing the app relies on. When they are built, "listening history" means the playback segments and nothing else, and an erase leaves a marker so an offline device cannot upload old rows again.

**Not in this decision.**

- Point events (playlist created, subscription added, episode downloaded, queued, and so on) are not logged. Nothing reads them yet, and each brings a kind list, causes, versioned payloads and its own duplicates when two devices see the same thing. [[US-0271 See other app events in my listening statistics]] is the story that would bring them; write a decision then.
- Syncing state as "last writer wins per field" is not decided here; that belongs to the sync design.
- Full event sourcing is not chosen: it would replace schema migrations with permanent event versioning, and most of the data has no history worth keeping. The log is not meant to rebuild the state tables.

## Consequences

- Statistics for time per show, per device, speed and counts of pauses, skips and seeks come from the log ([[US-0264 See time listened per show in episode time and wall time]] to [[US-0268 See a year in review]]).
- The write on the playback path is one extra column group on a row that is already written every 10s at most, and one insert when a segment closes. Measure it before building.
- The log grows without bound, mostly by segments. Rolling old segments into per-day or per-show totals can be added later.
- The log is the most personal data the app stores. Decide where it may sync before it does.
- The log tables and the `play_context` columns are an ordinary additive migration, so they do not have to exist in the frozen 1.0 baseline (the baseline rule is in [[ADR-0062 Logged and synced data is keyed by identities that agree across devices]]).
