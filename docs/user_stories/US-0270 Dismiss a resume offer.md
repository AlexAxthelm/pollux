---
type: user-story
status: draft
feature:
  - "[[sync-playback]]"
  - "[[library-recommendations]]"
related:
  - "[[US-0088 Sync playback]]"
  - "[[US-0089 Sync per-device state]]"
  - "[[ADR-0057 Each device writes its own playheads and reads the others' as state]]"
---
As a listener with several devices
I want to dismiss a resume offer from another device
so that I am not nudged to resume an episode I have decided to leave

Note: the exact interaction is to be designed later. Open: whether a dismissal lasts until the other device writes a newer playhead for that episode, and whether it applies to the home offer only or also to "more".
