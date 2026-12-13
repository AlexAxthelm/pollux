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
//! one, renaming, discarding, saving, and deleting a saved playlist; the sources (`choose_sources`
//! and the rows below), the rules (`rules.rs`), the counts under each rule (`counts.rs`) and the
//! preview (`preview.rs`), and the playlist's **Next episode** setting (saved with the playlist, as its
//! own settings document), and the confirmation before a source makes a loop (`loops.rs`, ADR-0048).
//! and undo and redo (`history.rs`). Not built: the other playlist settings.
//!
//! **Save** stores the playlist whole, and only when it has a name. When storage confirms, the
//! saved list is updated, the editor closes, and what depends on playlists is counted again (the
//! library's rows, and the page if one is open). A failed save keeps the draft and says so, and
//! Save can be pressed again. While a save is out the draft cannot be changed, replaced or
//! discarded, so its answer always belongs to the draft that is open.

use crux_core::{render::render, Command};

use crate::capabilities::storage::{StorageOperation, StorageResult};
use crate::domain::{Playlist, PlaylistRule, PlaylistSource, PlaylistSourceEntry, SourcePicker};
use crate::effect::Effect;
use crate::model::Model;
use crate::playlists::{PlaylistNotice, PlaylistNoticeKind};
use crate::settings::{self, SettingChange, Settings, SettingsScope};
use crate::view_model::{EditorSourceKind, EditorSourceView, PlaylistEditorView};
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

#[derive(Debug)]
pub struct PlaylistEditor {
    pub draft: Playlist,
    /// The playlist as last saved, or `None` for one that has never been saved.
    pub saved: Option<Playlist>,
    pub status: EditorStatus,
    /// How many episodes the draft's list holds after its sources and after each rule, when
    /// worked out for the draft as it is now (`counts.rs`).
    pub counts: Option<crate::playlist_resolver::RuleCounts>,
    /// The latest request for counts. An answer to any other is dropped.
    pub counts_seq: u32,
    /// The episodes read for the counts, kept while the editor is open.
    pub held: Option<counts::HeldEpisodes>,
    /// The shows the episodes being read will cover.
    pub pending_shows: Option<crate::playlist_resolver::RequiredShows>,
    /// The preview of the draft's list, while the shell is showing it (`preview.rs`).
    pub preview: Option<crate::playlist_view::OpenPlaylist>,
    /// The playlist's own settings as the draft has them: a setting that is `None` follows the
    /// level above (each source, for the playback settings). They are saved after the playlist is,
    /// as its settings document, and only the ones that changed (`on_saved`).
    pub settings: Settings,
    /// The settings as they were when the editor opened.
    pub saved_settings: Settings,
    /// Whether the saved settings had been read when the editor opened. When they had not
    /// (the launch read failed or is still out) `saved_settings` is only a guess, so the
    /// settings cannot be edited yet: the draft would be measured against the wrong baseline,
    /// and a reset could be lost. Once they arrive the editor takes them (`on_settings_loaded`).
    /// A new playlist has none to read, so for it this is always true.
    pub settings_known: bool,
    /// A choice of sources held until the listener says whether to make a loop (`loops.rs`).
    pub pending_loop: Option<loops::PendingLoop>,
    /// What can be undone and redone (`history.rs`).
    pub history: history::History,
}

impl PlaylistEditor {
    fn is_named(&self) -> bool {
        !self.draft.name.trim().is_empty()
    }

    /// A new playlist is always unsaved work; a saved one is when it differs from what is saved.
    fn is_dirty(&self) -> bool {
        self.saved.as_ref() != Some(&self.draft) || self.settings != self.saved_settings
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
        counts: None,
        counts_seq: 0,
        held: None,
        pending_shows: None,
        preview: None,
        settings: Settings::default(),
        saved_settings: Settings::default(),
        settings_known: true,
        pending_loop: None,
        history: history::History::default(),
    });
    counts::after_edit(model)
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
    let settings = model
        .playlist_settings
        .get(playlist_id)
        .cloned()
        .unwrap_or_default();
    model.playlist_editor = Some(PlaylistEditor {
        draft: playlist.clone(),
        saved: Some(playlist),
        status: EditorStatus::Editing,
        counts: None,
        counts_seq: 0,
        held: None,
        pending_shows: None,
        preview: None,
        settings: settings.clone(),
        saved_settings: settings,
        settings_known: model.settings_loaded,
        pending_loop: None,
        history: history::History::default(),
    });
    counts::after_edit(model)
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

