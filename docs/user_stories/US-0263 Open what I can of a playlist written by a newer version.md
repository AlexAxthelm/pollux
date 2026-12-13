---
type: user-story
status: draft
feature:
  - "[[playlists]]"
related:
  - "[[ADR-0055 A playlist with parts this build does not understand is not loaded]]"
---
As a listener whose playlist was written by a newer version of the app
I want this version to read and play what it understands, and let me make a copy that is safe to edit
so that an older version is still useful, and nothing the newer version wrote is lost

Note: [[ADR-0055 A playlist with parts this build does not understand is not loaded]] refuses the whole playlist
for now. Later, the parts this version can read could be used (the unknown ones ignored for display) and the
playlist could be copied, the copy keeping only what this version understands, so the original is never
saved by a version that would drop part of it. Playing it with parts missing can give a different list from the
one the listener built (an unread exclude filter could add episodes), so that needs its own decision. Later work.
