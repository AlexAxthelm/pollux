---
type: user-story
status: draft
feature:
  - "[[listening-stats]]"
  - "[[episode]]"
related:
  - "[[ADR-0038 A missing guid is replaced by an id derived from the enclosure URL and title]]"
  - "[[ADR-0055 Logged and synced data is keyed by identities that agree across devices]]"
---
As a listener
I want my listening history and played status to stay with an episode when its feed edits the title or guid
so that I do not lose it or see the episode twice

Note: not delivered by the proposed log. ADR-0038 accepts a duplicate row when a guid-less episode's title changes, and played status is state, not history. This needs an alias from the old key to the new one, which ADR-0055 leaves open.
