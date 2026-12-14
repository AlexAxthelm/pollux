---
type: feature
status: accepted
priority: MVP
area: playlists
parent: "[[playlists]]"
depends:
  - "[[playlists]]"
  - "[[player-progress]]"
---
# Playing a playlist

How a playlist plays, and how one becomes the active playlist. The data model is in
[[playlists]].

## Behavior

- Sequential playback through episodes, in playlist order. The playlist is resolved again each time playback moves on, and "next" is what follows the episode that just finished ([[ADR-0049 Playback moves on to whatever follows the finished episode in the re-resolved playlist]]).
    - Alternate behavior (configurable per playlist, default from global): **From the top** plays the first
      episode that is not played in the re-resolved list on advance (and ends if all are played), instead of **Play next**. It is the active
      playlist's own value and does not follow the settings route ([[ADR-0044 An episode's settings come from the context it is played from]])
- No manual Next or Previous in the first version, in the app or on the lock screen; the 30s and 15s skips stay and do not move into another episode ([[ADR-0009 Next and previous track are disabled on the lock screen]]). See [[US-0257 Go to the next or previous episode by hand]].
- Current position tracked (which episode, timestamp within episode)
- Pause and resume supported
- Episodes in a playlist may or may not be downloaded; download status visible
  per episode
- Duplicates are removed by the playlist's Deduplicate filter, which is on by default and
  can be moved or turned off ([[playlists-rules]]). With it off an episode can appear more
  than once, each time with its own settings route ([[ADR-0044 An episode's settings come from the context it is played from]])
- A playlist with no rules applied includes all episodes from its sources

**As built so far:** playing a playlist, or an episode in it, resolves it first and only then replaces the current playback; the failures and the empty playlist behave as below. The play control of the active playlist resumes it (or retries a failed move-on), and an episode already playing is never loaded again when it is chosen from another context. A playlist episode that ends moves on to what follows it, and a failed resolution at that moment is the waiting state described below ([[playlists]], "As built"). **"From the top" is built** (the playlist's `next_episode` setting, set in the editor, else the global one; default Play next): the first episode of the re-resolved list that is not played, every copy of the finished episode counting as played, ending when all are played, and still ending if the finished copy has left the list. Not built: the queue ([[US-0261 See where a playlist will resume after the queue]]), skipping an episode whose audio is gone ([[US-0262 Skip episodes whose audio is gone when moving on]]), a manual Next, and the warning about settings that make a playlist replay ([[US-0254 Be warned about settings that make a playlist replay]]).

**Playlist persistence:** the active playlist persists through fully closing the app, and becomes inactive when playback ends ([[ADR-0029 The active playlist is set by where playback started]]).

## Active playlist

There is one active playlist at a time, set by where in the UI playback started: a playlist page, a show page, or a row in the library. The activation rules, and the first-version gap that pressing play on an inactive row always starts at the first episode, are in [[ADR-0029 The active playlist is set by where playback started]].

**Episode ordering note:** The playlist's list is not dragged into order; episodes are pinned instead, and pinned episodes can be dragged within their group (later). Pinning an episode to the top
or end adds a "Manual ordering" sort to the rules (not MVP;
see [[ADR-0051 Pinned episodes are a per-playlist list that the Manual ordering sort uses]] and [[US-0242 Order a playlist by hand with top and end pools]]).

**Queue:** A separate queue plays before the active playlist resumes, without
changing it or its saved resume anchor. Pending entries retain their origin route;
when one starts, its playback route gains a Queue step at the head. Settings still
come from the origin, and the player shows that origin with a queued badge. The
queue cannot be used as a playlist source. See [[ADR-0046 Queued episodes play before the active playlist resumes]]
and [[ADR-0054 Queued playback adds a queue step at the head of its route]]. *Not built yet.* *As built so far:* the route type exists, with a head-only `Queue` step and `is_queued`, `origin`, `into_queued` and `into_origin`, and resolution returns routes without ever producing a Queue step ([[playlists]], "As built"); nothing plays from a queue yet.

## When playback ends, fails or is restored

These are the operational rules around the active playlist. The choice of the next episode, and what an edit does to the playing episode, are in [[ADR-0049 Playback moves on to whatever follows the finished episode in the re-resolved playlist]].

- **If the active playlist is deleted**, it is the same case as an edit that removes the playing episode ([[ADR-0049 Playback moves on to whatever follows the finished episode in the re-resolved playlist]]): the playing episode finishes with the context it started with, and playback then ends. The queue keeps playing, because it is not part of the playlist ([[ADR-0046 Queued episodes play before the active playlist resumes]]), and playback ends when it empties, since there is no playlist to resume. Other playlists that include the deleted one drop it as a source. The delete confirmation says when the playlist is playing ("It is playing now; it will finish this episode and stop"). The player's "From:" row then keeps the playlist's name as it was when the episode started, and is not tappable ([[player]]).
- **If the app closes and restarts before the playing episode has finished**, the episode is reopened with its stored context (the route and resolved settings), also when its playlist has since been deleted or changed. Restoring an active context restores that context. Once the episode finishes, playback ends as above. An episode that was marked played by hand is not restored, as [[ADR-0012 The play context is restored on launch with capped save retries]] says.
- Pausing near the end of an episode does not finish it; see [[ADR-0052 Pausing near the end does not mark an episode played]].
- **A failed resolution** (the work bound is passed, [[ADR-0053 Resolution is bounded by the work it does, and playlists have no episode limit]], or a storage read fails) is different from an empty playlist, which is valid, and from reaching the end.
  - **Activating a playlist** resolves it first. If it fails, the current playlist keeps playing, the new one shows "This playlist could not be loaded", and nothing is evicted. An empty playlist is valid to have and to view, but it is not activated: pressing play on it leaves the current playback alone and shows "This playlist is empty".
  - **At an advance,** the finished episode is completed as usual (marked played, position reset, saved context cleared, [[ADR-0002 Played is decided when the listener leaves an episode]]). In the running session the player stays on the playlist with the anchor kept in memory, shows "Couldn't load the playlist", and Play retries the resolution, not the episode that finished. This waiting state is **not saved**: if the app restarts first, the player is inactive and nothing is restored. A failure can happen if the library or the rules changed so that the resolution now costs more than the bound, or on a transient read error.
  - **Pause and Play act on what is about to start.** While the retry (or any move-on) reads, the player shows playing, so Pause or an interruption cues the successor instead of starting it, and Play after a Pause during the read takes that back and starts it; the finished episode is never sought or played again. A second Play during a retry does nothing.
  - **The move-on starts from what the listener last asked for:** an episode that ends while playing starts its successor playing, but one finished while paused (a scrub or skip to its end, including a restored paused episode) cues its successor paused.
  - **A start still reading follows the same rule:** pressing play on a playlist is a request for sound, a Pause or an interruption before its episode arrives (even with nothing playing) makes it arrive cued paused, and a Play takes that back; a new request starts afresh. This holds when the episode asked for is the one already playing too: its context changes to the playlist and it stays paused.
  - **A restore still resumes the stored episode** with its stored context, as it does when its playlist has been deleted. The rule above applies when that episode finishes.
  - **The library's compact rows** show their counts as each resolution completes, without a loading screen ([[US-0238 The app opens straight into the library without a loading screen]]), and a playlist that fails shows a small error state on its row.

## Future work

- **Resolve early.** The next episode is resolved when the finished one ends ([[ADR-0049 Playback moves on to whatever follows the finished episode in the re-resolved playlist]], [[ADR-0056 A playlist is resolved from a fresh read of the episodes it needs]]). Resolving in the last seconds and keeping the successor would remove the gap between episodes, at the cost of missing an edit made in those seconds. Not built; revisit if the gap is audible.
- **Library rows.** The rows show their counts as each resolution completes, with no loading screen ([[US-0238 The app opens straight into the library without a loading screen]]), which fits reading for each resolution. Resolving each row with a read of its own would repeat the same shows many times over, so the library should read once for the union of the shows its playlists reach and resolve every row from that one answer. If that is still too slow, a cached slim index is the alternative, with the invalidation cost in ADR-0056.

## Related

- An episode played from a playlist moves on when it ends, as [[ADR-0049 Playback moves on to whatever follows the finished episode in the re-resolved playlist]] says. An episode played from a show moves on too, through the show's implicit playlist ([[ADR-0028 A subscription is an implicit single-feed playlist]]): the show's episodes in its Episode order, with no filters, so **played episodes are in the list** and Play next goes straight down it; From the top takes the first one not played. The show's Next episode setting is used, else the global one. *Played episodes being included is as ADR-0028 says; that default is provisional and to be revisited after user testing, and it is to be settled with Play on a show starting its implicit playlist ([[ADR-0060 A show's move-on may later go through the playlist resolver]])* #needs-decision. ([[ADR-0006 No auto-advance until playlists exist]] is superseded by [[ADR-0059 A show moves on through its implicit playlist, played episodes included]].)
- Playback remembers what it was started from:
  [[ADR-0007 Playback source is separate from the episode's feed]].

## Decisions

- [[ADR-0029 The active playlist is set by where playback started]]
- [[ADR-0049 Playback moves on to whatever follows the finished episode in the re-resolved playlist]]
- [[ADR-0046 Queued episodes play before the active playlist resumes]]
- [[ADR-0042 A playlist owns an ordered list of hand-picked episodes as a source]]
- [[ADR-0051 Pinned episodes are a per-playlist list that the Manual ordering sort uses]]
- [[ADR-0067 Moving on skips an episode whose audio is not available]] (draft)

## Open questions

Reordering by hand is decided in
[[ADR-0051 Pinned episodes are a per-playlist list that the Manual ordering sort uses]]; queueing
in [[ADR-0046 Queued episodes play before the active playlist resumes]].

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
