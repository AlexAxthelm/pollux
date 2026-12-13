use std::fmt;

use serde::{Deserialize, Serialize};

/// One step of a playback route (ADR-0044, amended by ADR-0054).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum RouteStep {
    /// A playlist, and the entry in its Sources section that the episode came through. The
    /// entry's id, not its target or position, so that a reorder keeps the identity of the
    /// playing copy and removing then adding a source does not.
    Playlist {
        playlist_id: String,
        entry_id: String,
    },
    /// The episode was played from the queue. Valid only at the head of a route, at most
    /// once. It has no playlist and no entry, supplies no settings, and is added by queue
    /// playback only: it is not a playlist source and resolution never produces it.
    Queue,
}

/// The path an episode was reached by, from where playback started down to the entry that
/// provided it, optionally with a [`RouteStep::Queue`] at the head. The episode's show is
/// the provider at the end and is named by the episode itself.
///
/// The **origin** is the route without the queue step: settings, "By source" statistics and
/// the identity of a playlist copy (ADR-0049) all use it. Whether an episode was queued is
/// read from the head, never stored separately.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(try_from = "Vec<RouteStep>", into = "Vec<RouteStep>")]
pub struct PlaybackRoute {
    steps: Vec<RouteStep>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteError {
    /// A queue step anywhere but the head, or more than one.
    MisplacedQueueStep,
}

impl fmt::Display for RouteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RouteError::MisplacedQueueStep => {
                write!(
                    f,
                    "a queue step may only be the first step of a route, once"
                )
            }
        }
    }
}

impl TryFrom<Vec<RouteStep>> for PlaybackRoute {
    type Error = RouteError;

    fn try_from(steps: Vec<RouteStep>) -> Result<Self, RouteError> {
        if steps
            .iter()
            .skip(1)
            .any(|step| matches!(step, RouteStep::Queue))
        {
            return Err(RouteError::MisplacedQueueStep);
        }
        Ok(PlaybackRoute { steps })
    }
}

impl From<PlaybackRoute> for Vec<RouteStep> {
    fn from(route: PlaybackRoute) -> Self {
        route.steps
    }
}

impl PlaybackRoute {
    /// A route of playlist steps only, as resolution produces it.
    pub fn from_playlist_steps(steps: impl IntoIterator<Item = (String, String)>) -> Self {
        PlaybackRoute {
            steps: steps
                .into_iter()
                .map(|(playlist_id, entry_id)| RouteStep::Playlist {
                    playlist_id,
                    entry_id,
                })
                .collect(),
        }
    }

    pub fn steps(&self) -> &[RouteStep] {
        &self.steps
    }

    /// Played from the queue: the head is a queue step.
    pub fn is_queued(&self) -> bool {
        matches!(self.steps.first(), Some(RouteStep::Queue))
    }

    /// The steps without a queue step at the head.
    pub fn origin(&self) -> &[RouteStep] {
        if self.is_queued() {
            &self.steps[1..]
        } else {
            &self.steps
        }
    }

    /// The route this one has with the queue step removed, as a pending queue entry
    /// stores it (ADR-0054: queueing from a queued episode strips the prefix, so queue
    /// steps never nest).
    pub fn into_origin(self) -> PlaybackRoute {
        PlaybackRoute {
            steps: self.origin().to_vec(),
        }
    }

    /// The route of an entry that has left the pending queue and started: a queue step at
    /// the head of its origin. Already queued routes are not prefixed again.
    pub fn into_queued(self) -> PlaybackRoute {
        if self.is_queued() {
            return self;
        }
        let mut steps = Vec::with_capacity(self.steps.len() + 1);
        steps.push(RouteStep::Queue);
        steps.extend(self.steps);
        PlaybackRoute { steps }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(playlist: &str, entry: &str) -> RouteStep {
        RouteStep::Playlist {
            playlist_id: playlist.to_string(),
            entry_id: entry.to_string(),
        }
    }

    fn route(steps: Vec<RouteStep>) -> PlaybackRoute {
        PlaybackRoute::try_from(steps).expect("the route should be valid")
    }

    #[test]
    fn a_queue_step_is_valid_only_at_the_head_and_once() {
        assert!(PlaybackRoute::try_from(vec![RouteStep::Queue, step("a", "e")]).is_ok());
        assert!(PlaybackRoute::try_from(vec![RouteStep::Queue]).is_ok());
        assert_eq!(
            PlaybackRoute::try_from(vec![step("a", "e"), RouteStep::Queue]),
            Err(RouteError::MisplacedQueueStep)
        );
        assert_eq!(
            PlaybackRoute::try_from(vec![RouteStep::Queue, RouteStep::Queue]),
            Err(RouteError::MisplacedQueueStep)
        );
    }

    #[test]
    fn queued_is_read_from_the_head_and_the_origin_leaves_it_out() {
        let direct = route(vec![step("commute", "e1"), step("news", "e2")]);
        assert!(!direct.is_queued());
        assert_eq!(direct.origin(), direct.steps());

        let queued = direct.clone().into_queued();
        assert!(queued.is_queued());
        assert_eq!(queued.steps()[0], RouteStep::Queue);
        assert_eq!(queued.origin(), direct.steps());
    }

    #[test]
    fn queue_steps_never_nest() {
        let direct = route(vec![step("commute", "e1")]);
        let queued = direct.clone().into_queued();
        assert_eq!(queued.clone().into_queued(), queued);
        assert_eq!(queued.into_origin(), direct);
    }

    #[test]
    fn a_stored_route_that_is_not_valid_does_not_load() {
        let bad = r#"[{"Playlist":{"playlist_id":"a","entry_id":"e"}},"Queue"]"#;
        assert!(serde_json::from_str::<PlaybackRoute>(bad).is_err());
        let good = r#"["Queue",{"Playlist":{"playlist_id":"a","entry_id":"e"}}]"#;
        let loaded: PlaybackRoute = serde_json::from_str(good).expect("a valid route loads");
        assert!(loaded.is_queued());
        assert_eq!(
            serde_json::to_string(&loaded).expect("a route serializes"),
            good
        );
    }
}
