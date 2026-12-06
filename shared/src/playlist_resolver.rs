//! Resolves a playlist's query into an ordered episode list. Pure: it reads a snapshot of
//! the library and touches no storage. See ADR-0027, ADR-0047, ADR-0048, ADR-0050 and
//! ADR-0053.

use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap, HashSet};

use crate::domain::{
    AgeEnd, PlaybackRoute, PlaybackStatus, Playlist, PlaylistRule, PlaylistSource, PlaylistStatus,
    Polarity, ResolverEpisode, RouteStep, SortDirection,
};

/// The most work one resolution may do before it fails, counting every playlist expanded
/// and every episode handled, nested work included (ADR-0053).
///
/// A placeholder. The real number comes from performance testing with a worst-case
/// library (ADR-0053, "Open for the build").
pub const WORK_BOUND: usize = 5_000_000;

/// The most playlists that may be nested on one path, the root included. Resolution
/// recurses once per level, so without this a long chain (one that import or sync could
/// bring in) overflows the stack, which a shell's smaller threads reach sooner, and crashes
/// instead of failing as "could not be loaded" (ADR-0053). Far above what anyone builds by
/// hand.
pub const MAX_NESTING: usize = 64;

/// A snapshot of what resolution reads.
#[derive(Debug, Default)]
pub struct Library {
    pub playlists: HashMap<String, Playlist>,
    /// Subscription ids in the library's order (alphabetical). All shows and "by source"
    /// read this order.
    pub subscriptions: Vec<String>,
    /// Episodes by subscription id, in no particular order.
    pub episodes: HashMap<String, Vec<ResolverEpisode>>,
}

impl Library {
    /// A library from what storage returned: the playlists, the subscription ids in the
    /// library's order, and the slim episode rows of the shows that were asked for, in any
    /// order. A row whose show is not in `subscriptions` is still kept under its show, so a
    /// show named directly by a playlist resolves even if it has left the list.
    pub fn from_rows(
        playlists: impl IntoIterator<Item = Playlist>,
        subscriptions: Vec<String>,
        rows: Vec<ResolverEpisode>,
    ) -> Library {
        let mut episodes: HashMap<String, Vec<ResolverEpisode>> = HashMap::new();
        for row in rows {
            episodes
                .entry(row.subscription_id.clone())
                .or_default()
                .push(row);
        }
        Library {
            playlists: playlists.into_iter().map(|p| (p.id.clone(), p)).collect(),
            subscriptions,
            episodes,
        }
    }
}

/// The shows a resolution of one playlist can read, so that only their episodes are fetched
/// (ADR-0056).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequiredShows {
    /// An All shows source is reachable: every show.
    All,
    /// Exactly these shows, by id.
    Only(BTreeSet<String>),
}

impl RequiredShows {
    /// The ids to ask storage for, or `None` for every show.
    pub fn ids(&self) -> Option<Vec<String>> {
        match self {
            RequiredShows::All => None,
            RequiredShows::Only(ids) => Some(ids.iter().cloned().collect()),
        }
    }
}

/// The shows reachable from `root` through its sources and the playlists they include.
/// A superset of what one resolution reads (the path cut leaves out some branches), which
/// costs a few extra rows and never a missing one. Walks with a worklist, so a long chain
/// or a loop is no problem, and a playlist that does not exist adds nothing.
pub fn required_shows(playlists: &HashMap<String, Playlist>, root: &str) -> RequiredShows {
    let mut shows = BTreeSet::new();
    let mut seen: HashSet<&str> = HashSet::new();
    let mut pending: Vec<&str> = vec![root];
    while let Some(id) = pending.pop() {
        if !seen.insert(id) {
            continue;
        }
        let Some(playlist) = playlists.get(id) else {
            continue;
        };
        for entry in &playlist.sources {
            match &entry.source {
                PlaylistSource::Subscription { id } => {
                    shows.insert(id.clone());
                }
                PlaylistSource::Playlist { id } => pending.push(id.as_str()),
                PlaylistSource::AllShows => return RequiredShows::All,
            }
        }
    }
    RequiredShows::Only(shows)
}

/// Whether `from` includes `target`: `target` is one of its sources, or a source of a playlist it
/// includes, and so on. A playlist is not taken to include itself, only to be included. Walks with
/// a worklist, so a loop on the way ends it, and a playlist that does not exist includes nothing.
pub fn includes_playlist(playlists: &HashMap<String, Playlist>, from: &str, target: &str) -> bool {
    let mut seen: HashSet<&str> = HashSet::new();
    let mut pending: Vec<&str> = vec![from];
    while let Some(id) = pending.pop() {
        if !seen.insert(id) {
            continue;
        }
        let Some(playlist) = playlists.get(id) else {
            continue;
        };
        for entry in &playlist.sources {
            if let PlaylistSource::Playlist { id: included } = &entry.source {
                if included == target {
                    return true;
                }
                pending.push(included.as_str());
            }
        }
    }
    false
}

/// The shows to read so that every playlist in `playlists` can be resolved from one answer
/// (the library's rows, ADR-0058): every show if any playlist has an All shows source, else the
/// union of the shows they name. A playlist an included one points to is itself in the map, so
/// each source is looked at directly and nothing is walked.
pub fn required_shows_for_all(playlists: &HashMap<String, Playlist>) -> RequiredShows {
    let mut shows = BTreeSet::new();
    for playlist in playlists.values() {
        for entry in &playlist.sources {
            match &entry.source {
                PlaylistSource::Subscription { id } => {
                    shows.insert(id.clone());
                }
                PlaylistSource::AllShows => return RequiredShows::All,
                PlaylistSource::Playlist { .. } => {}
            }
        }
    }
    RequiredShows::Only(shows)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolveError {
    /// The playlist asked for does not exist.
    PlaylistNotFound,
    /// The work bound was passed. There is no partial result (ADR-0053).
    WorkBoundExceeded,
    /// Playlists were nested more than [`MAX_NESTING`] deep. Fails like the work bound.
    NestingTooDeep,
}

/// One step of an occurrence's route as resolution produces it: borrowed from the library, so
/// that returning a route for every episode costs no string copies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RouteStepRef<'a> {
    pub playlist_id: &'a str,
    pub entry_id: &'a str,
}

/// An episode at one place in a resolved playlist: the episode and the route it was reached
/// by, from the playlist that was resolved down to the entry that provided it (ADR-0044).
/// The same episode can occur more than once (Deduplicate off), each with its own route, and
/// "which copy" is the episode and its route (ADR-0049). Resolution never produces a queue
/// step (ADR-0054); queue playback adds it.
#[derive(Debug, Clone)]
pub struct Occurrence<'a> {
    pub episode: &'a ResolverEpisode,
    /// Root first: the resolved playlist and its entry, then the playlist that entry
    /// included and its entry, and so on to the entry that provided the show.
    pub route: Vec<RouteStepRef<'a>>,
}

impl Occurrence<'_> {
    /// The route as an owned value, for storing in a play context.
    pub fn playback_route(&self) -> PlaybackRoute {
        PlaybackRoute::from_playlist_steps(
            self.route
                .iter()
                .map(|step| (step.playlist_id.to_string(), step.entry_id.to_string())),
        )
    }
}

/// The occurrence that is playing, so that it keeps its place in the list it is playing from
/// (ADR-0049, ADR-0056): the episode and the origin route it was reached by. The
/// playback-status filters keep exactly this occurrence, whatever they say, and every other
/// rule treats it like any other episode. Used only when its status has changed since it
/// started (marked played by hand, a queue that drained since it finished, a retry after a
/// failed advance) or a status filter was edited while it played. At a normal advance it is
/// not needed, because the list is resolved just before the episode is marked played.
///
/// It names a copy, not an episode: with Deduplicate off the same episode can occur twice, and
/// only the copy with this route is held in place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Anchor {
    episode_id: String,
    /// The origin route, root first: playlist steps only.
    steps: Vec<RouteStep>,
}

impl Anchor {
    /// The episode the anchor holds.
    pub fn episode_id(&self) -> &str {
        &self.episode_id
    }

    /// An anchor for `episode_id` reached by `route`. A queue step at the head is left out:
    /// the anchor is the occurrence in the playlist, not the passage through the queue
    /// (ADR-0054).
    pub fn new(episode_id: impl Into<String>, route: &PlaybackRoute) -> Anchor {
        Anchor {
            episode_id: episode_id.into(),
            steps: route.origin().to_vec(),
        }
    }

    /// Whether `occurrence` is the anchored one: the same episode, reached by the same route.
    /// An anchor with no route at all (one restored from a route that would not read, which an
    /// episode played from a playlist never has otherwise) cannot say which copy, so it names
    /// the episode: the first copy is the one moved on from, as when a start has no route.
    pub fn is_occurrence(&self, occurrence: &Occurrence<'_>) -> bool {
        if occurrence.episode.id != self.episode_id {
            return false;
        }
        self.steps.is_empty()
            || (occurrence.route.len() == self.steps.len()
                && occurrence
                    .route
                    .iter()
                    .zip(&self.steps)
                    .all(|(have, want)| step_is(want, have)))
    }
}

/// Resolves `playlist_id` against `library` with the standard work bound.
pub fn resolve<'a>(
    library: &'a Library,
    playlist_id: &str,
) -> Result<Vec<Occurrence<'a>>, ResolveError> {
    resolve_anchored(library, playlist_id, None)
}

