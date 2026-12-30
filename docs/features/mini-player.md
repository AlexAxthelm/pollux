---
type: feature
status: accepted
priority: MVP
area: player
depends:
  - "[[player]]"
---
# Mini Player

The mini-player is a persistent, compact playback control visible whenever an
episode is active (playing or paused) and the full player view is not open.

## Visibility

- Shown whenever there is an active episode (playing or paused)
- Hidden entirely when nothing is active — no placeholder state
- Not shown when the full player is open
- While shown, it has its own space: the screens above it end where it starts, so it never
  covers them. When it closes, they take that space back.

*As built:* the bar is stacked below the navigation stack, not drawn over it
([[BUG-0001 Mini-player covers the Feed URL field]]). Checked in the
iOS 27.3 simulator (iPhone 18 Pro Max): the Feed URL row and an episode list end above
the bar. Not checked on a device.

## Layout

Full-width bar, anchored to the bottom of the screen (above any system nav):

```
[ Art ] [ Episode title / Feed title ]  [ From: source ] [ ▶ / ⏸ ]
[────────────────── progress strip ──────────────────────────────]
```

- **Episode art**: small thumbnail
- **Episode title / Feed title**: truncated as needed
- **From: source**: display-only, shows the playing episode's origin playlist or subscription name. Queued playback adds a queued indication, as in [[player]], without changing touch targets ([[ADR-0054 Queued playback adds a queue step at the head of its route]]). *Queue playback and its indication are not built yet.*
- **Play/Pause button**: primary action
- **Progress strip**: thin strip at the bottom edge, not a touch target —
  visual only

## Touch Targets

Two zones only:
- **Play/Pause button**: toggles playback
- **Everything else**: opens the full player view

No other tappable elements. Keeps accidental navigation to a minimum.

## Transitions

*(Nice-to-have, not MVP)* When expanding to full player or collapsing back,
a transition showing the mini-player as a contained version of the full player
would be a polished touch. Similarly, when a new episode starts from a list row,
the row could animate into the player as an "open" affordance.

## Open Questions

- On tablet/desktop layouts, should the mini-player be a sidebar or bottom bar?

## Large Screen Layout

For MVP, large screen layouts are a scaled-up version of the mobile layout
(bottom bar, full width). Later, this will likely become a width-constrained
component, but the interaction model remains the same.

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
