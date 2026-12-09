//! Player policy. The shell owns the audio engine (see `capabilities::player`); this
//! module decides what it should do: which source to load, where to start, how far a
//! skip goes, when position is persisted, and when an episode counts as played.
//!
//! Engine-originated news arrives as ordinary events (`PlayerTick`, `PlayerEnded`, …)
//! rather than request results, mirroring how download progress is reported.
//!
//! # Sessions
//!
//! Every `Load` gets a fresh *session* id, and the shell tags everything the engine
//! reports with the session of the item that produced it. The core ignores news from
//! any session but the current one, so a late tick, end-of-file or failure from a
//! replaced item (a source swap, a retry, or a different episode) can't touch the
//! current one.
//!
//! # When an episode counts as played
//!
//! The decision is made at the moments the listener *leaves* the episode, never as a
//! side effect of saving progress:
//!
//! - the engine reaches the end of the file (natural completion), or they scrub to the very end;
//! - they start another episode while within the tolerance of the end.
//!
//! A pause is not leaving, even in the last seconds (ADR-0052): it saves the place and keeps the
//! episode and its context, so Play resumes it.
//!
//! Periodic and background saves only ever record "in progress" and a position, so
//! listening on through the last seconds with the screen locked is never cut short or
//! reset. A system interruption (a call, unplugged headphones) is not leaving: it
//! pauses and keeps the place so playback can resume to the end.

use crux_core::{render::render, Command};

use crate::app::{
    enqueue_download, fail_download, reset_to_not_downloaded, Event, DESCRIPTION_PREVIEW_CHARS,
};
use crate::capabilities::player::{MediaSource, PlayerOperation, PlayerResult};
use crate::capabilities::storage::{StorageOperation, StorageResult};
use crate::defaults::{CONTEXT_SAVE_ATTEMPTS, PLAYED_TOLERANCE_SECS, POSITION_CHECKPOINT_SECS};
use crate::domain::{DownloadStatus, Episode, EpisodeSource, PlaybackRoute, PlaybackStatus};
use crate::effect::Effect;
use crate::html::strip_html_preview;
use crate::model::{ActivePlayback, Model};
use crate::playlist_advance;
use crate::settings::resolve_for_route;
use crate::view_model::PlayerView;

#[cfg(test)]
mod context_save_tests;
#[cfg(test)]
mod download_declined_tests;
#[cfg(test)]
mod download_loop_tests;
#[cfg(test)]
mod download_recovery_tests;
#[cfg(test)]
mod interruption_resume_tests;
#[cfg(test)]
mod metadata_refresh_tests;
#[cfg(test)]
mod played_tests;
#[cfg(test)]
mod settings_tests;
#[cfg(test)]
mod tests;

type Cmd = Command<Effect, Event>;

/// Where an episode should play from: its downloaded file when we have one, else the
/// network.
fn source_for(episode: &Episode) -> MediaSource {
    match (&episode.download_status, &episode.local_path) {
        (DownloadStatus::Downloaded, Some(path)) => MediaSource::Local {
            local_path: path.clone(),
        },
        _ => MediaSource::Stream {
            url: episode.enclosure_url.clone(),
        },
    }
}

/// Issues an engine operation. Its resolution comes back tagged with `session`, so an
/// error from a replaced item is dropped rather than blamed on the current one.
fn player_op(session: u32, op: PlayerOperation) -> Cmd {
    Command::request_from_shell(op).then_send(move |r| Event::PlayerResponded {
        session,
        result: Box::new(r),
    })
}

/// Downloads what playback is streaming, unless the listener turned that download away
/// (cancelled it, or deleted the file). Every download playback starts on its own goes
/// through here: starting an episode, resuming one whose download never started or failed,
/// and replacing a file the engine lost. Only an explicit request (`DownloadEpisode`) can
/// override a decline.
fn auto_download(model: &mut Model, episode_id: &str) -> Cmd {
    if model.declined_downloads.contains(episode_id) {
        return Command::done();
    }
    enqueue_download(model, episode_id)
}

/// Hands out the next session id. Ids only ever increase, across episodes.
fn next_session(model: &mut Model) -> u32 {
    model.player_sessions += 1;
    model.player_sessions
}

/// Persists an episode's playback state. Best-effort: a failed write only costs
/// durability (the next checkpoint retries), so the result is dropped.
fn persist_playback(episode_id: &str, status: PlaybackStatus, position_secs: Option<u32>) -> Cmd {
    Command::request_from_shell(StorageOperation::UpdatePlaybackStatus {
        episode_id: episode_id.to_string(),
        status,
        position_secs,
    })
    .then_send(|r| Event::PlaybackPersisted(Box::new(r)))
}

