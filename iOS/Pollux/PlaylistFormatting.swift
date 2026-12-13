import App
import Foundation

/// How a playlist's numbers read on a row and in the page header. The core owns the numbers
/// (`PlaylistStats`); the words for them are a shell concern, kept here so they can be
/// unit-tested without SwiftUI, like `EpisodeFormatting`.
enum PlaylistFormatting {
    /// "42 episodes · 18h 30m", or "1 episode · 45m". With nothing in it, "Empty". When some
    /// of it is downloaded, " · 5h 10m ready" follows: the playtime ready to play without a
    /// connection. One line, so a row that is still being counted can hold the same space.
    static func summaryLine(_ stats: PlaylistStats) -> String {
        guard stats.episodeCount > 0 else { return "Empty" }
        var parts = [episodeCountText(stats.episodeCount)]
        if let total = duration(stats.totalSecs) {
            parts.append(total)
        }
        var line = parts.joined(separator: " · ")
        if stats.readyCount > 0 {
            let ready = duration(stats.readySecs) ?? "\(stats.readyCount)"
            line += " · \(ready) ready"
        }
        return line
    }

    /// Whether the page's play control can be pressed. A playlist that is already the one playing
    /// can always be paused or resumed (or have a failed move-on tried again), even when its list is
    /// empty or being read again: its last episode may just have been marked played and filtered
    /// out. Starting one that is not playing needs a list to start at.
    static func canPlay(isOpenHere: Bool, isActive: Bool, isReady: Bool, total: UInt32) -> Bool {
        isOpenHere && (isActive || (isReady && total > 0))
    }

    /// Whether a page has settings behind its **Advanced** switch, so the switch is offered
    /// at all ("when there are any"). Which settings are advanced is the core's to say, and
    /// depends on what is being edited (US-0233).
    static func hasAdvanced(_ settings: SettingsView) -> Bool {
        advanced(in: settings).isEmpty == false
    }

    /// Whether the Advanced switch starts on: when an advanced setting is already set, so that
    /// something the user customised is never hidden from them.
    static func startsWithAdvanced(_ settings: SettingsView) -> Bool {
        advanced(in: settings).contains { $0.isSet }
    }

    private static func advanced(in settings: SettingsView) -> [SettingValue] {
        [settings.skipForwardSecs, settings.skipBackSecs, settings.resumeRewindSecs].filter(\.advanced)
    }

    /// The name of a Next episode choice, as the picker and its reset show it.
    static func nextEpisodeName(_ choice: NextEpisode) -> String {
        switch choice {
        case .playNext: "Play next"
        case .fromTheTop: "From the top"
        }
    }

    /// What the two choices do, under the picker.
    static let nextEpisodeExplanation =
        "Play next continues with the episode after the one that finished. "
            + "From the top plays the first episode in the list that is not played yet."

    /// "1 episode", "42 episodes".
    static func episodeCountText(_ count: UInt32) -> String {
        count == 1 ? "1 episode" : "\(count) episodes"
    }

    /// Text of about the width of a real summary line, drawn redacted while a row's numbers
    /// are still being worked out, so the row does not change size when they arrive
    /// (US-0241).
    static let placeholderLine = "000 episodes · 00h 00m · 00h 00m ready"

    /// The line for a row whose numbers could not be worked out.
    static let failedLine = "Couldn't count the episodes"

    /// The line for a playlist this version of the app cannot read: the core says what is wrong.
    static func unreadableLine(_ playlist: PlaylistSummary) -> String {
        playlist.unreadableReason ?? "Can't be loaded"
    }

    /// What VoiceOver reads for a row: the name, then its numbers or why it has none.
    static func accessibilityValue(for playlist: PlaylistSummary) -> String {
        if !playlist.readable {
            return unreadableLine(playlist)
        }
        if playlist.statsFailed {
            return failedLine
        }
        guard let stats = playlist.stats else { return "Counting episodes" }
        return summaryLine(stats)
    }

    private static func duration(_ seconds: UInt64) -> String? {
        EpisodeFormatting.formatDuration(UInt32(clamping: seconds))
    }
}
