import App
import Foundation
import GRDB
@testable import Pollux
import Testing

// Status round-trip tests; split from `DatabaseManagerTests` to keep each file and suite a reasonable size.

private func makeManager() throws -> DatabaseManager {
    let path = FileManager.default.temporaryDirectory
        .appendingPathComponent(UUID().uuidString + ".sqlite").path
    return try DatabaseManager(path: path)
}

private func makeSubscription(
    id: String = UUID().uuidString,
    title: String = "Test Podcast",
    feedUrl: String? = nil,
) -> Subscription {
    Subscription(
        id: id,
        feedUrl: feedUrl ?? "https://example.com/\(id).rss",
        title: title,
        artworkUrl: nil,
        description: nil,
        lastRefreshed: nil,
        createdAt: 1_000_000,
        etag: nil,
        lastModified: nil,
        lastRefreshError: nil,
        retryAfterUntil: nil,
    )
}

private func makeEpisode(
    id: String = UUID().uuidString,
    subscriptionId: String,
    feedGuid: String? = nil,
    title: String = "Test Episode",
    playbackStatus: PlaybackStatus = .unplayed,
    downloadStatus: DownloadStatus = .notDownloaded,
    fileSizeBytes: UInt64? = nil,
) -> Episode {
    Episode(
        id: id,
        feedGuid: feedGuid ?? "guid-\(id)",
        subscriptionId: subscriptionId,
        title: title,
        description: nil,
        pubDate: 1_000_000,
        durationSecs: 3600,
        enclosureUrl: "https://example.com/\(id).mp3",
        artworkUrl: nil,
        playbackStatus: playbackStatus,
        playbackPositionSecs: nil,
        downloadStatus: downloadStatus,
        isFlagged: false,
        fileSizeBytes: fileSizeBytes,
        localPath: nil,
    )
}

@Suite("DatabaseManager status round-trips")
struct DatabaseManagerStatusTests {
    @Test func `playback status all cases round trip`() async throws {
        let db = try makeManager()
        let sub = makeSubscription(id: "sub-1")
        try await db.execute(.upsertSubscription(sub))

        let cases: [(String, PlaybackStatus)] = [
            ("ep-unplayed", .unplayed),
            ("ep-inprogress", .inProgress),
            ("ep-played", .played),
        ]
        for (id, status) in cases {
            try await db.execute(.upsertEpisode(makeEpisode(id: id, subscriptionId: "sub-1", playbackStatus: status)))
        }
        for (id, expected) in cases {
            let result = try await db.execute(.getEpisode(id: id))
            guard case let .episode(episode) = result else {
                Issue.record("Expected .episode for id \(id), got \(result)")
                continue
            }
            #expect(episode.playbackStatus == expected, "id: \(id)")
        }
    }

    @Test func `download status all cases round trip`() async throws {
        let db = try makeManager()
        let sub = makeSubscription(id: "sub-1")
        try await db.execute(.upsertSubscription(sub))

        let cases: [(String, DownloadStatus)] = [
            ("ep-notdownloaded", .notDownloaded),
            ("ep-queued", .queued),
            ("ep-downloading", .downloading),
            ("ep-downloaded", .downloaded),
            ("ep-failed", .failed),
            ("ep-removedfromfeed", .removedFromFeed),
        ]
        for (id, status) in cases {
            try await db.execute(.upsertEpisode(makeEpisode(id: id, subscriptionId: "sub-1", downloadStatus: status)))
        }
        for (id, expected) in cases {
            let result = try await db.execute(.getEpisode(id: id))
            guard case let .episode(episode) = result else {
                Issue.record("Expected .episode for id \(id), got \(result)")
                continue
            }
            #expect(episode.downloadStatus == expected, "id: \(id)")
        }
    }
}
