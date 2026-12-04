---
type: feature
status: accepted
priority: MVP
area: playlists
depends:
  - "[[episode]]"
  - "[[subscription]]"
  - "[[playlists-rules]]"
  - "[[playlists-circular-dependencies]]"
---
# Playlists

Playlists are the primary way users organize and consume episodes in Pollux.

## Parts

- [[playlists-playback]]: playing a playlist, the active playlist, duplicates
- [[playlists-ui]]: the full and compact views
- [[playlists-convenience]]: system playlists and quick options
- [[playlists-rules]]: filters and sorts
- [[playlists-editor]]: creating and editing a playlist
- [[playlists-archive]]: archive binge playlists
- [[playlists-circular-dependencies]]: playlists that include each other
- [[playlists-how-it-works]]: a plain-language guide, a draft for the in-app help

## Data Model

A playlist is fundamentally a **query** over a set of sources, with filters and sorts applied:

```
(sources) → [rules: filters, sorts, deduplicate, in one ordered stack] → ordered episode list
```

**Sources** are shows, other playlists, the All shows source, and (later) the playlist's own hand-picked list; see [[ADR-0027 A playlist is a query over sources]].

**Filters** narrow which episodes are included (see [[playlists-rules]])

**Sorts** define the order of the resulting episodes (see [[playlists-rules]])

MVP scope is set in the MVP slice below; the model is extensible ([[ADR-0027 A playlist is a query over sources]]).

### Subscriptions as Implicit Playlists

A feed subscription behaves as an implicit single-feed playlist. It responds to
the same play/queue actions as any other playlist. This means playback logic
only needs to understand playlists — not whether the source is a subscription
or a user-created playlist.

## Meta-playlists

A playlist whose sources include other playlists inherits those playlists'
resolved episode lists at playback time. This is the primary mechanism for
building composite listening queues. See [[playlists-archive]].

## Circular Dependencies

See [[playlists-circular-dependencies]].

## MVP slice

The slice is which parts get built first. The milestone is the one in [[ROADMAP]]: create a playlist with rules, play from it, and have it behave as the active playlist.

**In**

