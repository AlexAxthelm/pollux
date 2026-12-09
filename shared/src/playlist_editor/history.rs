//! Undo and redo in the editor (`playlists-editor`, [[US-0245]]).
//!
//! The history is a stack of snapshots of what the editor edits: the draft playlist (name,
//! sources, rules) and its Next episode setting. An edit that changes the draft pushes the state
//! from before it, so **Undo** goes back to it one edit at a time, repeatedly, and **Redo** comes
//! back. A new edit after an undo ends what can be redone. Nothing else is in it: the preview, the
//! counts and a held loop question are worked out again from the draft.
//!
//! An edit is recorded by wrapping it (`tracked`), and only if it changed something, so one that
//! does nothing (a rule that is not there, the same value) is not a step. **Typing and stepping
//! are one step:** consecutive edits with the same key (the name, one rule's values) merge into the
//! one step, so Undo takes back the whole run of typing rather than one letter. There is no
//! notion of a pause: the run lasts until a different edit (another key), an undo or a redo, so
//! name edits made minutes apart with nothing else edited between them are still one step.

use crux_core::{render::render, Command};

use super::{counts, Cmd, EditorStatus, PlaylistEditor};
use crate::domain::Playlist;
use crate::model::Model;
use crate::settings::Settings;

/// How many steps are kept. The oldest is forgotten past this.
const MAX_STEPS: usize = 100;

/// What the editor edits, as it was at one moment.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    draft: Playlist,
    settings: Settings,
}

/// The steps that can be undone and redone, and the run of merged edits in progress.
#[derive(Clone, Debug, Default)]
pub struct History {
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// The key of the last recorded edit, while the next one may merge into it.
    last_key: Option<String>,
}

impl History {
    /// Puts `settings` into every step. Used when the settings the editor opened with turn out to
    /// have been a guess and are replaced (`on_settings_loaded`): nothing could have edited them.
    pub(super) fn replace_settings(&mut self, settings: &Settings) {
        for step in self.undo.iter_mut().chain(self.redo.iter_mut()) {
            step.settings = settings.clone();
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

fn snapshot(editor: &PlaylistEditor) -> Snapshot {
    Snapshot {
        draft: editor.draft.clone(),
        settings: editor.settings.clone(),
    }
}

fn restore(editor: &mut PlaylistEditor, snapshot: Snapshot) {
    editor.draft = snapshot.draft;
    editor.settings = snapshot.settings;
    editor.pending_loop = None;
    editor.status = EditorStatus::Editing;
}

/// Runs `edit`, and if it changed the draft records the state from before it as a step. `key`
/// names a run of edits that merge into one step (typing in one field, stepping one value);
/// `None` makes every edit its own.
pub(crate) fn tracked(
    model: &mut Model,
    key: Option<String>,
    edit: impl FnOnce(&mut Model) -> Cmd,
) -> Cmd {
    let before = model.playlist_editor.as_ref().map(snapshot);
    let cmd = edit(model);
    let (Some(before), Some(editor)) = (before, model.playlist_editor.as_mut()) else {
        return cmd;
    };
    if snapshot(editor) == before {
        return cmd;
    }
    let history = &mut editor.history;
    let merges = key.is_some() && history.last_key == key && history.can_undo();
    if !merges {
        history.undo.push(before);
        if history.undo.len() > MAX_STEPS {
            history.undo.remove(0);
        }
    }
    history.redo.clear();
    history.last_key = key;
    cmd
}

/// Goes back one step. Nothing happens with nothing to undo, or while a save is out.
pub(crate) fn undo(model: &mut Model) -> Cmd {
    step(
        model,
        |history| &mut history.undo,
        |history| &mut history.redo,
    )
}

/// Goes forward again after an undo.
pub(crate) fn redo(model: &mut Model) -> Cmd {
    step(
        model,
        |history| &mut history.redo,
        |history| &mut history.undo,
    )
}

/// Takes the latest snapshot from `from`, keeps the current state in `to`, and restores it.
fn step(
    model: &mut Model,
    from: fn(&mut History) -> &mut Vec<Snapshot>,
    to: fn(&mut History) -> &mut Vec<Snapshot>,
) -> Cmd {
    let Some(editor) = model
        .playlist_editor
        .as_mut()
        .filter(|e| e.status != EditorStatus::Saving)
    else {
        return Command::done();
    };
    let Some(target) = from(&mut editor.history).pop() else {
        return Command::done();
    };
    let current = snapshot(editor);
    to(&mut editor.history).push(current);
    restore(editor, target);
    editor.history.last_key = None;
    counts::after_edit(model).and(render())
}
