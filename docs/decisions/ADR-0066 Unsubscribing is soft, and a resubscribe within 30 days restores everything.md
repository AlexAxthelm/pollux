---
type: decision
status: accepted
feature:
  - "[[subscription-soft-delete]]"
  - "[[subscription-unsubscribe]]"
related:
  - "[[ADR-0062 Logged and synced data is keyed by identities that agree across devices]]"
  - "[[ADR-0064 An episode that has left its feed is marked removed separately from its download state]]"
  - "[[ADR-0065 Played and starred are shared state on the episode row, with pending marks for episodes not yet seen]]"
  - "[[ADR-0051 Pinned episodes are a per-playlist list that the Manual ordering sort uses]]"
  - "[[ADR-0042 A playlist owns an ordered list of hand-picked episodes as a source]]"
  - "[[ADR-0045 Settings are saved as one JSON document per level]]"
  - "[[US-0099 Undo Subscription]]"
  - "[[US-0100 Remove Subscription]]"
  - "[[US-0161 Stop on unsubscribe]]"
---
# Unsubscribing is soft, and a resubscribe within 30 days restores everything

## Context

[[subscription-soft-delete]] is an accepted feature: unsubscribing keeps the show for 30 days, and resubscribing in that time restores it "as if the unsubscribe never happened". The plain unsubscribe ([[subscription-unsubscribe]]) deletes the show with its episodes, its hand-picked members, pins and source rows, and its settings, in one transaction, and the soft-delete note left open what happens to playlist membership and pins during the grace period.

## Decision

Resubscribing within the grace period restores the show as if the unsubscribe had not happened: its episodes with their played marks, stars and positions, its settings, and its place in playlists, including hand-picked members, source rows and pins, put back where they were.

- **Soft delete marks, it does not remove.** The subscription gets a nullable `deleted_at` time and nothing else is removed. Resubscribing to the same feed (found by the show's key, [[ADR-0062 Logged and synced data is keyed by identities that agree across devices]]) finds that row and clears the mark, instead of adding a subscription.
- **During the 30 days the show counts as absent.** Its episodes are in no playlist, also not through the All shows source, and the hand-picked page and count skip its members. Playback of its episodes stops ([[US-0161 Stop on unsubscribe]]).
- **Its settings, hand-picked members, pins and source rows stay stored without effect**, so settings are kept until the hard delete and no longer removed with the unsubscribe.
- **Pin cleanup leaves alone the pins whose episodes belong to a soft-deleted show.** Cleanup removes a pin when no source provides its episode ([[ADR-0051 Pinned episodes are a per-playlist list that the Manual ordering sort uses]]), so without this, opening a playlist during the grace period would remove pins that a resubscribe is promised to restore.
- **Marks keep arriving.** Played and starred marks for the show's episodes are applied to the kept rows, or held as pending marks, and survive a restore ([[ADR-0065 Played and starred are shared state on the episode row, with pending marks for episodes not yet seen]]).
- **Hard delete** (at 30 days, or "Delete now") drops all of it, and the show's pending marks. A small tombstone is kept: the show's key and the time. A device that was offline through the grace period then cannot bring the show back. A new subscribe carries its own time, and the later of the subscribe and the tombstone wins.
- **Queue entries are dropped at once.** Unsubscribing removes the show's pending queue entries ([[ADR-0046 Queued episodes play before the active playlist resumes]]), and a resubscribe does not bring them back. Someone who unsubscribes means to be done with the show, and can queue an episode again if they change their mind. Unlike playlist membership, a queue entry is a short-lived intention and not part of the show's arrangement, so there is nothing to protect. A queue anchor that the show supplied is cleaned up in the same step.
- The unsubscribe confirmation says that playlists stop using the show now, and that it comes back if the listener resubscribes in time. Queued episodes of the show are removed and are not restored.

## Consequences

- The cascading delete from a subscription to its episodes stays, but it is used only by the hard delete.
- **The unsubscribe that exists today is a hard delete.** `deleteSubscription` removes the subscription (and with it its episodes), its settings, and every playlist source that points at it, in one transaction, because a source cannot be a foreign key (`playlist_sources.source_id` depends on `kind`). A soft delete cannot use that path: it only sets `deleted_at`, and the settings and source rows stay. The hard delete at 30 days is the existing path.
- `deleted_at` is also the sync tombstone while the show is kept; the permanent tombstone replaces it after the hard delete.
- The feature's rule that files lose their protection on soft delete holds for ordinary downloads, but not for archive copies ([[ADR-0064 An episode that has left its feed is marked removed separately from its download state]]): they keep it through the grace period.
- Not built yet.
