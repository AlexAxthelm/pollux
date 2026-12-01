---
type: feature
status: draft
priority: mid
area: stats
---
# Listening Statistics


I'd like to be able to compile listening statistics about the podcasts that I've listened to.

Basically, I would like to break down the amount of time I've listened to each episode of a podcast, both in episode time and in wall time if I'm listening at like a 2x speed or something. And then I will want to be able to identify the amount of time saved from the various speed multipliers, silencing, etc.

But what I also want is to track time listening per device. Overall, a big thing that I'm thinking this is going to need is: basically, as we're listening to everything, we're going to need to run some sort of continuous log where it's episode listened, how much listened to, what device we're on, blah blah blah — all the important metadata about the actual listening events. And then we'll have to compile those across devices somehow (see sync), and once we have that we can get the grand totals of everything.

This is making me think that we can probably also use this to do, as part of sync, what the current head position is on a podcast — by figuring out which device listened to it most recently and what is the timestamp on that device.

In the future, we can extend this to do some automated "year in review" fun
stuff

I'd like for this to also help me identify listening time (and habits)
per-device (I listen to these podcasts on my phone, and these other ones on my
laptop)

## Decisions

- [[ADR-0055 Listening is recorded as an append-only log of playback segments]] (draft)
- [[ADR-0056 Logged and synced data is keyed by identities that agree across devices]] (draft)

#needs-decision The paragraph above that suggests finding the playhead from this log is not followed: [[ADR-0055 Listening is recorded as an append-only log of playback segments]] keeps the log for statistics, and playheads are shared as state ([[ADR-0057 Each device writes its own playheads and reads the others' as state]], draft).

## Not built yet

Nothing here is built. The proposal is a log of playback segments (one per continuous stretch
of listening, with speed, listened time, device, route and why it ended). Other app events
(subscriptions, downloads, playlists) are not part of it yet: [[US-0268 See other app events in my listening statistics]].

## Playback source

Playback segments (the listening events) retain the playing episode's route, including a leading Queue
step when it started from the queue ([[ADR-0054 Queued playback adds a queue step at the head of its route]]).
"By source" groups listening time by the origin playlist or subscription.
"Queued versus direct" is derived from the queue prefix, without a separately
stored flag. These dimensions can be combined to compare how a source was heard.
The recorded route stays historical even after the queue entry is consumed or
the source playlist changes.

*Not built yet:* playback segments, route attribution and statistics aggregation.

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