/// As [`resolve`], holding the anchored occurrence in place against the playback-status
/// filters (see [`Anchor`]). The anchor changes which episodes pass those filters and nothing
/// else. It can lengthen the lists the later rules work on, and so the work counted, so a
/// preview and an anchored playback resolution agree on the result but not always on the
/// count (ADR-0053).
pub fn resolve_anchored<'a>(
    library: &'a Library,
    playlist_id: &str,
    anchor: Option<&Anchor>,
) -> Result<Vec<Occurrence<'a>>, ResolveError> {
    resolve_anchored_with_bound(library, playlist_id, anchor, WORK_BOUND)
}

/// As [`resolve`], with an explicit work bound (for tests).
pub fn resolve_with_bound<'a>(
    library: &'a Library,
    playlist_id: &str,
    bound: usize,
) -> Result<Vec<Occurrence<'a>>, ResolveError> {
    resolve_anchored_with_bound(library, playlist_id, None, bound)
}

/// As [`resolve_anchored`], with an explicit work bound (for tests).
pub fn resolve_anchored_with_bound<'a>(
    library: &'a Library,
    playlist_id: &str,
    anchor: Option<&Anchor>,
    bound: usize,
) -> Result<Vec<Occurrence<'a>>, ResolveError> {
    let playlist = library
        .playlists
        .get(playlist_id)
        .ok_or(ResolveError::PlaylistNotFound)?;
    let mut walk = Walk {
        library,
        bound,
        work: 0,
        path: Vec::new(),
        anchor,
        descent: Vec::new(),
        trace: None,
    };
    let items = walk.playlist(playlist)?;
    Ok(occurrences(items))
}

fn occurrences(items: Vec<Item<'_>>) -> Vec<Occurrence<'_>> {
    items
        .into_iter()
        .map(|item| {
            // Routes are built innermost first, since each level adds its step at the end;
            // flip them once here so they read root first.
            let mut route = item.route;
            route.reverse();
            Occurrence {
                episode: item.episode,
                route,
            }
        })
        .collect()
}

/// How many episodes a playlist's list holds at each step of its own rule stack: what the
/// sources give, and what is left after each rule in turn (the editor's "→ 37 episodes").
/// Counted per occurrence, as the list would play, and for the playlist itself: the stacks of
/// the playlists it includes are not shown, only what they contribute.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuleCounts {
    pub from_sources: usize,
    pub after_rule: Vec<usize>,
}

/// What [`trace`] returns: the counts, and the resolved list when it was asked for.
#[derive(Debug)]
pub struct Traced<'a> {
    pub counts: RuleCounts,
    pub list: Option<Vec<Occurrence<'a>>>,
}

/// Resolves `playlist_id` as [`resolve`] does and reports the count at each step of its rules,
/// with the list itself if `want_list` (the editor's preview). The count after the last rule is
/// the length of the list `resolve` returns.
pub fn trace<'a>(
    library: &'a Library,
    playlist_id: &str,
    want_list: bool,
) -> Result<Traced<'a>, ResolveError> {
    let playlist = library
        .playlists
        .get(playlist_id)
        .ok_or(ResolveError::PlaylistNotFound)?;
    let mut walk = Walk {
        library,
        bound: WORK_BOUND,
        work: 0,
        path: Vec::new(),
        anchor: None,
        descent: Vec::new(),
        trace: Some(RuleCounts::default()),
    };
    let items = walk.playlist(playlist)?;
    let list = want_list.then(|| occurrences(items));
    Ok(Traced {
        counts: walk.trace.take().unwrap_or_default(),
        list,
    })
}

/// [`trace`] without the list.
pub fn trace_counts(library: &Library, playlist_id: &str) -> Result<RuleCounts, ResolveError> {
    trace(library, playlist_id, false).map(|t| t.counts)
}

/// Which source an episode came through, as the per-source rules see it: the index in
/// the Sources section, and the show's place in the library for All shows (0 otherwise).
/// An included playlist is one source, so its episodes all carry its index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct SourceKey {
    section: usize,
    show: usize,
}

#[derive(Debug, Clone)]
struct Item<'a> {
    episode: &'a ResolverEpisode,
    source: SourceKey,
    /// Innermost step first (see `resolve_with_bound`).
    route: Vec<RouteStepRef<'a>>,
}

struct Walk<'a, 'b> {
    library: &'a Library,
    bound: usize,
    work: usize,
    /// Playlists being resolved, root first (ADR-0048).
    path: Vec<&'a str>,
    anchor: Option<&'b Anchor>,
    /// How the walk came down to the playlist being resolved: for each ancestor, root first,
    /// the playlist and the entry that included the next one. The same shape as the first
    /// steps of a route, so it can be compared with an anchor's.
    descent: Vec<RouteStepRef<'a>>,
    /// Filled while resolving when the counts of the root playlist's stack are wanted
    /// (`trace_counts`).
    trace: Option<RuleCounts>,
}

impl<'a> Walk<'a, '_> {
    fn charge(&mut self, amount: usize) -> Result<(), ResolveError> {
        self.work = self.work.saturating_add(amount);
        if self.work > self.bound {
            Err(ResolveError::WorkBoundExceeded)
        } else {
            Ok(())
        }
    }

    fn playlist(&mut self, playlist: &'a Playlist) -> Result<Vec<Item<'a>>, ResolveError> {
        if self.path.len() >= MAX_NESTING {
            return Err(ResolveError::NestingTooDeep);
        }
        self.charge(1)?;
        self.path.push(playlist.id.as_str());

        let mut items: Vec<Item<'a>> = Vec::new();
        for (section, entry) in playlist.sources.iter().enumerate() {
            // Visiting an entry costs one even when it adds nothing (an empty show, a
            // deleted playlist, a playlist cut by the path), so a wide list of empty or
            // skipped sources cannot get around the bound (ADR-0053).
            self.charge(1)?;
            let step = RouteStepRef {
                playlist_id: playlist.id.as_str(),
                entry_id: entry.id.as_str(),
            };
            match &entry.source {
                PlaylistSource::Subscription { id } => {
                    let mut episodes = self.show_episodes(id);
                    self.charge(episodes.len())?;
                    sort_natural(&mut episodes);
                    let source = SourceKey { section, show: 0 };
                    items.extend(episodes.into_iter().map(|episode| Item {
                        episode,
                        source,
                        route: vec![step],
                    }));
                }
                PlaylistSource::Playlist { id } => {
                    // A playlist already on the path contributes nothing; a deleted one
                    // has nothing to give.
                    if self.path.contains(&id.as_str()) {
                        continue;
                    }
                    let Some(included) = self.library.playlists.get(id) else {
                        continue;
                    };
                    self.descent.push(step);
                    let inner = self.playlist(included)?;
                    self.descent.pop();
                    self.charge(inner.len())?;
                    let source = SourceKey { section, show: 0 };
                    items.extend(inner.into_iter().map(|item| {
                        let mut route = item.route;
                        route.push(step);
                        Item {
                            episode: item.episode,
                            source,
                            route,
                        }
                    }));
                }
                PlaylistSource::AllShows => {
                    let mut merged: Vec<Item<'a>> = Vec::new();
                    let library = self.library;
                    for (show, id) in library.subscriptions.iter().enumerate() {
                        // One per show, as for any other source entry, empty or not.
                        self.charge(1)?;
                        let source = SourceKey { section, show };
                        merged.extend(self.show_episodes(id).into_iter().map(|episode| Item {
                            episode,
                            source,
                            route: vec![step],
                        }));
                    }
                    self.charge(merged.len())?;
                    // One big show: merged by release date, newest first.
                    sort_natural_items(&mut merged);
                    items.extend(merged);
                }
            }
        }

        // The anchor, if the walk came down to this playlist by the steps it names.
        let depth = self.descent.len();
        let here = self.anchor.and_then(|a| {
            if a.steps.is_empty() {
                // No route to follow, so the anchor names the episode wherever it is found.
                return Some(AnchorHere {
                    episode_id: a.episode_id.as_str(),
                    steps: &a.steps,
                    loose: true,
                });
            }
            let (above, below) = (a.steps.get(..depth)?, a.steps.get(depth..)?);
            let came_by_anchor = self.descent.len() == above.len()
                && self
                    .descent
                    .iter()
                    .zip(above)
                    .all(|(have, want)| step_is(want, have));
            came_by_anchor.then_some(AnchorHere {
                episode_id: a.episode_id.as_str(),
                steps: below,
                loose: false,
            })
        });

        let is_root = self.path.len() == 1;
        if let (true, Some(trace)) = (is_root, self.trace.as_mut()) {
            trace.from_sources = items.len();
        }
        for rule in &playlist.rules {
            // Each rule is a pass over the list, so it costs about the list's length (at
            // least 1, so a stack of rules on an empty list still counts). A sort really
            // costs n log n; this is a guard against a runaway, not a profile (ADR-0053).
            self.charge(items.len().max(1))?;
            apply_rule(rule, &mut items, here.as_ref());
            if let (true, Some(trace)) = (is_root, self.trace.as_mut()) {
                trace.after_rule.push(items.len());
            }
        }

        self.path.pop();
        Ok(items)
    }

    fn show_episodes(&self, subscription_id: &str) -> Vec<&'a ResolverEpisode> {
        self.library
            .episodes
            .get(subscription_id)
            .map(|episodes| episodes.iter().collect())
            .unwrap_or_default()
    }
}

