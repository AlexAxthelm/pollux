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

Note: when an episode ends, moving on passes over an episode that its feed has removed and that is not
downloaded, because it has no audio to play. A removed episode that is downloaded can still play, so it
stays in the list: only an episode that is both removed and not downloaded is skipped. This applies to a show's move-on and a playlist's alike. #needs-decision [[ADR-0064 An episode that has left its feed is marked removed separately from its download state]] (draft) lets a removed episode be tried for download, which this story treats as having no audio. Today neither makes the
difference, so the next episode can be one that cannot play.
