import App
@testable import Pollux
import Testing

private func stats(
    count: UInt32 = 0, total: UInt64 = 0, ready: UInt32 = 0, readySecs: UInt64 = 0,
) -> PlaylistStats {
    PlaylistStats(episodeCount: count, totalSecs: total, readyCount: ready, readySecs: readySecs)
}

private func summary(
    stats: PlaylistStats? = nil, failed: Bool = false, readable: Bool = true, reason: String? = nil,
) -> PlaylistSummary {
    PlaylistSummary(
        id: "p", name: "Mix", system: false, stats: stats, statsFailed: failed, readable: readable,
        unreadableReason: reason,
    )
}

struct PlaylistFormattingTests {
    @Test func `an empty playlist reads as empty`() {
        #expect(PlaylistFormatting.summaryLine(stats()) == "Empty")
    }

    @Test func `the line gives the count and the total playtime`() {
        #expect(PlaylistFormatting.summaryLine(stats(count: 42, total: 66600)) == "42 episodes · 18h 30m")
    }

    @Test func `one episode is singular`() {
        #expect(PlaylistFormatting.summaryLine(stats(count: 1, total: 2700)) == "1 episode · 45m")
    }

    @Test func `what is downloaded is added as ready playtime`() {
        let line = PlaylistFormatting.summaryLine(
            stats(count: 42, total: 66600, ready: 12, readySecs: 18600),
        )
        #expect(line == "42 episodes · 18h 30m · 5h 10m ready")
    }

    @Test func `episodes with no known duration still count`() {
        #expect(PlaylistFormatting.summaryLine(stats(count: 3)) == "3 episodes")
        // Ready episodes with no duration say how many instead of a time.
        let line = PlaylistFormatting.summaryLine(stats(count: 3, ready: 2))
        #expect(line == "3 episodes · 2 ready")
    }

    @Test func `a very long playtime does not overflow`() {
        let line = PlaylistFormatting.summaryLine(stats(count: 1, total: UInt64.max))
        #expect(line.hasPrefix("1 episode · "))
    }

    @Test func `the placeholder is as wide as a real line so a row does not change size`() {
        let real = PlaylistFormatting.summaryLine(
            stats(count: 142, total: 666_000, ready: 12, readySecs: 18600),
        )
        // The placeholder is at least as long as a realistic line, never shorter.
        #expect(PlaylistFormatting.placeholderLine.count >= real.count)
    }

    @Test func `voiceover reads the numbers, or why there are none`() {
        #expect(PlaylistFormatting.accessibilityValue(for: summary()) == "Counting episodes")
        #expect(
            PlaylistFormatting.accessibilityValue(for: summary(stats: stats(count: 2, total: 600)))
                == "2 episodes · 10m",
        )
        #expect(
            PlaylistFormatting.accessibilityValue(for: summary(failed: true))
                == "Couldn't count the episodes",
        )
        #expect(
            PlaylistFormatting.accessibilityValue(
                for: summary(readable: false, reason: "Can't be loaded: it has a rule this version doesn't know."),
            ) == "Can't be loaded: it has a rule this version doesn't know.",
        )
        // With no reason from the core there is still a plain line.
        #expect(
            PlaylistFormatting.accessibilityValue(for: summary(readable: false)) == "Can't be loaded",
        )
    }

    @Test func `the play control is on for a playlist that is playing even when its list is empty`() {
        // Starting one needs a list: ready and not empty.
        #expect(PlaylistFormatting.canPlay(isOpenHere: true, isActive: false, isReady: true, total: 3))
        #expect(!PlaylistFormatting.canPlay(isOpenHere: true, isActive: false, isReady: true, total: 0))
        #expect(!PlaylistFormatting.canPlay(isOpenHere: true, isActive: false, isReady: false, total: 3))
        // One already playing can be paused, resumed or retried whatever its list says (its last
        // episode may have just been marked played and filtered out).
        #expect(PlaylistFormatting.canPlay(isOpenHere: true, isActive: true, isReady: true, total: 0))
        #expect(PlaylistFormatting.canPlay(isOpenHere: true, isActive: true, isReady: false, total: 0))
        // Never from a page that is not this playlist's.
        #expect(!PlaylistFormatting.canPlay(isOpenHere: false, isActive: true, isReady: true, total: 3))
    }

    @Test func `the next episode choices are named and explained`() {
        #expect(PlaylistFormatting.nextEpisodeName(.playNext) == "Play next")
        #expect(PlaylistFormatting.nextEpisodeName(.fromTheTop) == "From the top")
        #expect(PlaylistFormatting.nextEpisodeExplanation.contains("not played"))
    }

    @Test func `the advanced switch is offered when the page has advanced settings and starts on for a set one`() {
        func value(set: Bool, advanced: Bool) -> SettingValue {
            SettingValue(value: 30, resetValue: 30, isSet: set, advanced: advanced)
        }
        func page(forward: SettingValue, back: SettingValue, rewind: SettingValue) -> SettingsView {
            SettingsView(
                skipForwardSecs: forward, skipBackSecs: back, resumeRewindSecs: rewind,
                nextEpisode: NextEpisodeSettingView(
                    advanced: false, value: .playNext, resetValue: .playNext, isSet: false,
                ),
                episodeOrder: EpisodeOrderSettingView(
                    advanced: false, value: .pubDateDesc, resetValue: .pubDateDesc, isSet: false,
                ),
            )
        }
        let plain = value(set: false, advanced: false)
        // A page where nothing is advanced has no switch.
        #expect(!PlaylistFormatting.hasAdvanced(page(forward: plain, back: plain, rewind: plain)))
        // One where the playback settings are: the switch is there, and starts off.
        let hidden = value(set: false, advanced: true)
        let behind = page(forward: hidden, back: hidden, rewind: hidden)
        #expect(PlaylistFormatting.hasAdvanced(behind))
        #expect(!PlaylistFormatting.startsWithAdvanced(behind))
        // With one of them set it starts on, so the customised value is not hidden.
        let customised = page(forward: value(set: true, advanced: true), back: hidden, rewind: hidden)
        #expect(PlaylistFormatting.startsWithAdvanced(customised))
        // A set setting that is not advanced does not turn it on.
        let shown = page(forward: value(set: true, advanced: false), back: hidden, rewind: hidden)
        #expect(!PlaylistFormatting.startsWithAdvanced(shown))
    }
}
