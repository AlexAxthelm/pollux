---
type: decision
status: draft
feature:
  - "[[subscription-delisted-episodes]]"
  - "[[storage-protection]]"
related:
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

- **Removal is its own field.** An episode has a nullable `removed_from_feed_at` time (null while it is in the feed). `RemovedFromFeed` is no longer a download state, so the field is decided independently of whether the episode is downloaded.
- **Any episode can be marked removed**, including `Downloaded`, `Queued` and `Downloading` ones. The marking rule is otherwise ADR-0023's: a continuous absence of 48 hours, a 304 that finds a clock already run out, nothing marked on an empty or failed response, and the clock restarting if the episode reappears.
- **A downloaded, removed episode is an archive copy.** It keeps its file and stays playable, appears in the removed list ([[US-0064 Removed episodes notice]], [[US-0063 Access removed episodes]]) and is protected from automatic cleanup ([[US-0047 Always retain irrecoverable files]], [[storage-protection]]). Deleting it by hand warns that it cannot be downloaded again.
- **Reappearing** in the feed clears `removed_from_feed_at` and leaves the download state alone. Under ADR-0023 a reappearing episode returned to `NotDownloaded`, which would have discarded a downloaded file's state.
- **Removal is per device.** Each device refreshes its own feeds, so the mark is not synced.

## Consequences

- The baseline changes: a new column, and a variant removed from the download state. The 48-hour clock (`missing_since`) is unchanged.
- ADR-0023's rules that only `NotDownloaded` or `Failed` episodes are flagged, and that a reappearing episode returns to `NotDownloaded`, no longer hold. The rest of ADR-0023 stands. ADR-0023 carries a note pointing here.
- The episode list and the "Show unavailable episodes" toggle are still not built ([[subscription-delisted-episodes]]).
