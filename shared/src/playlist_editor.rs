//! The playlist being created or edited: a draft the core holds until it is saved
//! (`playlists-editor`).
//!
//! The draft is a copy of the playlist (or a blank one) that the editor's actions change; the
//! saved playlists in `Model::playlists` do not change until Save lands. Because the draft is a
//! whole `Playlist`, the rules and sources of a playlist survive being opened and renamed
//! without the editor knowing about them yet: they are edited by later actions on the same
//! draft.
//!
//! **Built so far:** a blank playlist (named, with Deduplicate on at the top), opening a saved
//! one, renaming, discarding, saving, and deleting a saved playlist. Not built: editing sources and
//! rules, undo and redo, the preview, the settings.
//!
//! **Save** stores the playlist whole, and only when it has a name. When storage confirms, the
//! saved list is updated, the editor closes, and what depends on playlists is counted again (the
//! library's rows, and the page if one is open). A failed save keeps the draft and says so, and
//! Save can be pressed again. While a save is out the draft cannot be changed, replaced or
//! discarded, so its answer always belongs to the draft that is open.

use crux_core::{render::render, Command};

use crate::capabilities::storage::{StorageOperation, StorageResult};
use crate::domain::{Playlist, PlaylistRule, PlaylistSource, PlaylistSourceEntry};
use crate::effect::Effect;
use crate::model::Model;
use crate::playlists::{PlaylistNotice, PlaylistNoticeKind};
use crate::view_model::PlaylistEditorView;
use crate::Event;

type Cmd = Command<Effect, Event>;

/// What the editor says when a save did not work.
pub const COULDNT_SAVE: &str = "This playlist could not be saved";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorStatus {
    Editing,
    /// The write has been asked for and not answered.
    Saving,
    /// The last save did not work. The draft is as it was.
    Failed,
}

#[derive(Clone, Debug)]
pub struct PlaylistEditor {
    pub draft: Playlist,
    /// The playlist as last saved, or `None` for one that has never been saved.
    pub saved: Option<Playlist>,
    pub status: EditorStatus,
}

impl PlaylistEditor {
    fn is_named(&self) -> bool {
        !self.draft.name.trim().is_empty()
    }

    /// A new playlist is always unsaved work; a saved one is when it differs from what is saved.
    fn is_dirty(&self) -> bool {
        self.saved.as_ref() != Some(&self.draft)
    }
}

/// Starts a blank playlist: no name, no sources, Deduplicate at the top. Replaces any draft that
/// is open, unless one is being saved.
pub(crate) fn new_blank(model: &mut Model) -> Cmd {
    if is_saving(model) {
        return Command::done();
    }
    model.playlist_editor = Some(PlaylistEditor {
        draft: Playlist {
            id: uuid::Uuid::new_v4().to_string(),
            name: String::new(),
            sources: Vec::new(),
            rules: vec![PlaylistRule::Deduplicate],
        },
        saved: None,
        status: EditorStatus::Editing,
    });
    render()
}

/// Opens a saved playlist for editing. Nothing happens for one that cannot be edited: a
/// convenience playlist, one this build cannot read, one that is not there, or any before the
/// playlists have loaded.
pub(crate) fn edit(model: &mut Model, playlist_id: &str) -> Cmd {
    if is_saving(model) {
        return Command::done();
    }
    let Some(playlist) = model
        .playlists
        .iter()
        .find(|p| p.id == playlist_id)
        .cloned()
    else {
        return Command::done();
    };
    model.playlist_editor = Some(PlaylistEditor {
        draft: playlist.clone(),
        saved: Some(playlist),
        status: EditorStatus::Editing,
    });
    render()
}

/// Gives the draft the name as typed. It is trimmed when saved.
pub(crate) fn rename(model: &mut Model, name: String) -> Cmd {
    let Some(editor) = model
        .playlist_editor
        .as_mut()
        .filter(|e| e.status != EditorStatus::Saving)
    else {
        return Command::done();
    };
    editor.draft.name = name;
    editor.status = EditorStatus::Editing;
    render()
}

/// Closes the editor and drops the draft. Refused while a save is out.
pub(crate) fn discard(model: &mut Model) -> Cmd {
    if is_saving(model) {
        return Command::done();
    }
    if model.playlist_editor.take().is_some() {
        return render();
    }
    Command::done()
}

