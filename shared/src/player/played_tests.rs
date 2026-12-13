//! When an episode counts as played, what restore brings back, and which engine news is
//! stale. See the module docs in `player.rs`.

use crux_core::App;

use super::tests::{
    active, answer_show_advance, checkpoints, episode, model_with, player_ops, saved_context, send,
    send_ended, session, storage_ops, tick, view_player,
};
use super::*;
use crate::Pollux;

#[test]
fn backgrounding_in_the_tail_while_listening_does_not_finish_the_episode() {
    let mut model = model_with(vec![episode("e1")]);
    send(&mut model, Event::PlayEpisode("e1".into()));
    tick(&mut model, 590);

    let effects = send(&mut model, Event::AppBackgrounded);

    // Still listening to the last seconds: only the place is saved, never "played".
    assert_eq!(
        checkpoints(&effects),
        vec![(PlaybackStatus::InProgress, Some(590))]
    );
    assert!(model.active_playback.is_some());
    assert_eq!(
        model.episodes[0].playback_status,
        PlaybackStatus::InProgress
    );
}

#[test]
fn a_periodic_checkpoint_in_the_tail_never_resets_the_position() {
    let mut model = model_with(vec![episode("e1")]);
    send(&mut model, Event::PlayEpisode("e1".into()));
    tick(&mut model, 585);

    // Crosses the 10s checkpoint interval inside the tail.
    let effects = tick(&mut model, 596);

    assert_eq!(
        checkpoints(&effects),
        vec![(PlaybackStatus::InProgress, Some(596))]
    );
    assert_eq!(active(&model).position_secs, 596);
}

#[test]
fn a_played_episode_is_not_restored_and_its_saved_context_is_cleared() {
    let mut e = episode("e1");
    e.playback_status = PlaybackStatus::Played;
    e.playback_position_secs = Some(0);
    let mut model = model_with(vec![]);

    let effects = send(&mut model, saved_context(e));

    assert!(Pollux.view(&model).player.is_none());
    assert!(storage_ops(&effects)
        .iter()
        .any(|op| matches!(op, StorageOperation::ClearPlayContext)));
}

#[test]
fn an_in_progress_episode_is_still_restored() {
    let mut e = episode("e1");
    e.playback_status = PlaybackStatus::InProgress;
    e.playback_position_secs = Some(595);
    let mut model = model_with(vec![]);

    send(&mut model, saved_context(e));

    assert_eq!(view_player(&model).position_secs, 595);
}

#[test]
fn pausing_before_the_tail_just_saves_the_place() {
    let mut model = model_with(vec![episode("e1")]);
    send(&mut model, Event::PlayEpisode("e1".into()));
    tick(&mut model, 300);

    let effects = send(&mut model, Event::Pause);

    assert!(model.active_playback.is_some());
    assert_eq!(
        checkpoints(&effects),
        vec![(PlaybackStatus::InProgress, Some(300))]
    );
}

#[test]
fn a_system_interruption_in_the_tail_pauses_without_finishing() {
    let mut model = model_with(vec![episode("e1")]);
    send(&mut model, Event::PlayEpisode("e1".into()));
    tick(&mut model, 590);

    let effects = send(&mut model, Event::Interrupted { resumable: true });

    assert!(matches!(
        player_ops(&effects).as_slice(),
        [PlayerOperation::Pause]
    ));
    assert_eq!(
        checkpoints(&effects),
        vec![(PlaybackStatus::InProgress, Some(590))]
    );
    assert!(!view_player(&model).is_playing);

    // The call ended and the system says it's fine to resume: the last seconds play out.
    let effects = send(
        &mut model,
        Event::InterruptionEnded {
            should_resume: true,
        },
    );
    assert!(matches!(
        player_ops(&effects).as_slice(),
        [PlayerOperation::Seek { .. }, PlayerOperation::Play]
    ));
}

#[test]
fn switching_episode_from_the_tail_marks_the_outgoing_one_played() {
    let mut model = model_with(vec![episode("e1"), episode("e2")]);
    send(&mut model, Event::PlayEpisode("e1".into()));
    tick(&mut model, 595);

    let effects = send(&mut model, Event::PlayEpisode("e2".into()));

    assert!(storage_ops(&effects).iter().any(|op| matches!(
        op,
        StorageOperation::UpdatePlaybackStatus {
            episode_id,
            status: PlaybackStatus::Played,
            position_secs: Some(0),
        } if episode_id == "e1"
    )));
    assert_eq!(model.episodes[0].playback_status, PlaybackStatus::Played);
    assert_eq!(active(&model).episode.id, "e2");
}

