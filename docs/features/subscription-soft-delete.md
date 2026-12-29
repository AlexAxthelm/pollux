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

*Exception, not built yet:* an archive copy (a downloaded episode that has left its feed) keeps its protection through the grace period ([[ADR-0064 An episode that has left its feed is marked removed separately from its download state]], accepted).

A "Delete now" button is available for users who want immediate hard deletion.
"Delete now" also immediately removes all associated content files.

## Playlists, hand-picked episodes and pins

What a soft delete keeps, what happens to playlists, hand-picked episodes, pins and settings during the grace period, and what stays after a hard delete are in [[ADR-0066 Unsubscribing is soft, and a resubscribe within 30 days restores everything]]. In short: a resubscribe in time restores everything, pins included, except queue entries, which are dropped at once. *Not built yet; this is for when soft-delete is built.*

- Queue entries for the show's episodes are dropped when the show is unsubscribed, and are not restored by a resubscribe ([[subscription-unsubscribe]]). Someone who unsubscribes can queue an episode again.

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