fn save_play_context(episode_id: &str, source: &EpisodeSource, route: &PlaybackRoute) -> Cmd {
    let id = episode_id.to_string();
    Command::request_from_shell(StorageOperation::SavePlayContext {
        episode_id: episode_id.to_string(),
        source: source.clone(),
        // A route is a list of ids and cannot fail to serialize; an empty one is the safe
        // reading if it somehow did, since a route only narrows where settings come from.
        route_json: serde_json::to_string(route).unwrap_or_else(|_| "[]".to_string()),
    })
    .then_send(move |r| Event::PlayContextSaved {
        episode_id: id.clone(),
        result: Box::new(r),
    })
}

/// A play-context save resolved. Success means a relaunch will restore this episode; a
/// failure leaves it unsaved, and every checkpoint retries until it lands. News about an
/// episode that has since been replaced says nothing about the current one.
pub(crate) fn on_context_saved(model: &mut Model, episode_id: &str, result: &StorageResult) -> Cmd {
    if let Some(active) = model
        .active_playback
        .as_mut()
        .filter(|a| a.episode.id == episode_id)
    {
        active.context_saved = !matches!(result, StorageResult::Error(_));
        if !active.context_saved {
            active.context_save_failures += 1;
        }
    }
    Command::done()
}

fn clear_play_context() -> Cmd {
    Command::request_from_shell(StorageOperation::ClearPlayContext)
        .then_send(|r| Event::PlaybackPersisted(Box::new(r)))
}

/// Mirrors a playback-state change onto the feed on screen, if that episode is loaded,
/// so its row updates without a reload (see the note at `SelectSubscription`).
fn sync_episode_row(
    model: &mut Model,
    episode_id: &str,
    status: &PlaybackStatus,
    position_secs: Option<u32>,
) {
    if let Some(row) = model.episodes.iter_mut().find(|e| e.id == episode_id) {
        row.playback_status = status.clone();
        row.playback_position_secs = position_secs;
    }
    // The same for the open playlist's row, if it is shown there.
    crate::playlist_view::sync_row(model, episode_id, status, position_secs);
}

/// The duration to judge the end by: the engine's once known, else the feed's.
fn known_duration(active: &ActivePlayback) -> Option<u32> {
    active.duration_secs.or(active.episode.duration_secs)
}

/// Whether the playhead is close enough to the end to count as finished. The tolerance
/// is `PLAYED_TOLERANCE_SECS`, but never more than a quarter of the episode, so a short
/// clip isn't "finished" almost as soon as it starts. An unknown (or zero) duration is
/// never in the tail: only the engine reaching the end can finish such an episode.
fn in_tail(active: &ActivePlayback) -> bool {
    let Some(duration) = known_duration(active).filter(|&d| d > 0) else {
        return false;
    };
    let tolerance = PLAYED_TOLERANCE_SECS.min(duration / 4);
    active.position_secs.saturating_add(tolerance) >= duration
}

/// Persists the current position as in-progress. Called on seek, interruption,
/// backgrounding and every `POSITION_CHECKPOINT_SECS` of playback. It never decides
/// "played": see the module docs.
fn checkpoint(model: &mut Model) -> Cmd {
    // Waiting after a failed advance, the finished episode is already played and its context
    // cleared. Saving it as in progress would undo both.
    if model.advance_retry.is_some() {
        return Command::done();
    }
    let Some(active) = model.active_playback.as_mut() else {
        return Command::done();
    };
    let position = Some(active.position_secs);
    active.last_checkpoint_secs = active.position_secs;
    active.episode.playback_status = PlaybackStatus::InProgress;
    active.episode.playback_position_secs = position;
    let id = active.episode.id.clone();
    // Retry an unconfirmed context save, but not for ever: after enough failures the write
    // is one that won't succeed, and trying again at every checkpoint only costs writes.
    let retry_context =
        !active.context_saved && active.context_save_failures < CONTEXT_SAVE_ATTEMPTS;
    let unsaved_context = retry_context.then(|| (active.source.clone(), active.route.clone()));
    sync_episode_row(model, &id, &PlaybackStatus::InProgress, position);
    let write = persist_playback(&id, PlaybackStatus::InProgress, position);
    match unsaved_context {
        Some((source, route)) => write.and(save_play_context(&id, &source, &route)),
        None => write,
    }
}

/// Finishes the active episode: marked played with its position reset, the saved
/// context cleared, the engine stopped, and the player inactive. An episode played from a
/// playlist moves on first (`playlist_advance`); one played from a show does not advance yet
/// (ADR-0006 stands for shows), and this is where it ends.
pub(crate) fn complete(model: &mut Model) -> Cmd {
    crate::playlist_view::mark_dirty(model);
    model.advance = None;
    model.advance_retry = None;
    let Some(active) = model.active_playback.take() else {
        return Command::done();
    };
    let id = active.episode.id;
    sync_episode_row(model, &id, &PlaybackStatus::Played, Some(0));
    persist_playback(&id, PlaybackStatus::Played, Some(0))
        .and(clear_play_context())
        .and(player_op(active.session, PlayerOperation::Stop))
        .and(render())
}

