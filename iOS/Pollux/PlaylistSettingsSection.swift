import App
import SwiftUI

/// The editor's **Settings** section, collapsed until opened (`playlists-editor`, "Settings"). It
/// holds the playlist's own **Next episode** setting. Like every setting it shows whether the
/// value is set here or follows the level above, and a set one has a reset. A change is the
/// draft's until the playlist is saved.
struct PlaylistSettingsSection: View {
    @ObservedObject var core: Core
    let editor: PlaylistEditorView
    @Environment(\.themeColors) private var themeColors
    @State private var expanded = false

    private var setting: NextEpisodeSettingView {
        editor.nextEpisode
    }

    var body: some View {
        Section {
            DisclosureGroup("Settings", isExpanded: $expanded) {
                nextEpisodeRow
            }
            .foregroundStyle(themeColors.text)
        }
        .disabled(editor.saving)
        .listRowBackground(themeColors.secondaryBackground)
    }

    private var nextEpisodeRow: some View {
        VStack(alignment: .leading, spacing: 4) {
            Picker("Next episode", selection: Binding(
                get: { setting.value },
                set: { core.update(.setPlaylistDraftNextEpisode($0)) },
            )) {
                ForEach([NextEpisode.playNext, .fromTheTop], id: \.self) { choice in
                    Text(PlaylistFormatting.nextEpisodeName(choice)).tag(choice)
                }
            }
            status
            Text(PlaylistFormatting.nextEpisodeExplanation)
                .font(.caption)
                .foregroundStyle(themeColors.secondaryText)
        }
    }

    @ViewBuilder private var status: some View {
        if setting.isSet {
            Button("Reset to \(PlaylistFormatting.nextEpisodeName(setting.resetValue))") {
                core.update(.setPlaylistDraftNextEpisode(nil))
            }
            // Borderless, or the picker claims the whole list row and swallows the tap.
            .buttonStyle(.borderless)
            .font(.caption)
        } else {
            Text("(inherited from library)")
                .font(.caption)
                .foregroundStyle(themeColors.secondaryText)
        }
    }
}
