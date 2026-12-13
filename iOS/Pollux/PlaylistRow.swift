import App
import SwiftUI

/// A playlist in the library's Playlists section (the compact view, `playlists-ui`): its name
/// and one line of numbers. The numbers are worked out after the list appears, so until they
/// arrive the line is a redacted placeholder of about the same width, and the row does not change
/// size when they do (US-0241). A playlist whose numbers could not be worked out says so, and
/// one this version of the app cannot read is shown with that reason and cannot be opened.
struct PlaylistRow: View {
    @Environment(\.themeColors) private var themeColors
    let playlist: PlaylistSummary

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: playlist.system ? "square.stack.fill" : "music.note.list")
                .font(.title3)
                .foregroundStyle(themeColors.accent)
                .frame(width: 32)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(playlist.name)
                    .foregroundStyle(themeColors.text)
                    .lineLimit(1)
                detailLine
            }
            Spacer(minLength: 0)
        }
        .accessibilityElement(children: .combine)
        .accessibilityValue(PlaylistFormatting.accessibilityValue(for: playlist))
    }

    @ViewBuilder private var detailLine: some View {
        if !playlist.readable {
            warningLine(PlaylistFormatting.unreadableLine(playlist), lines: nil)
        } else if playlist.statsFailed {
            warningLine(PlaylistFormatting.failedLine)
        } else if let stats = playlist.stats {
            Text(PlaylistFormatting.summaryLine(stats))
                .font(.caption)
                .foregroundStyle(themeColors.secondaryText)
                .lineLimit(1)
        } else {
            Text(PlaylistFormatting.placeholderLine)
                .font(.caption)
                .lineLimit(1)
                .redacted(reason: .placeholder)
                .accessibilityHidden(true)
        }
    }

    /// A one-line warning, or with `lines: nil` as many as it needs (an unreadable playlist's
    /// reason is a sentence the listener should read whole).
    private func warningLine(_ text: String, lines: Int? = 1) -> some View {
        Label(text, systemImage: "exclamationmark.triangle.fill")
            .font(.caption)
            .foregroundStyle(themeColors.warning)
            .lineLimit(lines)
    }
}