/// The active episode reached its end (the engine reported it, or the listener scrubbed
/// there). One played from a playlist moves on to what follows it; any other ends playback.
fn finish(model: &mut Model) -> Cmd {
    match playlist_advance::begin(model) {
        Some(cmd) => cmd,
        None => complete(model),
    }
}

/// Marks the active episode played and lets it go, without stopping the engine or clearing the
/// saved context: the next episode is about to replace both.
pub(crate) fn settle_finished(model: &mut Model) -> Cmd {
    crate::playlist_view::mark_dirty(model);
    let Some(active) = model.active_playback.take() else {
        return Command::done();
    };
    let id = active.episode.id;
    sync_episode_row(model, &id, &PlaybackStatus::Played, Some(0));
    persist_playback(&id, PlaybackStatus::Played, Some(0))
}

/// A playlist episode finished and what follows it could not be worked out (ADR-0049, and
/// "A failed resolution" in `playlists-playback`). The episode is completed as usual (played,
/// position reset, saved context cleared, engine stopped), but the player stays on it, stopped
/// and showing `message`, so that Play can try the resolution again. This waiting state is
/// held in memory only: after a restart nothing is restored.
pub(crate) fn wait_after_failed_advance(model: &mut Model, message: &str) -> Cmd {
    crate::playlist_view::mark_dirty(model);
    let Some(active) = model.active_playback.as_mut() else {
        return Command::done();
    };
    active.is_playing = false;
    active.loaded = false;
    active.resume_after_interruption = false;
    active.error = Some(message.to_string());
    active.episode.playback_status = PlaybackStatus::Played;
    active.episode.playback_position_secs = Some(0);
    // Nothing is saved for it any more, so no checkpoint retries a context save.
    active.context_saved = true;
    let (id, session) = (active.episode.id.clone(), active.session);
    sync_episode_row(model, &id, &PlaybackStatus::Played, Some(0));
    persist_playback(&id, PlaybackStatus::Played, Some(0))
        .and(clear_play_context())
        .and(player_op(session, PlayerOperation::Stop))
        .and(render())
}

/// Settles the episode about to be replaced by another: played if it was left in the
/// tail, otherwise its place is saved.
fn leave_for_another(model: &mut Model) -> Cmd {
    let Some(active) = model.active_playback.as_ref() else {
        return Command::done();
    };
    if !in_tail(active) {
        return checkpoint(model);
    }
    let id = active.episode.id.clone();
    sync_episode_row(model, &id, &PlaybackStatus::Played, Some(0));
    persist_playback(&id, PlaybackStatus::Played, Some(0))
}

/// Whether `session` is the current load's, i.e. the news is not stale.
pub(crate) fn is_current(model: &Model, session: u32) -> bool {
    model
        .active_playback
        .as_ref()
        .is_some_and(|a| a.session == session)
}

/// Starts playing `episode_id` from the feed on screen. If it is already the active episode it
/// carries on in place, now played from this show (ADR-0029: playing from a show makes the show
/// the active context).
pub(crate) fn play_episode(model: &mut Model, episode_id: &str) -> Cmd {
    // An explicit selection supersedes a playlist start that is still waiting on its reads.
    model.playlist_play = None;
    if let Some(active) = model.active_playback.as_ref().filter(|a| {
        a.episode.id == episode_id && model.advance.is_none() && model.advance_retry.is_none()
    }) {
        let source = EpisodeSource::Subscription {
            id: active.episode.subscription_id.clone(),
        };
        return resume_in_context(model, source, PlaybackRoute::default(), true);
    }
    let Some(episode) = model.episodes.iter().find(|e| e.id == episode_id).cloned() else {
        return render();
    };
    // Started from this episode's feed: a feed's episode list is where this event starts
    // playback. (A playlist starts it through `playlists::play_from_playlist`.)
    let source = EpisodeSource::Subscription {
        id: episode.subscription_id.clone(),
    };
    // Played from a show, so it passed through no playlist.
    start_episode(model, episode, source, PlaybackRoute::default(), true)
}

