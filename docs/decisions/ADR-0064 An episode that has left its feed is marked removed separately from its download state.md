---
type: decision
status: draft
feature:
  - "[[subscription-delisted-episodes]]"
  - "[[storage-protection]]"
related:
  - "[[ADR-0067 Moving on skips an episode whose audio is not available]]"
  - "[[ADR-0023 An episode is marked removed only after 48 hours of continuous absence]]"
  - "[[ADR-0037 Audio files are re-downloaded on each device, not synced]]"
  - "[[ADR-0040 The database schema is a single baseline until the first release]]"
  - "[[US-0047 Always retain irrecoverable files]]"
  - "[[US-0063 Access removed episodes]]"
  - "[[US-0064 Removed episodes notice]]"
  - "[[US-0131 Play missing episode]]"
---
# An episode that has left its feed is marked removed separately from its download state

## Context

[[ADR-0023 An episode is marked removed only after 48 hours of continuous absence]] stores "removed from feed" as one value of the episode's download state (`RemovedFromFeed`), next to `NotDownloaded`, `Downloading` and `Downloaded`. One field cannot say both "the file is on this device" and "the feed no longer lists it", so ADR-0023 flags only episodes that are `NotDownloaded` or `Failed`, and a downloaded episode that has left the feed is never marked.

The listener wants the opposite for downloaded episodes: a downloaded episode that has left the feed is an **archive copy**, the one thing the app cannot get again ([[ADR-0037 Audio files are re-downloaded on each device, not synced]]), and it should be marked as such and protected.

## Decision

*Proposed, not decided.* This amends [[ADR-0023 An episode is marked removed only after 48 hours of continuous absence]].

- **Removal is its own field.** An episode has a nullable `removed_from_feed_at` time (null while it is in the feed). `RemovedFromFeed` is no longer a download state. *Removed* comes from the feed, and *downloaded* comes from the audio file being on the device; the two are decided independently.
- **The time recorded is when the feed stopped listing the episode.** It is the publication time of the first version of the feed that lacks it (the feed's own last-updated date, or the response's `Last-Modified`), never later than the first refresh that missed it, and the time of that refresh when the feed gives none. The marking is unchanged and runs on the app's own clock (below), so a stale response with an old publication date cannot hurry it. To carry the publication time from the first miss to the marking, storage keeps it beside `missing_since` (storage-only, like `missing_since`).
- **Any episode can be marked removed**, including `Downloaded`, `Queued` and `Downloading` ones. The marking rule is otherwise ADR-0023's: a continuous absence of 48 hours of the app's own time, a 304 that finds a clock already run out, nothing marked on an empty or failed response, and the clock restarting if the episode reappears.
- **A removed episode can still be downloaded.** The server may still have the file, so the app tries, and says that it may fail. This replaces ADR-0023's rule that removed episodes cannot be downloaded. A failed attempt becomes `Failed`, stays removed, and can be retried.
- **A download in flight when the episode is marked removed finishes.** If it succeeds the episode is `Downloaded` and removed.
- **A downloaded, removed episode is an archive copy.** It keeps its file and stays playable, appears in the removed list ([[US-0064 Removed episodes notice]], [[US-0063 Access removed episodes]]) and is protected from automatic cleanup ([[US-0047 Always retain irrecoverable files]], [[storage-protection]]). Deleting it by hand warns that it may not be downloadable again.
- **Archive copies keep their protection when the show is unsubscribed.** This includes the grace period of a soft unsubscribe ([[ADR-0066 Unsubscribing is soft, and a resubscribe within 30 days restores everything]]), which otherwise releases a show's files. The unsubscribe confirmation says how many episodes may not be downloadable again, for example "12 episodes, including 3 that are no longer in the feed". "Delete now" asks for the same confirmation.
- **Reappearing** in the feed clears `removed_from_feed_at` and leaves the download state alone. Under ADR-0023 a reappearing episode returned to `NotDownloaded`, which would have discarded a downloaded file's state.
- **Removal is per device.** Each device refreshes its own feeds, so the mark is not synced.
- **Moving on past a removed episode** is covered by [[ADR-0067 Moving on skips an episode whose audio is not available]], of which [[US-0262 Skip episodes whose audio is gone when moving on]] is a specific case: a removed, not-downloaded episode is tried like any other when moving on, and skipped if its audio is gone.
- **What the listener sees.** In a list, two markers: **Unavailable** (cannot be played right now: removed and not downloaded, or [[ADR-0067 Moving on skips an episode whose audio is not available]]'s audio gone) and a quiet **archive copy** glyph (plays, may not be downloadable again). The reason, with its date, is on the episode page: "Removed from the feed on 3 March", "Audio not available since 3 March", or both. The delete and unsubscribe warnings say "archive copy" in words. The filter that finds removed episodes ([[US-0063 Access removed episodes]]) is named "Removed from feed" and includes archive copies. The toggle stays "Show unavailable episodes". The data keeps the two facts apart (`removed_from_feed_at`, `audio_unavailable_at`); only the list vocabulary is merged, because the listener's question in a list is whether they can play it. Terms are in [[GLOSSARY]]. The glyph and the page layout are UI detail to confirm when built.

## Consequences

- The baseline changes: a new column, a storage-only column for the publication time, and a variant removed from the download state. The core's `Episode` gains a removed field. The 48-hour clock (`missing_since`) is unchanged.
- ADR-0023's rules that only `NotDownloaded` or `Failed` episodes are flagged, that a reappearing episode returns to `NotDownloaded`, and that removed episodes cannot be downloaded, no longer hold. The rest of ADR-0023 stands. ADR-0023 carries a note pointing here.
- It amends the soft-delete feature's rule that a soft-deleted show's files lose their protection ([[subscription-soft-delete]]): archive copies keep it.
- The episode list and the "Show unavailable episodes" toggle are still not built ([[subscription-delisted-episodes]]).
