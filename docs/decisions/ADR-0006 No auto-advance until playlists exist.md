---
type: decision
status: superseded
feature:
  - "[[player-progress]]"
  - "[[playlists]]"
related:
  - "[[US-0139 Auto play next episode]]"
  - "[[ADR-0059 A show moves on through its implicit playlist, played episodes included]]"
---
# No auto-advance until playlists exist

*Superseded by [[ADR-0059 A show moves on through its implicit playlist, played episodes included]] (accepted): playback now moves on from a show as well as from a playlist ([[ADR-0049 Playback moves on to whatever follows the finished episode in the re-resolved playlist]]).*

## Context

Only subscription-as-playlist exists in the MVP build, so there is no defined
"next episode" to advance to.

## Decision

At the end of an episode it is marked played and the player goes inactive (the
mini-player disappears). "Next episode" arrives with playlists.

## Consequences

- This is a temporary decision. Supersede it when playlist playback lands
  ([[US-0139 Auto play next episode]]).
