//! Resolves a playlist's query into an ordered episode list. Pure: it reads a snapshot of
//! the library and touches no storage. See ADR-0027, ADR-0047, ADR-0048, ADR-0050 and
//! ADR-0053.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use crate::domain::{Episode, Playlist, PlaylistRule, PlaylistSource, Polarity, SortDirection};

/// The most work one resolution may do before it fails, counting every playlist expanded
/// and every episode handled, nested work included (ADR-0053).
///
/// A placeholder. The real number comes from performance testing with a worst-case
/// library (ADR-0053, "Open for the build").
pub const WORK_BOUND: usize = 5_000_000;

/// A snapshot of what resolution reads.
#[derive(Debug, Default)]
pub struct Library {
    pub playlists: HashMap<String, Playlist>,
    /// Subscription ids in the library's order (alphabetical). All shows and "by source"
    /// read this order.
    pub subscriptions: Vec<String>,
    /// Episodes by subscription id, in no particular order.
    pub episodes: HashMap<String, Vec<Episode>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolveError {
    /// The playlist asked for does not exist.
    PlaylistNotFound,
    /// The work bound was passed. There is no partial result (ADR-0053).
    WorkBoundExceeded,
}

/// Resolves `playlist_id` against `library` with the standard work bound.
pub fn resolve<'a>(
    library: &'a Library,
    playlist_id: &str,
) -> Result<Vec<&'a Episode>, ResolveError> {
    resolve_with_bound(library, playlist_id, WORK_BOUND)
}

/// As [`resolve`], with an explicit work bound (for tests).
pub fn resolve_with_bound<'a>(
    library: &'a Library,
    playlist_id: &str,
    bound: usize,
) -> Result<Vec<&'a Episode>, ResolveError> {
    let playlist = library
        .playlists
        .get(playlist_id)
        .ok_or(ResolveError::PlaylistNotFound)?;
    let mut walk = Walk {
        library,
        bound,
        work: 0,
        path: Vec::new(),
    };
    let items = walk.playlist(playlist)?;
    Ok(items.into_iter().map(|item| item.episode).collect())
}

/// Which source an episode came through, as the per-source rules see it: the index in
/// the Sources section, and the show's place in the library for All shows (0 otherwise).
/// An included playlist is one source, so its episodes all carry its index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct SourceKey {
    section: usize,
    show: usize,
}

#[derive(Debug, Clone, Copy)]
struct Item<'a> {
    episode: &'a Episode,
    source: SourceKey,
}

struct Walk<'a> {
    library: &'a Library,
    bound: usize,
    work: usize,
    /// Playlists being resolved, root first (ADR-0048).
    path: Vec<&'a str>,
}

impl<'a> Walk<'a> {
    fn charge(&mut self, amount: usize) -> Result<(), ResolveError> {
        self.work = self.work.saturating_add(amount);
        if self.work > self.bound {
            Err(ResolveError::WorkBoundExceeded)
        } else {
            Ok(())
        }
    }

    fn playlist(&mut self, playlist: &'a Playlist) -> Result<Vec<Item<'a>>, ResolveError> {
        self.charge(1)?;
        self.path.push(playlist.id.as_str());

        let mut items: Vec<Item<'a>> = Vec::new();
        for (section, source) in playlist.sources.iter().enumerate() {
            match source {
                PlaylistSource::Subscription { id } => {
                    let mut episodes = self.show_episodes(id);
                    self.charge(episodes.len())?;
                    sort_natural(&mut episodes);
                    let source = SourceKey { section, show: 0 };
                    items.extend(episodes.into_iter().map(|episode| Item { episode, source }));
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
                    let inner = self.playlist(included)?;
                    self.charge(inner.len())?;
                    let source = SourceKey { section, show: 0 };
                    items.extend(inner.into_iter().map(|item| Item {
                        episode: item.episode,
                        source,
                    }));
                }
                PlaylistSource::AllShows => {
                    let mut merged: Vec<Item<'a>> = Vec::new();
                    for (show, id) in self.library.subscriptions.iter().enumerate() {
                        let source = SourceKey { section, show };
                        merged.extend(
                            self.show_episodes(id)
                                .into_iter()
                                .map(|episode| Item { episode, source }),
                        );
                    }
                    self.charge(merged.len())?;
                    // One big show: merged by release date, newest first.
                    sort_natural_items(&mut merged);
                    items.extend(merged);
                }
            }
        }

        for rule in &playlist.rules {
            apply_rule(rule, &mut items);
        }

        self.path.pop();
        Ok(items)
    }

    fn show_episodes(&self, subscription_id: &str) -> Vec<&'a Episode> {
        self.library
            .episodes
            .get(subscription_id)
            .map(|episodes| episodes.iter().collect())
            .unwrap_or_default()
    }
}