/// The episode the listener chose is the one already playing, so nothing is loaded again: it is
/// now played from `source`, by `route` (a queue step at the head is not part of that,
/// ADR-0054), and resumes if it was paused. When that is a different context from the one it was
/// started in, the saved context follows, so that it advances from where the listener last chose
/// it. Not used while a move-on is in flight or waiting: the episode has finished then, and
/// choosing it again starts it afresh.
pub(crate) fn resume_in_context(
    model: &mut Model,
    source: EpisodeSource,
    route: PlaybackRoute,
    autoplay: bool,
) -> Cmd {
    let Some(active) = model.active_playback.as_mut() else {
        return Command::done();
    };
    let changed = active.source != source || active.route.origin() != route.origin();
    let save = changed.then(|| {
        active.source = source.clone();
        active.route = route.clone();
        // The new context is only a request until storage confirms it.
        active.context_saved = false;
        active.context_save_failures = 0;
        save_play_context(&active.episode.id, &source, &route)
    });
    if changed {
        // The same episode now played from another context takes that context's settings.
        crate::settings::refresh_active(model);
    }
    // A Pause or interruption that arrived while a playlist start was reading is kept: the
    // context changes, the sound does not start.
    let resumed = if autoplay {
        play(model)
    } else {
        Command::done()
    };
    match save {
        Some(save) => save.and(resumed).and(render()),
        None => resumed.and(render()),
    }
}

/// Starts `episode` from `source`, reached by `route`: settles whatever was playing, loads the
/// episode, and saves the context a relaunch restores. The one place playback starts, whether
/// from a show or a playlist. With `autoplay` off the episode is cued, paused, at its place.
pub(crate) fn start_episode(
    model: &mut Model,
    episode: Episode,
    source: EpisodeSource,
    route: PlaybackRoute,
    autoplay: bool,
) -> Cmd {
    let episode_id = episode.id.clone();
    let episode_id = episode_id.as_str();
    // Starting something changes what is in progress, and ends any move-on in flight and any
    // wait after a failed one.
    crate::playlist_view::mark_dirty(model);
    model.advance = None;
    model.advance_retry = None;

    // Whatever was playing keeps its place (or counts as played) before it's replaced.
    let outgoing = leave_for_another(model);

    let media = source_for(&episode);
    // A played episode restarts from the top; otherwise resume with the usual rewind.
    let saved = match episode.playback_status {
        PlaybackStatus::Played => 0,
        _ => episode.playback_position_secs.unwrap_or(0),
    };
    // The settings along the route it is played by, resolved now and kept with the episode.
    let settings = resolve_for_route(model, &episode.subscription_id, &route);
    let start = saved.saturating_sub(settings.resume_rewind_secs);

    let mut playing_episode = episode.clone();
    playing_episode.playback_status = PlaybackStatus::InProgress;
    playing_episode.playback_position_secs = Some(start);
    sync_episode_row(model, episode_id, &PlaybackStatus::InProgress, Some(start));
    let streaming = matches!(media, MediaSource::Stream { .. });
    let session = next_session(model);
    model.active_playback = Some(ActivePlayback {
        episode: playing_episode,
        session,
        position_secs: start,
        duration_secs: None,
        is_playing: autoplay,
        media: media.clone(),
        source: source.clone(),
        route: route.clone(),
        settings,
        loaded: true,
        last_checkpoint_secs: start,
        resume_after_interruption: false,
        // The save below is only a request until storage confirms it.
        context_saved: false,
        context_save_failures: 0,
        local_unusable: false,
        error: None,
    });

    let mut cmd = outgoing
        .and(persist_playback(
            episode_id,
            PlaybackStatus::InProgress,
            Some(start),
        ))
        .and(save_play_context(episode_id, &source, &route))
        .and(player_op(
            session,
            PlayerOperation::Load {
                session,
                media,
                start_secs: start,
                autoplay,
            },
        ));
    // Streaming now, local later: kick off the download so the copy is there next
    // time (and for the mid-play swap in `on_download_completed`).
    if streaming {
        cmd = cmd.and(auto_download(model, episode_id));
    }
    cmd.and(render())
}

