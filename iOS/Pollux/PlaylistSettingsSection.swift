import App
import SwiftUI

/// The editor's **Settings** section, collapsed until opened (`playlists-editor`, "Settings"). It
/// holds the playlist's own settings: skip forward, skip back and rewind on resume, which an
/// episode played from the playlist uses over its show's, and **Next episode**. Like every setting
/// each shows whether the value is set here or follows the level above, and a set one has a reset.
/// A playlist has no one inherited value for the playback settings (it varies by source), so an
/// unset one reads "Follows each source". A change is the draft's until the playlist is saved.
///
/// The skip and rewind settings are behind the **Advanced** switch in the section's header, which
/// the core declares for a playlist (US-0233); Next episode is always shown. The switch starts on
/// when one of them is already set, so a customised value is never hidden. With the permanent
/// opt-in on (global Settings, US-0176) they are shown and the switch is not offered.
struct PlaylistSettingsSection: View {
    @ObservedObject var core: Core
    let editor: PlaylistEditorView
    @Environment(\.themeColors) private var themeColors
    @State private var expanded = false
    @State private var showAdvanced: Bool

    /// The listener's permanent opt-in (the global Settings page): the advanced settings are
    /// shown all the time, so there is no switch to turn on.
    private var alwaysShowAdvanced: Bool {
        core.view.showAdvanced
    }

    private var advancedShown: Bool {
        alwaysShowAdvanced || showAdvanced
    }

    init(core: Core, editor: PlaylistEditorView) {
        self.core = core
        self.editor = editor
        _showAdvanced = State(initialValue: PlaylistFormatting.startsWithAdvanced(editor.settings))
    }

    var body: some View {
        Section {
            DisclosureGroup(isExpanded: $expanded) {
                if !editor.settingsKnown {
                    Text("Your saved settings haven't loaded yet, so these can't be changed. They unlock when they do.")
                        .font(.caption)
                        .foregroundStyle(themeColors.secondaryText)
                }
                // Only the controls are held until the saved settings are known: the group itself
                // stays open-able, so the explanation above them can be read, including after a
                // failed read.
                Group {
                    PlaybackSettingsRows(
                        settings: editor.settings,
                        unsetLabel: "Follows each source",
                        resetTitle: "Reset to follow each source",
                        showAdvanced: advancedShown,
                        onChange: { core.update(.setPlaylistDraftSetting($0)) },
                    )
                    NextEpisodeRow(
                        setting: editor.settings.nextEpisode,
                        unsetLabel: "(inherited from library)",
                        onChange: { core.update(.setPlaylistDraftSetting(.nextEpisode($0))) },
                    )
                }
                .disabled(!editor.settingsKnown)
            } label: {
                HStack {
                    Text("Settings")
                    if PlaylistFormatting.hasAdvanced(editor.settings), !alwaysShowAdvanced {
                        Spacer()
                        Toggle("Advanced", isOn: $showAdvanced)
                            .toggleStyle(.switch)
                            .font(.subheadline)
                            .fixedSize()
                    }
                }
            }
            .foregroundStyle(themeColors.text)
        }
        .disabled(editor.saving)
        // The saved settings arriving can bring a customised advanced value, which is never hidden.
        .onChange(of: editor.settingsKnown) { _, known in
            if known, PlaylistFormatting.startsWithAdvanced(editor.settings) {
                showAdvanced = true
            }
        }
        .listRowBackground(themeColors.secondaryBackground)
    }
}