#[test]
fn switching_episode_before_the_tail_keeps_the_place() {
    let mut model = model_with(vec![episode("e1"), episode("e2")]);
    send(&mut model, Event::PlayEpisode("e1".into()));
    tick(&mut model, 120);

    let effects = send(&mut model, Event::PlayEpisode("e2".into()));

    assert!(storage_ops(&effects).iter().any(|op| matches!(
        op,
        StorageOperation::UpdatePlaybackStatus {
            episode_id,
            status: PlaybackStatus::InProgress,
            position_secs: Some(120),
        } if episode_id == "e1"
    )));
}

#[test]
fn a_short_episode_is_not_finished_by_pausing_near_its_start() {
    let mut e = episode("e1");
    e.duration_secs = Some(10);
    let mut model = model_with(vec![e]);
    send(&mut model, Event::PlayEpisode("e1".into()));
    tick(&mut model, 3);

    send(&mut model, Event::Pause);

    assert!(
        model.active_playback.is_some(),
        "3s into a 10s episode is not the tail"
    );
    assert_eq!(
        model.episodes[0].playback_status,
        PlaybackStatus::InProgress
    );

    // It still finishes when it actually ends.
    send(&mut model, Event::Play);
    send_ended(&mut model);
    assert_eq!(model.episodes[0].playback_status, PlaybackStatus::Played);
}

#[test]
fn an_unknown_duration_never_finishes_by_pausing() {
    let mut e = episode("e1");
    e.duration_secs = None;
    let mut model = model_with(vec![e]);
    send(&mut model, Event::PlayEpisode("e1".into()));
    tick(&mut model, 5000);

    send(&mut model, Event::Pause);

    assert!(model.active_playback.is_some());
    assert_eq!(
        model.episodes[0].playback_status,
        PlaybackStatus::InProgress
    );

    // Only the engine reaching the end finishes it.
    send(&mut model, Event::Play);
    send_ended(&mut model);
    assert_eq!(model.episodes[0].playback_status, PlaybackStatus::Played);
}

#[test]
fn the_engines_duration_beats_a_too_short_feed_duration() {
    // The feed claims 600s; the file is really an hour long.
    let mut model = model_with(vec![episode("e1")]);
    send(&mut model, Event::PlayEpisode("e1".into()));
    let session = session(&model);
    send(
        &mut model,
        Event::PlayerDuration {
            session,
            duration_secs: 3600,
        },
    );
    tick(&mut model, 590);

    send(&mut model, Event::Pause);

    assert!(
        model.active_playback.is_some(),
        "590s of 3600s is nowhere near the end"
    );
    assert_eq!(
        model.episodes[0].playback_status,
        PlaybackStatus::InProgress
    );
}

#[test]
fn engine_events_from_a_replaced_load_are_ignored() {
    let mut e = episode("e1");
    e.download_status = DownloadStatus::Downloaded;
    e.local_path = Some("Downloads/gone.mp3".into());
    let mut model = model_with(vec![e]);
    send(&mut model, Event::PlayEpisode("e1".into()));
    let first = session(&model);

    // The local file fails, so playback is re-loaded from the network: a new session.
    send(
        &mut model,
        Event::PlayerMediaUnusable {
            session: first,
            message: "file missing".into(),
        },
    );
    assert_ne!(session(&model), first);

    // Late news from the first load must not touch the second.
    send(
        &mut model,
        Event::PlayerTick {
            session: first,
            position_secs: 99,
        },
    );
    send(&mut model, Event::PlayerEnded { session: first });
    assert_eq!(active(&model).position_secs, 0);
    assert!(model.active_playback.is_some());
}

#[test]
fn a_source_swap_starts_a_new_session_and_drops_the_old_loads_news() {
    let mut model = model_with(vec![episode("e1")]);
    send(&mut model, Event::PlayEpisode("e1".into()));
    let streaming = session(&model);

    send(
        &mut model,
        Event::DownloadFinished {
            episode_id: "e1".into(),
            result: Box::new(crate::capabilities::download::DownloadResult::Completed {
                local_path: "Downloads/x.mp3".into(),
                size_bytes: 10,
            }),
        },
    );
    assert_ne!(session(&model), streaming);

    // The streaming item's end-of-file arriving late must not finish the episode.
    send(&mut model, Event::PlayerEnded { session: streaming });
    assert!(model.active_playback.is_some());
}

