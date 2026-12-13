---
type: decision
status: accepted
feature:
  - "[[playlists]]"
  - "[[playlists-playback]]"
related:
  - "[[ADR-0049 Playback moves on to whatever follows the finished episode in the re-resolved playlist]]"
  - "[[ADR-0053 Resolution is bounded by the work it does, and playlists have no episode limit]]"
  - "[[ADR-0044 An episode's settings come from the context it is played from]]"
  - "[[ADR-0029 The active playlist is set by where playback started]]"
  - "[[ADR-0006 No auto-advance until playlists exist]]"
---
# A playlist is resolved from a fresh read of the episodes it needs

## Context

The core keeps the episodes of only the show on screen (`model.episodes`), and a playlist can reach any show's. Resolving a playlist for playback (activating it, advancing at the end of an episode) needs the episodes of every show it reaches, with their play status. How the core gets them, and when it resolves, had to be chosen before playlist playback could be built.

## Decision

- **Each resolution reads what it needs from storage; the core keeps no index of all episodes.** A resolution asks for the episodes of the shows the playlist graph reaches (every show, if an All shows source is reachable), and resolves on the answer. Nothing has to be kept in step with playback writes, refreshes or status changes, memory stays small, and the data is as fresh as the moment of the read, which is the moment ADR-0049 asks for. The cost is an asynchronous round trip for each resolution, which is acceptable for an advance or an activation. It is not obviously acceptable for the library's row counts, which resolve many playlists; if those need an index, it is a separate decision, made with a measurement.
- **The read returns a slim row, not an `Episode`:** the id, the show, the title, the release time, the playback status and the position. Descriptions and file details are most of an episode, and they would cross the shell boundary for every episode on every resolution. Once the next episode is chosen, playback reads the whole episode by id.
- **The anchor matches the exact occurrence**: the episode and its origin route, as ADR-0049 says, not the episode id alone. With Deduplicate off an id alone can hold the wrong copy in place.
- **Starting playback from a playlist names the occurrence by its route.** The playlist views carry each row's route as an opaque value and the shell sends it back with the play request, so no second resolution is needed to find the copy. A play with no episode (a playlist row) starts at the first episode of a playlist that is not active; for the active playlist it resumes, as [[ADR-0029 The active playlist is set by where playback started]] says.
- **The next episode is resolved when the finished episode ends**, as ADR-0049 says: end event, read, resolve, choose the successor, mark the finished episode played, load the next. The player is "advancing" while the read is out, so a tap in that moment does not race it.

## Consequences

- **Future work: resolve early.** Resolving in the last seconds of an episode and keeping the successor would remove the gap between episodes, at the cost of missing an edit made in those seconds and of departing from "the last moment" in ADR-0049. Not built; revisit if the gap between episodes is audible or measurable.
- **Future work: an index for library rows.** If resolving many playlists for their counts is too slow through reads, a cached slim index is the alternative, with the invalidation cost described above.
- A failed read is a failed resolution, with the behaviour in [[playlists-playback]] ("A failed resolution"): an advance never happens, and an activation does not switch.
- The read does not filter episodes that are removed from the feed. Whether a de-listed episode can be played from a playlist is open in [[subscription-delisted-episodes]]; the resolver sees what the read returns, so the answer belongs in the read or the rules, once decided.
- Plain show playback advances too (a show is an implicit playlist, [[ADR-0028 A subscription is an implicit single-feed playlist]]). It reads the show's episodes with the same `ListEpisodesForResolution` and orders them itself, not through the resolver.
