---
type: user-story
status: accepted
feature:
  - "[[playlists-playback]]"
  - "[[player]]"
related:
  - "[[ADR-0009 Next and previous track are disabled on the lock screen]]"
  - "[[ADR-0049 Playback moves on to whatever follows the finished episode in the re-resolved playlist]]"
---
As a listener
I want to move to the next or the previous episode of a playlist by hand
so that I can skip an episode I do not want without waiting for it to end

Notes (later, not specified further):

- Not in the first version: only automatic advance exists, and the lock screen keeps its skip buttons ([[ADR-0009 Next and previous track are disabled on the lock screen]]).
- A manual Next would work like an automatic advance (the playlist is resolved again and the episode after the current one plays). Leaving the current episode follows the usual completion rule, below: it is not marked played unless it was near the end.
- A Previous needs a play history, because played episodes drop out of a playlist's list. That is its own piece of work.
- Until then there is no skip. Marking the playing episode as played does not stop it: the audio keeps playing, and the listener has to scrub to the end or let it finish. What marking it played does is keep the playlist going, so the next episode plays when it ends ([[ADR-0049 Playback moves on to whatever follows the finished episode in the re-resolved playlist]]). If the app restarts before it finishes, the episode is not restored, because a played episode is not ([[ADR-0012 The play context is restored on launch with capped save retries]]). Kept as decided for the first version.
- **Settled: Next near the end of an episode also marks it played.** A manual Next follows the completion rule, not an exception to it: the rule marks an episode played when the listener starts something else within the played tolerance ([[ADR-0002 Played is decided when the listener leaves an episode]]), and moving to the next episode is leaving. Further from the end, Next saves the place and does not mark it played, as starting another episode does today. As at a natural end, the list is resolved just before the episode is marked played ([[ADR-0049 Playback moves on to whatever follows the finished episode in the re-resolved playlist]]), so what follows the current episode is read with it still in its place.