/// Newest first, undated last; equal dates fall back to the episode id so the order is
/// stable between resolutions.
fn natural_order(a: &ResolverEpisode, b: &ResolverEpisode) -> Ordering {
    by_age(a, b, SortDirection::Desc).then_with(|| a.id.cmp(&b.id))
}

fn sort_natural(episodes: &mut [&ResolverEpisode]) {
    episodes.sort_by(|a, b| natural_order(a, b));
}

fn sort_natural_items(items: &mut [Item<'_>]) {
    items.sort_by(|a, b| natural_order(a.episode, b.episode));
}

/// Compares by release time in `direction`, with undated episodes after dated ones in
/// both directions.
fn by_age(a: &ResolverEpisode, b: &ResolverEpisode, direction: SortDirection) -> Ordering {
    match (a.pub_date, b.pub_date) {
        (Some(x), Some(y)) => match direction {
            SortDirection::Asc => x.cmp(&y),
            SortDirection::Desc => y.cmp(&x),
        },
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

fn apply_rule(rule: &PlaylistRule, items: &mut Vec<Item<'_>>, anchor: Option<&AnchorHere<'_>>) {
    match rule {
        PlaylistRule::Deduplicate => {
            let mut seen: HashSet<&str> = HashSet::new();
            items.retain(|item| seen.insert(item.episode.id.as_str()));
        }
        PlaylistRule::FirstN { count, polarity } => {
            let count = usize::try_from(*count).unwrap_or(usize::MAX);
            match polarity {
                Polarity::Include => items.truncate(count),
                Polarity::Exclude => {
                    items.drain(..count.min(items.len()));
                }
            }
        }
        PlaylistRule::NPerSource {
            count,
            direction,
            polarity,
        } => {
            let count = usize::try_from(*count).unwrap_or(usize::MAX);
            let direction = match direction {
                AgeEnd::Newest => SortDirection::Desc,
                AgeEnd::Oldest => SortDirection::Asc,
            };
            // Rank each source's episodes by age, then keep or drop by rank without moving
            // anything. The sort is stable and has no id tie-break: episodes with equal
            // dates keep the order the rules above left, and a base tie-break never
            // overrides an earlier sort (playlists-rules).
            let mut by_source: HashMap<SourceKey, Vec<usize>> = HashMap::new();
            for (index, item) in items.iter().enumerate() {
                by_source.entry(item.source).or_default().push(index);
            }
            let mut in_top = vec![false; items.len()];
            for indexes in by_source.values_mut() {
                indexes.sort_by(|&a, &b| by_age(items[a].episode, items[b].episode, direction));
                for &index in indexes.iter().take(count) {
                    in_top[index] = true;
                }
            }
            retain_by(items, *polarity, |index, _| in_top[index]);
        }
        PlaylistRule::PlaybackStatus { statuses, polarity } => {
            let include = *polarity == Polarity::Include;
            let mut keep = Vec::with_capacity(items.len());
            for item in items.iter() {
                // The anchored occurrence passes every status filter, include or exclude.
                let held = anchor.is_some_and(|a| a.is(item.episode, &item.route));
                let matched = statuses
                    .iter()
                    .any(|status| matches_status(item.episode, *status));
                keep.push(held || matched == include);
            }
            let mut index = 0;
            items.retain(|_| {
                index += 1;
                keep[index - 1]
            });
        }
        PlaylistRule::Title {
            text,
            case_sensitive,
            polarity,
        } => {
            let needle = if *case_sensitive {
                text.clone()
            } else {
                text.to_lowercase()
            };
            retain_by(items, *polarity, |_, item| {
                if *case_sensitive {
                    item.episode.title.contains(&needle)
                } else {
                    item.episode.title.to_lowercase().contains(&needle)
                }
            });
        }
        // A stable sort: ties keep the order the rules above left, so a later sort is the
        // primary order and an earlier one only breaks ties (ADR-0047).
        PlaylistRule::SortByAge { direction } => {
            items.sort_by(|a, b| by_age(a.episode, b.episode, *direction));
        }
        PlaylistRule::SortBySource => items.sort_by_key(|item| item.source),
    }
}

/// The anchor as one playlist sees it: the episode, and the rest of its route from this
/// playlist down. Only made when the walk came down by the anchor's own steps, so an item that
/// matches is the anchored occurrence and not another copy of the episode.
struct AnchorHere<'x> {
    episode_id: &'x str,
    steps: &'x [RouteStep],
    /// The anchor has no route (see `Anchor::is_occurrence`), so any copy of the episode is it.
    loose: bool,
}

impl AnchorHere<'_> {
    /// `route` is innermost first, as items carry it while they are being resolved.
    fn is(&self, episode: &ResolverEpisode, route: &[RouteStepRef<'_>]) -> bool {
        if episode.id != self.episode_id {
            return false;
        }
        self.loose
            || (route.len() == self.steps.len()
                && route
                    .iter()
                    .rev()
                    .zip(self.steps)
                    .all(|(have, want)| step_is(want, have)))
    }
}

fn step_is(step: &RouteStep, have: &RouteStepRef<'_>) -> bool {
    matches!(step, RouteStep::Playlist { playlist_id, entry_id }
        if playlist_id == have.playlist_id && entry_id == have.entry_id)
}

/// Keeps the items `matches` says yes to (include) or no to (exclude), in order.
fn retain_by(
    items: &mut Vec<Item<'_>>,
    polarity: Polarity,
    matches: impl Fn(usize, &Item<'_>) -> bool,
) {
    let mut index = 0;
    items.retain(|item| {
        let keep = matches(index, item) == (polarity == Polarity::Include);
        index += 1;
        keep
    });
}

/// `Played` is the stored mark. `InProgress` is derived: not played, position not at the
/// start. `NotPlayed` is anything not marked played, started or not.
fn matches_status(episode: &ResolverEpisode, status: PlaylistStatus) -> bool {
    let played = episode.playback_status == PlaybackStatus::Played;
    match status {
        PlaylistStatus::Played => played,
        PlaylistStatus::NotPlayed => !played,
        PlaylistStatus::InProgress => {
            !played && episode.playback_position_secs.is_some_and(|secs| secs > 0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::PlaylistSourceEntry;

    fn episode(id: &str, subscription: &str, pub_date: Option<i64>) -> ResolverEpisode {
        ResolverEpisode {
            id: id.to_string(),
            subscription_id: subscription.to_string(),
            title: id.to_string(),
            pub_date,
            duration_secs: None,
            playback_status: PlaybackStatus::Unplayed,
            playback_position_secs: None,
            download_status: crate::domain::DownloadStatus::NotDownloaded,
        }
    }

    fn entry(source: PlaylistSource) -> PlaylistSourceEntry {
        PlaylistSourceEntry::new(source)
    }

    fn show(id: &str) -> PlaylistSourceEntry {
        entry(PlaylistSource::Subscription { id: id.to_string() })
    }

    fn included(id: &str) -> PlaylistSourceEntry {
        entry(PlaylistSource::Playlist { id: id.to_string() })
    }

    fn all_shows() -> PlaylistSourceEntry {
        entry(PlaylistSource::AllShows)
    }

    fn playlist(id: &str, sources: Vec<PlaylistSourceEntry>, rules: Vec<PlaylistRule>) -> Playlist {
        Playlist {
            id: id.to_string(),
            name: id.to_string(),
            sources,
            rules,
        }
    }

    fn library(playlists: Vec<Playlist>, shows: &[(&str, Vec<ResolverEpisode>)]) -> Library {
        Library {
            playlists: playlists.into_iter().map(|p| (p.id.clone(), p)).collect(),
            subscriptions: shows.iter().map(|(id, _)| (*id).to_string()).collect(),
            episodes: shows
                .iter()
                .map(|(id, episodes)| ((*id).to_string(), episodes.clone()))
                .collect(),
        }
    }

    fn ids(result: Result<Vec<Occurrence<'_>>, ResolveError>) -> Vec<String> {
        result
            .expect("resolution should succeed")
            .into_iter()
            .map(|o| o.episode.id.clone())
            .collect()
    }

    /// Each occurrence's episode id and its route as `playlist/entry` pairs, root first.
    fn routes(
        result: Result<Vec<Occurrence<'_>>, ResolveError>,
    ) -> Vec<(String, Vec<(String, String)>)> {
        result
            .expect("resolution should succeed")
            .into_iter()
            .map(|o| {
                let route = o
                    .route
                    .iter()
                    .map(|s| (s.playlist_id.to_string(), s.entry_id.to_string()))
                    .collect();
                (o.episode.id.clone(), route)
            })
            .collect()
    }

    fn pair(playlist: &Playlist, entry: usize) -> (String, String) {
        (playlist.id.clone(), playlist.sources[entry].id.clone())
    }

    /// Show `a` has a1 (oldest) .. a3 (newest); show `b` has b1, b2.
    fn two_shows() -> Vec<(&'static str, Vec<ResolverEpisode>)> {
        vec![
            (
                "a",
                vec![
                    episode("a2", "a", Some(20)),
                    episode("a1", "a", Some(10)),
                    episode("a3", "a", Some(30)),
                ],
            ),
            (
                "b",
                vec![episode("b1", "b", Some(15)), episode("b2", "b", Some(25))],
            ),
        ]
    }

    #[test]
    fn unknown_playlist_is_an_error() {
        let lib = library(vec![], &[]);
        assert_eq!(
            resolve(&lib, "nope").err(),
            Some(ResolveError::PlaylistNotFound)
        );
    }

    #[test]
    fn a_playlist_with_no_sources_is_empty() {
        // ADR-0050: even with episodes in the library.
        let lib = library(vec![playlist("p", vec![], vec![])], &two_shows());
        assert!(ids(resolve(&lib, "p")).is_empty());
    }

    #[test]
    fn a_show_source_is_newest_first() {
        let lib = library(vec![playlist("p", vec![show("a")], vec![])], &two_shows());
        assert_eq!(ids(resolve(&lib, "p")), ["a3", "a2", "a1"]);
    }

    #[test]
    fn with_no_sorts_the_order_is_source_order() {
        let lib = library(
            vec![playlist("p", vec![show("b"), show("a")], vec![])],
            &two_shows(),
        );
        assert_eq!(ids(resolve(&lib, "p")), ["b2", "b1", "a3", "a2", "a1"]);
    }

    #[test]
    fn all_shows_is_one_big_show_newest_first() {
        let lib = library(vec![playlist("p", vec![all_shows()], vec![])], &two_shows());
        assert_eq!(ids(resolve(&lib, "p")), ["a3", "b2", "a2", "b1", "a1"]);
    }

    #[test]
    fn a_show_with_no_episodes_or_an_unknown_show_adds_nothing() {
        let lib = library(
            vec![playlist("p", vec![show("gone"), show("a")], vec![])],
            &two_shows(),
        );
        assert_eq!(ids(resolve(&lib, "p")), ["a3", "a2", "a1"]);
    }

    #[test]
    fn undated_episodes_sort_last_in_both_directions() {
        let shows = vec![(
            "a",
            vec![
                episode("u1", "a", None),
                episode("d1", "a", Some(10)),
                episode("d2", "a", Some(20)),
            ],
        )];
        for (direction, expected) in [
            (SortDirection::Asc, ["d1", "d2", "u1"]),
            (SortDirection::Desc, ["d2", "d1", "u1"]),
        ] {
            let lib = library(
                vec![playlist(
                    "p",
                    vec![show("a")],
                    vec![PlaylistRule::SortByAge { direction }],
                )],
                &shows,
            );
            assert_eq!(ids(resolve(&lib, "p")), expected);
        }
    }

    #[test]
    fn equal_dates_keep_a_stable_order() {
        let shows = vec![(
            "a",
            vec![
                episode("z", "a", Some(10)),
                episode("m", "a", Some(10)),
                episode("q", "a", Some(10)),
            ],
        )];
        let lib = library(vec![playlist("p", vec![show("a")], vec![])], &shows);
        assert_eq!(ids(resolve(&lib, "p")), ["m", "q", "z"]);
    }

    #[test]
    fn sort_by_source_groups_by_the_sources_section() {
        let lib = library(
            vec![playlist(
                "p",
                vec![show("b"), show("a")],
                vec![
                    PlaylistRule::SortByAge {
                        direction: SortDirection::Asc,
                    },
                    PlaylistRule::SortBySource,
                ],
            )],
            &two_shows(),
        );
        // By source is last, so it is the primary order; age only breaks ties.
        assert_eq!(ids(resolve(&lib, "p")), ["b1", "b2", "a1", "a2", "a3"]);
    }

    #[test]
    fn sort_by_source_orders_all_shows_by_the_library() {
        let lib = library(
            vec![playlist(
                "p",
                vec![all_shows()],
                vec![PlaylistRule::SortBySource],
            )],
            &two_shows(),
        );
        assert_eq!(ids(resolve(&lib, "p")), ["a3", "a2", "a1", "b2", "b1"]);
    }

    #[test]
    fn the_last_sort_is_the_primary_order() {
        // ADR-0047's example: the N most recent episodes, shown oldest first.
        let lib = library(
            vec![playlist(
                "p",
                vec![all_shows()],
                vec![
                    PlaylistRule::SortByAge {
                        direction: SortDirection::Desc,
                    },
                    PlaylistRule::FirstN {
                        count: 3,
                        polarity: Polarity::Include,
                    },
                    PlaylistRule::SortByAge {
                        direction: SortDirection::Asc,
                    },
                ],
            )],
            &two_shows(),
        );
        assert_eq!(ids(resolve(&lib, "p")), ["a2", "b2", "a3"]);
    }

    #[test]
    fn first_n_include_and_exclude() {
        let rule = |polarity| PlaylistRule::FirstN { count: 2, polarity };
        let lib = library(
            vec![
                playlist("keep", vec![show("a")], vec![rule(Polarity::Include)]),
                playlist("drop", vec![show("a")], vec![rule(Polarity::Exclude)]),
            ],
            &two_shows(),
        );
        assert_eq!(ids(resolve(&lib, "keep")), ["a3", "a2"]);
        assert_eq!(ids(resolve(&lib, "drop")), ["a1"]);
    }

    #[test]
    fn first_n_larger_than_the_list_is_harmless() {
        let rule = |polarity| PlaylistRule::FirstN {
            count: 99,
            polarity,
        };
        let lib = library(
            vec![
                playlist("keep", vec![show("a")], vec![rule(Polarity::Include)]),
                playlist("drop", vec![show("a")], vec![rule(Polarity::Exclude)]),
            ],
            &two_shows(),
        );
        assert_eq!(ids(resolve(&lib, "keep")), ["a3", "a2", "a1"]);
        assert!(ids(resolve(&lib, "drop")).is_empty());
    }

    #[test]
    fn deduplicate_keeps_the_first_occurrence_at_that_point() {
        let lib = library(
            vec![
                playlist(
                    "p",
                    vec![show("a"), all_shows()],
                    vec![PlaylistRule::Deduplicate],
                ),
                playlist("off", vec![show("a"), show("a")], vec![]),
            ],
            &two_shows(),
        );
        assert_eq!(ids(resolve(&lib, "p")), ["a3", "a2", "a1", "b2", "b1"]);
        assert_eq!(ids(resolve(&lib, "off")).len(), 6);
    }

    #[test]
    fn an_included_playlist_resolves_with_its_own_rules() {
        let lib = library(
            vec![
                playlist(
                    "inner",
                    vec![show("a")],
                    vec![PlaylistRule::FirstN {
                        count: 1,
                        polarity: Polarity::Include,
                    }],
                ),
                playlist("outer", vec![included("inner"), show("b")], vec![]),
            ],
            &two_shows(),
        );
        assert_eq!(ids(resolve(&lib, "outer")), ["a3", "b2", "b1"]);
    }

    #[test]
    fn an_included_playlist_is_one_source_for_sort_by_source() {
        let lib = library(
            vec![
                playlist("inner", vec![show("b"), show("a")], vec![]),
                playlist(
                    "outer",
                    vec![show("a"), included("inner")],
                    vec![PlaylistRule::SortBySource],
                ),
            ],
            &two_shows(),
        );
        // Show a first, then everything from inner in inner's order.
        assert_eq!(
            ids(resolve(&lib, "outer")),
            ["a3", "a2", "a1", "b2", "b1", "a3", "a2", "a1"]
        );
    }

    #[test]
    fn a_playlist_that_includes_itself_leaves_itself_out() {
        let lib = library(
            vec![playlist("p", vec![included("p"), show("a")], vec![])],
            &two_shows(),
        );
        assert_eq!(ids(resolve(&lib, "p")), ["a3", "a2", "a1"]);
    }

    #[test]
    fn adr_0048_example_a_includes_b_and_c_and_b_includes_a_c_and_d() {
        let shows = vec![
            ("c", vec![episode("c1", "c", Some(1))]),
            ("d", vec![episode("d1", "d", Some(2))]),
        ];
        let lib = library(
            vec![
                playlist("A", vec![included("B"), included("C")], vec![]),
                playlist(
                    "B",
                    vec![included("A"), included("C"), included("D")],
                    vec![],
                ),
                playlist("C", vec![show("c")], vec![]),
                playlist("D", vec![show("d")], vec![]),
            ],
            &shows,
        );
        // A is (C + D) + C.
        assert_eq!(ids(resolve(&lib, "A")), ["c1", "d1", "c1"]);
        // On its own, B includes A, which includes B (cut) and C: so B is (C) + C + D.
        assert_eq!(ids(resolve(&lib, "B")), ["c1", "c1", "d1"]);
    }

    #[test]
    fn a_deleted_included_playlist_contributes_nothing() {
        let lib = library(
            vec![playlist("p", vec![included("gone"), show("b")], vec![])],
            &two_shows(),
        );
        assert_eq!(ids(resolve(&lib, "p")), ["b2", "b1"]);
    }

    #[test]
    fn passing_the_work_bound_fails_with_no_partial_result() {
        let lib = library(vec![playlist("p", vec![show("a")], vec![])], &two_shows());
        // One playlist, one source entry and three episodes is five units of work.
        assert!(resolve_with_bound(&lib, "p", 5).is_ok());
        assert_eq!(
            resolve_with_bound(&lib, "p", 4).err(),
            Some(ResolveError::WorkBoundExceeded)
        );
    }

    #[test]
    fn an_included_playlist_that_fails_fails_the_playlist_that_includes_it() {
        let lib = library(
            vec![
                playlist("inner", vec![show("a")], vec![]),
                playlist("outer", vec![included("inner")], vec![]),
            ],
            &two_shows(),
        );
        // The count covers the whole request, nested work included.
        assert_eq!(
            resolve_with_bound(&lib, "outer", 5).err(),
            Some(ResolveError::WorkBoundExceeded)
        );
    }

    #[test]
    fn work_bound_stops_a_dense_cluster_without_unbounded_effort() {
        // Eight playlists that include each other: about 14,000 paths (ADR-0048).
        let names: Vec<String> = (0..8).map(|i| format!("p{i}")).collect();
        let playlists = names
            .iter()
            .map(|n| playlist(n, names.iter().map(|m| included(m)).collect(), vec![]))
            .collect();
        let lib = library(playlists, &[]);
        assert_eq!(
            resolve_with_bound(&lib, "p0", 1_000).err(),
            Some(ResolveError::WorkBoundExceeded)
        );
        assert!(resolve(&lib, "p0").is_ok());
    }

    fn one_rule(source: Vec<PlaylistSourceEntry>, rule: PlaylistRule) -> Library {
        library(vec![playlist("p", source, vec![rule])], &two_shows())
    }

    #[test]
    fn n_per_source_keeps_the_newest_of_each_show_in_list_order() {
        let lib = one_rule(
            vec![show("a"), show("b")],
            PlaylistRule::NPerSource {
                count: 1,
                direction: AgeEnd::Newest,
                polarity: Polarity::Include,
            },
        );
        assert_eq!(ids(resolve(&lib, "p")), ["a3", "b2"]);
    }

    #[test]
    fn n_per_source_oldest_and_exclude() {
        let rule = |polarity| PlaylistRule::NPerSource {
            count: 2,
            direction: AgeEnd::Oldest,
            polarity,
        };
        let lib = one_rule(vec![show("a"), show("b")], rule(Polarity::Include));
        assert_eq!(ids(resolve(&lib, "p")), ["a2", "a1", "b2", "b1"]);
        let lib = one_rule(vec![show("a"), show("b")], rule(Polarity::Exclude));
        assert_eq!(ids(resolve(&lib, "p")), ["a3"]);
    }

    #[test]
    fn n_per_source_counts_all_shows_as_one_source_per_show() {
        // ADR-0050: one episode from each show.
        let lib = one_rule(
            vec![all_shows()],
            PlaylistRule::NPerSource {
                count: 1,
                direction: AgeEnd::Newest,
                polarity: Polarity::Include,
            },
        );
        assert_eq!(ids(resolve(&lib, "p")), ["a3", "b2"]);
    }

    #[test]
    fn n_per_source_counts_an_included_playlist_as_one_source() {
        let lib = library(
            vec![
                playlist("all", vec![all_shows()], vec![]),
                playlist(
                    "p",
                    vec![included("all")],
                    vec![PlaylistRule::NPerSource {
                        count: 1,
                        direction: AgeEnd::Newest,
                        polarity: Polarity::Include,
                    }],
                ),
            ],
            &two_shows(),
        );
        // One episode from the whole included list.
        assert_eq!(ids(resolve(&lib, "p")), ["a3"]);
    }

    #[test]
    fn n_per_source_puts_undated_episodes_last_either_way() {
        let shows = vec![(
            "a",
            vec![episode("u1", "a", None), episode("d1", "a", Some(10))],
        )];
        for (direction, expected) in [(AgeEnd::Newest, "d1"), (AgeEnd::Oldest, "d1")] {
            let lib = library(
                vec![playlist(
                    "p",
                    vec![show("a")],
                    vec![PlaylistRule::NPerSource {
                        count: 1,
                        direction,
                        polarity: Polarity::Include,
                    }],
                )],
                &shows,
            );
            assert_eq!(ids(resolve(&lib, "p")), [expected]);
        }
    }

    fn status_library(statuses: Vec<PlaylistStatus>, polarity: Polarity) -> Library {
        let mut fresh = episode("fresh", "a", Some(4));
        fresh.playback_status = PlaybackStatus::Unplayed;
        let mut started = episode("started", "a", Some(3));
        started.playback_status = PlaybackStatus::InProgress;
        started.playback_position_secs = Some(90);
        // Played first, then rewound to the start: stored in progress at position 0.
        let mut rewound = episode("rewound", "a", Some(2));
        rewound.playback_status = PlaybackStatus::InProgress;
        rewound.playback_position_secs = Some(0);
        let mut done = episode("done", "a", Some(1));
        done.playback_status = PlaybackStatus::Played;
        done.playback_position_secs = Some(500);
        library(
            vec![playlist(
                "p",
                vec![show("a")],
                vec![PlaylistRule::PlaybackStatus { statuses, polarity }],
            )],
            &[("a", vec![fresh, started, rewound, done])],
        )
    }

    #[test]
    fn not_played_includes_episodes_that_are_started() {
        let lib = status_library(vec![PlaylistStatus::NotPlayed], Polarity::Include);
        assert_eq!(ids(resolve(&lib, "p")), ["fresh", "started", "rewound"]);
    }

    #[test]
    fn in_progress_is_derived_from_the_position() {
        let lib = status_library(vec![PlaylistStatus::InProgress], Polarity::Include);
        assert_eq!(ids(resolve(&lib, "p")), ["started"]);
    }

    #[test]
    fn status_is_multi_select_and_can_exclude() {
        let lib = status_library(
            vec![PlaylistStatus::InProgress, PlaylistStatus::Played],
            Polarity::Include,
        );
        assert_eq!(ids(resolve(&lib, "p")), ["started", "done"]);
        let lib = status_library(vec![PlaylistStatus::Played], Polarity::Exclude);
        assert_eq!(ids(resolve(&lib, "p")), ["fresh", "started", "rewound"]);
    }

    fn titled(id: &str, title: &str, date: i64) -> ResolverEpisode {
        let mut e = episode(id, "a", Some(date));
        e.title = title.to_string();
        e
    }

    fn title_library(case_sensitive: bool, polarity: Polarity) -> Library {
        library(
            vec![playlist(
                "p",
                vec![show("a")],
                vec![PlaylistRule::Title {
                    text: "News".to_string(),
                    case_sensitive,
                    polarity,
                }],
            )],
            &[(
                "a",
                vec![
                    titled("t1", "Weekly News", 3),
                    titled("t2", "weekly news", 2),
                    titled("t3", "Interview", 1),
                ],
            )],
        )
    }

    #[test]
    fn title_matches_a_substring_ignoring_case_by_default() {
        let lib = title_library(false, Polarity::Include);
        assert_eq!(ids(resolve(&lib, "p")), ["t1", "t2"]);
    }

    #[test]
    fn title_can_be_case_sensitive_or_exclude() {
        let lib = title_library(true, Polarity::Include);
        assert_eq!(ids(resolve(&lib, "p")), ["t1"]);
        let lib = title_library(false, Polarity::Exclude);
        assert_eq!(ids(resolve(&lib, "p")), ["t3"]);
    }

    #[test]
    fn rolling_window_example_from_the_rules_note() {
        // Not played, oldest first, First N. Library A..E, A playing (stored as started).
        let mut eps: Vec<ResolverEpisode> = ["A", "B", "C", "D", "E"]
            .iter()
            .zip(1..)
            .map(|(id, date)| episode(id, "a", Some(date)))
            .collect();
        eps[0].playback_status = PlaybackStatus::InProgress;
        eps[0].playback_position_secs = Some(10);
        let rules = vec![
            PlaylistRule::PlaybackStatus {
                statuses: vec![PlaylistStatus::NotPlayed],
                polarity: Polarity::Include,
            },
            PlaylistRule::SortByAge {
                direction: SortDirection::Asc,
            },
            PlaylistRule::FirstN {
                count: 2,
                polarity: Polarity::Include,
            },
        ];
        let lib = library(vec![playlist("p", vec![show("a")], rules)], &[("a", eps)]);
        assert_eq!(ids(resolve(&lib, "p")), ["A", "B"]);
    }

    #[test]
    fn a_stack_of_rules_counts_against_the_work_bound() {
        // One playlist, one source entry and one episode: three units before any rule runs.
        let titles = |n: usize| {
            let rule = PlaylistRule::Title {
                text: "x".to_string(),
                case_sensitive: false,
                polarity: Polarity::Exclude,
            };
            let shows = vec![("a", vec![episode("e", "a", Some(1))])];
            library(vec![playlist("p", vec![show("a")], vec![rule; n])], &shows)
        };
        let lib = titles(1_000);
        assert!(resolve_with_bound(&lib, "p", 1_003).is_ok());
        assert_eq!(
            resolve_with_bound(&lib, "p", 1_002).err(),
            Some(ResolveError::WorkBoundExceeded)
        );
    }

    #[test]
    fn rules_on_an_empty_list_still_count() {
        let lib = library(
            vec![playlist("p", vec![], vec![PlaylistRule::Deduplicate; 10])],
            &[],
        );
        assert_eq!(
            resolve_with_bound(&lib, "p", 10).err(),
            Some(ResolveError::WorkBoundExceeded)
        );
        assert!(resolve_with_bound(&lib, "p", 11).is_ok());
    }

    #[test]
    fn n_per_source_keeps_incoming_order_for_equal_dates() {
        // inner is ordered z then a by source, both released at the same time. The outer
        // playlist sees one source, so "newest 1" keeps the first it was given: z.
        let shows = vec![
            ("z", vec![episode("ez", "z", Some(10))]),
            ("a", vec![episode("ea", "a", Some(10))]),
        ];
        let lib = library(
            vec![
                playlist(
                    "inner",
                    vec![show("z"), show("a")],
                    vec![PlaylistRule::SortBySource],
                ),
                playlist(
                    "outer",
                    vec![included("inner")],
                    vec![PlaylistRule::NPerSource {
                        count: 1,
                        direction: AgeEnd::Newest,
                        polarity: Polarity::Include,
                    }],
                ),
            ],
            &shows,
        );
        assert_eq!(ids(resolve(&lib, "outer")), ["ez"]);
    }

    fn chain(length: usize) -> Library {
        let playlists = (0..length)
            .map(|i| {
                let sources = if i + 1 < length {
                    vec![included(&format!("p{}", i + 1))]
                } else {
                    vec![show("a")]
                };
                playlist(&format!("p{i}"), sources, vec![])
            })
            .collect();
        library(playlists, &two_shows())
    }

    #[test]
    fn nesting_up_to_the_limit_resolves() {
        let lib = chain(MAX_NESTING);
        assert_eq!(ids(resolve(&lib, "p0")), ["a3", "a2", "a1"]);
    }

    #[test]
    fn nesting_past_the_limit_fails_instead_of_overflowing_the_stack() {
        assert_eq!(
            resolve(&chain(MAX_NESTING + 1), "p0").err(),
            Some(ResolveError::NestingTooDeep)
        );
        // Far deeper than the stack could take if it were followed.
        assert_eq!(
            resolve(&chain(100_000), "p0").err(),
            Some(ResolveError::NestingTooDeep)
        );
    }

    #[test]
    fn visiting_empty_and_skipped_sources_counts_against_the_work_bound() {
        // 100 entries that each add nothing: a deleted playlist, an empty show, and
        // the playlist itself (cut by the path). One for the playlist, one per entry.
        let sources: Vec<PlaylistSourceEntry> = (0..100)
            .map(|i| match i % 3 {
                0 => included("gone"),
                1 => show("empty"),
                _ => included("p"),
            })
            .collect();
        let lib = library(vec![playlist("p", sources, vec![])], &[("empty", vec![])]);
        assert!(resolve_with_bound(&lib, "p", 101).is_ok());
        assert_eq!(
            resolve_with_bound(&lib, "p", 100).err(),
            Some(ResolveError::WorkBoundExceeded)
        );
    }

    #[test]
    fn all_shows_counts_every_show_even_when_empty() {
        let names: Vec<String> = (0..50).map(|i| format!("s{i}")).collect();
        let shows: Vec<(&str, Vec<ResolverEpisode>)> =
            names.iter().map(|n| (n.as_str(), vec![])).collect();
        let lib = library(vec![playlist("p", vec![all_shows()], vec![])], &shows);
        // The playlist, the entry, and 50 shows.
        assert!(resolve_with_bound(&lib, "p", 52).is_ok());
        assert_eq!(
            resolve_with_bound(&lib, "p", 51).err(),
            Some(ResolveError::WorkBoundExceeded)
        );
    }

    #[test]
    fn a_show_source_routes_through_its_entry() {
        let p = playlist("p", vec![show("a")], vec![]);
        let step = pair(&p, 0);
        let lib = library(vec![p], &two_shows());
        let got = routes(resolve(&lib, "p"));
        assert_eq!(got.len(), 3);
        assert!(got.iter().all(|(_, route)| route == &vec![step.clone()]));
    }

    #[test]
    fn an_included_playlist_adds_a_step_root_first() {
        let inner = playlist("inner", vec![show("a")], vec![]);
        let outer = playlist("outer", vec![show("b"), included("inner")], vec![]);
        let (outer_b, outer_inner) = (pair(&outer, 0), pair(&outer, 1));
        let inner_a = pair(&inner, 0);
        let lib = library(vec![inner, outer], &two_shows());
        let got = routes(resolve(&lib, "outer"));
        // b's episodes came straight through outer's first entry; a's through outer's
        // second entry, which includes inner, whose first entry provides a.
        assert_eq!(got[0], ("b2".to_string(), vec![outer_b.clone()]));
        assert_eq!(got[1], ("b1".to_string(), vec![outer_b]));
        assert_eq!(got[2], ("a3".to_string(), vec![outer_inner, inner_a]));
    }

    #[test]
    fn all_shows_routes_through_its_own_entry() {
        let p = playlist("p", vec![all_shows()], vec![]);
        let step = pair(&p, 0);
        let lib = library(vec![p], &two_shows());
        let got = routes(resolve(&lib, "p"));
        assert!(got.iter().all(|(_, route)| route == &vec![step.clone()]));
    }

    #[test]
    fn the_same_episode_through_two_entries_has_two_routes() {
        // Deduplicate off: ADR-0044's "show S directly and show S through All shows".
        let p = playlist("p", vec![show("a"), all_shows()], vec![]);
        let (direct, via_all) = (pair(&p, 0), pair(&p, 1));
        let lib = library(vec![p], &two_shows());
        let got = routes(resolve(&lib, "p"));
        let a3: Vec<_> = got.iter().filter(|(id, _)| id == "a3").collect();
        assert_eq!(a3.len(), 2);
        assert_eq!(a3[0].1, vec![direct]);
        assert_eq!(a3[1].1, vec![via_all]);
    }

    #[test]
    fn deduplicate_keeps_the_route_of_the_first_occurrence() {
        let p = playlist(
            "p",
            vec![show("a"), all_shows()],
            vec![PlaylistRule::Deduplicate],
        );
        let direct = pair(&p, 0);
        let lib = library(vec![p], &two_shows());
        let got = routes(resolve(&lib, "p"));
        let a3: Vec<_> = got.iter().filter(|(id, _)| id == "a3").collect();
        assert_eq!(a3.len(), 1);
        assert_eq!(a3[0].1, vec![direct]);
    }

    #[test]
    fn routes_follow_their_episodes_through_sorts_and_filters() {
        let p = playlist(
            "p",
            vec![show("b"), show("a")],
            vec![
                PlaylistRule::SortByAge {
                    direction: SortDirection::Asc,
                },
                PlaylistRule::FirstN {
                    count: 2,
                    polarity: Polarity::Include,
                },
            ],
        );
        let (from_b, from_a) = (pair(&p, 0), pair(&p, 1));
        let lib = library(vec![p], &two_shows());
        // Oldest two: a1 (10) then b1 (15).
        assert_eq!(
            routes(resolve(&lib, "p")),
            [
                ("a1".to_string(), vec![from_a]),
                ("b1".to_string(), vec![from_b])
            ]
        );
    }

    #[test]
    fn a_resolved_route_never_has_a_queue_step_and_converts_to_a_playback_route() {
        let inner = playlist("inner", vec![show("a")], vec![]);
        let outer = playlist("outer", vec![included("inner")], vec![]);
        let lib = library(vec![inner, outer], &two_shows());
        let resolved = resolve(&lib, "outer").expect("resolution should succeed");
        let route = resolved[0].playback_route();
        assert!(!route.is_queued());
        assert_eq!(route.steps().len(), 2);
        // Queue playback adds the step later, at the head, leaving the origin as it was.
        let queued = route.clone().into_queued();
        assert!(queued.is_queued());
        assert_eq!(queued.origin(), route.steps());
    }

    // --- the anchor (ADR-0049, ADR-0056) ---

    fn not_played_filter() -> PlaylistRule {
        PlaylistRule::PlaybackStatus {
            statuses: vec![PlaylistStatus::NotPlayed],
            polarity: Polarity::Include,
        }
    }

    fn played(mut e: ResolverEpisode) -> ResolverEpisode {
        e.playback_status = PlaybackStatus::Played;
        e
    }

    fn anchor_for(episode: &str, steps: &[(String, String)]) -> Anchor {
        Anchor::new(
            episode,
            &PlaybackRoute::from_playlist_steps(steps.iter().cloned()),
        )
    }

    /// Show `a` with a1 (oldest), a2, a3 (newest); a2 is the one that was playing and is now
    /// marked played, in a playlist that only lists what is not played.
    fn playing_a2() -> (Library, Playlist) {
        let eps = vec![
            episode("a1", "a", Some(10)),
            played(episode("a2", "a", Some(20))),
            episode("a3", "a", Some(30)),
        ];
        let p = playlist(
            "p",
            vec![show("a")],
            vec![
                not_played_filter(),
                PlaylistRule::SortByAge {
                    direction: SortDirection::Asc,
                },
            ],
        );
        (library(vec![p.clone()], &[("a", eps)]), p)
    }

    #[test]
    fn the_anchored_episode_keeps_its_place_against_a_status_filter() {
        let (lib, p) = playing_a2();
        // Without the anchor the played episode has left the list.
        assert_eq!(ids(resolve(&lib, "p")), ["a1", "a3"]);
        // With it, a2 is still in its place, so what follows it is a3.
        let anchor = anchor_for("a2", &[pair(&p, 0)]);
        assert_eq!(
            ids(resolve_anchored(&lib, "p", Some(&anchor))),
            ["a1", "a2", "a3"]
        );
    }

    #[test]
    fn the_anchor_holds_against_an_exclude_status_filter_too() {
        let eps = vec![
            episode("a1", "a", Some(10)),
            played(episode("a2", "a", Some(20))),
        ];
        let p = playlist(
            "p",
            vec![show("a")],
            vec![PlaylistRule::PlaybackStatus {
                statuses: vec![PlaylistStatus::Played],
                polarity: Polarity::Exclude,
            }],
        );
        let anchor = anchor_for("a2", &[pair(&p, 0)]);
        let lib = library(vec![p], &[("a", eps)]);
        assert_eq!(ids(resolve(&lib, "p")), ["a1"]);
        assert_eq!(
            ids(resolve_anchored(&lib, "p", Some(&anchor))),
            ["a2", "a1"]
        );
    }

    #[test]
    fn editing_a_status_filter_while_an_episode_plays_does_not_remove_it() {
        // ADR-0049's example: E is playing, and the playlist is changed to "include Played".
        let eps = vec![
            episode("e", "a", Some(30)),
            played(episode("x", "a", Some(20))),
        ];
        let p = playlist(
            "p",
            vec![show("a")],
            vec![PlaylistRule::PlaybackStatus {
                statuses: vec![PlaylistStatus::Played],
                polarity: Polarity::Include,
            }],
        );
        let anchor = anchor_for("e", &[pair(&p, 0)]);
        let lib = library(vec![p], &[("a", eps)]);
        assert_eq!(ids(resolve(&lib, "p")), ["x"]);
        assert_eq!(ids(resolve_anchored(&lib, "p", Some(&anchor))), ["e", "x"]);
    }

    #[test]
    fn the_anchor_does_not_hold_against_other_rules() {
        // A title filter and a First N cut take the episode out, anchor or not.
        let eps = vec![
            episode("a1", "a", Some(10)),
            played(episode("a2", "a", Some(20))),
            episode("a3", "a", Some(30)),
        ];
        let by_title = playlist(
            "title",
            vec![show("a")],
            vec![
                not_played_filter(),
                PlaylistRule::Title {
                    text: "a2".to_string(),
                    case_sensitive: false,
                    polarity: Polarity::Exclude,
                },
            ],
        );
        let cut = playlist(
            "cut",
            vec![show("a")],
            vec![
                not_played_filter(),
                PlaylistRule::FirstN {
                    count: 1,
                    polarity: Polarity::Include,
                },
            ],
        );
        let (a_title, a_cut) = (
            anchor_for("a2", &[pair(&by_title, 0)]),
            anchor_for("a2", &[pair(&cut, 0)]),
        );
        let lib = library(vec![by_title, cut], &[("a", eps)]);
        assert_eq!(
            ids(resolve_anchored(&lib, "title", Some(&a_title))),
            ["a3", "a1"]
        );
        // The held episode counts as in the list at the status filter, so First N (newest
        // first, the show's own order) keeps the newest, a3, and a2 is cut as any episode
        // would be.
        assert_eq!(ids(resolve_anchored(&lib, "cut", Some(&a_cut))), ["a3"]);
    }

    #[test]
    fn only_the_anchored_copy_is_held_when_the_same_episode_occurs_twice() {
        // Deduplicate off: a2 through the show entry and again through All shows.
        let eps = vec![
            episode("a1", "a", Some(10)),
            played(episode("a2", "a", Some(20))),
        ];
        let p = playlist("p", vec![show("a"), all_shows()], vec![not_played_filter()]);
        let (direct, via_all) = (pair(&p, 0), pair(&p, 1));
        let lib = library(vec![p], &[("a", eps)]);

        let held_direct = anchor_for("a2", std::slice::from_ref(&direct));
        let got = routes(resolve_anchored(&lib, "p", Some(&held_direct)));
        let a2: Vec<_> = got.iter().filter(|(id, _)| id == "a2").collect();
        assert_eq!(a2.len(), 1);
        assert_eq!(a2[0].1, vec![direct]);

        let held_all = anchor_for("a2", std::slice::from_ref(&via_all));
        let got = routes(resolve_anchored(&lib, "p", Some(&held_all)));
        let a2: Vec<_> = got.iter().filter(|(id, _)| id == "a2").collect();
        assert_eq!(a2.len(), 1);
        assert_eq!(a2[0].1, vec![via_all]);
    }

    #[test]
    fn an_anchor_with_no_route_holds_every_copy_and_moves_on_from_the_first() {
        // Same library as above, but the anchor has no route (one restored from a route that
        // would not read), so it cannot say which copy it is.
        let eps = vec![
            episode("a1", "a", Some(10)),
            played(episode("a2", "a", Some(20))),
        ];
        let p = playlist("p", vec![show("a"), all_shows()], vec![not_played_filter()]);
        let lib = library(vec![p], &[("a", eps)]);
        let anchor = anchor_for("a2", &[]);

        let list = resolve_anchored(&lib, "p", Some(&anchor)).expect("resolves");
        let a2_copies = list.iter().filter(|o| o.episode.id == "a2").count();
        // Both copies stay against the status filter, where a routed anchor holds one.
        assert_eq!(a2_copies, 2);
        // The copy moved on from is the first one in the list.
        let first = list
            .iter()
            .position(|o| anchor.is_occurrence(o))
            .expect("found");
        assert_eq!(list[first].episode.id, "a2");
        assert!(list[..first].iter().all(|o| o.episode.id != "a2"));
    }

    #[test]
    fn an_anchor_with_no_route_holds_the_episode_inside_an_included_playlist_too() {
        let eps = vec![
            episode("a1", "a", Some(10)),
            played(episode("a2", "a", Some(20))),
        ];
        let inner = playlist("inner", vec![show("a")], vec![not_played_filter()]);
        let outer = playlist("outer", vec![included("inner")], vec![]);
        let lib = library(vec![inner, outer], &[("a", eps)]);

        let loose = anchor_for("a2", &[]);
        let got = ids(resolve_anchored(&lib, "outer", Some(&loose)));
        assert!(got.contains(&"a2".to_string()), "got {got:?}");
        // Unanchored, the played episode is gone.
        assert!(!ids(resolve(&lib, "outer")).contains(&"a2".to_string()));
    }

    #[test]
    fn a_status_filter_inside_an_included_playlist_holds_the_anchor_when_the_route_matches() {
        let eps = vec![
            episode("a1", "a", Some(10)),
            played(episode("a2", "a", Some(20))),
        ];
        let inner = playlist("inner", vec![show("a")], vec![not_played_filter()]);
        let outer = playlist("outer", vec![included("inner")], vec![]);
        let (outer_inner, inner_a) = (pair(&outer, 0), pair(&inner, 0));
        let lib = library(vec![inner, outer], &[("a", eps)]);

        let anchor = anchor_for("a2", &[outer_inner, inner_a]);
        assert_eq!(
            ids(resolve_anchored(&lib, "outer", Some(&anchor))),
            ["a2", "a1"]
        );
        assert_eq!(ids(resolve(&lib, "outer")), ["a1"]);
    }

    #[test]
    fn an_anchor_reached_by_a_different_route_holds_nothing() {
        let eps = vec![
            episode("a1", "a", Some(10)),
            played(episode("a2", "a", Some(20))),
        ];
        let inner = playlist("inner", vec![show("a")], vec![not_played_filter()]);
        let outer = playlist("outer", vec![included("inner")], vec![]);
        let inner_a = pair(&inner, 0);
        let lib = library(vec![inner, outer], &[("a", eps)]);

        // Right episode, right inner entry, but an outer entry that does not exist: the
        // route that was playing is gone, so there is nothing to hold.
        let wrong_outer = ("outer".to_string(), "no-such-entry".to_string());
        let anchor = anchor_for("a2", &[wrong_outer, inner_a.clone()]);
        assert_eq!(ids(resolve_anchored(&lib, "outer", Some(&anchor))), ["a1"]);

        // A shorter route (as if played from `inner` itself) does not match the inner copy
        // reached through `outer` either.
        let from_inner = anchor_for("a2", &[inner_a]);
        assert_eq!(
            ids(resolve_anchored(&lib, "outer", Some(&from_inner))),
            ["a1"]
        );
    }

    #[test]
    fn an_anchor_for_an_episode_that_is_not_there_changes_nothing() {
        let (lib, p) = playing_a2();
        let anchor = anchor_for("nope", &[pair(&p, 0)]);
        assert_eq!(
            ids(resolve_anchored(&lib, "p", Some(&anchor))),
            ids(resolve(&lib, "p"))
        );
    }

    #[test]
    fn a_queue_step_on_the_route_is_left_out_of_the_anchor() {
        let (lib, p) = playing_a2();
        let step = pair(&p, 0);
        let queued = PlaybackRoute::from_playlist_steps([step.clone()]).into_queued();
        let anchor = Anchor::new("a2", &queued);
        assert_eq!(anchor, anchor_for("a2", &[step]));
        assert_eq!(
            ids(resolve_anchored(&lib, "p", Some(&anchor))),
            ["a1", "a2", "a3"]
        );
    }

    #[test]
    fn the_anchor_counts_the_longer_lists_it_leaves_for_the_later_rules() {
        let (lib, p) = playing_a2();
        let anchor = anchor_for("a2", &[pair(&p, 0)]);
        // One playlist, one entry and three episodes make 5. Then the status filter works on
        // 3 and the sort on what is left: 2 without the anchor, 3 with it, which is held.
        assert!(resolve_with_bound(&lib, "p", 10).is_ok());
        assert!(resolve_with_bound(&lib, "p", 9).is_err());
        assert!(resolve_anchored_with_bound(&lib, "p", Some(&anchor), 11).is_ok());
        assert!(resolve_anchored_with_bound(&lib, "p", Some(&anchor), 10).is_err());
    }

    /// Timing for the worst-case library in ADR-0053 (200 shows with 500 episodes each,
    /// through All shows), and for many overlapping playlists, as the library's rows
    /// resolve. Not a pass/fail test: run with
    /// `cargo test -p shared --release -- --ignored --nocapture measure_` and read the
    /// times. It is here for ADR-0053's performance pass, which sets the work bound.
    fn big_library(playlists: Vec<Playlist>) -> Library {
        let shows: Vec<(String, Vec<ResolverEpisode>)> = (0..200)
            .map(|s| {
                let id = format!("show{s:03}");
                let episodes = (0..500)
                    .map(|e| episode(&format!("{id}-ep{e:03}"), &id, Some(e * 7 + s)))
                    .collect();
                (id, episodes)
            })
            .collect();
        Library {
            playlists: playlists.into_iter().map(|p| (p.id.clone(), p)).collect(),
            subscriptions: shows.iter().map(|(id, _)| id.clone()).collect(),
            episodes: shows.into_iter().collect(),
        }
    }

    fn timed<T>(label: &str, runs: u32, mut work: impl FnMut() -> T) {
        let start = std::time::Instant::now();
        for _ in 0..runs {
            std::hint::black_box(work());
        }
        let per_run = start.elapsed() / runs;
        println!("{label}: {per_run:?} per resolution ({runs} runs)");
    }

    #[test]
    #[ignore = "measurement, run by hand"]
    fn measure_all_shows_worst_case() {
        let lib = big_library(vec![
            playlist(
                "newest",
                vec![all_shows()],
                vec![
                    PlaylistRule::Deduplicate,
                    PlaylistRule::SortByAge {
                        direction: SortDirection::Desc,
                    },
                    PlaylistRule::FirstN {
                        count: 50,
                        polarity: Polarity::Include,
                    },
                ],
            ),
            playlist("everything", vec![all_shows()], vec![]),
        ]);
        timed("100,000 episodes, dedupe + sort + first 50", 5, || {
            resolve(&lib, "newest")
                .map(|r| r.len())
                .expect("should resolve")
        });
        timed("100,000 episodes, no rules", 5, || {
            resolve(&lib, "everything")
                .map(|r| r.len())
                .expect("should resolve")
        });
    }

    #[test]
    #[ignore = "measurement, run by hand"]
    fn measure_library_rows_with_nested_playlists() {
        // Playlists that each include the one before them and then add a show: what the
        // library's compact rows resolve at once, with real nesting. Ten levels fit in the
        // placeholder work bound over this library; thirty do not (each level costs about
        // 200,000 units here), which the last line reports.
        let mut playlists = vec![playlist("l0", vec![all_shows()], vec![])];
        for i in 1..30 {
            playlists.push(playlist(
                &format!("l{i}"),
                vec![included(&format!("l{}", i - 1)), show("show000")],
                vec![PlaylistRule::Deduplicate],
            ));
        }
        let lib = big_library(playlists);
        timed("the 10 library rows, one after another", 1, || {
            (0..10)
                .map(|i| {
                    resolve(&lib, &format!("l{i}"))
                        .map(|r| r.len())
                        .expect("should resolve")
                })
                .collect::<Vec<_>>()
        });
        timed("the deepest of them (10 levels) alone", 3, || {
            resolve(&lib, "l9")
                .map(|r| r.len())
                .expect("should resolve")
        });
        println!(
            "30 levels over 100,000 episodes against the placeholder bound: {}",
            match resolve(&lib, "l29") {
                Ok(r) => format!("resolves, {} episodes", r.len()),
                Err(e) => format!("fails with {e:?}"),
            }
        );
    }

    fn graph(playlists: Vec<Playlist>) -> HashMap<String, Playlist> {
        playlists.into_iter().map(|p| (p.id.clone(), p)).collect()
    }

    fn only(ids: &[&str]) -> RequiredShows {
        RequiredShows::Only(ids.iter().map(|s| s.to_string()).collect())
    }

    #[test]
    fn required_shows_are_the_shows_a_playlist_names() {
        let g = graph(vec![playlist("p", vec![show("a"), show("b")], vec![])]);
        assert_eq!(required_shows(&g, "p"), only(&["a", "b"]));
        assert_eq!(
            required_shows(&g, "p").ids(),
            Some(vec!["a".to_string(), "b".to_string()])
        );
    }

    #[test]
    fn required_shows_follow_included_playlists_and_ignore_unreachable_ones() {
        let g = graph(vec![
            playlist("outer", vec![show("a"), included("inner")], vec![]),
            playlist("inner", vec![show("b")], vec![]),
            playlist("elsewhere", vec![show("z")], vec![]),
        ]);
        assert_eq!(required_shows(&g, "outer"), only(&["a", "b"]));
    }

    #[test]
    fn required_shows_end_on_a_loop_and_ignore_a_missing_playlist() {
        let g = graph(vec![
            playlist(
                "a",
                vec![included("b"), included("gone"), show("x")],
                vec![],
            ),
            playlist("b", vec![included("a"), show("y")], vec![]),
        ]);
        assert_eq!(required_shows(&g, "a"), only(&["x", "y"]));
    }

    #[test]
    fn an_all_shows_source_anywhere_on_the_graph_needs_every_show() {
        let g = graph(vec![
            playlist("outer", vec![show("a"), included("inner")], vec![]),
            playlist("inner", vec![all_shows()], vec![]),
        ]);
        assert_eq!(required_shows(&g, "outer"), RequiredShows::All);
        assert_eq!(required_shows(&g, "outer").ids(), None);
    }

    #[test]
    fn a_long_chain_does_not_overflow_the_walk() {
        let g = graph(
            (0..100_000)
                .map(|i| {
                    let next = if i + 1 < 100_000 {
                        included(&format!("p{}", i + 1))
                    } else {
                        show("end")
                    };
                    playlist(&format!("p{i}"), vec![next], vec![])
                })
                .collect(),
        );
        assert_eq!(required_shows(&g, "p0"), only(&["end"]));
    }

    #[test]
    fn the_shows_for_all_playlists_are_the_union_of_the_shows_they_name() {
        let g = graph(vec![
            playlist("p", vec![show("a"), show("b")], vec![]),
            playlist("q", vec![show("b"), show("c"), included("p")], vec![]),
        ]);
        assert_eq!(required_shows_for_all(&g), only(&["a", "b", "c"]));
    }

    #[test]
    fn any_all_shows_source_among_the_playlists_needs_every_show() {
        let g = graph(vec![
            playlist("p", vec![show("a")], vec![]),
            playlist("q", vec![all_shows()], vec![]),
        ]);
        assert_eq!(required_shows_for_all(&g), RequiredShows::All);
        assert_eq!(required_shows_for_all(&g).ids(), None);
    }

    #[test]
    fn no_playlists_need_no_shows() {
        assert_eq!(required_shows_for_all(&graph(vec![])), only(&[]));
    }

    #[test]
    fn a_library_groups_rows_by_show_and_resolves() {
        let rows = vec![
            episode("a2", "a", Some(20)),
            episode("b1", "b", Some(15)),
            episode("a1", "a", Some(10)),
        ];
        let lib = Library::from_rows(
            vec![playlist("p", vec![all_shows()], vec![])],
            vec!["a".to_string(), "b".to_string()],
            rows,
        );
        assert_eq!(ids(resolve(&lib, "p")), ["a2", "b1", "a1"]);
        assert_eq!(lib.episodes["a"].len(), 2);
    }

    #[test]
    fn the_trace_counts_what_the_sources_give_and_what_is_left_after_each_rule() {
        let inner = playlist(
            "inner",
            vec![show("b")],
            vec![PlaylistRule::FirstN {
                count: 1,
                polarity: Polarity::Include,
            }],
        );
        let outer = playlist(
            "outer",
            vec![show("a"), included("inner")],
            vec![
                PlaylistRule::Deduplicate,
                PlaylistRule::FirstN {
                    count: 2,
                    polarity: Polarity::Include,
                },
                PlaylistRule::FirstN {
                    count: 1,
                    polarity: Polarity::Exclude,
                },
            ],
        );
        let lib = library(
            vec![inner, outer],
            &[
                (
                    "a",
                    vec![
                        episode("a1", "a", Some(3)),
                        episode("a2", "a", Some(2)),
                        episode("a3", "a", Some(1)),
                    ],
                ),
                (
                    "b",
                    vec![episode("b1", "b", Some(9)), episode("b2", "b", Some(8))],
                ),
            ],
        );
        let counts = trace_counts(&lib, "outer").expect("resolves");
        // Three from a, one from inner (its own first-1 rule is not shown), then 2, then 1.
        assert_eq!(counts.from_sources, 4);
        assert_eq!(counts.after_rule, vec![4, 2, 1]);
        assert_eq!(
            counts.after_rule.last().copied(),
            Some(resolve(&lib, "outer").expect("resolves").len())
        );
    }

    #[test]
    fn the_trace_of_a_playlist_that_is_not_there_fails() {
        let lib = library(vec![], &[]);
        assert_eq!(
            trace_counts(&lib, "nope"),
            Err(ResolveError::PlaylistNotFound)
        );
    }
}
