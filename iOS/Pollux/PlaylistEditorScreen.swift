import App
import SwiftUI

/// The playlist editor (`playlists-editor`), shown as a sheet while the core holds a draft.
///
/// The draft lives in the core: this screen sends what the listener does and shows what the core
/// says (`PlaylistEditorView`). It edits the name, the sources, the rules and the settings, and
/// the preview is pushed from its last row. The sheet is shown for as long as the core has a draft,
/// so it closes by itself when a save lands.
struct PlaylistEditorScreen: View {
    @ObservedObject var core: Core
    @Environment(\.themeColors) private var themeColors
    /// What is in the field. Kept here and sent to the core as it changes, rather than bound to
    /// the core's copy, so typing is never interrupted by the round trip.
    @State private var name: String
    @State private var confirmingDiscard = false
    @State private var picker: SourcePicker?
    @State private var editingRule: Int?
    @State private var showingPreview = false
    @FocusState private var nameFocused: Bool

    init(core: Core, editor: PlaylistEditorView) {
        self.core = core
        _name = State(initialValue: editor.name)
    }

    private var editor: PlaylistEditorView? {
        core.view.playlistEditor
    }

    var body: some View {
        NavigationStack {
            Form {
                Section("Name") {
                    TextField("Playlist name", text: $name)
                        .focused($nameFocused)
                        .submitLabel(.done)
                        .disabled(editor?.saving ?? false)
                }
                .listRowBackground(themeColors.secondaryBackground)
                if let editor {
                    PlaylistSourcesSection(core: core, editor: editor, picker: $picker)
                    PlaylistRulesSection(core: core, editor: editor, editing: $editingRule)
                    PlaylistSettingsSection(core: core, editor: editor)
                    PlaylistPreviewLink(editor: editor) { showingPreview = true }
                }
                if let error = editor?.error {
                    Section {
                        Text(error)
                            .foregroundStyle(themeColors.error)
                    }
                    .listRowBackground(themeColors.secondaryBackground)
                }
            }
            .scrollContentBackground(.hidden)
            // Always in edit mode so the source rows show their drag handles and remove buttons.
            .environment(\.editMode, .constant(.active))
            .background(themeColors.background)
            .navigationTitle(editor?.isNew ?? true ? "New playlist" : "Edit playlist")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { cancel() }
                        .disabled(editor?.saving ?? false)
                }
                // Undo takes back the last edit, repeatedly; Redo is there once something has been
                // undone (US-0245).
                ToolbarItemGroup(placement: .primaryAction) {
                    Button { stepHistory(.undoPlaylistEdit) } label: {
                        Label("Undo", systemImage: "arrow.uturn.backward")
                    }
                    .disabled(!(editor?.canUndo ?? false) || (editor?.saving ?? false))
                    if editor?.canRedo ?? false {
                        Button { stepHistory(.redoPlaylistEdit) } label: {
                            Label("Redo", systemImage: "arrow.uturn.forward")
                        }
                        .disabled(editor?.saving ?? false)
                    }
                }
                ToolbarItem(placement: .confirmationAction) {
                    if editor?.saving ?? false {
                        ProgressView()
                    } else {
                        Button("Save") { core.update(.savePlaylistDraft) }
                            .disabled(!(editor?.canSave ?? false))
                    }
                }
            }
            // A picker is pushed rather than presented: a sheet over this sheet would make the
            // editor's own sheet report that it was dismissed, and discard the draft.
            .navigationDestination(item: $picker) { picker in
                if let editor {
                    SourcePickerScreen(core: core, editor: editor, picker: picker)
                }
            }
            .navigationDestination(isPresented: $showingPreview) {
                PlaylistPreviewScreen(core: core)
            }
            .navigationDestination(item: $editingRule) { index in
                if let rule = editor?.rules[safe: index]?.rule {
                    PlaylistRuleEditorScreen(core: core, index: index, rule: rule)
                }
            }
            .confirmationDialog(
                "Discard this playlist?",
                isPresented: $confirmingDiscard,
                titleVisibility: .visible,
            ) {
                Button("Discard changes", role: .destructive) {
                    core.update(.discardPlaylistDraft)
                }
                Button("Keep editing", role: .cancel) {}
            }
        }
        // A choice of sources that would make a loop waits here for the listener's answer
        // (ADR-0048). Dismissing the question any other way counts as no.
        .confirmationDialog(
            "Make a loop?",
            isPresented: Binding(
                get: { editor?.loopPrompt != nil },
                set: { shown in
                    if !shown {
                        core.update(.cancelPlaylistLoop)
                    }
                },
            ),
            titleVisibility: .visible,
        ) {
            Button("Add anyway") { core.update(.confirmPlaylistLoop) }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text(editor?.loopPrompt?.message ?? "")
        }
        .onChange(of: name) { _, typed in
            core.update(.renamePlaylistDraft(typed))
        }
        .onAppear {
            if editor?.isNew ?? false {
                nameFocused = true
            }
        }
        // A swipe down must not lose changes: it is allowed only when there are none.
        .interactiveDismissDisabled(editor?.dirty ?? false)
    }

    /// Undo or redo, then show the name the core went back to: the field keeps its own text so that
    /// typing is never interrupted, so a name changed by the core has to be put in it.
    private func stepHistory(_ event: Event) {
        core.update(event)
        if let coreName = core.view.playlistEditor?.name, coreName != name {
            name = coreName
        }
    }

    /// Leaving with changes asks first; with none, just leaves.
    private func cancel() {
        if editor?.dirty ?? false {
            confirmingDiscard = true
        } else {
            core.update(.discardPlaylistDraft)
        }
    }
}

/// The options on a saved playlist's page: edit it, or delete it after confirming.
struct PlaylistOptionsMenu: View {
    @ObservedObject var core: Core
    let playlistId: String
    @State private var confirmingDelete = false

    var body: some View {
        Menu {
            Button("Edit", systemImage: "pencil") {
                core.update(.editPlaylist(playlistId: playlistId))
            }
            Button("Delete", systemImage: "trash", role: .destructive) {
                confirmingDelete = true
            }
        } label: {
            Label("Playlist options", systemImage: "ellipsis.circle")
        }
        .confirmationDialog(
            "Delete this playlist?",
            isPresented: $confirmingDelete,
            titleVisibility: .visible,
        ) {
            Button("Delete playlist", role: .destructive) {
                core.update(.deletePlaylist(playlistId: playlistId))
            }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Its episodes are not deleted. It is removed from any playlist that includes it.")
        }
    }
}

private extension Array {
    subscript(safe index: Int) -> Element? {
        indices.contains(index) ? self[index] : nil
    }
}
