//! The confirmation before a source makes a loop (ADR-0048, US-0244, `playlists-circular-
//! dependencies`).
//!
//! A loop is allowed: resolution leaves out a playlist that is already on its path, so it always
//! ends. But a source that already includes the playlist being edited, directly or through other
//! playlists, has its copy of this playlist left out, and the editor says so before adding it. A
//! picker choice that would make a loop is held here instead of applied. `ConfirmPlaylistLoop`
//! applies it as it was chosen, `CancelPlaylistLoop` drops it, and the shell shows the question
//! while `PlaylistEditorView::loop_prompt` is set.
//!
//! Only playlists newly chosen can make a loop (a show cannot include a playlist), and only
//! against the saved playlists: a playlist never saved is not in any other, and what a source
//! holds is what was saved. A playlist is not offered to itself at all (`choose_sources`).

use crux_core::{render::render, Command};

use super::{apply_choice, draft_mut, Cmd, EditorStatus};
use crate::domain::{PlaylistSource, SourcePicker};
use crate::model::Model;
use crate::playlist_resolver::includes_playlist;
use crate::playlists::{find_playlist, playlist_graph};
use crate::view_model::LoopPromptView;

/// A picker choice waiting for the listener to say whether to make the loop.
#[derive(Clone, Debug)]
pub struct PendingLoop {
    pub picker: SourcePicker,
    /// The choice as it was made, applied whole on confirmation.
    pub chosen: Vec<PlaylistSource>,
    /// The playlists, by id, that already include the one being edited.
    pub looping: Vec<String>,
}

/// The newly chosen playlists that already include the draft's playlist.
pub(super) fn looping(
    model: &Model,
    picker: SourcePicker,
    chosen: &[PlaylistSource],
) -> Vec<String> {
    if picker != SourcePicker::Playlists {
        return Vec::new();
    }
    let Some(editor) = model.playlist_editor.as_ref() else {
        return Vec::new();
    };
    let own = &editor.draft.id;
    let graph = playlist_graph(model);
    let mut found: Vec<String> = Vec::new();
    for source in chosen {
        let PlaylistSource::Playlist { id } = source else {
            continue;
        };
        let already_a_source = editor.draft.sources.iter().any(|e| e.source == *source);
        if id != own
            && !already_a_source
            && !found.contains(id)
            && includes_playlist(&graph, id, own)
        {
            found.push(id.clone());
        }
    }
    found
}

/// The listener said to add the held choice anyway.
pub(crate) fn confirm(model: &mut Model) -> Cmd {
    let holding = model
        .playlist_editor
        .as_ref()
        .is_some_and(|e| e.status != EditorStatus::Saving && e.pending_loop.is_some());
    if !holding {
        return Command::done();
    }
    let Some(editor) = draft_mut(model) else {
        return Command::done();
    };
    let Some(pending) = editor.pending_loop.take() else {
        return Command::done();
    };
    apply_choice(editor, pending.picker, pending.chosen);
    super::counts::after_edit(model)
}

/// The listener said no: the held choice is dropped and the draft is as it was.
pub(crate) fn cancel(model: &mut Model) -> Cmd {
    let Some(editor) = model.playlist_editor.as_mut() else {
        return Command::done();
    };
    if editor.pending_loop.take().is_some() {
        return render();
    }
    Command::done()
}

/// The question for the shell, in words ready to show, while a choice is held.
pub(super) fn prompt(model: &Model) -> Option<LoopPromptView> {
    let pending = model.playlist_editor.as_ref()?.pending_loop.as_ref()?;
    let names: Vec<String> = pending
        .looping
        .iter()
        .map(|id| {
            let playlist = find_playlist(model, id);
            // The held choice only names playlists that exist, so this is a regression if it fires.
            debug_assert!(
                playlist.is_some(),
                "a held loop names a playlist that is gone"
            );
            playlist.map_or_else(|| "Unknown playlist".to_string(), |p| p.name.clone())
        })
        .collect();
    Some(LoopPromptView {
        message: message(&names),
        playlist_names: names,
    })
}

fn message(names: &[String]) -> String {
    let quoted: Vec<String> = names
        .iter()
        .map(|n| format!("\u{201c}{n}\u{201d}"))
        .collect();
    match quoted.as_slice() {
        [one] => format!(
            "{one} already includes this playlist. Adding it makes a loop, and its copy of this \
             playlist is left out."
        ),
        [init @ .., last] => format!(
            "{} and {last} already include this playlist. Adding them makes loops, and their \
             copies of this playlist are left out.",
            init.join(", ")
        ),
        [] => String::new(),
    }
}
