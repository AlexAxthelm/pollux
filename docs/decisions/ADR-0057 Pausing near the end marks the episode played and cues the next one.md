---
type: decision
status: rejected
feature:
  - "[[player-progress]]"
  - "[[playlists-playback]]"
related:
  - "[[ADR-0052 Pausing near the end does not mark an episode played]]"
  - "[[ADR-0002 Played is decided when the listener leaves an episode]]"
  - "[[ADR-0049 Playback moves on to whatever follows the finished episode in the re-resolved playlist]]"
  - "[[US-0155 Set played threshold]]"
  - "[[US-0074 Mark as unplayed]]"
---
# Pausing near the end marks the episode played and cues the next one

*Rejected: a considered alternative to [[ADR-0052 Pausing near the end does not mark an episode played]], which stands and is what the player does. The downsides below, above all an accidental pause losing the episode's place with no undo, outweigh the small cost ADR-0052 accepts, and no undo is designed. Kept so the idea and its reasons are not lost; it can be reopened with an undo.*

## Context

[[ADR-0052 Pausing near the end does not mark an episode played]] says a pause in the last seconds saves the place and nothing else. The cost is small: the episode can sit a few seconds from its end, and resuming plays those seconds and then moves on. The idea here is the other reading of a pause in the outro: the listener is done with this episode, so it should count as played and the playlist should move on, without losing the playlist ([[ADR-0002 Played is decided when the listener leaves an episode]] had the first half; it ended playback, which ADR-0052 was written to stop).

## Decision

Not chosen. The shape it would have had:

- An **explicit** pause (the pause button, the lock screen, headphone controls) within the played tolerance of the end marks the episode played, as at its end, and the playlist moves on as it does at an end ([[ADR-0049 Playback moves on to whatever follows the finished episode in the re-resolved playlist]]), with one difference: **the next episode is cued, paused, and not started**, because the listener has just asked for silence.
- System pauses (a call, Siri, unplugged headphones) are unchanged: they keep the episode and its place.

## Downsides, to be weighed before choosing

These all come from one fact: a pause stops being a harmless toggle and changes what is playing.

1. **The episode being looked at disappears.** The listener pauses in the last seconds to read the show notes or the transcript of what they just heard, and the pause swaps the player to the next episode.
2. **An accidental pause cannot be undone.** A tap on a headphone or lock-screen button, 12 seconds from the end, marks the episode played and resets its position to 0. Pressing play starts the next episode, not the last 12 seconds. Getting them back means marking the episode unplayed by hand ([[US-0074 Mark as unplayed]]) and scrubbing from the start.
3. **Pause and play stop being a pair.** Near the end, pause then play no longer returns to the same place, and the player, lock screen and Now Playing display change while paused.
4. **The rule is invisible.** The window is the last 15 seconds ([[US-0155 Set played threshold]]) and nothing shows where it starts: pausing at 16 seconds from the end does nothing, and at 14 it swaps the episode.
5. **Played has side effects.** Played episodes are first in line to be evicted when storage runs low ([[storage-eviction]]), leave "in progress" views, and count as finished in listening history.
6. **A pause can fail.** Moving on resolves the playlist, which can fail, so a pause could end in "Couldn't load the playlist".

Judged by how much is lost with no way back, 1 and 2 matter most; 4 and 5 are moderate; 3 and 6 are minor.

## Ways to soften it

- **An undo.** After a pause-triggered move-on, show "Marked played, Undo" for a few seconds, and keep the old position so that Undo restores it exactly. Fixes 2 and most of 1; needs UI design.
- **Delay it.** Mark played and move on only when the listener leaves the player, or after the pause has lasted a while. Fixes 1 and 2, but the timing is harder to test and to explain.
- **Only for in-app pauses.** Ignore remote pauses from the lock screen and headphones. Cuts accidents, but is inconsistent, since a lock-screen pause is a deliberate pause for many people.
- **A smaller window for pauses only.** Blunt, and it makes 4 worse.

## Consequences

- Without an undo this is the version that bites people; with one, it is a reasonable design. If chosen, it supersedes [[ADR-0052 Pausing near the end does not mark an episode played]] and revisits the pause rule in [[ADR-0002 Played is decided when the listener leaves an episode]].
- Building it is small: `pause` would mark the episode played and run the advance with autoplay off (the advance in `playlist_advance.rs` starts the next episode, so it needs a flag for that), and the undo needs the previous position kept until it expires.
- ADR-0052 is what the player does.