/// Resumes the active episode, rewinding slightly for context.
pub(crate) fn play(model: &mut Model) -> Cmd {
    // A playlist start still reading: Play takes back an earlier request for silence. This comes
    // first on purpose: with nothing playing yet, the early return below would otherwise skip it.
    if let Some(pending) = model.playlist_play.as_mut() {
        pending.autoplay = true;
    }
    // The episode has ended and a move-on is reading: what the listener asks for is whether the
    // successor starts, and the finished episode is not played again. A Play that follows a Pause
    // (or an interruption) during the read takes back the request for silence.
    if let Some(advance) = model.advance.as_mut() {
        if advance.autoplay {
            return Command::done();
        }
        advance.autoplay = true;
        if let Some(active) = model.active_playback.as_mut() {
            active.is_playing = true;
            active.resume_after_interruption = false;
        }
        return render();
    }
    // After a failed move-on, Play tries the resolution again; the episode that finished is
    // not played again.
    if model.advance_retry.is_some() {
        return playlist_advance::retry(model);
    }
    if model.active_playback.as_ref().is_none_or(|a| a.is_playing) {
        return Command::done();
    }
    // A restored (or errored) episode has nothing loaded, so it needs a fresh session.
    let needs_load = model.active_playback.as_ref().is_some_and(|a| !a.loaded);
    let fresh = needs_load.then(|| next_session(model));
    let rewind = model
        .active_playback
        .as_ref()
        .map(|a| a.settings.resume_rewind_secs);
    let (Some(rewind), Some(active)) = (rewind, model.active_playback.as_mut()) else {
        return Command::done();
    };
    active.error = None;
    active.is_playing = true;
    // The listener took over: an interruption ending later must not second-guess them.
    active.resume_after_interruption = false;
    let rewound = active.position_secs.saturating_sub(rewind);
    active.position_secs = rewound;
    let cmd = if let Some(session) = fresh {
        active.session = session;
        active.loaded = true;
        player_op(
            session,
            PlayerOperation::Load {
                session,
                media: active.media.clone(),
                start_secs: rewound,
                autoplay: true,
            },
        )
    } else {
        let session = active.session;
        player_op(session, PlayerOperation::Seek { secs: rewound })
            .and(player_op(session, PlayerOperation::Play))
    };
    // Still streaming with no file coming (a restored episode whose download was never
    // started, or failed): playing is the moment to try again, as starting an episode
    // does. A download already queued or underway is left alone, and so is one whose file
    // already proved bad: that is a different problem, and fetching it again on every play
    // would never end.
    let retry = (matches!(active.media, MediaSource::Stream { .. }) && !active.local_unusable)
        .then(|| active.episode.id.clone());
    match retry {
        Some(id) => cmd.and(auto_download(model, &id)).and(render()),
        None => cmd.and(render()),
    }
}

/// A Pause or an interruption while a playlist start is still reading: the episode, when it
/// arrives, is cued paused and not started (06-01). It applies whether or not anything is
/// playing now, since the start would otherwise begin sound the listener has just stopped.
fn cue_pending_start_paused(model: &mut Model) {
    if let Some(pending) = model.playlist_play.as_mut() {
        pending.autoplay = false;
    }
}

/// An explicit pause (the pause button, the lock screen, headphone controls). It saves the
/// place and nothing else, wherever the episode is, the last seconds included: pausing near
/// the end does not mark the episode played or clear its context, so Play resumes it and, from
/// a playlist, carries on in the playlist (ADR-0052). An episode is marked played when it ends,
/// or when the listener starts something else within the played tolerance (`leave_for_another`).
pub(crate) fn pause(model: &mut Model) -> Cmd {
    cue_pending_start_paused(model);
    let Some(active) = model.active_playback.as_mut() else {
        return Command::done();
    };
    // The listener's pause settles it even if an interruption already paused playback:
    // that interruption ending later must not start audio they have just stopped.
    active.resume_after_interruption = false;
    if !active.is_playing {
        return Command::done();
    }
    active.is_playing = false;
    let session = active.session;
    // The episode has ended and a move-on is reading, so there is nothing to pause. What the
    // listener asked for is silence, and that outlasts the read: the successor is cued, not
    // started.
    if let Some(advance) = model.advance.as_mut() {
        advance.autoplay = false;
        return render();
    }
    player_op(session, PlayerOperation::Pause)
        .and(checkpoint(model))
        .and(render())
}

/// The system paused playback (a call, Siri, unplugged headphones). That is not the
/// listener leaving: the place is saved and the episode stays active, so playback can
/// resume and play out the final seconds. When `resumable`, the end of the interruption
/// may resume it (see `on_interruption_ended`); a route change never does.
pub(crate) fn interrupt(model: &mut Model, resumable: bool) -> Cmd {
    cue_pending_start_paused(model);
    let Some(active) = model.active_playback.as_mut() else {
        return Command::done();
    };
    if !resumable {
        // A route change (headphones out) during an interruption: the output the audio
        // was going to is gone, so the interruption's end must not restart it, even
        // though that interruption is what paused it.
        active.resume_after_interruption = false;
    }
    if !active.is_playing {
        return Command::done();
    }
    active.is_playing = false;
    active.resume_after_interruption = resumable;
    let session = active.session;
    // As for a pause: a move-on in flight honours the interruption by cueing the successor
    // paused. The cued episode is a new one, so the interruption's end does not start it; the
    // listener presses play.
    if let Some(advance) = model.advance.as_mut() {
        advance.autoplay = false;
        return render();
    }
    player_op(session, PlayerOperation::Pause)
        .and(checkpoint(model))
        .and(render())
}

