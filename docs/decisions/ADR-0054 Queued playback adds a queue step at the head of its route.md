---
type: decision
status: accepted
feature:
  - "[[playlists-playback]]"
  - "[[player]]"
  - "[[mini-player]]"
  - "[[settings-cascade]]"
  - "[[listening-stats]]"
related:
  - "[[ADR-0044 An episode's settings come from the context it is played from]]"
  - "[[ADR-0046 Queued episodes play before the active playlist resumes]]"
  - "[[ADR-0049 Playback moves on to whatever follows the finished episode in the re-resolved playlist]]"
  - "[[ADR-0029 The active playlist is set by where playback started]]"
  - "[[US-0152 Queue]]"
  - "[[US-0145 Track listening]]"
---
# Queued playback adds a queue step at the head of its route

## Context

The player and listening history need to distinguish a queued play from a direct play while retaining where the episode was queued from. A separate `from_queue` field would repeat information that can live in the playback route. ADR-0044 defines only playlist steps, and ADR-0046 gives a queued episode its origin route without recording the passage through the queue.

## Decision

This supersedes the route definition in [[ADR-0044 An episode's settings come from the context it is played from]] and the started queue entry's route representation in [[ADR-0046 Queued episodes play before the active playlist resumes]]. Their other rules remain in force, including settings precedence, queue ordering, persistence and resume behavior. Their unresolved queue questions remain unresolved.

- **Playback routes have typed steps.** A playlist step still identifies the playlist and its source-entry id. A `Queue` step has neither, occurs at most once, and is valid only at the head. The **origin route** is the playback route with that optional step removed. The origin retains the subscription/provider context as before; direct playback uses the origin route unchanged.
- **Pending entries store only the origin.** Queueing captures the selected occurrence's origin route. Queueing from the queue UI or from a queued episode's player strips any existing queue prefix, so queue steps never nest.
- **Starting a queued entry prepends `Queue`.** When an entry leaves the pending queue and becomes the playing episode, its playback route gains the prefix. The prefix stays with the playing episode and its saved context across restarts; it does not depend on the entry still being pending. A restore uses the saved route without prepending again. Listening events retain that playback route. Whether playback came from the queue is derived from the head, with no separately stored `from_queue` flag.
- **Queue is not a playlist source.** The playlist-source types do not include Queue, and playlist resolution never emits it. The playback-route step is added by queue playback only. The head-only constraint validates the playback route; it does not grant playlists access to the queue.
- **Settings use the origin route.** Queue supplies no settings or source-entry identity and is not a level that can go missing when its entry is consumed. Settings resolution, including checks for missing levels, uses the origin under ADR-0044 and ADR-0046's existing rules: skip missing origin levels when a queued entry starts; freeze the resolved values if a level disappears during playback.
- **Playlist copy identity uses episode plus origin route.** Source-entry ids still distinguish copies under ADR-0049. Removing a queue prefix can identify the original occurrence, but does not turn a queued play into the interrupted playlist's resume anchor. The active source and its separately saved anchor remain unchanged through queued playback. The anchor stores an episode id and its origin route.
- **Next-episode behavior reads the active source explicitly.** It must not infer the active playlist from the first step of the playing episode's route, even after removing Queue: the queued episode may have come from a different playlist. Queue ordering and resumption still follow ADR-0046. This does not settle its open question about queue drain and "From the top".
- **The player shows the origin with a queued badge.** For example, `From: Commute · Queued`; tapping the origin opens Commute, while Up next opens the queue. The origin's saved name and deleted-source navigation rules still apply. The mini-player shows the same origin and queued indication, retaining its existing touch targets. Pending queue rows continue to show their origin in the `from:` line.
- **Listening statistics keep origin and queue provenance.** "By source" groups on the origin source, not the Queue step. "Queued versus direct" derives from the prefix. An explicit grouping by passage through the queue can also use it. Historical routes are recorded with the listening events, not reconstructed from current queue membership or playlist contents.

## Consequences

- Route consumers use shared accessors for the origin route and queue provenance, rather than each interpreting or stripping the first step independently. The exact accessor names and serialization format are for the build.
- Playback records carry one route that supports both source attribution and queue provenance. The active source and resume anchor still have their own roles in playback state.
- For example, a queued play from Commute through News keeps `Queue → Commute → News → provider`; its settings and source grouping use `Commute → News → provider`. Playlist steps retain their source-entry ids even though this example omits them.
- This is a specification change. Queue playback, route storage and listening statistics are not built yet.
