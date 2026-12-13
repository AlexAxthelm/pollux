import App
import Foundation
import GRDB
@testable import Pollux
import Testing

// Feed upsert and schema-constraint tests; split from `DatabaseManagerTests` to keep each file
// and suite a reasonable size.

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

@Suite("DatabaseManager feed upsert and schema")
struct DatabaseManagerUpsertFeedTests {
    @Test func `upsert feed with episodes creates new subscription and episodes`() async throws {
        let db = try makeManager()
        let sub = makeSubscription(id: "sub-new", title: "New Feed", feedUrl: "https://example.com/new.rss")
        let ep1 = makeEpisode(id: "ep-1", subscriptionId: "sub-new", feedGuid: "guid-1", title: "Episode One")
        let ep2 = makeEpisode(id: "ep-2", subscriptionId: "sub-new", feedGuid: "guid-2", title: "Episode Two")

        let result = try await db.execute(.upsertFeedWithEpisodes(subscription: sub, episodes: [ep1, ep2]))
        guard case let .subscription(saved) = result else {
            Issue.record("Expected .subscription, got \(result)")
            return
        }
        #expect(saved.title == "New Feed")
        #expect(saved.feedUrl == "https://example.com/new.rss")

        let epResult = try await db.execute(.listEpisodesBySubscription(subscriptionId: saved.id))
        guard case let .episodes(eps) = epResult else { return }
        #expect(eps.count == 2)
        #expect(eps.map(\.subscriptionId).allSatisfy { $0 == saved.id })
    }

    @Test func `upsert feed with episodes refresh updates metadata and preserves id`() async throws {
        let db = try makeManager()
        let feedUrl = "https://example.com/existing.rss"
        let original = makeSubscription(id: "original-id", title: "Original Title", feedUrl: feedUrl)
        try await db.execute(.upsertSubscription(original))

        // Refresh: Rust sends a new UUID id but same feed_url
        let refreshed = makeSubscription(id: UUID().uuidString, title: "Updated Title", feedUrl: feedUrl)
        let episode = makeEpisode(id: "ep-1", subscriptionId: refreshed.id, feedGuid: "guid-1")

        let result = try await db.execute(.upsertFeedWithEpisodes(subscription: refreshed, episodes: [episode]))
        guard case let .subscription(saved) = result else {
            Issue.record("Expected .subscription, got \(result)")
            return
        }
        // Existing id must be preserved
        #expect(saved.id == "original-id", "should preserve existing subscription id on refresh")
        #expect(saved.title == "Updated Title")

        // Episode should be linked to canonical id
        let epResult = try await db.execute(.listEpisodesBySubscription(subscriptionId: "original-id"))
        guard case let .episodes(eps) = epResult else { return }
        #expect(eps.count == 1)
        #expect(eps[0].subscriptionId == "original-id")
    }

    @Test func `upsert feed with episodes updates existing episode metadata`() async throws {
        let db = try makeManager()
        let sub = makeSubscription(id: "sub-1", feedUrl: "https://example.com/feed.rss")
        try await db.execute(.upsertSubscription(sub))

        let episode = makeEpisode(id: "ep-1", subscriptionId: "sub-1", feedGuid: "stable-guid", title: "Old Title")
        try await db.execute(.upsertEpisode(episode))

        let updatedSub = makeSubscription(id: UUID().uuidString, feedUrl: "https://example.com/feed.rss")
        let updatedEp = makeEpisode(
            id: UUID().uuidString,
            subscriptionId: updatedSub.id,
            feedGuid: "stable-guid",
            title: "New Title",
        )
        try await db.execute(.upsertFeedWithEpisodes(subscription: updatedSub, episodes: [updatedEp]))

        let result = try await db.execute(.getEpisodeByFeedGuid(subscriptionId: "sub-1", feedGuid: "stable-guid"))
        guard case let .episode(fetched) = result else { return }
        #expect(fetched.title == "New Title")
        // id should be preserved from original insert
        #expect(fetched.id == "ep-1")
    }

