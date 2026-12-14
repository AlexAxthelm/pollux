---
type: decision
status: draft
feature:
  - "[[player]]"
  - "[[playlists-playback]]"
  - "[[subscription-delisted-episodes]]"
related:
  - "[[ADR-0011 Playback errors pause playback and retry on play]]"
  - "[[ADR-0023 An episode is marked removed only after 48 hours of continuous absence]]"
  - "[[ADR-0046 Queued episodes play before the active playlist resumes]]"
  - "[[ADR-0049 Playback moves on to whatever follows the finished episode in the re-resolved playlist]]"
  - "[[ADR-0059 A show moves on through its implicit playlist, played episodes included]]"
  - "[[ADR-0064 An episode that has left its feed is marked removed separately from its download state]]"
  - "[[US-0262 Skip episodes whose audio is gone when moving on]]"
---
# Moving on skips an episode whose audio is not available

## Context

When an episode ends, playback moves on to whatever follows it: the next queued episode, else the next one in the playlist or the show ([[ADR-0046 Queued episodes play before the active playlist resumes]], [[ADR-0049 Playback moves on to whatever follows the finished episode in the re-resolved playlist]], [[ADR-0059 A show moves on through its implicit playlist, played episodes included]]). [[ADR-0011 Playback errors pause playback and retry on play]] covers a **playback failure**: playback that was under way, or that the listener asked for, failing. It pauses with a banner, and pressing play retries.

Audio that is **not available** when the app tries to start an episode (not downloaded yet, not on the server, not there any more) is not a playback failure. It is a fact about the episode. When the app picked that episode on its own, nobody is there to press play, so pausing is the wrong response ([[US-0262 Skip episodes whose audio is gone when moving on]]). A removed episode may still be on the server ([[ADR-0064 An episode that has left its feed is marked removed separately from its download state]]), so "removed" is not what decides whether to skip. Whether the audio is there is.

## Decision

*Reopened as a draft after review.* #needs-decision The traversal that makes moving on terminate, availability independent of feed membership, the retry transitions, local-file failure under [[ADR-0003 Streaming starts at once and swaps to the download]], a simpler first version, and the list badge are open: items 8 to 13 in [[BASELINE_CHECKLIST]]. The text below is as it was accepted and is not to be built from until they are settled.

- **Not available: retry, then move on.** When moving on by itself and the next episode's audio is not available, the app moves on to what follows, and it keeps trying the skipped episode on later passes. This holds for every move-on the app makes by itself: from the queue, a playlist or a show.
- **A limit on skips in a row, which the listener can set.** After that many episodes skipped in a row, playback pauses with a message: "Several episodes couldn't be played in a row". The setting is an advanced one, in the settings cascade ([[settings-cascade]]), with a default of about five. Zero means no limit. The message offers recovery steps (see below).
- **A skipped episode is left as it was.** It is not marked played and keeps its place in the list. The player says what was skipped, for example "Skipped 2 episodes that couldn't be played". It is tried again the next time the list is resolved, so an episode that can be fetched later is fetched later.
- **Unreachable is not unavailable.** A request that fails because the audio cannot be reached right now (offline, a timeout, a server error, a refused login, the audio session held by another app) does not mean the audio is gone. It is not skipped: it ends in [[ADR-0011 Playback errors pause playback and retry on play]]'s pause and banner, so a moment without signal does not run through a whole playlist.
- **An episode the listener starts** keeps [[ADR-0011 Playback errors pause playback and retry on play]]: if its audio is not available, playback pauses with the banner and pressing play retries.
- **Gone is marked.** If the audio is gone (the server says the file does not exist, 404 or 410; a local file is missing; or it cannot be decoded) while the feed **still lists the episode**, the episode is marked **unavailable**. This is separate from *removed from feed* ([[ADR-0064 An episode that has left its feed is marked removed separately from its download state]]): one says the feed no longer lists it, the other says the feed lists it but its audio cannot be fetched. An episode can be both. One answer is not enough, as with [[ADR-0023 An episode is marked removed only after 48 hours of continuous absence]]: the first "gone" answer starts a clock, and the mark is set when a later answer, at least 48 hours of the app's own time later, is still "gone". The period is the same 48 hours as for a feed, so a feed and an episode are treated alike. A local file that is missing could be answered sooner, since the file will not come back on its own, but it is held to the same period. One rule is simpler, and a file can be missing for a moment while it is being replaced.
- **Recovery steps from the message.** The message offers what the listener can try, which depends on what failed:
  - **Try again:** retries the episodes just skipped, ignoring the daily limit on an unavailable episode.
  - **Check the connection:** shown when the failures were unreachable and not gone.
  - **Download or refresh the show:** a refresh may bring a new enclosure URL, which clears the mark.
  - **Open the episode:** for an episode the listener can see is unavailable, where it can be tried by hand, removed from the list, or marked played.
  - **Continue anyway:** raises the limit for this run and resumes moving on.
- **The mark is cleared** by a successful fetch or stream, and when a refresh changes the episode's enclosure URL, since that may be a new file.
- **An unavailable episode is skipped without trying** when moving on, and tried again at most once a day, when the listener plays or downloads it, or when its enclosure URL changes.
- **[[US-0262 Skip episodes whose audio is gone when moving on]] is a specific case.** An episode its feed has removed and that is not downloaded is tried like any other. If the server still has it, it plays. Once its audio is found to be gone it is marked and then skipped.

## Consequences

- This amends [[ADR-0011 Playback errors pause playback and retry on play]], which carries a note pointing here. Its decision stands for playback failures.
- Storage is a nullable `audio_unavailable_at` time on the episode, plus a storage-only column for the clock. Both are an additive migration, not part of the 1.0 baseline ([[ADR-0062 Logged and synced data is keyed by identities that agree across devices]]). The mark is per device, because each device fetches for itself.
- The shell's report of a failure has to say which kind it is, gone or unreachable, so the core can decide. Today it reports one failure ([[ADR-0001 Engine events carry a session id]]).
- The advance in `playlist_advance.rs` needs a path for "the episode it started cannot play" and a count of skips in a row.
- The word "unavailable" is now taken, which is why the list wording in [[ADR-0064 An episode that has left its feed is marked removed separately from its download state]] uses "Unavailable" for both removed and gone-audio episodes and keeps the reasons on the episode page.
- Nothing is built yet.
