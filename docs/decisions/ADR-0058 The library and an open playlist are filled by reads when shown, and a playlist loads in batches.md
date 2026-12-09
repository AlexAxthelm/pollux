---
type: decision
status: accepted
feature:
  - "[[playlists-ui]]"
  - "[[library]]"
  - "[[playlists]]"
related:
  - "[[ADR-0056 A playlist is resolved from a fresh read of the episodes it needs]]"
  - "[[ADR-0053 Resolution is bounded by the work it does, and playlists have no episode limit]]"
  - "[[US-0238 The app opens straight into the library without a loading screen]]"
  - "[[US-0241 The screen does not shift as data loads]]"
---
# The library and an open playlist are filled by reads when shown, and a playlist loads in batches

## Context

The library's playlist rows show an episode count and a playtime, and the playlist view lists episodes. Both need playlists resolved, and [[ADR-0056 A playlist is resolved from a fresh read of the episodes it needs]] chose a read for each resolution, with no index of all episodes. A playlist can also be very long ([[ADR-0053 Resolution is bounded by the work it does, and playlists have no episode limit]]: "lists are shown and played lazily"), and the screens must not jump as data arrives ([[US-0241 The screen does not shift as data loads]]) or show a loading screen ([[US-0238 The app opens straight into the library without a loading screen]]).

## Decision

- **The library's playlist rows are filled when the library is shown, and after a refresh.** The shell sends one event when the library appears. The core reads once, for the shows every playlist reaches together (every show, if any playlist has an All shows source), resolves each playlist from that one answer, and fills in each row's count and playtime (ready, meaning downloaded, and total). Until a row's numbers are ready it shows a placeholder of the same size, and a playlist that fails to resolve shows a small error state on its row. The playlist list itself (names, which exist) loads together with the shows, so the list does not grow after it appears. **More triggers can be added later**, such as a playback status change or a download change, as the need shows; they would send the same event.
- **An open playlist shows its rows in batches.** The core resolves the whole playlist and keeps the resolved list, so the total is known at once. It exposes the rows in batches, read as full episodes for just that window: the first batch (about 100 rows) comes first so the view appears quickly, then further batches are loaded in the background shortly after, and as the shell scrolls towards rows that are not loaded yet. Rows not loaded yet are placeholders of the same height, so the scroll extent is right from the start and nothing shifts as they fill in. The batch size, and how far background loading goes before it waits for scrolling, are numbers to tune by measuring.
- **An open playlist is kept true.** While it is open, the core resolves it again when an episode ends or playback moves on, when a feed refresh completes, and when a download changes, so that what is shown matches what would play.
- **Each row carries the route it was reached by**, as an opaque value, so that pressing play on it sends back the exact copy ([[ADR-0056 A playlist is resolved from a fresh read of the episodes it needs]]).

## Consequences

- A row's detail comes from a read of full episodes by id for the window, so the playlist's rows have the same fields as a show's rows.
- The resolver's slim row grows by duration and download status, which the counts need.
- The library list is "loading" until both the shows and the playlists have loaded, as one go ([[US-0241 The screen does not shift as data loads]]); only the numbers inside a playlist row arrive later.
- **Measured when built** (release build): recounting the library's rows for 12 playlists over 100,000 episodes takes about 35 ms in the core. An open page with 1,000 loaded rows builds in about 0.2 ms and serializes to about 440 KB as JSON (an upper bound for the shell's encoding), sent on every render. In the app with 100,000 episodes: the read of every slim row about 0.4 s, encoding it about 0.14 s (8 MB), and the library from shown to every row's numbers about 0.9 s; opening the page over them about 0.9 s. See [[playlists]], "As built".
- Resolving many playlists from one read repeats the resolution but not the read. If that is too slow with a large library, a cached index is the alternative ([[ADR-0056 A playlist is resolved from a fresh read of the episodes it needs]]), a separate decision made with a measurement.