#[test]
fn news_for_a_finished_episode_is_ignored() {
    let mut model = model_with(vec![episode("e1")]);
    send(&mut model, Event::PlayEpisode("e1".into()));
    let finished = session(&model);
    send_ended(&mut model);
    assert!(model.active_playback.is_none());

    // A straggling tick or second end event after completion is a no-op.
    let effects = send(
        &mut model,
        Event::PlayerTick {
            session: finished,
            position_secs: 599,
        },
    );
    assert!(effects.is_empty());
    assert!(model.active_playback.is_none());
    assert_eq!(model.episodes[0].playback_status, PlaybackStatus::Played);
}

#[test]
fn seeking_to_the_very_end_while_paused_finishes_the_episode() {
    // The engine only reports the end of the file while it is playing, so a skip or
    // scrub that lands on the end while paused would otherwise leave the episode
    // stuck active at 100%.
    let mut model = model_with(vec![episode("e1")]);
    send(&mut model, Event::PlayEpisode("e1".into()));
    send(&mut model, Event::Interrupted { resumable: true });
    assert!(!view_player(&model).is_playing);

    let mut effects = send(&mut model, Event::SeekTo(600));
    effects.extend(answer_show_advance(&mut model));

    assert!(model.active_playback.is_none());
    assert_eq!(model.episodes[0].playback_status, PlaybackStatus::Played);
    assert!(storage_ops(&effects)
        .iter()
        .any(|op| matches!(op, StorageOperation::ClearPlayContext)));
}

#[test]
fn a_seek_that_lands_short_of_the_end_does_not_finish() {
    let mut model = model_with(vec![episode("e1")]);
    send(&mut model, Event::PlayEpisode("e1".into()));

    send(&mut model, Event::SeekTo(599));

    assert_eq!(active(&model).position_secs, 599);
}

// --- Interruptions ---------------------------------------------------------------------

fn interrupted() -> Event {
    Event::Interrupted { resumable: true }
}

fn interruption_ended() -> Event {
    Event::InterruptionEnded {
        should_resume: true,
    }
}

#[test]
fn an_interruption_that_paused_playback_resumes_when_it_ends() {
    let mut model = model_with(vec![episode("e1")]);
    send(&mut model, Event::PlayEpisode("e1".into()));
    tick(&mut model, 100);
    send(&mut model, interrupted());
    assert!(!view_player(&model).is_playing);

    let effects = send(&mut model, interruption_ended());

    assert!(view_player(&model).is_playing);
    assert!(matches!(
        player_ops(&effects).as_slice(),
        [PlayerOperation::Seek { secs: 97 }, PlayerOperation::Play]
    ));
}

#[test]
fn an_interruption_does_not_resume_playback_the_listener_had_paused() {
    // The system reports "should resume" after any interruption, including one that found
    // playback already paused. The pause was the listener's choice and stands.
    let mut model = model_with(vec![episode("e1")]);
    send(&mut model, Event::PlayEpisode("e1".into()));
    tick(&mut model, 100);
    send(&mut model, Event::Pause);

    send(&mut model, interrupted());
    let effects = send(&mut model, interruption_ended());

    assert!(!view_player(&model).is_playing);
    assert!(player_ops(&effects).is_empty());
}

#[test]
fn an_interruption_that_says_not_to_resume_leaves_playback_paused() {
    let mut model = model_with(vec![episode("e1")]);
    send(&mut model, Event::PlayEpisode("e1".into()));
    send(&mut model, interrupted());

    let effects = send(
        &mut model,
        Event::InterruptionEnded {
            should_resume: false,
        },
    );

    assert!(!view_player(&model).is_playing);
    assert!(player_ops(&effects).is_empty());
}

#[test]
fn a_route_change_pause_is_never_resumed_by_a_later_interruption() {
    // Unplugged headphones pause playback but have no matching "ended" event. The arming
    // must not linger and let an unrelated call, hours later, restart the audio.
    let mut model = model_with(vec![episode("e1")]);
    send(&mut model, Event::PlayEpisode("e1".into()));
    send(&mut model, Event::Interrupted { resumable: false });
    assert!(!view_player(&model).is_playing);

    // Later: a call begins and ends while playback is paused.
    send(&mut model, interrupted());
    let effects = send(&mut model, interruption_ended());

    assert!(!view_player(&model).is_playing);
    assert!(player_ops(&effects).is_empty());
}

