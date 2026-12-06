import App
import SwiftUI

/// The editor's **Settings** section, collapsed until opened (`playlists-editor`, "Settings"). It
/// holds the playlist's own settings: skip forward, skip back and rewind on resume, which an
/// episode played from the playlist uses over its show's, and **Next episode**. Like every setting
/// each shows whether the value is set here or follows the level above, and a set one has a reset.
/// A playlist has no one inherited value for the playback settings (it varies by source), so an
/// unset one reads "Follows each source". A change is the draft's until the playlist is saved.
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
                PlaybackSettingsRows(
                    settings: editor.settings,
                    unsetLabel: "Follows each source",
                    resetTitle: "Reset to follow each source",
                    onChange: { core.update(.setPlaylistDraftSetting($0)) },
                )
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
                set: { core.update(.setPlaylistDraftSetting(.nextEpisode($0))) },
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
                core.update(.setPlaylistDraftSetting(.nextEpisode(nil)))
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
