import App
import SwiftUI

/// The editor's **Sources** section: the shows and playlists the playlist draws from, in order.
/// Rows can be dragged to reorder and removed; the two add buttons open pickers
/// (`playlists-editor`). The draft is the core's: each action is an event.
struct PlaylistSourcesSection: View {
    @ObservedObject var core: Core
    let editor: PlaylistEditorView
    @Environment(\.themeColors) private var themeColors
    /// The picker being shown, owned by the screen: it is pushed there, not presented here.
    @Binding var picker: SourcePicker?

    var body: some View {
        Section("Sources") {
            if editor.sources.isEmpty {
                Text("Nothing yet. Add the shows and playlists this one draws from.")
                    .foregroundStyle(themeColors.secondaryText)
            }
            ForEach(editor.sources, id: \.entryId) { source in
                PlaylistSourceRow(source: source)
            }
            .onMove { from, destination in
                guard let index = from.first else { return }
                let target = index < destination ? destination - 1 : destination
                core.update(.movePlaylistSource(
                    entryId: editor.sources[index].entryId,
                    to: UInt32(target),
                ))
            }
            .onDelete { offsets in
                for index in offsets {
                    core.update(.removePlaylistSource(entryId: editor.sources[index].entryId))
                }
            }
            HStack {
                Button("Add show", systemImage: "plus") { picker = .shows }
                Spacer()
                Button("Add playlist", systemImage: "plus") { picker = .playlists }
            }
            .buttonStyle(.borderless)
        }
        .disabled(editor.saving)
        .listRowBackground(themeColors.secondaryBackground)
    }
}

private struct PlaylistSourceRow: View {
    let source: EditorSourceView
    @Environment(\.themeColors) private var themeColors

    var body: some View {
        HStack {
            Image(systemName: icon)
                .foregroundStyle(themeColors.secondaryText)
            VStack(alignment: .leading) {
                Text(source.title)
                if source.missing {
                    Text("No longer available")
                        .font(.caption)
                        .foregroundStyle(themeColors.error)
                }
            }
        }
        .accessibilityElement(children: .combine)
    }

    private var icon: String {
        switch source.kind {
        case .show: "mic"
        case .playlist: "music.note.list"
        case .allShows: "square.stack"
        }
    }
}

/// A multi-select list for one kind of source. Sources already in the playlist start checked
/// and float to the top; the choice is sent when the listener taps Done.
struct SourcePickerScreen: View {
    @ObservedObject var core: Core
    let picker: SourcePicker
    @Environment(\.dismiss) private var dismiss
    @Environment(\.themeColors) private var themeColors

    private struct Item: Identifiable {
        let source: PlaylistSource
        let title: String
        var id: PlaylistSource {
            source
        }
    }

    private let items: [Item]
    @State private var selected: Set<PlaylistSource>
    /// What was already in the playlist, including sources that are gone from the library: they
    /// are kept unless unchecked, which a list without them cannot do, so they stay.
    private let existing: [PlaylistSource]

    init(core: Core, editor: PlaylistEditorView, picker: SourcePicker) {
        self.core = core
        self.picker = picker
        let library = core.view.library
        var all: [Item] = switch picker {
        case .shows:
            [Item(source: .allShows, title: "All shows")]
                + library.subscriptions.map { Item(source: .subscription(id: $0.id), title: $0.title) }
        case .playlists:
            library.playlists
                .filter { $0.id != editor.playlistId }
                .map { Item(source: .playlist(id: $0.id), title: $0.name) }
        }
        let held = Set(editor.sources.compactMap(Self.source(of:)))
        all = all.filter { held.contains($0.source) } + all.filter { !held.contains($0.source) }
        items = all
        existing = editor.sources.compactMap(Self.source(of:)).filter { source in
            switch (picker, source) {
            case (.shows, .subscription), (.shows, .allShows), (.playlists, .playlist): true
            default: false
            }
        }
        _selected = State(initialValue: Set(existing))
    }

    private static func source(of row: EditorSourceView) -> PlaylistSource? {
        switch row.kind {
        case .show: .subscription(id: row.targetId)
        case .playlist: .playlist(id: row.targetId)
        case .allShows: .allShows
        }
    }

    var body: some View {
        List(items) { item in
            Button {
                toggle(item.source)
            } label: {
                HStack {
                    Text(item.title)
                        .foregroundStyle(themeColors.text)
                    Spacer()
                    if selected.contains(item.source) {
                        Image(systemName: "checkmark")
                            .foregroundStyle(themeColors.accent)
                    }
                }
            }
            .accessibilityAddTraits(selected.contains(item.source) ? .isSelected : [])
            .listRowBackground(themeColors.secondaryBackground)
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .background(themeColors.background)
        .navigationTitle(picker == .shows ? "Add shows" : "Add playlists")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .confirmationAction) {
                Button("Done") {
                    core.update(.choosePlaylistSources(picker: picker, chosen: chosen))
                    dismiss()
                }
            }
        }
    }

    private func toggle(_ source: PlaylistSource) {
        if selected.contains(source) {
            selected.remove(source)
        } else {
            selected.insert(source)
        }
    }

    /// The checked sources in the order shown, with any that are gone kept in front.
    private var chosen: [PlaylistSource] {
        let listed = Set(items.map(\.source))
        return existing.filter { !listed.contains($0) } + items.map(\.source).filter { selected.contains($0) }
    }
}