#[test]
fn the_listener_taking_over_during_an_interruption_cancels_the_auto_resume() {
    // Interrupted, then the listener plays and pauses by hand while the interruption is
    // still nominally open: its end must not start playback again.
    let mut model = model_with(vec![episode("e1")]);
    send(&mut model, Event::PlayEpisode("e1".into()));
    send(&mut model, interrupted());
    send(&mut model, Event::Play);
    send(&mut model, Event::Pause);
    assert!(!view_player(&model).is_playing);

    let effects = send(&mut model, interruption_ended());

    assert!(!view_player(&model).is_playing);
    assert!(player_ops(&effects).is_empty());
}

#[test]
fn scrubbing_during_an_interruption_cancels_the_auto_resume() {
    let mut model = model_with(vec![episode("e1")]);
    send(&mut model, Event::PlayEpisode("e1".into()));
    send(&mut model, interrupted());
    send(&mut model, Event::SeekTo(300));

    send(&mut model, interruption_ended());

    assert!(!view_player(&model).is_playing);
}

#[test]
fn the_end_of_an_interruption_with_nothing_active_does_nothing() {
    let mut model = model_with(vec![]);

    let effects = send(&mut model, interruption_ended());

    assert!(effects.is_empty());
}

// --- Failures on a downloaded file ----------------------------------------------------------

/// A model whose only episode is downloaded and has just been started, so it plays from
/// the local file.
fn playing_a_download() -> Model {
    let mut e = episode("e1");
    e.download_status = DownloadStatus::Downloaded;
    e.local_path = Some("Downloads/e1.mp3".into());
    let mut model = model_with(vec![e]);
    send(&mut model, Event::PlayEpisode("e1".into()));
    model
}

fn download_state_writes(effects: &[Effect]) -> usize {
    storage_ops(effects)
        .iter()
        .filter(|op| matches!(op, StorageOperation::UpdateDownloadState { .. }))
        .count()
}

#[test]
fn a_refused_audio_session_does_not_discard_a_good_download() {
    // Another app holds the audio session, so the load is refused. That says nothing about
    // the file, which must not be reset to not-downloaded and fetched again.
    let mut model = playing_a_download();
    let session = session(&model);

    let effects = send(
        &mut model,
        Event::PlayerResponded {
            session,
            result: Box::new(PlayerResult::Error("Couldn't start audio: busy".into())),
        },
    );

    assert_eq!(download_state_writes(&effects), 0);
    assert!(model.downloading.is_none());
    assert!(model.download_queue.is_empty());
    assert_eq!(
        model.episodes[0].download_status,
        DownloadStatus::Downloaded
    );
    assert_eq!(
        active(&model).episode.download_status,
        DownloadStatus::Downloaded
    );
    let view = view_player(&model);
    assert!(!view.is_playing);
    assert!(!view.is_streaming, "still pointed at the local file");
    assert_eq!(view.error.as_deref(), Some("Couldn't start audio: busy"));
}

#[test]
fn after_a_refused_session_playing_again_retries_the_same_file() {
    let mut model = playing_a_download();
    let first = session(&model);
    send(
        &mut model,
        Event::PlayerResponded {
            session: first,
            result: Box::new(PlayerResult::Error("Couldn't start audio: busy".into())),
        },
    );

    let effects = send(&mut model, Event::Play);

    assert!(matches!(
        player_ops(&effects).as_slice(),
        [PlayerOperation::Load {
            media: MediaSource::Local { .. },
            autoplay: true,
            ..
        }]
    ));
    assert!(view_player(&model).error.is_none());
}

#[test]
fn a_mid_play_failure_on_a_download_is_not_taken_for_a_bad_file() {
    let mut model = playing_a_download();
    let session = session(&model);

    let effects = send(
        &mut model,
        Event::PlayerFailed {
            session,
            message: "Playback stopped unexpectedly".into(),
        },
    );

    assert_eq!(download_state_writes(&effects), 0);
    assert_eq!(
        model.episodes[0].download_status,
        DownloadStatus::Downloaded
    );
    assert!(!view_player(&model).is_playing);
}

