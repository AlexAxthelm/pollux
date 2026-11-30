---
type: user-story
status: draft
feature:
  - "[[sync-playback]]"
  - "[[player]]"
related: []
---
As a user with multiple devices
I want my playback position to sync across them
so that I can resume listening on another device

Note: with [[ADR-0057 Each device writes its own playheads and reads the others' as state]] the position does not sync itself; this device offers "Resume from [device]" at the other device's position.
