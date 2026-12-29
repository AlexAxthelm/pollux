---
type: reference
---
# Baseline freeze: open points

A working checklist of what is still open before the schema baseline is frozen
([[ADR-0040 The database schema is a single baseline until the first release]], amended: the freeze is the first
daily-driver install). It collects the findings of three reviews of the listening, sync and
soft-delete ADRs, and of a scan of `iOS/Pollux/DatabaseMigrations.swift` against the
accepted decisions. Take the items in order: later ones depend on earlier ones.

Each item says what to decide. When an item is settled, record the result in the ADR or note
it belongs to, then tick it here and keep the line. Delete this note when the freeze is done.

## Done so far

- Listening, sync and soft-delete ADRs accepted: [[ADR-0061 Listening is recorded as an append-only log of playback segments]], [[ADR-0062 Logged and synced data is keyed by identities that agree across devices]], [[ADR-0063 Each device writes its own playheads and reads the others' as state]], [[ADR-0064 An episode that has left its feed is marked removed separately from its download state]], [[ADR-0065 Played and starred are shared state on the episode row, with pending marks for episodes not yet seen]], [[ADR-0066 Unsubscribing is soft, and a resubscribe within 30 days restores everything]], [[ADR-0067 Moving on skips an episode whose audio is not available]] (reopened as a draft: items 8 to 13).
- List wording for removed, unavailable and archive-copy episodes settled ([[subscription-delisted-episodes]]); item 13 reopens part of it.
- Playlist references (source entries, settings scopes, pins, hand-picked members) translate to keys at the sync boundary and keep unresolved references ([[ADR-0062 Logged and synced data is keyed by identities that agree across devices]]). Local ids stay.
- [[ADR-0040 The database schema is a single baseline until the first release]] amended: freeze at the first daily-driver install.
- Scan of the baseline done. Known baseline changes: `removed_from_feed_at` with its storage-only publication-time column and the dropped `RemovedFromFeed` download state, and `subscriptions.deleted_at`.

## Phase 1: identity (everything else is keyed by it)

- [ ] **1. Sticky show key.** (Same-audio identity changes use one additive alias table, resolved at read time: [[ADR-0062 Logged and synced data is keyed by identities that agree across devices]].) Compute the key once, when the show is first subscribed, and store it. Never recompute it from a later refresh.
  - Settled so far: `show_key TEXT NOT NULL` in the baseline, since no rows exist before the freeze and no default can be a correct key after it. A plain index, not unique: a public and a patron feed of one show can share a `podcast:guid`, and uniqueness is for sync to decide.
  - Still to decide: the hash function, the URL normalisation rules (they cannot change once data is keyed by them), and the `podcast:guid` preference. The parser does not read `podcast:guid` today, so the core's feed parsing needs it before the freeze. Match an incoming key against the stored key, the URL hash and `podcast:guid`, as aliases.
  - Fix [[ADR-0062 Logged and synced data is keyed by identities that agree across devices]]'s wording: a URL move with an unchanged `podcast:guid` keeps the key.
  - Say that soft-delete restore matches on `feed_url` until sync exists.
  - Permanent redirects and rotated tokens: [[feed-parsing]] wants the old URL kept as outdated and the new one as working, and nothing handles a 301 yet. For now this is one rule: the URL is updated on the same subscription, which keeps its key. No alias or related-feeds table in the baseline. Linking feeds and grouping versions of an episode is deferred: [[US-0274 Link related feeds and versions of an episode]].
- [ ] **2. Where feed URLs may travel.** [[ADR-0062 Logged and synced data is keyed by identities that agree across devices]] says no feed URL leaves the device, "any export" included. That blocks OPML export ([[import-export-opml]]) and leaves subscription sync with nothing to fetch ([[US-0086 Sync subscriptions]]).
  - Scope the rule to the log, marks and playheads. Decide separately how subscription sync and exports carry URLs and private-feed credentials.
  - Decide: a product call. Do subscriptions sync with their URLs, or does each device subscribe on its own?
- [ ] **3. Credentials in `feed_url`.** Store the URL without credentials, with credentials in the Keychain keyed by the local id ([[subscription-auth]]). `feed_url` is unique and an identity input, so it is cheaper to settle now. Ties into item 2.

## Phase 2: the rest of the baseline

- [ ] **4. `episodes.first_seen_at`.** New-episode notifications and a "new" marker need it, and it cannot be reconstructed later (`pub_date` is the publisher's). `downloaded_at` is optional and similar (eviction's "oldest first" needs a clock; file modification times could rebuild it). Decide: add both, or only the first.
- [ ] **5. Per-device overrides of synced settings.** [[US-0087 Sync settings]] and [[US-0090 Per-device settings]] disagree ([[sync-settings]]). If a synced setting may differ per device, the settings key `(scope_kind, scope_id)` needs a device dimension, which rebuilds the table. If each setting is declared device-local or synced, no schema change is needed. Decide which. I lean to declared.
- [ ] **6. The already-decided columns.** `removed_from_feed_at`, its publication-time column, and `deleted_at`. [[ADR-0040 The database schema is a single baseline until the first release]] should name `deleted_at` as an additive exception included for convenience.
- [ ] **7. Record the final baseline** in [[DATA_MODEL]] under "Schema baseline", so the code branch has a spec.

## Phase 3: audio unavailable and moving on

`ADR-0067` is a draft again: these are defects in text that was accepted.

- [ ] **8. Traversal.** "From the top" picks the first unplayed episode on each resolution, and a skipped episode stays unplayed in place, so it is picked again. Define a move-on that visits each candidate at most once, say when exclusions reset (and whether an exclusion names an episode or an occurrence when duplicates are on), and say whether a queue entry is consumed or kept. A finite candidate set must terminate even with no skip limit.
- [ ] **9. Availability is independent of feed membership.** The mark currently requires that the feed still lists the episode, then says an episode can be both removed and unavailable, so a removed episode can never be marked. Fix the ADR, [[US-0262 Skip episodes whose audio is gone when moving on]] and the [[GLOSSARY]] entry.
- [ ] **10. Retry transitions.** Define first failure, recovery, confirmed unavailable and next retry. A 404 at hour 0, a success at hour 24 and a 404 at hour 49 must not count as persistent. Say what resets a pending 48-hour clock, where the last retry is stored, how an explicit Play differs from an automatic probe, and whether "once a day" is elapsed time or a calendar day. The "Check the connection" recovery step cannot follow a run of skips, because an unreachable failure pauses on the first one.
- [ ] **11. Local-file failure.** [[ADR-0003 Streaming starts at once and swaps to the download]] falls back to streaming when a local file is bad, so judge availability after that recovery. "Not downloaded yet" is not unavailable. Define behaviour offline and when streaming is not allowed.
- [ ] **12. Simplify the first version.** A fixed skip limit per run, a bounded traversal, explicit retries. Decide whether the cap stays configurable in the settings cascade or starts fixed.
- [ ] **13. The list badge.** "Unavailable" is wrong for a removed episode that still streams. Decide: reserve "Unavailable" for a known failure and use a separate removal indicator, or describe the combined badge as uncertainty. The "Show unavailable episodes" toggle name has the same problem. Touches [[GLOSSARY]], [[ADR-0064 An episode that has left its feed is marked removed separately from its download state]] and [[subscription-delisted-episodes]].

## Phase 4: removal, unsubscribe and archive copies

- [ ] **14. Archive copies against the 30-day hard delete.** [[ADR-0064 An episode that has left its feed is marked removed separately from its download state]] and [[US-0047 Always retain irrecoverable files]] protect them, but the automatic hard delete in [[ADR-0066 Unsubscribing is soft, and a resubscribe within 30 days restores everything]] drops the files, and the only warning was 30 days earlier. Decide: the automatic hard delete keeps archive copies' files, or it asks again.
- [ ] **15. One model of unsubscribe.** [[ADR-0062 Logged and synced data is keyed by identities that agree across devices]] removes source entries at once and locally. [[ADR-0066 Unsubscribing is soft, and a resubscribe within 30 days restores everything]] keeps them until hard delete. Settle that source removal happens only at hard delete. State the tombstone's scope (account-wide or per device), what a received tombstone does to local source entries, and that suppressing a source locally must not export a playlist without it.
- [ ] **16. Removal date.** The recorded time is an inference from a response's publication time, and a stale response can make it wrong. Either call it an estimate, or show "first noticed missing on" with our own observation time. Decide which.

## Phase 5: played, positions and playheads

- [ ] **17. A truth table for Played, Not played and In progress.** Count zero or above against position absent or present, and which predicate "From the top" uses ([[ADR-0065 Played and starred are shared state on the episode row, with pending marks for episodes not yet seen]]). A completed episode writes position `0`, so a non-null position cannot mean in progress. Give "a few seconds" in the offer rule a number.
- [ ] **18. Manual marks on this device** clear this device's position and context. A remote mark leaves the position alone.
- [ ] **19. A remote "played" newer than the local position's write time** counts as played here (hide the position, do not delete it). This reverses part of [[ADR-0065 Played and starred are shared state on the episode row, with pending marks for episodes not yet seen]]'s accepted behaviour. Decide yes or no.
- [ ] **20. Offer hiding** in [[ADR-0063 Each device writes its own playheads and reads the others' as state]] reads "count above 0 and changed after the row". Marking unplayed also moves the changed-at.
- [ ] **21. Playhead revisions across deletion.** If the owner deletes a row and later recreates it, the revision restarts and loses to retained old rows. Updates and deletions need one ordering that survives row removal, for example a device-wide sequence, or a revision-bearing tombstone per device and episode.
- [ ] **22. `play_count` against a played flag.** Nothing reads it except "above 0", it is not an audit, and [[episode]] still describes the old rules. Decide: keep the count (chosen earlier so repeat plays are recorded), or a flag with changed-at and changed-by, taking counts from the log's `reached end` rows.
- [ ] **23. Clock trust.** Add a note in [[ADR-0062 Logged and synced data is keyed by identities that agree across devices]] that merges and offers use device clocks and accept the skew, and that statistics use segment start and end.

## Phase 6: undefined behaviour and cleanups

- [ ] **24. Scrubbing.** Is a drag on the progress slider one seek or many? The log's size and the seek count in [[US-0267 See counts of my listening actions]] depend on it.
- [ ] **25. Stale offers.** Whether an age cap should send old candidates to "more", beside the dismiss in [[US-0273 Dismiss a resume offer]].
- [ ] **26. Write amplification** on the 10-second `play_context` write (titles, route, open-segment values). Measure it before building the log, and consider storing names once.
- [ ] **27. Mark sync as "design for later"** in [[DATA_MODEL]] and [[sync]]. Define the route's log form in one place.
- [ ] **28. Stale wording.** [[ADR-0061 Listening is recorded as an append-only log of playback segments]]'s Context ("before 1.0", "two reviews"), and [[ADR-0064 An episode that has left its feed is marked removed separately from its download state]]'s listener-wording paragraph, which could move to the feature note.
- [ ] **29. Downgrade or restore** into an older build ([[ADR-0055 A playlist with parts this build does not understand is not loaded]]). Verify what GRDB's migrator does with migrations it does not know, and put it in the migration tests.

## Phase 7: code

- [ ] **30. The baseline branch.** Baseline columns (items 1, 4, 6), the `podcast:guid` parse, [[ADR-0064 An episode that has left its feed is marked removed separately from its download state]] in the core and the shell, drop `eraseDatabaseOnSchemaChange`, back up before a migration, and migration tests against populated databases. Decide: one branch, or the removed-from-feed change first.
- [ ] **31. Before building the log.** Verify the engine reports listened time without buffering or skipped silence, and time the extra write.
- [ ] **32. Before building the file hash and the swap check** ([[ADR-0068 Audio files are compared by hash, and a stream swaps to its download only when durations agree]]). Open: the duration tolerance (2 seconds is a starting value); what the swap does when the stream's duration never becomes known (the draft says keep streaming); the time to hash a typical file; whether a hash of the audio frames is needed because some host rewrites ID3 tags. Also test whether two real devices on different networks get the same bytes for a DAI feed, which the first test (one network) could not show.

## Deferred, no action now

- The laptop example in [[ADR-0063 Each device writes its own playheads and reads the others' as state]] (how two places are best shown together; UI design).
- [[US-0269 Pause or erase my listening history]], [[US-0270 Keep my listening history when an episode is edited in its feed]], device retirement, the resume-offer UI ([[US-0273 Dismiss a resume offer]]), US-0258 (per-playlist positions).
- [[US-0274 Link related feeds and versions of an episode]] (public and private feeds of one show, fallback between them, versions of an episode with different audio). Not attempted until it is taken up: one feed is one subscription, and an episode is its show key and guid. Related facts to keep in mind: dynamic ad insertion serves different audio under one guid, so audio identity is not episode identity, and a playhead or bookmark should carry the duration of the file it refers to ([[ADR-0063 Each device writes its own playheads and reads the others' as state]] already does for playheads).
- Dynamic ad insertion, short term: [[ADR-0068 Audio files are compared by hash, and a stream swaps to its download only when durations agree]] (draft). A position carries the hash and duration of the file it was made against, "may not line up" is shown only for files that differ, and a stream swaps to its download only when durations agree. `audio_sha256` and `audio_duration_secs` are additive, so not baseline. Positions and anything derived from audio (bookmarks, chapters, transcripts) are bound to the file they came from. Carrying a position by chapter: [[US-0275 Resume in the matching chapter when the audio differs]] (far future).
- Additive later, no baseline effect: bookmarks (store the duration and enclosure they were made against, for dynamic ad insertion), chapters, transcripts, the queue and anchor, pins, hand-picked lists, episode settings rows, a library `sort_order`, new feed-derived fields (any migration adding them should clear `etag` and `last_modified` to force a refetch), the durable declined-downloads memory ([[ADR-0004 Playback never downloads against the listener's wishes]]), and a changed-at and changed-by on every synced table.