/// Newest first, undated last; equal dates fall back to the episode id so the order is
/// stable between resolutions.
fn natural_order(a: &Episode, b: &Episode) -> Ordering {
    by_age(a, b, SortDirection::Desc).then_with(|| a.id.cmp(&b.id))
}

fn sort_natural(episodes: &mut [&Episode]) {
    episodes.sort_by(|a, b| natural_order(a, b));
}

fn sort_natural_items(items: &mut [Item<'_>]) {
    items.sort_by(|a, b| natural_order(a.episode, b.episode));
}

/// Compares by release time in `direction`, with undated episodes after dated ones in
/// both directions.
fn by_age(a: &Episode, b: &Episode, direction: SortDirection) -> Ordering {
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

fn apply_rule(rule: &PlaylistRule, items: &mut Vec<Item<'_>>) {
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
        // A stable sort: ties keep the order the rules above left, so a later sort is the
        // primary order and an earlier one only breaks ties (ADR-0047).
        PlaylistRule::SortByAge { direction } => {
            items.sort_by(|a, b| by_age(a.episode, b.episode, *direction));
        }
        PlaylistRule::SortBySource => items.sort_by_key(|item| item.source),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{DownloadStatus, PlaybackStatus};

    fn episode(id: &str, subscription: &str, pub_date: Option<i64>) -> Episode {
        Episode {
            id: id.to_string(),
            feed_guid: id.to_string(),
            subscription_id: subscription.to_string(),
            title: id.to_string(),
            description: None,
            pub_date,
            duration_secs: None,
            enclosure_url: format!("https://example.com/{id}.mp3"),
            artwork_url: None,
            playback_status: PlaybackStatus::Unplayed,
            playback_position_secs: None,
            download_status: DownloadStatus::NotDownloaded,
            is_flagged: false,
            file_size_bytes: None,
            local_path: None,
        }
    }

    fn show(id: &str) -> PlaylistSource {
        PlaylistSource::Subscription { id: id.to_string() }
    }

    fn included(id: &str) -> PlaylistSource {
        PlaylistSource::Playlist { id: id.to_string() }
    }

    fn playlist(id: &str, sources: Vec<PlaylistSource>, rules: Vec<PlaylistRule>) -> Playlist {
        Playlist {
            id: id.to_string(),
            name: id.to_string(),
            sources,
            rules,
        }
    }

    fn library(playlists: Vec<Playlist>, shows: &[(&str, Vec<Episode>)]) -> Library {
        Library {
            playlists: playlists.into_iter().map(|p| (p.id.clone(), p)).collect(),
            subscriptions: shows.iter().map(|(id, _)| (*id).to_string()).collect(),
            episodes: shows
                .iter()
                .map(|(id, episodes)| ((*id).to_string(), episodes.clone()))
                .collect(),
        }
    }

    fn ids(result: Result<Vec<&Episode>, ResolveError>) -> Vec<String> {
        result
            .expect("resolution should succeed")
            .into_iter()
            .map(|e| e.id.clone())
            .collect()
    }

    /// Show `a` has a1 (oldest) .. a3 (newest); show `b` has b1, b2.
    fn two_shows() -> Vec<(&'static str, Vec<Episode>)> {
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
        let lib = library(
            vec![playlist("p", vec![PlaylistSource::AllShows], vec![])],
            &two_shows(),
        );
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
                vec![PlaylistSource::AllShows],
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
                vec![PlaylistSource::AllShows],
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
                    vec![show("a"), PlaylistSource::AllShows],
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
        // One playlist plus three episodes is four units of work.
        assert!(resolve_with_bound(&lib, "p", 4).is_ok());
        assert_eq!(
            resolve_with_bound(&lib, "p", 3).err(),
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
}