#[test]
fn an_unusable_file_in_a_load_response_falls_back_to_streaming() {
    // The same fallback as the engine's own "couldn't decode it" event, reached through
    // the response to the Load itself (the file was missing).
    let mut model = playing_a_download();
    let session = session(&model);

    let effects = send(
        &mut model,
        Event::PlayerResponded {
            session,
            result: Box::new(PlayerResult::MediaUnusable(
                "The downloaded file is missing".into(),
            )),
        },
    );

    assert!(player_ops(&effects).iter().any(|op| matches!(
        op,
        PlayerOperation::Load {
            media: MediaSource::Stream { .. },
            autoplay: true,
            ..
        }
    )));
    // Reset to not-downloaded, queued, then started (nothing else is downloading).
    assert_eq!(download_state_writes(&effects), 3);
    assert_eq!(model.downloading.as_deref(), Some("e1"));
    assert!(view_player(&model).error.is_none());
}

#[test]
fn an_unusable_stream_just_shows_the_error() {
    // There is no other source to fall back to: a streamed item the engine can't use is
    // reported, not retried.
    let mut model = model_with(vec![episode("e1")]);
    send(&mut model, Event::PlayEpisode("e1".into()));
    let session = session(&model);

    send(
        &mut model,
        Event::PlayerMediaUnusable {
            session,
            message: "Invalid episode URL".into(),
        },
    );

    let view = view_player(&model);
    assert!(!view.is_playing);
    assert_eq!(view.error.as_deref(), Some("Invalid episode URL"));
}

// --- ADR-0052: pausing near the end does not finish the episode ---

#[test]
fn pausing_in_the_tail_saves_the_place_and_does_not_finish_the_episode() {
    let mut model = model_with(vec![episode("e1")]);
    send(&mut model, Event::PlayEpisode("e1".into()));
    tick(&mut model, 595);

    let effects = send(&mut model, Event::Pause);

    // Still the active episode, paused at its place, in progress.
    assert!(!active(&model).is_playing);
    assert_eq!(active(&model).position_secs, 595);
    assert_eq!(
        checkpoints(&effects),
        vec![(PlaybackStatus::InProgress, Some(595))]
    );
    assert_eq!(
        model.episodes[0].playback_status,
        PlaybackStatus::InProgress
    );
    // The saved context stays, so a relaunch restores it.
    assert!(!storage_ops(&effects)
        .iter()
        .any(|op| matches!(op, StorageOperation::ClearPlayContext)));
    assert!(player_ops(&effects)
        .iter()
        .any(|op| matches!(op, PlayerOperation::Pause)));
    assert!(!player_ops(&effects)
        .iter()
        .any(|op| matches!(op, PlayerOperation::Stop)));
}

#[test]
fn play_after_pausing_in_the_tail_resumes_the_same_episode() {
    let mut model = model_with(vec![episode("e1")]);
    send(&mut model, Event::PlayEpisode("e1".into()));
    tick(&mut model, 595);
    send(&mut model, Event::Pause);

    let effects = send(&mut model, Event::Play);

    assert!(active(&model).is_playing);
    assert_eq!(active(&model).episode.id, "e1");
    assert!(player_ops(&effects)
        .iter()
        .any(|op| matches!(op, PlayerOperation::Play)));
    // It can still play out to its end, which is when it finishes.
    let effects = send_ended(&mut model);
    assert!(model.active_playback.is_none());
    assert!(checkpoints(&effects).contains(&(PlaybackStatus::Played, Some(0))));
}

#[test]
fn starting_another_episode_after_a_tail_pause_still_finishes_the_first() {
    // ADR-0052 keeps the tolerance for this: the listener manually starts something else.
    let mut model = model_with(vec![episode("e1"), episode("e2")]);
    send(&mut model, Event::PlayEpisode("e1".into()));
    tick(&mut model, 595);
    send(&mut model, Event::Pause);

    let effects = send(&mut model, Event::PlayEpisode("e2".into()));

    assert!(checkpoints(&effects).contains(&(PlaybackStatus::Played, Some(0))));
    assert_eq!(active(&model).episode.id, "e2");
}

#[test]
fn pausing_a_playlist_episode_in_the_tail_keeps_its_playlist_and_does_not_move_on() {
    let mut model = model_with(vec![episode("e1")]);
    send(&mut model, Event::PlayEpisode("e1".into()));
    if let Some(active) = model.active_playback.as_mut() {
        active.source = EpisodeSource::Playlist { id: "p".into() };
    }
    tick(&mut model, 595);

    let effects = send(&mut model, Event::Pause);

    assert_eq!(
        active(&model).source,
        EpisodeSource::Playlist { id: "p".into() }
    );
    assert!(model.advance.is_none());
    assert!(!storage_ops(&effects).iter().any(|op| matches!(
        op,
        StorageOperation::ListEpisodesForResolution { .. } | StorageOperation::ClearPlayContext
    )));
}
