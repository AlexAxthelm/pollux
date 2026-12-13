//! The editor's preview (`playlists-editor`, "Preview"): the list the draft would have if it
//! were saved now, shown as the playlist page shows one, without a play control. It is a second
//! open playlist, held by the editor, that reuses the page's machinery: the whole list is
//! resolved at once and its rows are read in batches near where the shell is scrolling
//! ([[ADR-0058]]). It is resolved again with the counts whenever the draft changes
//! (`counts.rs`), and exists only while the shell is showing it.

use crux_core::{render::render, Command};

use super::Cmd;
use crate::capabilities::storage::{StorageOperation, StorageResult};
use crate::model::Model;
use crate::playlist_view::{rows_view, OpenPlaylist, OpenStatus, COULD_NOT_LOAD};
use crate::view_model::{PlaylistDetailView, PlaylistViewStatus};
use crate::Event;

/// The shell is showing the preview: start it, and have the draft resolved for it.
pub(crate) fn show(model: &mut Model) -> Cmd {
    let Some(editor) = model.playlist_editor.as_mut() else {
        return Command::done();
    };
    if editor.preview.is_some() {
        return Command::done();
    }
    editor.preview = Some(OpenPlaylist::new(
        editor.draft.id.clone(),
        editor.counts_seq,
        OpenStatus::Loading,
    ));
    super::counts::after_edit(model)
}

/// The shell has left the preview: nothing more is read for it.
pub(crate) fn hide(model: &mut Model) -> Cmd {
    let Some(editor) = model.playlist_editor.as_mut() else {
        return Command::done();
    };
    if editor.preview.take().is_some() {
        return render();
    }
    Command::done()
}

/// Reads the next wanted batch of the preview, if none is being read.
pub(crate) fn next_fetch(model: &mut Model) -> Cmd {
    let Some(preview) = model
        .playlist_editor
        .as_mut()
        .and_then(|e| e.preview.as_mut())
    else {
        return Command::done();
    };
    let seq = preview.seq;
    let Some((batch, ids)) = preview.next_request() else {
        return Command::done();
    };
    Command::request_from_shell(StorageOperation::GetEpisodes { ids }).then_send(move |result| {
        Event::PlaylistPreviewRowsFetched {
            seq,
            batch,
            result: Box::new(result),
        }
    })
}

/// A batch of the preview's rows has been read.
pub(crate) fn on_rows_fetched(
    model: &mut Model,
    seq: u32,
    batch: u32,
    result: StorageResult,
) -> Cmd {
    let Some(preview) = model
        .playlist_editor
        .as_mut()
        .and_then(|e| e.preview.as_mut())
        .filter(|p| p.seq == seq)
    else {
        return Command::done();
    };
    let episodes = match &result {
        StorageResult::Episodes(episodes) => Some(episodes.as_slice()),
        _ => None,
    };
    preview.store_rows(batch as usize, episodes);
    next_fetch(model).and(render())
}

/// The shell is scrolling towards rows `from..to` of the preview.
pub(crate) fn rows_needed(model: &mut Model, from: u32, to: u32) -> Cmd {
    let Some(preview) = model
        .playlist_editor
        .as_mut()
        .and_then(|e| e.preview.as_mut())
    else {
        return Command::done();
    };
    preview.want_rows(from, to);
    next_fetch(model)
}

/// The preview as the shell shows it, if it is open.
pub(crate) fn view(model: &Model) -> Option<PlaylistDetailView> {
    let editor = model.playlist_editor.as_ref()?;
    let preview = editor.preview.as_ref()?;
    Some(PlaylistDetailView {
        playlist_id: Some(preview.playlist_id.clone()),
        title: editor.draft.name.clone(),
        system: false,
        status: match preview.status {
            OpenStatus::Loading => PlaylistViewStatus::Loading,
            OpenStatus::Ready => PlaylistViewStatus::Ready,
            OpenStatus::Failed => PlaylistViewStatus::Failed,
        },
        message: (preview.status == OpenStatus::Failed).then(|| COULD_NOT_LOAD.to_string()),
        total: u32::try_from(preview.list.len()).unwrap_or(u32::MAX),
        stats: None,
        rows: rows_view(model, preview, None),
        is_active: false,
        is_playing: false,
        playing_episode_id: None,
    })
}
