---
type: feature
status: accepted
priority: MVP
area: player
parent: "[[player]]"
depends:
  - "[[player]]"
  - "[[episode]]"
  - "[[settings]]"
---
# Playback progress and resume

How Pollux remembers where the listener is, decides when an episode is finished,
and brings playback back after the app closes.

## Resume position

If the user leaves and comes back, playback resumes approximately where they left
off. A small rewind on resume (e.g. 3-5s) is acceptable and common practice for
context overlap. The user can disable that behavior (see `settings.md`).

Today the rewind is 3s on any resume after a pause, on cold-start restore, and when
resuming a saved position (clamped at 0), and was hard-coded; the rewind is now a setting (see [[settings]]).

## Saving position

Position is written at most every 10s while playing, and on pause, seek,
backgrounding, switching episode, and end. Per-second ticks are transient.

## When an episode counts as played

Played is decided when the listener *leaves* an episode, never as a side effect of
saving progress: when the engine reaches the end or when they start another episode, while within **15s** of the end (never more than a quarter
of a short episode). The episode becomes played, its position resets to 0, and the
player goes inactive. The 15s will become a user setting
([[US-0155 Set played threshold]]).

A pause near the end does not finish the episode: it stays in progress with its place and its playlist context, and play resumes it ([[ADR-0052 Pausing near the end does not mark an episode played]]). *As built.* An episode is marked played when it ends (or the listener scrubs to the very end), or when they start another within the tolerance. Marking played on a pause, and moving on to the next episode, is a considered alternative: [[ADR-0057 Pausing near the end marks the episode played and cues the next one]] (draft).

Saving progress and backgrounding never finish an episode, so listening on through
the last seconds with the screen locked is never cut short. A system pause (a call,
Siri, unplugged headphones) keeps the episode and its place.

## Restore on launch

The active playlist and current position are restored on cold start, so the
mini-player is visible immediately if something was playing when the app closed.

- An episode already marked played is not restored. This includes the wait after a failed advance to the next episode: it is not saved, so a restart leaves the player inactive ([[playlists-playback]]).
- An in-progress episode comes back paused at its place.
- Saving the play context is retried until storage confirms it, up to 5 attempts.
  If it never succeeds, a relaunch may not restore that episode.

## End of episode

At the end of an episode played from a **playlist**, the playlist is resolved again and the
next episode plays ([[playlists-playback]], [[ADR-0049 Playback moves on to whatever follows the finished episode in the re-resolved playlist]]). An episode played from a **show** moves on too, down the show's list in its Episode order
(played episodes included, [[ADR-0028 A subscription is an implicit single-feed playlist]]); when nothing follows it is marked played and
the player goes inactive (the mini-player disappears), as [[ADR-0006 No auto-advance until playlists exist]] (superseded by [[ADR-0059 A show moves on through its implicit playlist, played episodes included]]) once said for every show.

## Unsubscribing from the playing show

The player has to stop and clear if its episode's show is removed. See "Effect on
playback" in [[subscription-unsubscribe]].

## Decisions

- [[ADR-0002 Played is decided when the listener leaves an episode]]
- [[ADR-0005 Position persistence cadence and resume rewind]]
- [[ADR-0006 No auto-advance until playlists exist]]
- [[ADR-0010 The engine's duration beats the feed's]]
- [[ADR-0012 The play context is restored on launch with capped save retries]]

## User stories

```base
views:
  - type: table
    name: User Stories
    filters:
      and:
        - file.hasLink(this.file)
        - type == "user-story"
    order:
      - file.name
      - status
    sort:
      - property: file.name
        direction: ASC
```