/// An audio-session interruption ended. Playback resumes only if the system says it may
/// *and* this interruption is what paused it: the system also reports "should resume"
/// after interruptions that found playback already paused, and resuming then would start
/// audio the listener had stopped.
pub(crate) fn on_interruption_ended(model: &mut Model, should_resume: bool) -> Cmd {
    let was_interrupted = model
        .active_playback
        .as_mut()
        .is_some_and(|a| std::mem::take(&mut a.resume_after_interruption));
    if should_resume && was_interrupted {
        play(model)
    } else {
        Command::done()
    }
}

pub(crate) fn toggle(model: &mut Model) -> Cmd {
    match model.active_playback.as_ref() {
        Some(a) if a.is_playing => pause(model),
        Some(_) => play(model),
        None => Command::done(),
    }
}

/// Moves the playhead, clamped to the episode: a skip never runs past the end (so it
/// can't spill into another episode) or before the start. Seeking to the very end
/// finishes the episode.
pub(crate) fn seek_to(model: &mut Model, secs: u32) -> Cmd {
    // Nothing to scrub while a move-on is reading (the episode has ended) or waiting.
    if model.advance.is_some() || model.advance_retry.is_some() {
        return Command::done();
    }
    let needs_load = model.active_playback.as_ref().is_some_and(|a| !a.loaded);
    let fresh = needs_load.then(|| next_session(model));
    let Some(active) = model.active_playback.as_mut() else {
        return Command::done();
    };
    active.resume_after_interruption = false;
    let duration = known_duration(active).filter(|&d| d > 0);
    // Skipping or scrubbing to the very end is finishing: decided here rather than left
    // to the engine, which only reports the end of the file while it is playing.
    if duration.is_some_and(|d| secs >= d) {
        return finish(model);
    }
    let target = duration.map_or(secs, |d| secs.min(d));
    active.position_secs = target;
    let (session, op) = if let Some(session) = fresh {
        // Seeking a restored-but-unloaded episode loads it paused at the new spot.
        active.session = session;
        active.loaded = true;
        (
            session,
            PlayerOperation::Load {
                session,
                media: active.media.clone(),
                start_secs: target,
                autoplay: false,
            },
        )
    } else {
        (active.session, PlayerOperation::Seek { secs: target })
    };
    player_op(session, op).and(checkpoint(model)).and(render())
}

pub(crate) fn skip_forward(model: &mut Model) -> Cmd {
    let Some((position, skip)) = model
        .active_playback
        .as_ref()
        .map(|a| (a.position_secs, a.settings.skip_forward_secs))
    else {
        return Command::done();
    };
    seek_to(model, position.saturating_add(skip))
}

pub(crate) fn skip_back(model: &mut Model) -> Cmd {
    let Some((position, skip)) = model
        .active_playback
        .as_ref()
        .map(|a| (a.position_secs, a.settings.skip_back_secs))
    else {
        return Command::done();
    };
    seek_to(model, position.saturating_sub(skip))
}

pub(crate) fn on_tick(model: &mut Model, session: u32, position_secs: u32) -> Cmd {
    if !is_current(model, session) {
        return Command::done();
    }
    let Some(active) = model.active_playback.as_mut() else {
        return Command::done();
    };
    active.position_secs = position_secs;
    let due = active.is_playing
        && position_secs.abs_diff(active.last_checkpoint_secs) >= POSITION_CHECKPOINT_SECS;
    if due {
        checkpoint(model).and(render())
    } else {
        render()
    }
}

pub(crate) fn on_duration(model: &mut Model, session: u32, duration_secs: u32) -> Cmd {
    if !is_current(model, session) {
        return Command::done();
    }
    if let Some(active) = model.active_playback.as_mut() {
        active.duration_secs = Some(duration_secs);
        // The engine opened the file well enough to read its length: it works. (A stream
        // loading says nothing about the file, so it doesn't clear the suspicion.)
        if matches!(active.media, MediaSource::Local { .. }) {
            active.local_unusable = false;
        }
    }
    render()
}

/// The engine reached the end of the file: natural completion.
pub(crate) fn on_ended(model: &mut Model, session: u32) -> Cmd {
    if !is_current(model, session) {
        return Command::done();
    }
    finish(model)
}

/// Why the engine failed, as far as the shell can tell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Failure {
    /// The media itself can't be used: a missing, unreadable or undecodable file.
    MediaUnusable,
    /// Anything else (the audio session was refused, playback stopped mid-play). Says
    /// nothing about the media.
    Other,
}

