---
type: decision
status: accepted
feature:
  - "[[playlists-playback]]"
  - "[[player-progress]]"
related:
  - "[[ADR-0006 No auto-advance until playlists exist]]"
  - "[[ADR-0028 A subscription is an implicit single-feed playlist]]"
  - "[[ADR-0044 An episode's settings come from the context it is played from]]"
  - "[[ADR-0049 Playback moves on to whatever follows the finished episode in the re-resolved playlist]]"
  - "[[US-0139 Auto play next episode]]"
---
# A show moves on through its implicit playlist, played episodes included

## Context

[[ADR-0006 No auto-advance until playlists exist]] ended playback when any episode ended, as there was
no defined "next". Playlists now move on ([[ADR-0049 Playback moves on to whatever follows the finished episode in the re-resolved playlist]]),
and [[ADR-0028 A subscription is an implicit single-feed playlist]] already says a show is a playlist with no
filters whose order is its Episode order. Only the move-on itself was missing for shows.

## Decision

An episode played from a show moves on when it ends, as one played from a playlist does:

- The list is the show's episodes in its **Episode order** (a stored setting: a per-show value, else the global
  one, else newest first), with no filters, so **played episodes are in the list**.
- **Play next** takes the episode after the finished one. **From the top** takes the first episode not played,
  the finished one counting as played. The setting is the show's own Next episode, else the global one
  ([[ADR-0044 An episode's settings come from the context it is played from]]).
- Nothing after it, or the finished episode no longer in the show: playback ends. A failed read waits on the
  episode until Play tries again, as for a playlist.

## Consequences

- With the default (newest first, Play next) a show plays backwards through its older episodes, played or not.
  From the top is the way to skip the played ones; a show that should do that can set it itself.
- #needs-decision **Should a show skip played episodes by default?** The default as built (played episodes
  included) is **provisional**, to be revisited after user testing. The mechanism is accepted; the default is not
  final. The listener expects to decide once it has been used in practice. Changing it means a different default for Next episode on shows, not a new mechanism.
  It ties to Play on a show starting the show's implicit playlist ([[ADR-0060 A show's move-on may later go through the playlist resolver]]),
  which would probably leave played episodes out; the two are to be settled together when that is picked up.
- Built as a dedicated path (`show_successor` in `playlist_advance.rs`), not through the playlist resolver.
  Whether it should be is open: [[ADR-0060 A show's move-on may later go through the playlist resolver]].
  An episode removed from its feed is in the list like any other. It plays if its file is downloaded; one that is not downloaded cannot, and [[US-0262 Skip episodes whose audio is gone when moving on]] covers skipping it.
- Supersedes [[ADR-0006 No auto-advance until playlists exist]].
