---
type: user-story
status: draft
feature:
  - "[[listening-stats]]"
related:
  - "[[US-0145 Track listening]]"
  - "[[ADR-0061 Listening is recorded as an append-only log of playback segments]]"
---
As a listener
I want my statistics to include other things I do in the app, such as subscribing, downloading, queueing and creating playlists
so that I see the whole picture of how I use it, not just my listening

Note: for later. ADR-0061 deliberately logs playback segments only. This is the story that would justify logging other events, and a decision on their shape, causes and duplicates across devices should come first.