/// The draft, if there is one that can be changed (none is being saved). Changing it takes it
/// out of any failed state, so a message about the last save does not outlive the edit.
fn draft_mut(model: &mut Model) -> Option<&mut PlaylistEditor> {
    let editor = model
        .playlist_editor
        .as_mut()
        .filter(|e| e.status != EditorStatus::Saving)?;
    editor.status = EditorStatus::Editing;
    Some(editor)
}

/// A picker was confirmed with `chosen` checked. The draft's sources of that picker's kind
/// become exactly those: an entry whose source is still chosen stays as it is (with its id and
/// place), one that is no longer chosen goes, and a source newly chosen is added at the end with
/// an id of its own. The playlist itself is not offered as a source of itself: until the editor
/// asks before a loop (ADR-0048) that is left out.
pub(crate) fn choose_sources(
    model: &mut Model,
    picker: SourcePicker,
    chosen: Vec<PlaylistSource>,
) -> Cmd {
    // Playlists newly chosen that already include this one: the choice waits for the listener to
    // say whether to make the loop (`loops.rs`).
    let looping = loops::looping(model, picker, &chosen);
    let Some(editor) = draft_mut(model) else {
        return Command::done();
    };
    if !looping.is_empty() {
        editor.pending_loop = Some(loops::PendingLoop {
            picker,
            chosen,
            looping,
        });
        return render();
    }
    editor.pending_loop = None;
    apply_choice(editor, picker, chosen);
    counts::after_edit(model)
}

/// Makes the draft's sources of `picker`'s kind exactly `chosen` (see `choose_sources`).
fn apply_choice(editor: &mut PlaylistEditor, picker: SourcePicker, chosen: Vec<PlaylistSource>) {
    let own_id = editor.draft.id.clone();
    let wanted: Vec<PlaylistSource> = chosen
        .into_iter()
        .filter(|s| picker.owns(s))
        .filter(|s| !matches!(s, PlaylistSource::Playlist { id } if *id == own_id))
        .collect();
    let sources = &mut editor.draft.sources;
    sources.retain(|e| !picker.owns(&e.source) || wanted.contains(&e.source));
    let mut added: Vec<PlaylistSource> = Vec::new();
    for source in wanted {
        if !sources.iter().any(|e| e.source == source) && !added.contains(&source) {
            added.push(source);
        }
    }
    sources.extend(added.into_iter().map(PlaylistSourceEntry::new));
}

/// Removes one entry from the Sources section.
pub(crate) fn remove_source(model: &mut Model, entry_id: &str) -> Cmd {
    let Some(editor) = draft_mut(model) else {
        return Command::done();
    };
    editor.draft.sources.retain(|e| e.id != entry_id);
    counts::after_edit(model)
}

/// Moves an entry so that it ends up at `to` (a place in the list as it is after the move,
/// clamped to the end). The entry keeps its id.
pub(crate) fn move_source(model: &mut Model, entry_id: &str, to: usize) -> Cmd {
    let Some(editor) = draft_mut(model) else {
        return Command::done();
    };
    let sources = &mut editor.draft.sources;
    let Some(from) = sources.iter().position(|e| e.id == entry_id) else {
        return Command::done();
    };
    let entry = sources.remove(from);
    sources.insert(to.min(sources.len()), entry);
    counts::after_edit(model)
}

/// Changes one of the draft's settings (`None` in the change resets it to follow the level above).
/// A value outside what the setting accepts is ignored, as at any level. Saved with the playlist,
/// not before.
pub(crate) fn set_setting(model: &mut Model, change: SettingChange) -> Cmd {
    // Episode order is a show's (and the global default's): a playlist's order comes from its
    // own rules (ADR-0028), and the preferences of the global level are not a playlist's.
    if !change.is_valid()
        || matches!(
            change,
            SettingChange::EpisodeOrder(_) | SettingChange::ShowAdvanced(_)
        )
    {
        return Command::done();
    }
    let Some(editor) = draft_mut(model) else {
        return Command::done();
    };
    // Not before the saved settings are known: see `PlaylistEditor::settings_known`.
    if !editor.settings_known {
        return Command::done();
    }
    editor.settings.apply(change);
    render()
}