- **Sources:** subscriptions and other playlists. The **All shows** source is in, because the All Subscriptions convenience playlist is one; its entry in the editor's picker can follow.
- **Rules:** one stack with include/exclude, drag to reorder and remove, a result count under each rule and a line of helper text on the tie-break order ([[ADR-0047 A playlist's rules are one ordered stack of operations on the list]]). Filters: "First N episodes", "N per source", "Playback status", Deduplicate (on by default, at most one), Title. Sorts: by age, by source. No sorts means source order.
- **Resolution:** loops end by leaving out a playlist already on the path, and a bound on the work stops a runaway ([[playlists-circular-dependencies]]).
- **Playback:** the playlist is the active context, with automatic advance on the re-resolved list, and a playing episode that leaves the list for any reason lets it finish ([[ADR-0049 Playback moves on to whatever follows the finished episode in the re-resolved playlist]]). This replaces [[ADR-0006 No auto-advance until playlists exist]]. The play context carries a `Playlist` source and a route.
- **Convenience playlists:** All Subscriptions, In progress.
- **Editor:** name, Save, Back with an unsaved-changes warning, Sources, Rules, Settings, a preview that matches the playlist view, and the empty state. Delete a playlist.
- **Playlist views:** full and compact ([[playlists-ui]]). Deleting the playlist that is playing lets its current episode finish, then playback ends ([[playlists-playback]]).

**Out (later)**

- The playlist's hand-picked list and everything that depends on it: [[ADR-0042 A playlist owns an ordered list of hand-picked episodes as a source]], Add to playlist, + Episode, [[US-0243 See when a filter hides a hand-picked episode]], [[US-0248 Be warned when an episode I add is hidden by the rules]], [[US-0252 Remove a hand-picked episode from the preview]].
- Pins and Manual ordering ([[ADR-0051 Pinned episodes are a per-playlist list that the Manual ordering sort uses]], [[US-0242 Order a playlist by hand with top and end pools]]).
- The queue ([[ADR-0046 Queued episodes play before the active playlist resumes]], and [[US-0260 Add an episode to the top of the queue]]).
- Undo and redo ([[US-0245 Undo and redo in the playlist editor]]), the preview's details menu and Show excluded ([[US-0246 Choose what the playlist preview shows]], [[US-0247 Preview the rules at any point in the stack]]).
- Loop confirmation in the editor ([[US-0244 Be asked before making a playlist loop]]), the warnings in [[US-0250 Be warned before removing the playing episode from its playlist]] and [[US-0251 See which playlists use a show or playlist before removing it]] (plain deletes and unsubscribes still work, with the ordinary confirmation).
- Duplicate a playlist ([[US-0255 Duplicate a playlist]]), soon after the MVP because it is the way to customise a system playlist.
- Remembering where each playlist and show was left ([[US-0258 Pick up each playlist where I left it]]): in the first version pressing play on one that is not active starts at its first episode ([[ADR-0029 The active playlist is set by where playback started]]). It needs a stored position for each playlist and show, which [[DATA_MODEL]] does not have yet, so it needs a decision when it is built.
- Restoring a deleted playlist ([[US-0256 Restore a deleted playlist from the player]]). Deleting a playlist is a hard delete until soft delete is built ([[subscription-soft-delete]]), and restoring needs the whole definition to be kept, so that is part of the same work.
- The Downloaded convenience playlist (needs the Download status filter), the later filters and sorts in [[playlists-rules]], "From the top", the archive template, import and export, playlist reordering.

**Settings in the slice.** The play context carries the route, and the settings resolver walks it ([[ADR-0044 An episode's settings come from the context it is played from]]). Playlist-level settings are wired up for a minimal set only, such as skip time, and only the active playlist's level is read at first: the route is stored from the start, and the levels of included playlists are read when they are built (adding a layer to the resolver, not changing stored data); the other settings join as they are built on the settings branch. Building the resolver over the route is part of this slice. Settings not yet wired up fall through to the subscription and global levels, as they do today.

## As built

*Resolver, storage and loading.* A pure resolver in `shared/src/playlist_resolver.rs` over the types in `shared/src/domain/playlist.rs`. Playlists are stored and loaded (below), and playback from a playlist, including moving on when an episode ends, is built in the core. The playlist screens in the shell are not.

- **Built:** sources (show, included playlist, All shows); the path cut for loops ([[ADR-0048 Resolution leaves out a playlist already on the path, and the editor asks before a loop is made]]); the work bound, which fails with no partial result ([[ADR-0053 Resolution is bounded by the work it does, and playlists have no episode limit]]); a playlist with no sources is empty ([[ADR-0050 A playlist with no sources is empty]]); all the MVP rules (First N episodes, N per source, Playback status, Deduplicate, Title, Sort by age, Sort by source), each with include or exclude where it has one, as one stack ([[ADR-0047 A playlist's rules are one ordered stack of operations on the list]]).
- **Choices made in the build:** a show's natural order is newest first, undated last, with the episode id as the base tie-break for equal dates; sorts are stable, so a later sort is the primary order. An included playlist that does not exist contributes nothing. Playback status reads the stored mark and the position: in progress is derived (not played, position above zero), and not played includes started episodes. N per source ranks each source by age with a stable sort, so equal dates keep the order the rules above left (the id tie-break is only in a show's own order), and it keeps the list's order. Title is a substring match, ignoring case unless the rule says otherwise. The work bound is a placeholder (5,000,000) until the performance testing ADR-0053 asks for. Each rule is charged the length of the list it works on (at least 1), so a long stack of rules counts, and each source entry and each show under All shows costs 1 even when it adds nothing, so a wide list of empty or skipped sources counts too; sorts really cost more than that, which the performance pass should know. Nesting is also capped at 64 playlists on one path, and past that resolution fails like the work bound does, because the resolver recurses once per level and a long chain would otherwise overflow the stack and crash ([[ADR-0053 Resolution is bounded by the work it does, and playlists have no episode limit]], amendment).
- **Routes.** Resolution returns each episode as an `Occurrence`: the episode and the route it was reached by, from the resolved playlist down to the entry that provided it, as playlist and source-entry ids ([[ADR-0044 An episode's settings come from the context it is played from]]). The route is borrowed from the library while resolving, and `Occurrence::playback_route` makes the owned `PlaybackRoute` that a play context will store. Deduplicate keeps the first occurrence with its route, and the same episode through two entries has two routes. `PlaybackRoute` (`shared/src/domain/route.rs`) has typed steps: a playlist step, or a `Queue` step that is valid only at the head, once ([[ADR-0054 Queued playback adds a queue step at the head of its route]]). Resolution never produces a Queue step and Queue is not a source; queue playback adds it. `is_queued` reads the head, `origin` is the route without it (settings, source statistics and the identity of a copy use the origin), and `into_queued` and `into_origin` add and strip the prefix so it never nests. A stored route with a misplaced Queue step does not load.
- **What routes cost.** Routes are always returned. Measured in release builds on the worst-case library of [[ADR-0053 Resolution is bounded by the work it does, and playlists have no episode limit]] (200 shows of 500 episodes through All shows, so 100,000 episodes), median of four interleaved runs against the same code without routes: 21 ms to 26 ms with dedupe, a sort and First N (+21%); 10 ms to 14 ms with no rules (+39%); ten nested playlists each adding a show, 100 ms to 139 ms for the deepest (+38%). The cost is the allocation of a route per episode per level. Nothing is slow enough to change the design, so routes stay always-on. If it matters later, the cheap fixes are a route with inline capacity (no allocation for shallow routes) or building routes only for the episodes that survive the rules. The tests named `measure_*` in `playlist_resolver.rs` are ignored by default and print the times (`cargo test -p shared --release -- --ignored --nocapture measure_`).
- **For the work bound's number.** A level of nesting over a 100,000-episode list costs about 200,000 units (the included list is charged, and so is each rule over it), so 30 nested levels over that library pass the placeholder bound of 5,000,000 and fail with `WorkBoundExceeded`, while ten fit. That is a contrived library, but the performance pass should know where the placeholder sits.
- **Play context.** `EpisodeSource` has a `Playlist { id }` variant, and the playing episode (`ActivePlayback`) carries its route beside its source. `SavePlayContext` and the loaded `PlayContext` carry the route as JSON; the `play_context` table has a `route_json` column. The route is fixed when the episode starts, is re-sent by the checkpoint retry of a failed save (so a retry cannot drop it), and is restored with the episode. Playing from a show or the library saves an empty route, because nothing is played from a playlist yet. The player's "From:" row names a playlist source by its current name, and tapping it does nothing yet, because there is no playlist page. Deleting a playlist leaves the saved context of its playing episode alone, as [[playlists-playback]] says. Not built yet: the playlist's saved name for the "From:" row once it is deleted, the resolved settings values in the context, and starting playback from a playlist.
- **Reading episodes to resolve.** The core does not hold every show's episodes, so each resolution reads what it needs ([[ADR-0056 A playlist is resolved from a fresh read of the episodes it needs]]). `StorageOperation::ListEpisodesForResolution` returns slim rows (`ResolverEpisode`: id, show, title, release time, status, position) for the given shows, or for every show with `None`, episodes removed from their feed included. The resolver works on those rows, not on `Episode`. `required_shows` walks the playlist graph from a root (a worklist, so a long chain or a loop is no problem) and says which shows to ask for, or all of them if an All shows source is reachable; `Library::from_rows` groups what came back. Nothing calls them yet: the next pieces (starting from a playlist, advancing) do. Whether a de-listed episode can be played from a playlist is still open in [[subscription-delisted-episodes]]; the read does not filter them.
- **The anchor.** `resolve_anchored` takes an optional `Anchor` (the episode and the origin route it was reached by) and holds that one occurrence in place against the playback-status filters, include or exclude, and against nothing else ([[ADR-0049 Playback moves on to whatever follows the finished episode in the re-resolved playlist]], [[ADR-0056 A playlist is resolved from a fresh read of the episodes it needs]]). It matches the exact copy: with Deduplicate off only the copy with the same route is held, and inside an included playlist the walk must have come down by the anchor's own steps. A queue step at the head of the route is left out. An anchor with no route (an episode restored from a route that would not read) cannot name a copy, so it names the episode: the first copy is the one moved on from, and it is held against the status filters wherever it appears. The advance uses the anchor every time (below), which covers the retry after a failed advance. Its other use cases ([[ADR-0049 Playback moves on to whatever follows the finished episode in the re-resolved playlist]]) are not built yet: the playing episode marked played by hand (there is no event for that yet), and a queue that drained since the episode finished. The anchor can lengthen the lists the later rules work on, so an anchored resolution can count slightly more work than a preview of the same playlist ([[ADR-0053 Resolution is bounded by the work it does, and playlists have no episode limit]] says an anchor makes work counts differ).
- **Starting playback from a playlist.** `Event::PlayFromPlaylist { playlist_id, episode_id, route_json }` ([[ADR-0029 The active playlist is set by where playback started]], [[ADR-0056 A playlist is resolved from a fresh read of the episodes it needs]]). `episode_id` is `None` for the playlist's own play control, which starts at the first episode; `route_json` is the route of the row pressed, as the playlist view will give it. The chain is: read the episodes the playlist reaches (`PlaylistEpisodesRead`), resolve, pick the occurrence, read that episode whole (`PlaylistEpisodeFetched`), then start it with source `Playlist` and the occurrence's route (`player::start_episode`, which a show's `PlayEpisode` now shares). Until that last step, whatever was playing is left alone; only then is it settled and replaced. The episode that is already playing is never loaded again, whatever it was playing from: pressing play on it from a playlist or from its show resumes it in place and makes that playlist (by that route) or that show the context it advances from, saving the new context (ADR-0029); only while a move-on is reading or waiting, when it has finished, is it started afresh. The play control of the playlist that is already active resumes it, and after a failed move-on retries it; only a playlist that is not active starts at its first episode. The pick: the exact copy by route if a readable route came with the episode, else the first copy of the episode, else the first episode. Requests are numbered and an answer to any but the latest is dropped. A start of an episode from a show cancels a playlist start still waiting on its reads, so the listener's last explicit choice wins; an automatic move-on does not cancel one, so a playlist the listener just chose still lands after it. The event waits for the launch settings read, like `PlayEpisode`, so the first start uses the saved skip and rewind.
- **When it cannot start,** nothing changes and `LibraryView.playlist_notice` names the playlist and says why, cleared by the next request: "This playlist could not be loaded" (the read failed, the work bound or the nesting limit was passed, or it is a playlist this build cannot read or does not know), "This playlist is empty", and, chosen in the build because the docs do not cover it, "That episode is no longer in this playlist" (the list changed since the view was drawn).
- **Moving on when a playlist episode ends** (`shared/src/playlist_advance.rs`, [[ADR-0049 Playback moves on to whatever follows the finished episode in the re-resolved playlist]], [[ADR-0056 A playlist is resolved from a fresh read of the episodes it needs]]). When the engine reports the end, or the listener scrubs to the very end, the playlist is read and resolved at that moment (`AdvanceEpisodesRead`), the episode that follows the finished one is picked and read whole (`AdvanceEpisodeFetched`), and only then is the finished one marked played and the next started, from the same playlist and by the route it was reached by. The finished episode is matched by episode and route, so with Deduplicate off the copy that was playing decides, and if its entry has been removed playback ends. Nothing following, or a deleted playlist, ends playback as it does for a show. A new start of any kind while the reads are out drops the move-on, and answers are checked against the request number and the episode's load. A pause or a system interruption while the reads are out is honoured: the move-on goes ahead and the successor is cued, paused, at its place (the finished episode is still marked played), and the interruption's end does not start it. Seeking and skipping are ignored while the reads are out. When the successor is another copy of the finished episode (Deduplicate off) it starts again from the top, not from the position it was read with.
- **The anchor at every advance (a build choice).** ADR-0049 describes the anchor as unused at a normal advance. The advance passes the finished episode as the anchor every time. With nothing changed the list is the same, and it is what makes the other cases work without tracking whether they happened: a status filter edited while the episode played still holds it, a retry after a failure finds an episode that is already marked played, and an "in progress" playlist does not lose an episode whose position was last saved before its final stretch.
- **A failed resolution at an advance.** The finished episode is completed as usual (played, position reset, context cleared, engine stopped), but the player stays on it, stopped, showing "Couldn't load the playlist" (`PlayerView.error`), and Play resolves again from the same anchor and does not replay the episode. The wait is in memory only: nothing is saved, backgrounding and scrubbing do nothing to the finished episode, and after a restart the player is inactive. A playlist deleted while it waits ends playback on Play; before the playlists have loaded at launch a missing one is a wait, not an end.
- **Convenience playlists** (`shared/src/domain/system_playlists.rs`, [[playlists-convenience]]). **All subscriptions** (the All shows source, no rules) and **In progress** (All shows, include the in-progress status) are built in code, the same every time, and never stored: `Playlist::to_stored` refuses them. Each has a fixed id in the reserved range (`system:`), and so does its entry (for example `system:all-subscriptions:all-shows`), so a route that names one means the same after a restart. They are real playlists to everything else: they resolve, play, advance, can be a playlist's source, and are found by `find_playlist` beside the user's. The library lists them whether or not storage has answered, because they do not depend on it. `PlaylistSummary.system` is for the shell, which gives them no config menu. Playing from All subscriptions goes down the list, played or not, since it has no filter. Not built: the Downloaded and Random playlists.
- **The numbers on the library's playlist rows** (`shared/src/library_stats.rs`, [[ADR-0058 The library and an open playlist are filled by reads when shown, and a playlist loads in batches]], draft). The shell sends `Event::LibraryShown` when the library appears (and can again after a refresh; more triggers can send it later). The core then sends **one** read for the shows every playlist reaches together (`required_shows_for_all`; with the convenience playlists that is always every show, because their source is All shows), resolves each playlist from that one answer, and fills in `PlaylistSummary.stats`: the episode count, the playtime, and how much of each is ready to play, meaning downloaded (`PlaylistStats`). It counts every occurrence, as the list would play, and an episode with no known duration counts as zero seconds. The read waits until the shows and the playlists have both loaded, because an All shows source takes its episodes from the shows and the user's playlists have to be known, and it goes out when the last of them arrives; a failed playlists read does not hold the convenience rows back. A row is a placeholder (`stats` and `stats_failed` both empty) until its numbers arrive, **keeps its last numbers while it recounts**, and is marked `stats_failed` if its playlist could not be resolved (only that row) or the read failed (every row, and the next showing asks again). An unreadable playlist has no numbers and is not marked failed. Reads are numbered and an answer to any but the latest is dropped. `ResolverEpisode` grew `duration_secs` and `download_status` for this. **Measured:** recounting 12 playlists (the two convenience ones and ten of the user's, some nested) over 100,000 episodes takes about 35 ms in the core (release build, `measure_the_library_recount`). The read itself and moving 100,000 rows across the shell boundary are **not measured yet**, and are the likelier cost: each row is a hundred-odd bytes once encoded, so a few tens of megabytes per recount at that size. Measure it in the app with a large library before adding more triggers.
- **Not built yet:** the Downloaded and Random convenience playlists (they need the Download status filter and the Random sort); saving and deleting playlists from the app (no event does it yet); advancing when an episode played from a show ends (a show is an implicit playlist, [[ADR-0028 A subscription is an implicit single-feed playlist]]; it still ends playback, [[ADR-0006 No auto-advance until playlists exist]]); "From the top"; the queue; the playlist's own view and play control; UI.

**Storage.** `StorageOperation` has `SavePlaylist`, `LoadAllPlaylists` and `DeletePlaylist`. Three tables, in the `v1_initial` baseline ([[ADR-0040 The database schema is a single baseline until the first release]]): `playlists` (id, name), `playlist_sources` (playlist, position, kind, id) and `playlist_rules` (playlist, position, JSON). Saving replaces a playlist's whole definition in one transaction, and the playlist keeps its place in the list. `playlist_sources` rows also have an id of their own: each source is a `PlaylistSourceEntry` (an id plus what it points at), the id is minted by the core when the source is added and saved with the playlist from then on, so a reorder keeps it and removing then adding a source makes a new one. It is unique within its playlist and not across playlists (the key is playlist and id), because a route names both, so duplicating a playlist can keep its entries' ids; `Playlist::to_stored` rejects two entries with the same id in one playlist. This is what a playback route names ([[ADR-0044 An episode's settings come from the context it is played from]], [[ADR-0054 Queued playback adds a queue step at the head of its route]]); Queue is never a source. The rules are one JSON string each, written and read by the core and opaque to the shell, as settings are ([[ADR-0045 Settings are saved as one JSON document per level]]); so a new rule needs no schema change. A source is a kind plus an id, which cannot be a foreign key, so deleting a subscription or a playlist removes the sources that point at it in the same transaction. Deleting a playlist also removes its settings row. A source of a kind the build does not know is not loaded, and the next save of that playlist deletes it (the row is only safe until then). A rule the build cannot parse fails `Playlist::from_stored`. What to do about both is open: [[ADR-0055 A playlist with parts this build does not understand is not edited until it is read in full]] (draft).

**Loading.** `Event::Started` asks storage for every playlist (`LoadAllPlaylists`, a metadata read, safe on a background launch), and `Event::PlaylistsLoaded` puts them in the model (`shared/src/playlists.rs`). The library view lists them (`LibraryView.playlists`, with `playlists_error` when the read failed), alphabetically and case-insensitively like the shows, with the convenience playlists among them (flagged `system`); ordering them by hand is later. A playlist this build cannot read (a rule it does not know) is not in the model as a playlist but is listed with `readable: false`, so it is not silently missing and the shell should not offer to play or edit it ([[ADR-0055 A playlist with parts this build does not understand is not edited until it is read in full]], draft). The library list loads in one go ([[US-0241 The screen does not shift as data loads]]): `LibraryView.loading` stays true until the shows and the playlists have both answered, whether or not the playlists read worked. Not built yet: retrying a failed read, and holding saves until the read has answered, which the editor must do as settings do (US-0235).

## Decisions

- [[ADR-0027 A playlist is a query over sources]]
- [[ADR-0028 A subscription is an implicit single-feed playlist]]
- [[ADR-0053 Resolution is bounded by the work it does, and playlists have no episode limit]]
- [[ADR-0048 Resolution leaves out a playlist already on the path, and the editor asks before a loop is made]]
- [[ADR-0046 Queued episodes play before the active playlist resumes]]
- [[ADR-0042 A playlist owns an ordered list of hand-picked episodes as a source]]
- [[ADR-0051 Pinned episodes are a per-playlist list that the Manual ordering sort uses]]
- [[ADR-0043 Every filter can include or exclude]]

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