/// Saves the draft, if it has a name and nothing is being saved.
pub(crate) fn save(model: &mut Model) -> Cmd {
    let Some(editor) = model
        .playlist_editor
        .as_mut()
        .filter(|e| e.status != EditorStatus::Saving && e.is_named())
    else {
        return Command::done();
    };
    editor.draft.name = editor.draft.name.trim().to_string();
    let stored = match editor.draft.to_stored() {
        Ok(stored) => stored,
        Err(_) => {
            editor.status = EditorStatus::Failed;
            return render();
        }
    };
    editor.status = EditorStatus::Saving;
    Command::request_from_shell(StorageOperation::SavePlaylist(stored))
        .then_send(|result| Event::PlaylistSaved(Box::new(result)))
        .and(render())
}

/// Storage answered the save.
pub(crate) fn on_saved(model: &mut Model, result: &StorageResult) -> Cmd {
    let Some(editor) = model
        .playlist_editor
        .as_mut()
        .filter(|e| e.status == EditorStatus::Saving)
    else {
        return Command::done();
    };
    if matches!(result, StorageResult::Error(_)) {
        editor.status = EditorStatus::Failed;
        return render();
    }
    let saved = editor.draft.clone();
    model.playlist_editor = None;
    match model.playlists.iter_mut().find(|p| p.id == saved.id) {
        Some(existing) => *existing = saved,
        None => model.playlists.push(saved),
    }
    // What the playlists hold has changed: the library's numbers, and the page if one is open.
    crate::library_stats::on_shown(model)
        .and(crate::playlist_view::refresh_if_open(model))
        .and(render())
}

/// Deletes a saved playlist. Nothing happens for one that is not among the user's readable
/// playlists (a convenience playlist cannot be deleted). The model changes when storage
/// confirms, not before, so a failure leaves everything as it was.
pub(crate) fn delete(model: &mut Model, playlist_id: String) -> Cmd {
    if !model.playlists.iter().any(|p| p.id == playlist_id) {
        return Command::done();
    }
    let id = playlist_id.clone();
    Command::request_from_shell(StorageOperation::DeletePlaylist { id: playlist_id }).then_send(
        move |result| Event::PlaylistDeleted {
            playlist_id: id.clone(),
            result: Box::new(result),
        },
    )
}

/// Storage answered the delete. It has removed the playlist and every place another playlist
/// used it as a source, and the core's copies follow: the saved list, an open draft's sources,
/// the open page (closed if it is this playlist, resolved again if it may have included it),
/// and the library's numbers. A playlist being played from stays the active one until its
/// episode ends, and then playback ends ("A deleted playlist", `playlist_advance`).
pub(crate) fn on_deleted(model: &mut Model, playlist_id: &str, result: &StorageResult) -> Cmd {
    if matches!(result, StorageResult::Error(_)) {
        model.playlist_notice = Some(PlaylistNotice {
            playlist_id: playlist_id.to_string(),
            kind: PlaylistNoticeKind::CouldNotDelete,
        });
        return render();
    }
    let used = |entry: &PlaylistSourceEntry| matches!(&entry.source, PlaylistSource::Playlist { id } if id == playlist_id);
    model.playlists.retain(|p| p.id != playlist_id);
    for playlist in &mut model.playlists {
        playlist.sources.retain(|e| !used(e));
    }
    if let Some(editor) = model.playlist_editor.as_mut() {
        // A draft of the deleted playlist goes with it, unless it is being saved: that write
        // was asked for after the delete, so storage has it again.
        if editor.draft.id == playlist_id && editor.status != EditorStatus::Saving {
            model.playlist_editor = None;
        } else {
            editor.draft.sources.retain(|e| !used(e));
            if let Some(saved) = editor.saved.as_mut() {
                saved.sources.retain(|e| !used(e));
            }
        }
    }
    let page_is_it = model
        .playlist_view
        .as_ref()
        .is_some_and(|o| o.playlist_id == playlist_id);
    let page = if page_is_it {
        crate::playlist_view::close(model)
    } else {
        crate::playlist_view::refresh_if_open(model)
    };
    crate::library_stats::on_shown(model)
        .and(page)
        .and(render())
}

fn is_saving(model: &Model) -> bool {
    model
        .playlist_editor
        .as_ref()
        .is_some_and(|e| e.status == EditorStatus::Saving)
}

pub(crate) fn view(model: &Model) -> Option<PlaylistEditorView> {
    let editor = model.playlist_editor.as_ref()?;
    let saving = editor.status == EditorStatus::Saving;
    Some(PlaylistEditorView {
        playlist_id: editor.draft.id.clone(),
        is_new: editor.saved.is_none(),
        name: editor.draft.name.clone(),
        dirty: editor.is_dirty(),
        can_save: editor.is_named() && !saving && editor.is_dirty(),
        saving,
        error: (editor.status == EditorStatus::Failed).then(|| COULDNT_SAVE.to_string()),
    })
}

#[cfg(test)]
mod tests;