/// The saved settings have been read. An open editor that opened without them takes them as what
/// the playlist's settings are: the draft, its baseline and every step of its history, none of
/// which could have been edited, since the settings were locked until now.
pub(crate) fn on_settings_loaded(model: &mut Model) {
    let Some(editor) = model.playlist_editor.as_mut().filter(|e| !e.settings_known) else {
        return;
    };
    let known = model
        .playlist_settings
        .get(&editor.draft.id)
        .cloned()
        .unwrap_or_default();
    editor.settings = known.clone();
    editor.saved_settings = known.clone();
    editor.history.replace_settings(&known);
    editor.settings_known = true;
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
    let saved_id = saved.id.clone();
    // The settings are written once the playlist is: a playlist that did not save leaves no
    // document of settings behind, and the ones that have not changed are not written.
    let changes = editor.settings.changes_from(&editor.saved_settings);
    model.playlist_editor = None;
    match model.playlists.iter_mut().find(|p| p.id == saved.id) {
        Some(existing) => *existing = saved,
        None => model.playlists.push(saved),
    }
    let settings = settings::set_many(model, SettingsScope::Playlist(saved_id), changes);
    // What the playlists hold has changed: the library's numbers, and the page if one is open.
    crate::library_stats::on_shown(model)
        .and(crate::playlist_view::refresh_if_open(model))
        .and(settings)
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
    // Storage removed the playlist's settings document in the same transaction.
    model.playlist_settings.remove(playlist_id);
    settings::forget_playlist(model, playlist_id);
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

fn to_u32(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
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
        sources: editor
            .draft
            .sources
            .iter()
            .map(|entry| source_view(model, entry))
            .collect(),
        sources_count: editor.counts.as_ref().map(|c| to_u32(c.from_sources)),
        rules: rules::views(&editor.draft.rules, editor.counts.as_ref()),
        preview: preview::view(model),
        loop_prompt: loops::prompt(model),
        can_undo: editor.history.can_undo(),
        can_redo: editor.history.can_redo(),
        settings_known: editor.settings_known,
        // A reset gives what the global setting says, so that is what an unset value shows. A
        // playlist's own page cannot show one inherited value, since it varies by source.
        settings: settings::settings_view(
            &editor.settings,
            &settings::resolve([&model.global_settings]),
            settings::PageLevel::Playlist,
        ),
    })
}

fn source_view(model: &Model, entry: &PlaylistSourceEntry) -> EditorSourceView {
    let (kind, target_id, title, missing) = match &entry.source {
        PlaylistSource::AllShows => (
            EditorSourceKind::AllShows,
            String::new(),
            "All shows".to_string(),
            false,
        ),
        PlaylistSource::Subscription { id } => {
            let show = model.subscriptions.iter().find(|s| s.id == *id);
            (
                EditorSourceKind::Show,
                id.clone(),
                show.map_or_else(|| "Unknown show".to_string(), |s| s.title.clone()),
                show.is_none(),
            )
        }
        PlaylistSource::Playlist { id } => {
            let found = crate::playlists::find_playlist(model, id).map(|p| p.name.clone());
            let name = found.clone().or_else(|| {
                model
                    .unreadable_playlists
                    .iter()
                    .find(|p| p.id == *id)
                    .map(|p| p.name.clone())
            });
            (
                EditorSourceKind::Playlist,
                id.clone(),
                name.unwrap_or_else(|| "Unknown playlist".to_string()),
                found.is_none(),
            )
        }
    };
    EditorSourceView {
        entry_id: entry.id.clone(),
        kind,
        target_id,
        title,
        missing,
    }
}

pub(crate) mod counts;
pub(crate) mod history;
pub(crate) mod loops;
pub(crate) mod preview;
pub(crate) mod rules;

#[cfg(test)]
mod counts_tests;
#[cfg(test)]
mod history_tests;
#[cfg(test)]
mod loops_tests;
#[cfg(test)]
mod preview_tests;
#[cfg(test)]
mod rules_tests;
#[cfg(test)]
mod settings_tests;
#[cfg(test)]
mod tests;
