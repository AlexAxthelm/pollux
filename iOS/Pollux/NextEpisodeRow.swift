import App
import SwiftUI

/// The **Next episode** setting of one level: a picker over Play next and From the top, then
/// either a quiet `unsetLabel` when the level has not set it or a button that puts it back, and a
/// sentence on what the two do. The global page and a playlist's editor show the same row, so it
/// takes the level's `NextEpisodeSettingView` and reports a change (`nil` resets it).
struct NextEpisodeRow: View {
    @Environment(\.themeColors) private var themeColors
    let setting: NextEpisodeSettingView
    /// What an unset value reads: "(default)" on the global page, what it follows on a playlist's.
    let unsetLabel: String
    let onChange: (NextEpisode?) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Picker("Next episode", selection: Binding(
                get: { setting.value },
                set: { onChange($0) },
            )) {
                ForEach([NextEpisode.playNext, .fromTheTop], id: \.self) { choice in
                    Text(PlaylistFormatting.nextEpisodeName(choice)).tag(choice)
                }
            }
            .foregroundStyle(themeColors.text)
            status
            Text(PlaylistFormatting.nextEpisodeExplanation)
                .font(.caption)
                .foregroundStyle(themeColors.secondaryText)
        }
    }

    @ViewBuilder private var status: some View {
        if setting.isSet {
            Button("Reset to \(PlaylistFormatting.nextEpisodeName(setting.resetValue))") {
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
