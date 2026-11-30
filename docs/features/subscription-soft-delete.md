---
type: feature
status: accepted
priority: mid
area: subscription
parent: "[[subscription]]"
depends:
  - "[[subscription]]"
  - "[[storage-eviction]]"
---
# Soft Unsubscribe

## Summary

Unsubscribing is a soft action. The feed is marked inactive and metadata is
retained for 30 days before hard deletion. During the grace period, the user
can resubscribe and have everything restored as if the unsubscribe never
happened (play history, flags, playlist membership, etc).

On soft-delete, content files lose their protection — they are no longer
treated as belonging to an active subscription and become eligible for eviction.
For MVP (no auto-eviction), they are deleted with the subscription.
When eviction is implemented (see `storage-eviction.md`), these
files will be eviction candidates.

A "Delete now" button is available for users who want immediate hard deletion.
"Delete now" also immediately removes all associated content files.

## Playlists, hand-picked episodes and pins

**Decided:** resubscribing within the grace period restores the show as if the unsubscribe had not happened: its episodes with their played marks, stars and positions, its settings, and its place in playlists, including hand-picked members, source rows and pins, put back where they were. *Not built yet; this is for when soft-delete is built.*

- The subscription is marked deleted (a nullable `deleted_at` time on the subscription row, which also serves as the sync tombstone, [[ADR-0056 Logged and synced data is keyed by identities that agree across devices]]) and nothing else is removed. Resubscribing to the same feed finds that row and clears the mark, instead of adding a new subscription.
- During the 30 days the show counts as absent: its episodes are in no playlist (also not through the All shows source), and the hand-picked page and count skip its members. Playback of its episodes stops ([[US-0161 Stop on unsubscribe]]).
- Its hand-picked members, pins, source rows and **settings** stay stored without effect. The planned unsubscribe deletes the settings in the same transaction ([[subscription-unsubscribe]]); with soft delete that moves to the hard delete.
- At hard delete (30 days, or "Delete now") all of it is dropped, as the unsubscribe does today.
- **Pin cleanup leaves alone the pins whose episodes belong to a soft-deleted show.** Cleanup removes a pin when no source provides its episode ([[ADR-0051 Pinned episodes are a per-playlist list that the Manual ordering sort uses]]), so without this, opening a playlist during the grace period would remove pins that the resubscribe is promised to restore.
- The unsubscribe confirmation says that playlists stop using the show now, and that it comes back if the user resubscribes in time.
- *Still to settle:* pending queue entries for the show's episodes ([[subscription-unsubscribe]]), kept or dropped during the grace period.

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
