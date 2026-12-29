---
type: user-story
status: draft
feature:
  - "[[subscription]]"
  - "[[subscription-auth]]"
related:
  - "[[US-0270 Keep my listening history when an episode is edited in its feed]]"
  - "[[ADR-0062 Logged and synced data is keyed by identities that agree across devices]]"
  - "[[ADR-0067 Moving on skips an episode whose audio is not available]]"
  - "[[US-0275 Resume in the matching chapter when the audio differs]]"
---
As a listener who follows a show through more than one feed
I want to link related feeds, such as a public ad-supported one and a private ad-free one, and fall back from one to the other
so that an episode I cannot get from one feed can still be played from the other

Note: deferred, and open-ended on purpose. Deciding that two episodes are "the same" has no natural stopping point: the guids of a public and a private feed usually differ, a dynamic-ad-insertion feed serves different audio under one guid, and the ad-free version is shorter, so a position in seconds does not carry across. Until this is taken up, one feed is one subscription, an episode is its show key and guid, and the app does not try to reconcile versions. The baseline does not need to change for it: it would arrive as a new table of related feeds, each with its own refresh state, and it builds on the key alias in [[US-0270 Keep my listening history when an episode is edited in its feed]]. That alias is a single additive table for identity changes where the audio is the same (a redirect, a rotated token, a guid edit, one show by two URLs: [[ADR-0062 Logged and synced data is keyed by identities that agree across devices]]). This story is for related but different audio, which is a link and not an alias. What it would have to settle: how episodes are matched across feeds (title and date, or a link the listener confirms), how a position carries between versions of different length, and how a fallback fits the skip rules in [[ADR-0067 Moving on skips an episode whose audio is not available]].
