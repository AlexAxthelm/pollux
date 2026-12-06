---
type: decision
status: accepted
feature:
  - "[[player-progress]]"
  - "[[playlists]]"
related:
  - "[[US-0139 Auto play next episode]]"
---
# No auto-advance until playlists exist

*Partly replaced by [[ADR-0049 Playback moves on to whatever follows the finished episode in the re-resolved playlist]]: an episode played from a playlist now moves on when it ends. Playing from a show now advances too, down the show's list in its Episode order ([[ADR-0028 A subscription is an implicit single-feed playlist]]), so nothing of this remains in effect. It still needs a superseding ADR, which is for the user to accept.* #needs-decision

## Context

Only subscription-as-playlist exists in the MVP build, so there is no defined
"next episode" to advance to.

## Decision

At the end of an episode it is marked played and the player goes inactive (the
mini-player disappears). "Next episode" arrives with playlists.

## Consequences

- This is a temporary decision. Supersede it when playlist playback lands
  ([[US-0139 Auto play next episode]]).
