---
type: decision
status: draft
feature:
  - "[[playlists]]"
  - "[[playlists-editor]]"
related:
  - "[[ADR-0045 Settings are saved as one JSON document per level]]"
  - "[[ADR-0040 The database schema is a single baseline until the first release]]"
  - "[[ADR-0047 A playlist's rules are one ordered stack of operations on the list]]"
---
# A playlist with parts this build does not understand is not edited until it is read in full

*Draft: open for discussion. The title is the leading option, not a settled decision.*

## Context

A build can meet a playlist written by a newer build (after a downgrade, a restore from backup, or, later, sync between devices on different versions). It may contain two things this build cannot read:

- **A rule it does not know.** Rules are stored as one JSON string each ([[playlists]], "Storage"). `Playlist::from_stored` fails when one does not parse, so the whole playlist fails to load.
- **A source of a kind it does not know.** The storage layer leaves such a row in place and does not return it. The playlist then loads without it, and the next save of that playlist deletes the row, because a save replaces every source.

Settings avoid this by keeping unknown keys and writing them back ([[ADR-0045 Settings are saved as one JSON document per level]]). Playlists have nothing like that yet. It only matters after the first release, because until then the database is disposable ([[ADR-0040 The database schema is a single baseline until the first release]]), but the shape of the types should not rule out the answer. Found in review of the first build.

## Options

1. **Lose them quietly.** What the first build does for sources. Simple, and the loss is silent. Not acceptable once there are real users.
2. **Carry the unknown parts through as opaque values.** The core keeps an "unknown" rule or source and writes it back unchanged. Nothing is lost. It costs design work: what resolution does with an unknown part (skip it, or fail?), where it shows in the editor, and what order it keeps. Rules are already opaque strings in storage, so for rules it is mostly a core type; sources need an opaque variant.
3. **Do not edit a playlist that has unknown parts.** It still plays, if the unknown parts can be skipped, and it cannot be saved until the app is updated. Safest for the data; the user is stuck until they update.
4. **Mark the playlist as needing a newer version, and neither play nor edit it.** Clearest message, and the most disruptive for a playlist the user listens to every day.

Resolution is the shared question: a playlist missing a rule it cannot read would resolve to something other than what the user built (an unread exclude filter could add episodes). Skipping unknown rules for playback is therefore not neutral.

## Decision

Not yet decided. The leading option is 3 for editing, with 4 for a playlist whose unknown parts change what it would play, but this needs a look at what the editor can show.

## Consequences

- Until this is decided, the first build loses unknown sources on the next save of a playlist and fails to load a playlist with an unknown rule. Neither is reachable before there is a second build writing the data.
- Source entries have ids of their own ([[ADR-0054 Queued playback adds a queue step at the head of its route]] and ADR-0044 name them in routes), so an opaque source variant in option 2 would carry one too.
- Revisit when sync or import of playlists is built ([[import-export-playlists]]), the first place a second version of the data can arrive, and before the first release.