/// The engine couldn't play (or lost) the item.
///
/// A downloaded file the engine reports as *unusable* (missing, unreadable, undecodable)
/// is given up on: the episode streams instead, from the same spot, and is re-downloaded.
/// Any other failure leaves playback paused with a notice and the download untouched, so
/// a transient problem (another app holding the audio session, say) can't make the app
/// discard a good multi-megabyte file and fetch it again.
pub(crate) fn on_failure(
    model: &mut Model,
    session: u32,
    message: String,
    failure: Failure,
) -> Cmd {
    if !is_current(model, session) {
        return Command::done();
    }
    let is_local = model
        .active_playback
        .as_ref()
        .is_some_and(|a| matches!(a.media, MediaSource::Local { .. }));
    if !(is_local && failure == Failure::MediaUnusable) {
        if let Some(active) = model.active_playback.as_mut() {
            active.is_playing = false;
            active.loaded = false;
            active.error = Some(message);
        }
        return checkpoint(model).and(render());
    }
    // The downloaded file is unreadable (deleted behind our back, say): forget it and
    // stream instead, carrying on from the same spot under a new session.
    let fresh = next_session(model);
    let Some(active) = model.active_playback.as_mut() else {
        return Command::done();
    };
    let media = MediaSource::Stream {
        url: active.episode.enclosure_url.clone(),
    };
    let id = active.episode.id.clone();
    active.media = media.clone();
    active.session = fresh;
    active.episode.download_status = DownloadStatus::NotDownloaded;
    active.episode.local_path = None;
    active.error = None;
    active.loaded = true;
    // A file that was missing or damaged is replaced once. If this one was already the
    // replacement, the file itself is bad and fetching it again would loop for as long as
    // playback goes on (stream, download, swap, fail, stream…): give up on downloading.
    let replacement_failed = std::mem::replace(&mut active.local_unusable, true);
    let (position, was_playing) = (active.position_secs, active.is_playing);
    let download = if replacement_failed {
        fail_download(
            model,
            &id,
            "The downloaded file can't be played. Playing from the stream instead.".to_string(),
        )
    } else {
        reset_to_not_downloaded(model, &id).and(auto_download(model, &id))
    };
    download
        .and(player_op(
            fresh,
            PlayerOperation::Load {
                session: fresh,
                media,
                start_secs: position,
                autoplay: was_playing,
            },
        ))
        .and(render())
}

pub(crate) fn on_response(model: &mut Model, session: u32, result: PlayerResult) -> Cmd {
    match result {
        PlayerResult::Ok => Command::done(),
        PlayerResult::Error(message) => on_failure(model, session, message, Failure::Other),
        PlayerResult::MediaUnusable(message) => {
            on_failure(model, session, message, Failure::MediaUnusable)
        }
    }
}

/// A download finished: if it's the episode on the player, move playback onto the
/// local file at the current position, so streaming stops using the network.
pub(crate) fn on_download_completed(
    model: &mut Model,
    episode_id: &str,
    local_path: &str,
    size_bytes: u64,
) -> Cmd {
    let needs_swap = model.active_playback.as_ref().is_some_and(|a| {
        a.episode.id == episode_id && a.loaded && matches!(a.media, MediaSource::Stream { .. })
    });
    let swap_session = needs_swap.then(|| next_session(model));
    let Some(active) = model.active_playback.as_mut() else {
        return Command::done();
    };
    if active.episode.id != episode_id {
        return Command::done();
    }
    active.episode.download_status = DownloadStatus::Downloaded;
    active.episode.local_path = Some(local_path.to_string());
    active.episode.file_size_bytes = Some(size_bytes);
    if matches!(active.media, MediaSource::Stream { .. }) {
        active.media = MediaSource::Local {
            local_path: local_path.to_string(),
        };
    }
    let Some(session) = swap_session else {
        // Not loaded into the engine (restored, or errored): the new source is picked up
        // by the next Load. Already local: nothing to swap.
        return render();
    };
    active.session = session;
    player_op(
        session,
        PlayerOperation::Load {
            session,
            media: active.media.clone(),
            start_secs: active.position_secs,
            autoplay: active.is_playing,
        },
    )
}

/// Restores the active episode at launch, paused, so the mini-player is there
/// immediately. The engine isn't loaded until the first Play. An episode that is already
/// played is not restored (there's nothing left to resume), and its stale context is
/// cleared.
pub(crate) fn on_context_loaded(model: &mut Model, result: StorageResult) -> Cmd {
    if model.active_playback.is_some() {
        return Command::done();
    }
    let StorageResult::PlayContext {
        episode,
        source,
        route_json,
    } = result
    else {
        return Command::done();
    };
    if episode.playback_status == PlaybackStatus::Played {
        return clear_play_context();
    }
    let position = episode.playback_position_secs.unwrap_or(0);
    // A route that will not read (written by a newer build, or damaged) must not cost the
    // listener their episode, so it restores as no route. Two things depend on the route and
    // degrade: settings, which fall back to the show and the globals, and the move-on when the
    // episode ends, which has no copy to name and so continues after the first copy of the
    // episode in its playlist (`Anchor::is_occurrence`).
    let route: PlaybackRoute = serde_json::from_str(&route_json).unwrap_or_default();
    // Resolved from the settings read so far; they are resolved again when the saved settings
    // arrive, if they had not yet (`settings::on_loaded`).
    let settings = resolve_for_route(model, &episode.subscription_id, &route);
    model.active_playback = Some(ActivePlayback {
        media: source_for(&episode),
        source,
        route,
        settings,
        episode,
        session: 0,
        position_secs: position,
        duration_secs: None,
        is_playing: false,
        loaded: false,
        last_checkpoint_secs: position,
        resume_after_interruption: false,
        // It came from the saved context, so that is what is saved.
        context_saved: true,
        context_save_failures: 0,
        local_unusable: false,
        error: None,
    });
    render()
}