    @Test func `upsert feed with episodes refresh updates file size`() async throws {
        // file_size_bytes is feed metadata and can change when a publisher
        // re-encodes an episode, so a refresh must not leave it stale.
        let db = try makeManager()
        let sub = makeSubscription(id: "sub-1", feedUrl: "https://example.com/feed.rss")
        try await db.execute(.upsertSubscription(sub))

        let episode = makeEpisode(
            id: "ep-1", subscriptionId: "sub-1", feedGuid: "stable-guid", fileSizeBytes: 1000,
        )
        try await db.execute(.upsertEpisode(episode))

        let refreshed = makeEpisode(
            id: UUID().uuidString, subscriptionId: "sub-1", feedGuid: "stable-guid",
            fileSizeBytes: 2000,
        )
        try await db.execute(.upsertFeedWithEpisodes(subscription: sub, episodes: [refreshed]))

        let result = try await db.execute(
            .getEpisodeByFeedGuid(subscriptionId: "sub-1", feedGuid: "stable-guid"),
        )
        guard case let .episode(fetched) = result else {
            Issue.record("Expected .episode, got \(result)")
            return
        }
        #expect(fetched.fileSizeBytes == 2000)
        #expect(fetched.id == "ep-1", "refresh should preserve the original row")
    }

    @Test func `upsert feed with episodes no episodes is valid`() async throws {
        let db = try makeManager()
        let sub = makeSubscription(id: "sub-1", feedUrl: "https://example.com/empty.rss")

        let result = try await db.execute(.upsertFeedWithEpisodes(subscription: sub, episodes: []))
        guard case let .subscription(saved) = result else {
            Issue.record("Expected .subscription, got \(result)")
            return
        }
        #expect(saved.id == "sub-1")
    }

    // MARK: Schema constraints

    @Test func `upsert episode overflow file size stored as null`() async throws {
        // UInt64 values > Int64.max can't be stored as a non-negative Int64.
        // The DB layer stores NULL rather than a negative value that would
        // violate the file_size_bytes >= 0 constraint.
        let db = try makeManager()
        let sub = makeSubscription(id: "sub-1")
        try await db.execute(.upsertSubscription(sub))

        let episode = Episode(
            id: "ep-1", feedGuid: "guid-1", subscriptionId: "sub-1",
            title: "Test", description: nil, pubDate: nil, durationSecs: nil,
            enclosureUrl: "https://example.com/episode.mp3", artworkUrl: nil,
            playbackStatus: .unplayed, playbackPositionSecs: nil,
            downloadStatus: .notDownloaded,
            isFlagged: false, fileSizeBytes: UInt64.max, localPath: nil,
        )

        try await db.execute(.upsertEpisode(episode))

        let result = try await db.execute(.getEpisode(id: "ep-1"))
        guard case let .episode(fetched) = result else {
            Issue.record("Expected .episode, got \(result)")
            return
        }
        #expect(fetched.fileSizeBytes == nil, "overflow file size should be stored as NULL")
    }

    @Test func `episode out of range duration reads as nil not crash`() async throws {
        // duration_secs is UInt32 in the typed API, so an out-of-range value can
        // only arrive from a later schema or external tooling. Plant one via raw
        // SQL and confirm the read degrades to nil instead of trapping.
        let path = FileManager.default.temporaryDirectory
            .appendingPathComponent(UUID().uuidString + ".sqlite").path
        let db = try DatabaseManager(path: path)
        try await db.execute(.upsertSubscription(makeSubscription(id: "sub-1")))
        try await db.execute(.upsertEpisode(
            makeEpisode(id: "ep-1", subscriptionId: "sub-1", feedGuid: "g1"),
        ))

        let raw = try DatabasePool(path: path)
        try await raw.write { db in
            // 5_000_000_000 > UInt32.max (4_294_967_295)
            try db.execute(sql: "UPDATE episodes SET duration_secs = 5000000000 WHERE id = 'ep-1'")
        }

        let result = try await db.execute(.getEpisode(id: "ep-1"))
        guard case let .episode(fetched) = result else {
            Issue.record("Expected .episode, got \(result)")
            return
        }
        #expect(fetched.durationSecs == nil, "out-of-range duration should read as nil")
    }
}
