---
type: user-story
status: draft
feature:
  - "[[player]]"
  - "[[sync-playback]]"
related:
  - "[[US-0088 Sync playback]]"
---
As a user with multiple devices
I want my playback position to point to what I was last listening to on this
device
so that I can resume listening where I was on this device

Note: see [[ADR-0063 Each device writes its own playheads and reads the others' as state]]: this device's playhead is its own and sync does not overwrite it.
