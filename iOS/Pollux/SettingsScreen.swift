import App
import SwiftUI

/// The global settings page, reached from the gear in the library toolbar. It edits the
/// library-wide values every subscription follows unless it overrides them. Each row reads
/// from `core.view.settings` and writes with `.setGlobalSetting`; nothing is kept here.
struct SettingsScreen: View {
    @ObservedObject var core: Core
    @Environment(\.themeColors) private var themeColors

    var body: some View {
        VStack(spacing: 0) {
            SettingsSaveNotice(core: core)
            form
        }
        .background(themeColors.background)
        .navigationTitle("Settings")
        .navigationBarTitleDisplayMode(.inline)
    }

    private var form: some View {
        Form {
            PlaybackSettingsSection(
                settings: core.view.settings,
                footer: "These apply to every podcast unless it has its own setting.",
                unsetLabel: "(default)",
                onChange: { core.update(.setGlobalSetting($0)) },
                onNextEpisodeChange: { core.update(.setGlobalSetting(.nextEpisode($0))) },
            )
            librarySection
            advancedSection
        }
        .scrollContentBackground(.hidden)
    }
}

extension SettingsScreen {
    /// The library's own settings: the order a show's episodes are listed and played in, for every
    /// show that does not set its own (ADR-0028).
    private var librarySection: some View {
        Section {
            EpisodeOrderRow(
                setting: core.view.settings.episodeOrder,
                unsetLabel: "(default)",
                onChange: { core.update(.setGlobalSetting(.episodeOrder($0))) },
            )
        } header: {
            Text("Library")
        } footer: {
            Text("The order a podcast's episodes are listed and played in, unless it has its own.")
        }
        .listRowBackground(themeColors.secondaryBackground)
    }

    /// The permanent opt-in to the advanced settings (US-0176): on, every page that has an
    /// Advanced switch shows what is behind it without the switch.
    private var advancedSection: some View {
        Section {
            Toggle("Show advanced settings", isOn: Binding(
                get: { core.view.showAdvanced },
                // Off is the default, so turning it off puts it back rather than setting "off".
                set: { core.update(.setGlobalSetting(.showAdvanced($0 ? true : nil))) },
            ))
            .foregroundStyle(themeColors.text)
        } header: {
            Text("Advanced")
        } footer: {
            Text("Show the advanced settings on every page, without its Advanced switch.")
        }
        .listRowBackground(themeColors.secondaryBackground)
    }
}

/// The Playback section of a settings page: skip forward, skip back and rewind on resume.
/// The global page and a subscription's page show the same rows, so the section takes the
/// level's `SettingsView` and reports a change as a `SettingChange` (`nil` resets it).
struct PlaybackSettingsSection: View {
    @Environment(\.themeColors) private var themeColors
    let settings: SettingsView
    let footer: String
    /// What a setting that isn't set at this level reads: "(default)" on the global page,
    /// where it follows the app default, and what it follows on a subscription's page.
    let unsetLabel: String
    let onChange: (SettingChange) -> Void
    /// The Next episode choice, on a page that has one (the global page and a podcast's); `nil` leaves it out.
    var onNextEpisodeChange: ((NextEpisode?) -> Void)?

    var body: some View {
        Section {
            PlaybackSettingsRows(
                settings: settings,
                unsetLabel: unsetLabel,
                resetTitle: nil,
                onChange: onChange,
            )
            if let onNextEpisodeChange {
                NextEpisodeRow(
                    setting: settings.nextEpisode,
                    unsetLabel: unsetLabel,
                    onChange: onNextEpisodeChange,
                )
            }
        } header: {
            Text("Playback")
        } footer: {
            Text(footer)
        }
        .listRowBackground(themeColors.secondaryBackground)
    }
}

/// The three playback rows (skip forward, skip back, rewind on resume), without a section around
/// them, so a page can put them where it likes: the settings pages in a Playback section, a
/// playlist's editor inside its Settings disclosure. `resetTitle`, when given, is what the reset
/// button says instead of naming the value it goes back to (a playlist has no one value to go
/// back to: it goes back to following each source).
struct PlaybackSettingsRows: View {
    let settings: SettingsView
    let unsetLabel: String
    let resetTitle: String?
    /// Whether the settings behind the page's Advanced switch are shown. A setting is advanced or
    /// not as the core says for the page being edited, so a page where none is passes nothing.
    var showAdvanced = true
    let onChange: (SettingChange) -> Void

    var body: some View {
        if shown(settings.skipForwardSecs) {
            skipRow("Skip forward", settings.skipForwardSecs, SettingChange.skipForwardSecs)
        }
        if shown(settings.skipBackSecs) {
            skipRow("Skip back", settings.skipBackSecs, SettingChange.skipBackSecs)
        }
        if shown(settings.resumeRewindSecs) {
            SettingRow(
                title: "Rewind on resume",
                setting: settings.resumeRewindSecs,
                presets: SettingsPresets.rewind,
                zeroLabel: "Off",
                unsetLabel: unsetLabel,
                resetTitle: resetTitle,
                onChange: { onChange(.resumeRewindSecs($0)) },
            )
        }
    }

    private func shown(_ setting: SettingValue) -> Bool {
        showAdvanced || !setting.advanced
    }

    private func skipRow(
        _ title: String,
        _ setting: SettingValue,
        _ change: @escaping (UInt32?) -> SettingChange,
    ) -> some View {
        SettingRow(
            title: title,
            setting: setting,
            presets: SettingsPresets.skip,
            zeroLabel: nil,
            unsetLabel: unsetLabel,
            resetTitle: resetTitle,
            onChange: { onChange(change($0)) },
        )
    }
}

/// One setting: a picker over the presets, then either a quiet `unsetLabel` when the user
/// hasn't set it or a button that puts it back. `onChange` gets the new value, or `nil` to
/// reset. Choosing the default's own number is a choice, so it counts as set (settings-cascade).
struct SettingRow: View {
    @Environment(\.themeColors) private var themeColors
    let title: String
    let setting: SettingValue
    let presets: [UInt32]
    let zeroLabel: String?
    let unsetLabel: String
    /// What the reset button says; `nil` names the value it goes back to ("Reset to 30s").
    var resetTitle: String?
    let onChange: (UInt32?) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Picker(title, selection: selection) {
                ForEach(SettingsPresets.options(presets, including: setting.value), id: \.self) { secs in
                    Text(SettingsPresets.label(secs, zero: zeroLabel)).tag(secs)
                }
            }
            .foregroundStyle(themeColors.text)
            status
        }
    }

    private var selection: Binding<UInt32> {
        Binding(get: { setting.value }, set: { onChange($0) })
    }

    @ViewBuilder private var status: some View {
        if setting.isSet {
            Button(resetTitle ?? "Reset to \(SettingsPresets.label(setting.resetValue, zero: zeroLabel))") {
                onChange(nil)
            }
            // Borderless, or the picker claims the whole list row and swallows the tap.
            .buttonStyle(.borderless)
            .font(.caption)
        } else {
            Text(unsetLabel)
                .font(.caption)
                .foregroundStyle(themeColors.secondaryText)
        }
    }
}

#Preview {
    NavigationStack { SettingsScreen(core: Core()) }
}
