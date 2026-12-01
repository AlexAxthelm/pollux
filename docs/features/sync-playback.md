---
type: feature
status: draft
priority: low
area: sync
parent: "[[sync]]"
depends:
  - "[[sync]]"
  - "[[player]]"
  - "[[subscription]]"
  - "[[library-recommendations]]"
---
# Playback and library sync

> **Not built yet.** Sync is out of scope for MVP and v1.0.

Syncing subscriptions, playback positions and the listening log, and seeing what is
playing on each device. "Continue from other devices" in [[library-recommendations]] depends
on this.

- **Is the playback position shared, or per device?** Settled by [[ADR-0057 Each device writes its own playheads and reads the others' as state]]: per device, with each device's playheads shared as state and the others' shown as "Resume from ..." offers. Played is shared ([[ADR-0059 Played and starred are shared state on the episode row, with pending marks for episodes not yet seen]], draft). The three stories below each describe part of it. Original note:
  [[US-0088 Sync playback]] wants the playback position to sync across devices.
  [[US-0092 Per-device playhead]] wants it to point to what was last played on this
  device. [[US-0089 Sync per-device state]] asks to see what is playing on each device and
  choose. Nothing says how these fit together. All are kept as written.

## User stories

```base
views:
  - type: table
    name: User Stories
    filters:
      and:
        - file.hasLink(this.file)
        - type == "user-story"
    order:
      - file.name
      - status
    sort:
      - property: file.name
        direction: ASC
```
