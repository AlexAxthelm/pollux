---
type: decision
status: draft
feature:
  - "[[sync-playback]]"
  - "[[player-streaming]]"
  - "[[downloads-queue]]"
related:
  - "[[ADR-0003 Streaming starts at once and swaps to the download]]"
  - "[[ADR-0037 Audio files are re-downloaded on each device, not synced]]"
  - "[[ADR-0062 Logged and synced data is keyed by identities that agree across devices]]"
  - "[[ADR-0063 Each device writes its own playheads and reads the others' as state]]"
  - "[[US-0274 Link related feeds and versions of an episode]]"
  - "[[US-0275 Resume in the matching chapter when the audio differs]]"
---
# Audio files are compared by hash, and a stream swaps to its download only when durations agree

## Context

Dynamic ad insertion (DAI) serves different bytes under one episode guid, so an episode's identity does not say which audio a position was made against. Two devices can download different files, and a stream and its own download can differ too. A position in seconds is only exact on the same file ([[ADR-0063 Each device writes its own playheads and reads the others' as state]]), and the swap in [[ADR-0003 Streaming starts at once and swaps to the download]] reloads the local file at the stream's position with no check.

What was observed on 2026-12-29, with `curl` from one network, one episode per feed. It is evidence for this decision and not a survey:

- **NPR "Up First"** (Simplecast, served by an "AIS Streaming Server"). The feed advertises 14,163,008 bytes and the host serves 14,881,468. The response carried no `ETag`. Two downloads with the same user agent were byte-identical (930.09 s). A third, with a different user agent, was a different file of 15,703,593 bytes (981.47 s). The two files first differ about 76 s in (byte 1,222,567 at 128 kbit/s) and then run 51 s apart. This fits ads stitched per client, but I did not listen to the files, so the cause of the difference is inferred.
- **Accidental Tech Podcast** (Libsyn, S3 behind CloudFront). Two downloads were byte-identical (76,451,439 bytes). The redirect URLs carried a fresh signature each time and the CDN node ids differed, but the file and its `ETag` (the MD5 of the file) did not change.
- Not found: a host that rewrites ID3 tags or watermarks per download. Not tested: different networks, so whether two devices of one listener usually get the same bytes is unknown.

## Decision

- **A file is identified by a SHA-256 hash of its whole bytes**, computed once after a download finishes (off the main thread) and stored on the episode as a nullable `audio_sha256`, with the decoded duration (`audio_duration_secs`) and the byte size that is already recorded. They are cleared with the file. A download that existed before the columns have no hash until one is computed. A hash is not a secret and holds no URL, so it may travel in a playhead row.
- **A position carries the file it was made against.** A playhead row ([[ADR-0063 Each device writes its own playheads and reads the others' as state]]) holds the hash of the local file when there is one and the duration the engine reported. Bookmarks, chapters and transcripts later follow the same rule.
- **"May not line up" is shown only for files that differ.** When an offer is taken, compare the row's file with this device's file for the episode:
  - Both hashes known and equal: the position is exact, no label.
  - Both known and different: the label is shown.
  - A hash missing on either side: compare durations, within a tolerance (2 seconds to start, since a decoded duration and a stream's estimate differ slightly). Different: the label is shown. Equal: no label. This leaves one known gap: files of equal length with their ads in different places look the same without a hash. It is accepted for now.
  - The label does not stop the resume. It resumes at the position, and the rewind-on-resume setting applies ([[ADR-0005 Position persistence cadence and resume rewind]]).
- **A stream swaps to its download only when the durations agree.** When a download finishes while the episode is streaming, compare the local file's decoded duration with the duration the engine reports for the stream, with the same tolerance. If they agree, swap as before. If they differ, or the stream's duration is not known yet, keep streaming for this play, and the local file is used from the next one. The stream's duration is learned late and can be an estimate for some files ([[player-streaming]]), so the check waits until it is known and gives up at the end of the play.
- **`ETag` is not used.** AVPlayer does not expose a stream's response headers, the NPR host sent none, and an equal `ETag` does not prove equal files under DAI. The downloaded file's hash is the comparison.
- **Central download, and re-downloading until two devices agree, are not done.** [[ADR-0037 Audio files are re-downloaded on each device, not synced]] stands.

## Consequences

- Only `audio_sha256` and `audio_duration_secs` are new columns on the episode, both additive and nullable, so they are not part of the baseline freeze. A playhead's hash and duration belong to the playheads table, which is built with sync.
- The whole-file hash includes ID3 tags. A host that rewrites them per download would show "may not line up" for audio that does line up. That is the safe direction. If it turns out to be common, the hash can cover the audio frames only, as a new column, with the old one kept.
- The swap rule changes [[ADR-0003 Streaming starts at once and swaps to the download]]: on a mismatch the stream stays until the episode ends or is left, and the download is wasted for this play.
- Resuming a position made on a stream, whose hash is unknown, can only be judged by duration.
- The feed's `<enclosure length>` is not the served size for DAI feeds (14,163,008 against 14,881,468 above), so it is a hint and not a check. The size recorded after a download is the real one ([[DATA_MODEL]]).
- Hashing costs a pass over the file (tens of megabytes) once per download. Measure it before building ([[BASELINE_CHECKLIST]], item 32).
- Better ways to carry a position across different files, such as by chapter, are a later addition: [[US-0275 Resume in the matching chapter when the audio differs]].
