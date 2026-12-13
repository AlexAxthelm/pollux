import App
import SwiftUI

/// The **Episode order** setting of one level: the order a show's episodes are listed in on its
/// page and played in by its implicit playlist (ADR-0028). A picker over the three orders, then
/// either a quiet `unsetLabel` when the level has not set it or a button that puts it back. The
/// global page and a show's settings page show the same row, so it takes the level's
/// `EpisodeOrderSettingView` and reports a change (`nil` resets it). A playlist has no such
/// setting: its order comes from its own rules.
struct EpisodeOrderRow: View {
    @Environment(\.themeColors) private var themeColors
    let setting: EpisodeOrderSettingView
    /// What an unset value reads: "(default)" on the global page, what it follows on a show's.
    let unsetLabel: String
    let onChange: (EpisodeSortOrder?) -> Void

    static let orders: [EpisodeSortOrder] = [.pubDateDesc, .pubDateAsc, .titleAsc]

    /// The name of an order, as the show page's Sort menu and this row show it.
    static func name(of order: EpisodeSortOrder) -> String {
        switch order {
        case .pubDateDesc: "Newest first"
        case .pubDateAsc: "Oldest first"
        case .titleAsc: "Title A–Z"
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Picker("Episode order", selection: Binding(
                get: { setting.value },
                set: { onChange($0) },
            )) {
                ForEach(Self.orders, id: \.self) { order in
                    Text(Self.name(of: order)).tag(order)
                }
            }
            .foregroundStyle(themeColors.text)
            status
        }
    }

    @ViewBuilder private var status: some View {
        if setting.isSet {
            Button("Reset to \(Self.name(of: setting.resetValue))") {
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
