---
type: feature
status: accepted
priority: MVP
area: subscription
parent: "[[subscription]]"
depends:
  - "[[subscription]]"
  - "[[episode]]"
  - "[[subscription-refresh]]"
---
# De-listed episodes

*Status: the marking is implemented; the hiding and toggle below are not.*

When an episode is no longer present in a feed's RSS/Atom/JSONFeed:

- Episode metadata is retained permanently in the local database
- Episode is hidden from the default subscription view
- A "Show unavailable episodes" toggle reveals them
- If the episode audio file is still on device, it remains playable
- Episode is marked with "Removed from feed" status (see `episode.md`)

Permanent metadata retention is intentional — it supports the library model
and keeps the archive complete even as publishers rotate content.

## Marking an episode removed

An episode is marked `RemovedFromFeed` only once it has been **continuously absent
for 48 hours of wall time**; a single absence is not enough, so a truncated or stale
response can't mark a feed removed. Only `NotDownloaded` or `Failed` episodes are
flagged: a downloaded, queued or in-flight episode keeps its state so its file stays
playable. A marked episode that reappears returns to `NotDownloaded`, and a refresh
that returns an empty feed marks nothing. A 304 can flag an episode whose clock has
already run out, but never starts a clock.

The full rules and the reasons are in
[[ADR-0023 An episode is marked removed only after 48 hours of continuous absence]].

## Changes decided, not built yet

[[ADR-0064 An episode that has left its feed is marked removed separately from its download state]] (accepted) changes the marking above. Until it is built, the app behaves as described in the section above.

- Removal is its own field (`removed_from_feed_at`) and leaves the download state, so any episode can be marked removed, including a downloaded, queued or downloading one.
- A removed episode can be tried for download, and a failed attempt becomes `Failed` and stays removed. A download in flight when it is marked finishes.
- A reappearing episode clears the mark and keeps its download state.
- The recorded time is when the feed stopped listing the episode (the first feed version without it), never later than our first miss. The 48-hour rule and its clock are unchanged.
- A downloaded, removed episode is an archive copy, protected from cleanup, including through the grace period of a soft unsubscribe ([[subscription-soft-delete]]).
- Removal is per device and is not synced.

## What the listener sees

*Decided in [[ADR-0064 An episode that has left its feed is marked removed separately from its download state]] (accepted) and [[ADR-0067 Moving on skips an episode whose audio is not available]] (accepted); not built yet.*

In a list, two markers only, because the listener's question there is whether they can play it:

| State | Row | Episode page |
|---|---|---|
| Removed from its feed, not downloaded | **Unavailable** | "Removed from the feed on 3 March"; "Download" stays, with a note that it may not work |
| In its feed, audio gone for 48 hours | **Unavailable** | "Audio not available since 3 March" |
| Removed and audio gone | **Unavailable** | both lines |
| Removed, downloaded (an **archive copy**) | a quiet glyph, no text | "Archive copy: the feed no longer lists this episode and it may not be downloadable again" |

- The delete and unsubscribe warnings say "archive copy" in words ([[US-0047 Always retain irrecoverable files]]).
- The filter that finds removed episodes ([[US-0063 Access removed episodes]]) is "Removed from feed" and includes archive copies. The toggle stays "Show unavailable episodes".
- The notice ([[US-0064 Removed episodes notice]]) is about removal, with its date.
- Terms are in [[GLOSSARY]]. The glyph and the layout are UI detail to confirm when built.

## Related

- Protection of removed episodes from automatic cleanup: [[storage-protection]]
- Episode status: [[episode]]
- Stored fields (`missing_since`): [[DATA_MODEL]]

## Not yet

The episode list does not yet hide removed episodes or offer the "Show unavailable
episodes" toggle.

*To settle with the hiding toggle:* whether hiding is display only or changes what a playlist can play. If a de-listed episode is hidden from the show's list but still part of its implicit playlist, it can auto-play unseen, and an oldest-first archive may start on a record that no longer plays. Keep the visible list and playback in agreement, or say how they differ ([[playlists]]).

## Decisions

- [[ADR-0023 An episode is marked removed only after 48 hours of continuous absence]]
- [[ADR-0064 An episode that has left its feed is marked removed separately from its download state]] (accepted)
- [[ADR-0067 Moving on skips an episode whose audio is not available]] (accepted)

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
