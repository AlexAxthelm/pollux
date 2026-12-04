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

*As built (the core side):* the open playlist's page comes from the core as `PlaylistDetailView`: the title, whether it is a convenience playlist (no config menu), the summary numbers, the total, and the rows loaded so far in batches, with a status for loading, ready, empty and failed. See [[playlists]], "As built". The screen that draws it is not built yet.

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

*As built (the core side):* each row's numbers come from the core as `PlaylistSummary.stats` (episode count, total playtime, and the same for what is ready to play), pending until they arrive and kept while they recount; see [[playlists]], "As built". The screens that draw them are not built yet.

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
