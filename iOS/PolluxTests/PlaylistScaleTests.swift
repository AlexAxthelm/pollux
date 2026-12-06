import App
import Foundation
import GRDB
@testable import Pollux
import Testing

// A measurement, not a check: how long the pieces of a big library take (ADR-0053, ADR-0056,
// ADR-0058). It prints timings and asserts only that the work finished. Off unless asked for:
//
//   TEST_RUNNER_POLLUX_MEASURE=1 mise run ios-test
//
// (xcodebuild hands `TEST_RUNNER_`-prefixed variables to the test process.)

private let measuring = ProcessInfo.processInfo.environment["POLLUX_MEASURE"] != nil

private func seed(_ db: DatabaseManager, shows: Int, perShow: Int) async throws {
    try await db.db.write { db in
        for show in 0 ..< shows {
            try db.execute(
                sql: "INSERT INTO subscriptions (id, feed_url, title, created_at) VALUES (?, ?, ?, 0)",
                arguments: ["show\(show)", "https://example.com/\(show).rss", "Show \(show)"],
            )
            for index in 0 ..< perShow {
                // A fifth in progress, a fifth played, as a real library would be.
                let status = index % 5 == 0 ? "InProgress" : (index % 5 == 1 ? "Played" : "Unplayed")
                try db.execute(
                    sql: """
                    INSERT INTO episodes (id, feed_guid, subscription_id, title, pub_date,
                        duration_secs, enclosure_url, playback_status, playback_position_secs)
                    VALUES (?, ?, ?, ?, ?, 1800, ?, ?, ?)
                    """,
                    arguments: [
                        "s\(show)e\(index)", "g\(show)-\(index)", "show\(show)", "Episode \(index) of show \(show)",
                        1_600_000_000 + index * 86400 + show,
                        "https://example.com/\(show)/\(index).mp3", status, status == "InProgress" ? 300 : nil,
                    ],
                )
            }
        }
    }
}

@MainActor
private func timed(_ label: String, _ body: () async throws -> Void) async rethrows {
    let start = ContinuousClock.now
    try await body()
    print("MEASURE \(label): \(ContinuousClock.now - start)")
}

/// The editor's counts: a source change reads the episodes once, a rule change does not, and a
/// value edit counts nothing until the pause.
@MainActor
private func measureEditor(_ core: Core) async throws {
    core.update(.newPlaylist)
    try await timed("editor: choose All shows until the counts are there") {
        core.update(.choosePlaylistSources(picker: .shows, chosen: [.allShows]))
        try await waitFor { core.view.playlistEditor?.sourcesCount != nil }
    }
    #expect(core.view.playlistEditor?.sourcesCount == 100_000)
    await timed("editor: add a rule (counts worked out in the update call)") {
        core.update(.addPlaylistRule(kind: .playbackStatus))
    }
    #expect(core.view.playlistEditor?.rules.last?.count == 80000)
    await timed("editor: change that rule's values (not counted)") {
        core.update(.setPlaylistRule(
            index: 1,
            rule: .playbackStatus(statuses: [.inProgress], polarity: .include),
        ))
    }
    await timed("editor: count after the pause") {
        core.update(.resolvePlaylistDraft)
    }
    await timed("editor: add a sort and move it up") {
        core.update(.addPlaylistRule(kind: .sortByAge))
        core.update(.movePlaylistRule(index: 2, to: 0))
    }
    // With the preview open every change also rebuilds the whole list (an id and a route for
    // each place), so it costs more.
    await timed("editor: show the preview (resolve the list)") {
        core.update(.showPlaylistPreview)
    }
    await timed("editor: add a rule with the preview open") {
        core.update(.addPlaylistRule(kind: .firstN))
    }
    await timed("editor: move a rule with the preview open") {
        core.update(.movePlaylistRule(index: 3, to: 0))
    }
    await timed("editor: count after a value edit with the preview open") {
        core.update(.setPlaylistRule(index: 0, rule: .firstN(count: 5000, polarity: .include)))
        core.update(.resolvePlaylistDraft)
    }
    core.update(.hidePlaylistPreview)
}

struct PlaylistScaleTests {
    @Test(.enabled(if: measuring)) @MainActor
    func `a library of 100,000 episodes`() async throws {
        let root = FileManager.default.temporaryDirectory
            .appendingPathComponent(UUID().uuidString, isDirectory: true)
        let db = try DatabaseManager(path: root.appendingPathExtension("sqlite").path)
        let downloads = try DownloadManager(storageRoot: root)
        try await timed("seed 100 shows x 1,000 episodes") {
            try await seed(db, shows: 100, perShow: 1000)
        }

        // The pieces, on their own.
        var rows: StorageResult?
        try await timed("storage: read every slim row") {
            rows = try await db.execute(.listEpisodesForResolution(subscriptionIds: nil))
        }
        guard let rows, case let .resolverEpisodes(list) = rows else {
            Issue.record("Expected rows")
            return
        }
        #expect(list.count == 100_000)
        var bytes = 0
        try await timed("shell: serialize the rows for the core") {
            bytes = try rows.bincodeSerialize().count
        }
        print("MEASURE rows on the wire: \(bytes / 1_000_000) MB")

        // The whole thing, through the real core.
        let core = Core(db: db, downloads: downloads, scheduleBackgroundRefresh: {})
        try await waitFor { core.view.library.subscriptions.count == 100 && !core.view.library.loading }
        try await timed("library: from shown to every row's numbers") {
            core.update(.libraryShown)
            try await waitFor {
                let all = core.view.library.playlists
                return !all.isEmpty && all.allSatisfy { $0.stats != nil }
            }
        }
        try await timed("page: open All subscriptions until ready") {
            core.update(.openPlaylist(playlistId: "system:all-subscriptions"))
            try await waitFor { core.view.playlistDetail.status == .ready }
        }
        let detail = core.view.playlistDetail
        print("MEASURE page total \(detail.total), rows loaded now \(detail.rows.count)")
        try await timed("page: until the background batches settle") {
            try await Task.sleep(for: .seconds(2))
        }
        print("MEASURE page rows loaded after settling \(core.view.playlistDetail.rows.count)")
        core.update(.closePlaylist)

        try await measureEditor(core)
    }
}

private struct TimedOut: Error {}

@MainActor
private func waitFor(timeout: Duration = .seconds(120), _ condition: () -> Bool) async throws {
    let deadline = ContinuousClock.now + timeout
    while !condition() {
        if ContinuousClock.now > deadline {
            throw TimedOut()
        }
        try await Task.sleep(for: .milliseconds(5))
    }
}
