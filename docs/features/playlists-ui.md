---
type: feature
status: accepted
priority: MVP
area: playlists
parent: "[[playlists]]"
depends:
  - "[[playlists]]"
  - "[[episode-ui]]"
---
# Playlists UI

How a playlist is shown. The editor is in [[playlists-editor]]; the episode rows are
described in [[episode-ui]].

## UI

### Full View

*As built* (`PlaylistScreen.swift`; the core side is in [[playlists]], "As built"): a header with the title, one line of numbers ("855 episodes · 298h 53m · 12m ready") and a **play control** that starts the playlist at its first episode, or, when it is the playlist playing, pauses and resumes it. Below it, one row for **every** episode in the list: the loaded ones show the art (the show's if the episode has none), title, show, date and duration, a glyph for its download (or a progress bar while it downloads) and for played or in progress, and a play button that starts that episode by the route of the row, or pauses it if it is the one playing. The row playing from this playlist is highlighted: the core marks each row `is_current` by episode **and** route, so with Deduplicate off, where one episode can be in the list twice, only the copy that was started is highlighted and shows pause, and the play button on the other copy starts that copy. The play control in the header stays on for a playlist that is playing even when its list is empty or being read again (its last episode may just have been marked played and filtered out), so it can still pause, resume or retry a failed move-on. A row whose episode has not loaded yet is a **placeholder of the same height**, redacted, and one that scrolls into view asks the core for its rows, so the list is the right length from the start and nothing shifts (US-0241). Tapping a row opens the episode's page, through its show (so its play and download controls work). Its play button plays the episode from this playlist, by the row's route, as the row's own button does, so the playlist's settings and move-on apply. The page shows a spinner while the show loads, "Try again" with the reason if that read failed, and "This episode is no longer available" only after a read that did not find it. While the playlist page loads there is a spinner; a playlist that could not be loaded says so with "Try again"; an empty one says "This playlist is empty". A "could not be loaded" or "is empty" result of pressing play shows as a banner on the page. The page is refreshed when it is shown again after an episode page is popped, and closed when the stack returns to the library.

*Built since:* the config menu on a user's playlist page, with **Edit** (the editor, [[playlists-editor]]) and **Delete** (confirmed); the convenience playlists have none. *Not built:* more in that menu than Edit and Delete, download actions on a row (they are on the episode's page), the summary numbers swapping on a timer, and tiled art for a playlist.

```
[ Icon / Title ]   [ Summary stats ]   [ ⋮ config ]   (config menu: Edit, Duplicate, Delete; Duplicate is later. A system playlist cannot be edited or deleted, so in the first version it has no config menu)
────────────────────────────────────────────────────
Episode row
Episode row
...
```

Summary stats show:
- Episodes ready to play (downloaded) / total hours ready
- Total episodes / total hours
- (These may transition between each other on a timer)

### Compact View

*As built* (`PlaylistRow.swift`; the numbers come from the core, see [[playlists]], "As built"): the playlist's name and one line, "42 episodes · 18h 30m", with " · 5h 10m ready" added when some of it is downloaded. Until its numbers arrive the line is a redacted placeholder of about the same width, so the row does not change size when they do (US-0241); a row whose numbers could not be worked out says "Couldn't count the episodes" with a warning glyph; a playlist this version cannot read says "Needs a newer version of Pollux" and is not opened. The convenience playlists have a different icon from the user's. The row's accessibility label is the name and its numbers, or why it has none.

For use in menus and selection flows:
- Icon (or tiled album art)
- Playlist title
- Episode count, playtime (ready / total)
- Playlist type indicator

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