/// Brings the active episode's feed-supplied details up to date from the reloaded episode
/// list, after a refresh. The player keeps its own copy of the episode, so without this a
/// corrected or renewed audio URL would never reach it, and retrying a failed stream would
/// load the old address again.
///
/// Only what the feed owns changes: title, description, artwork, duration, publication date
/// and the audio URL, and the engine is not reloaded (the new URL is for the next load, not a
/// reason to interrupt playback). Position, status and download state are the player's own
/// and stay. A downloaded file keeps playing from the file. The list's row for the episode
/// takes the player's live position and status in return.
pub(crate) fn refresh_active_from_list(model: &mut Model) {
    let Some(active) = model.active_playback.as_mut() else {
        return;
    };
    let Some(fresh) = model.episodes.iter().find(|e| e.id == active.episode.id) else {
        return;
    };
    active.episode.title = fresh.title.clone();
    active.episode.description = fresh.description.clone();
    active.episode.artwork_url = fresh.artwork_url.clone();
    active.episode.duration_secs = fresh.duration_secs;
    active.episode.pub_date = fresh.pub_date;
    active.episode.enclosure_url = fresh.enclosure_url.clone();
    if let MediaSource::Stream { url } = &mut active.media {
        url.clone_from(&fresh.enclosure_url);
    }
    // The list was just read from storage, which can be a checkpoint behind what is playing
    // (and may not yet know the episode was started): show the live position and status on
    // its row so it doesn't step back until the next checkpoint.
    let (id, position) = (active.episode.id.clone(), active.position_secs);
    sync_episode_row(model, &id, &PlaybackStatus::InProgress, Some(position));
}

/// Flushes position when the app leaves the foreground. Never decides "played": the
/// listener may well be still listening with the screen locked.
pub(crate) fn on_backgrounded(model: &mut Model) -> Cmd {
    checkpoint(model)
}

pub(crate) fn player_view(model: &Model) -> Option<PlayerView> {
    let active = model.active_playback.as_ref()?;
    let settings = active.settings;
    let subscription = model
        .subscriptions
        .iter()
        .find(|s| s.id == active.episode.subscription_id);
    // The source's display name. A subscription is named by its feed.
    let source_title = match &active.source {
        EpisodeSource::Subscription { id } => model
            .subscriptions
            .iter()
            .find(|s| &s.id == id)
            .map(|s| s.title.clone())
            .unwrap_or_default(),
        // A playlist is named as it is now. A deleted one will be named from the name saved
        // when the episode started; that is not built yet, so it is blank until then.
        EpisodeSource::Playlist { id } => crate::playlists::find_playlist(model, id)
            .map(|p| p.name.clone())
            .or_else(|| {
                model
                    .unreadable_playlists
                    .iter()
                    .find(|p| &p.id == id)
                    .map(|p| p.name.clone())
            })
            .unwrap_or_default(),
    };
    // A blank description is no show notes at all, so the page can be left out.
    let description = active
        .episode
        .description
        .clone()
        .filter(|d| !d.trim().is_empty());
    let description_text = description
        .as_deref()
        .map(|d| strip_html_preview(d, DESCRIPTION_PREVIEW_CHARS))
        .filter(|t| !t.is_empty());
    Some(PlayerView {
        episode_id: active.episode.id.clone(),
        episode_title: active.episode.title.clone(),
        feed_title: subscription.map(|s| s.title.clone()).unwrap_or_default(),
        source: active.source.clone(),
        source_title,
        artwork_url: active
            .episode
            .artwork_url
            .clone()
            .or_else(|| subscription.and_then(|s| s.artwork_url.clone())),
        position_secs: active.position_secs,
        duration_secs: known_duration(active),
        is_playing: active.is_playing,
        is_streaming: matches!(active.media, MediaSource::Stream { .. }),
        skip_forward_secs: settings.skip_forward_secs,
        skip_back_secs: settings.skip_back_secs,
        description,
        description_text,
        error: active.error.clone(),
    })
}
