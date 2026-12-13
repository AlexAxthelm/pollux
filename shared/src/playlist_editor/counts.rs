//! The counts under the editor's rules: how many episodes the draft's list holds after what its
//! sources give and after each rule (`playlists-editor`, "Count under each rule").
//!
//! The draft is resolved with a trace (`trace_counts`) every time its sources or rules change.
//! That happens in the core's update, on the same path as opening a playlist's page; if it proves
//! too slow on a large library it can move (the numbers measured for a page open are in
//! ADR-0058). The episodes the resolution reads are read once and kept while the editor is open:
//! a change that needs shows not read yet reads again, and any other resolves at once from what
//! is held. A feed refresh while the editor is open does not update them until the next change.

use crux_core::{render::render, Command};

use super::Cmd;
use crate::capabilities::storage::{StorageOperation, StorageResult};
use crate::model::Model;
use crate::playlist_resolver::{required_shows, trace, Library, RequiredShows};
use crate::playlist_view::{ListEntry, OpenStatus};
use crate::playlists::{library_order, playlist_graph};
use crate::Event;

/// The episodes read for the counts, and which shows they cover.
#[derive(Debug)]
pub struct HeldEpisodes {
    shows: RequiredShows,
    library: Library,
}

impl HeldEpisodes {
    fn covers(&self, needed: &RequiredShows) -> bool {
        match (&self.shows, needed) {
            (RequiredShows::All, _) => true,
            (RequiredShows::Only(_), RequiredShows::All) => false,
            (RequiredShows::Only(have), RequiredShows::Only(want)) => want.is_subset(have),
        }
    }
}

/// The listener has paused after changing a rule's values (`SetPlaylistRule` does not count):
/// work out the counts now. Nothing to do if they are already known, so a spare one is free.
pub(crate) fn settle(model: &mut Model) -> Cmd {
    let known = model
        .playlist_editor
        .as_ref()
        .is_none_or(|e| e.counts.is_some());
    if known {
        return Command::done();
    }
    after_edit(model)
}

/// What the draft has changed in: the counts are out of date, so they are dropped, and new ones
/// are worked out (at once if the episodes are held, else after reading them).
pub(crate) fn after_edit(model: &mut Model) -> Cmd {
    model.editor_seq += 1;
    let seq = model.editor_seq;
    let Some(editor) = model.playlist_editor.as_mut() else {
        return render();
    };
    editor.counts = None;
    editor.counts_seq = seq;
    let mut graph = playlist_graph(model);
    let Some(editor) = model.playlist_editor.as_ref() else {
        return render();
    };
    graph.insert(editor.draft.id.clone(), editor.draft.clone());
    let needed = required_shows(&graph, &editor.draft.id);
    if editor.held.as_ref().is_some_and(|h| h.covers(&needed)) {
        return compute(model).and(render());
    }
    if needed == RequiredShows::Only(std::collections::BTreeSet::new()) {
        // Nothing to read: no sources name a show, so the library the counts need is empty.
        if let Some(editor) = model.playlist_editor.as_mut() {
            editor.held = Some(HeldEpisodes {
                shows: needed,
                library: Library::default(),
            });
        }
        return compute(model).and(render());
    }
    let ids = needed.ids();
    if let Some(editor) = model.playlist_editor.as_mut() {
        editor.pending_shows = Some(needed);
    }
    Command::request_from_shell(StorageOperation::ListEpisodesForResolution {
        subscription_ids: ids,
    })
    .then_send(move |result| Event::PlaylistEditorEpisodesRead {
        seq,
        result: Box::new(result),
    })
    .and(render())
}

/// The episodes for the counts have arrived. An answer for a draft that has changed since is
/// dropped: the change asked for its own.
pub(crate) fn on_episodes_read(model: &mut Model, seq: u32, result: StorageResult) -> Cmd {
    let order = library_order(model);
    let Some(editor) = model
        .playlist_editor
        .as_mut()
        .filter(|e| e.counts_seq == seq)
    else {
        return Command::done();
    };
    let StorageResult::ResolverEpisodes(rows) = result else {
        // The counts stay blank and the editor works without them, but a preview waiting for
        // this read has nothing to show: it says so, and showing it again tries again.
        if let Some(preview) = editor.preview.as_mut() {
            preview.seq = seq;
            preview.in_flight = None;
            preview.status = OpenStatus::Failed;
        }
        editor.pending_shows = None;
        return render();
    };
    let Some(shows) = editor.pending_shows.take() else {
        return Command::done();
    };
    editor.held = Some(HeldEpisodes {
        shows,
        library: Library::from_rows([], order, rows),
    });
    compute(model).and(render())
}

/// Resolves the draft against the held episodes and keeps the counts, and the list for the
/// preview if it is open (and the first rows of it are asked for).
fn compute(model: &mut Model) -> Cmd {
    let mut graph = playlist_graph(model);
    let order = library_order(model);
    let Some(editor) = model.playlist_editor.as_mut() else {
        return Command::done();
    };
    graph.insert(editor.draft.id.clone(), editor.draft.clone());
    let Some(held) = editor.held.as_mut() else {
        return Command::done();
    };
    held.library.playlists = graph;
    held.library.subscriptions = order;
    let want_list = editor.preview.is_some();
    let traced = trace(&held.library, &editor.draft.id, want_list);
    let seq = editor.counts_seq;
    match traced {
        Ok(traced) => {
            editor.counts = Some(traced.counts);
            if let (Some(preview), Some(list)) = (editor.preview.as_mut(), traced.list) {
                let list = list
                    .iter()
                    .map(|o| ListEntry {
                        episode_id: o.episode.id.clone(),
                        route: o.playback_route(),
                    })
                    .collect();
                preview.seq = seq;
                preview.set_list(list, None);
            }
        }
        Err(_) => {
            editor.counts = None;
            if let Some(preview) = editor.preview.as_mut() {
                preview.seq = seq;
                preview.in_flight = None;
                preview.status = OpenStatus::Failed;
            }
        }
    }
    super::preview::next_fetch(model)
}
