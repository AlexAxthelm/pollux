---
type: user-story
status: draft
feature:
  - "[[playlists-ui]]"
  - "[[playlists-playback]]"
related:
  - "[[US-0152 Queue]]"
  - "[[ADR-0046 Queued episodes play before the active playlist resumes]]"
  - "[[ADR-0049 Playback moves on to whatever follows the finished episode in the re-resolved playlist]]"
  - "[[ADR-0054 Queued playback adds a queue step at the head of its route]]"
---
As a listener
I want the playlist to show a marker where playback will pick up again once the queue has finished
so that I can see what will play next, and why it is not the episode I expected

Notes (later, not specified further; depends on the queue):

- While the queue is playing, the playlist it interrupted has an **anchor**, the episode that was playing when the queue took over ([[ADR-0046 Queued episodes play before the active playlist resumes]]). The playlist view shows a marker at that place, with a message such as "Playback will resume here after the queue is finished". It is only there while an anchor exists: not when nothing is queued, and not for a playlist that is not the active one.
- **Where the marker sits.** Playback resumes with what follows the anchor, not with the anchor itself, so the marker belongs between the anchored episode and the one after it. The anchored episode is usually already played, and a "not played" playlist would normally have dropped it; the view has to resolve the playlist with the anchor held in place, as playback does ([[ADR-0049 Playback moves on to whatever follows the finished episode in the re-resolved playlist]]), or the marker has no row to sit beside and the preview disagrees with what will play.
- It is the playlist-side half of the Up next sheet, which already lists the queue and then "Then from" the playlist ([[US-0152 Queue]]). The marker shows the same place in the playlist's own view.
- **To settle with this story:** what to show when the anchor has left the list (an edit, a refresh), when playback ends once the queue empties ([[ADR-0046 Queued episodes play before the active playlist resumes]]): a different message, or no marker. And whether the marker is also shown in a playlist that includes the active one, and how it reads on a show's page, which is an implicit playlist.
