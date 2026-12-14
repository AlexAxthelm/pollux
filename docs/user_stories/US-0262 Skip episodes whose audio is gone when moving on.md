---
type: user-story
status: accepted
feature:
  - "[[playlists-playback]]"
  - "[[subscription-delisted-episodes]]"
related:
  - "[[ADR-0059 A show moves on through its implicit playlist, played episodes included]]"
  - "[[ADR-0049 Playback moves on to whatever follows the finished episode in the re-resolved playlist]]"
---
As a listener
I want playback to move past an episode that its feed has removed and that I never downloaded
so that it does not stop on something that cannot play

Note: this is a specific case of [[ADR-0067 Moving on skips an episode whose audio is not available]] (draft, reopened): when playback moves on by itself, it skips any episode whose audio is not there. An episode that its feed has removed and that is not downloaded is tried like any other, because the server may still have it ([[ADR-0064 An episode that has left its feed is marked removed separately from its download state]]), and is skipped if the audio is gone. A removed episode that is downloaded can still play, so it stays in the list. This applies to a show's move-on and a playlist's alike. Today neither makes the difference, so the next episode can be one that cannot play.
