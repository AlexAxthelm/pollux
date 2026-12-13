import App
import SwiftUI

/// The editor's preview (`playlists-editor`): the list the draft would have if it were saved now,
/// pushed from the editor. It is laid out as the playlist page is, with a row for every episode
/// and a placeholder for any whose row has not arrived, but it is not playable: no play control.
/// The core keeps it current as the sources and rules change, and the screen asks for the rows it
/// scrolls towards.
struct PlaylistPreviewScreen: View {
    @ObservedObject var core: Core
    @Environment(\.themeColors) private var themeColors

    private static let askAhead: UInt32 = 20

    private var preview: PlaylistDetailView? {
        core.view.playlistEditor?.preview
    }

    var body: some View {
        content
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(themeColors.background)
            .navigationTitle("Preview")
            .navigationBarTitleDisplayMode(.inline)
            .onAppear { core.update(.showPlaylistPreview) }
            .onDisappear { core.update(.hidePlaylistPreview) }
    }

    @ViewBuilder private var content: some View {
        if let preview, preview.status == .ready {
            if preview.total == 0 {
                Text(emptyMessage)
                    .foregroundStyle(themeColors.secondaryText)
                    .multilineTextAlignment(.center)
                    .padding()
            } else {
                rows(preview)
            }
        } else if preview?.status == .failed {
            Text(preview?.message ?? "This playlist could not be loaded")
                .foregroundStyle(themeColors.error)
        } else {
            ProgressView()
        }
    }

    /// Why there is nothing to show: nothing to draw from, or rules that remove it all.
    private var emptyMessage: String {
        core.view.playlistEditor?.sources.isEmpty ?? true
            ? "Add a show or a playlist to see its episodes here."
            : "No episodes match these rules."
    }

    private func rows(_ preview: PlaylistDetailView) -> some View {
        let loaded = Dictionary(
            preview.rows.map { (Int($0.index), $0) },
            uniquingKeysWith: { _, last in last },
        )
        return List {
            ForEach(0 ..< Int(preview.total), id: \.self) { index in
                if let row = loaded[index] {
                    PlaylistEpisodeRow(row: row, isCurrent: false, isPlaying: false, onPlay: nil)
                        .listRowBackground(themeColors.secondaryBackground)
                } else {
                    PlaylistRowPlaceholder()
                        .listRowBackground(themeColors.secondaryBackground)
                        .onAppear {
                            core.update(.playlistPreviewRowsNeeded(
                                from: UInt32(index), to: UInt32(index) + Self.askAhead,
                            ))
                        }
                }
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
    }
}

/// The editor's way in to the preview: a row that says how many episodes the list has now.
struct PlaylistPreviewLink: View {
    let editor: PlaylistEditorView
    let action: () -> Void
    @Environment(\.themeColors) private var themeColors

    var body: some View {
        Section {
            Button(action: action) {
                HStack {
                    Text("Preview")
                    Spacer()
                    Text((editor.rules.last?.count ?? editor.sourcesCount).map { episodeCount(Int($0)) } ?? "…")
                        .foregroundStyle(themeColors.secondaryText)
                    Image(systemName: "chevron.right")
                        .font(.caption)
                        .foregroundStyle(themeColors.secondaryText)
                }
            }
            .foregroundStyle(themeColors.text)
        }
        .listRowBackground(themeColors.secondaryBackground)
    }
}
