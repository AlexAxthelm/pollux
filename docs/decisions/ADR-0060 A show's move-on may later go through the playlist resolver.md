---
type: decision
status: draft
feature:
  - "[[playlists-playback]]"
related:
  - "[[ADR-0028 A subscription is an implicit single-feed playlist]]"
  - "[[ADR-0049 Playback moves on to whatever follows the finished episode in the re-resolved playlist]]"
  - "[[ADR-0059 A show moves on through its implicit playlist, played episodes included]]"
---
# A show's move-on may later go through the playlist resolver

## Context

[[ADR-0059 A show moves on through its implicit playlist, played episodes included]] says a show is a playlist,
but the move-on is built twice: `playlist_successor` asks the resolver what follows the finished episode, and
`show_successor` sorts the show's rows itself by Episode order and picks Play next or From the top. Only the
ordering is shared (`EpisodeSortOrder::compare`, which keeps the show page and playback in step). The pick
(finished episode counts as played, nothing after it ends playback) exists in both. The reasons for the split were not recorded when
`show_successor` was built, and the ones that came to mind later were weaker than they sounded.

The same split shows in what pressing Play records. An episode played from a show has `EpisodeSource::Subscription`
and one played from a playlist has `EpisodeSource::Playlist`, so playback has two kinds of context.
[[ADR-0028 A subscription is an implicit single-feed playlist]] implies Play on a show starts the show's implicit
playlist, not "the show". Move-on is only the first place the difference matters.

## Decision

Keep the dedicated path for this branch. Revisit it as its own change, with one of two shapes:

- **Share only the pick.** `playlist_successor` and `show_successor` call one function over an ordered list of
  (episode, played, is it the finished one). No change to the resolver, rules or routes. Small.
- **Resolve a `show:<id>` playlist.** Build a synthetic playlist for the show at advance time, as `system:`
  playlists are built in code and as the editor inserts its draft into the graph, and run it through
  `resolve_anchored`. Playback then understands only playlists.

## Consequences

- Things to settle before the second shape:
  - **Ordering must stay one thing.** The show page sorts `EpisodeSummary` rows with `compare`. Either the
    synthetic playlist's sort calls `compare`, or the page lists from the resolver too. Two implementations is
    the bug of a page and its playback sorting ties differently again.
  - **Title A to Z has no rule.** Newest first is the natural order and oldest first is Sort by age. A title
    sort needs a new `PlaylistRule` variant (rules UI, Swift types, ADR-0047) or an ordering the resolver
    uses internally and the editor never shows.
  - **Routes.** A `show:` step in a route is not a saved playlist, so `route_intact` would count it as gone and
    settings would stop re-resolving live. Either keep dropping the route as `show_successor` does, or teach
    the route code about `show:` ids.
  - **The play context.** The fuller version of the second shape is that Play on a show records the show's
    implicit playlist as the context, and `EpisodeSource::Subscription` goes away. That reaches the saved play
    context in storage, the shell's "playing from" label, and settings resolution (a show's settings are
    already its own level, which a `show:` playlist would have to keep). It is a larger change than the
    move-on alone, so decide it first: the move-on follows from it.
  - **Re-verify** show move-on in the app and the tests that cover it.
- It gains most when something else wants the same list: a show's page total, a "play this show from the top"
  button, show-level pins.
- Until then the cost is the pick logic in two places. The two shapes are not exclusive: sharing the pick first
  does not stop a later move to the resolver.
