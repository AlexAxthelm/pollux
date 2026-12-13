import App
import Foundation
import GRDB
@testable import Pollux
import Testing

// MARK: - Helpers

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

// MARK: - Tests

@Suite("DatabaseManager")
struct DatabaseManagerTests {
    @Test func `migrations run without error`() throws {
        _ = try makeManager()
    }

    // MARK: Subscriptions

    @Test func `list subscriptions empty on fresh database`() async throws {
        let db = try makeManager()
        let result = try await db.execute(.listSubscriptions)
        guard case let .subscriptions(subs) = result else {
            Issue.record("Expected .subscriptions, got \(result)")
            return
        }
        #expect(subs.isEmpty)
    }

    @Test func `upsert and retrieve subscription`() async throws {
        let db = try makeManager()
        let sub = makeSubscription(id: "sub-1", title: "Test Podcast Title")

        let upsertResult = try await db.execute(.upsertSubscription(sub))
        #expect(upsertResult == .success)

        let getResult = try await db.execute(.getSubscription(id: "sub-1"))
        guard case let .subscription(fetched) = getResult else {
            Issue.record("Expected .subscription, got \(getResult)")
            return
        }
        #expect(fetched.id == "sub-1")
        #expect(fetched.title == "Test Podcast Title")
        #expect(fetched.feedUrl == sub.feedUrl)
    }

    @Test func `upsert subscription updates on conflict`() async throws {
        let db = try makeManager()
        let sub = makeSubscription(id: "sub-1", title: "Title Before Update")
        try await db.execute(.upsertSubscription(sub))

        let updated = Subscription(
            id: "sub-1",
            feedUrl: sub.feedUrl,
            title: "Title After Update",
            artworkUrl: "https://example.com/art.png",
            description: sub.description,
            lastRefreshed: 2_000_000,
            createdAt: sub.createdAt,
            etag: nil,
            lastModified: nil,
            lastRefreshError: nil,
            retryAfterUntil: nil,
        )
        try await db.execute(.upsertSubscription(updated))

        let result = try await db.execute(.getSubscription(id: "sub-1"))
        guard case let .subscription(fetched) = result else { return }
        #expect(fetched.title == "Title After Update")
        #expect(fetched.artworkUrl == "https://example.com/art.png")
        #expect(fetched.lastRefreshed == 2_000_000)
    }

    @Test func `delete subscription`() async throws {
        let db = try makeManager()
        let sub = makeSubscription(id: "sub-1")
        try await db.execute(.upsertSubscription(sub))

        try await db.execute(.deleteSubscription(id: "sub-1"))

        let result = try await db.execute(.getSubscription(id: "sub-1"))
        #expect(result == .notFound)
    }

    @Test func `upsert subscription duplicate feed url updates existing`() async throws {
        let db = try makeManager()
        let feedUrl = "https://example.com/test.rss"
        let original = makeSubscription(id: "sub-1", title: "Original Title", feedUrl: feedUrl)
        try await db.execute(.upsertSubscription(original))

        let duplicate = makeSubscription(id: "sub-2", title: "Updated Title", feedUrl: feedUrl)
        try await db.execute(.upsertSubscription(duplicate))

        let result = try await db.execute(.listSubscriptions)
        guard case let .subscriptions(subs) = result else { return }
        #expect(subs.count == 1, "same feed_url should upsert, not insert a duplicate")
        #expect(subs[0].title == "Updated Title")
    }

    @Test func `list subscriptions sorted by title`() async throws {
        let db = try makeManager()
        try await db.execute(.upsertSubscription(makeSubscription(id: "b", title: "zebra cast")))
        try await db.execute(.upsertSubscription(makeSubscription(id: "a", title: "Apple Talks")))
        try await db.execute(.upsertSubscription(makeSubscription(id: "c", title: "middle ground")))

        let result = try await db.execute(.listSubscriptions)
        guard case let .subscriptions(subs) = result else { return }
        #expect(subs.map(\.title) == ["Apple Talks", "middle ground", "zebra cast"])
    }

    // MARK: Episodes

    @Test func `upsert and list episodes`() async throws {
        let db = try makeManager()
        let sub = makeSubscription(id: "sub-1")
        try await db.execute(.upsertSubscription(sub))

        let ep1 = makeEpisode(subscriptionId: "sub-1", title: "Episode 1")
        let ep2 = makeEpisode(subscriptionId: "sub-1", title: "Episode 2")
        try await db.execute(.upsertEpisode(ep1))
        try await db.execute(.upsertEpisode(ep2))

        let result = try await db.execute(.listEpisodesBySubscription(subscriptionId: "sub-1"))
        guard case let .episodes(eps) = result else {
            Issue.record("Expected .episodes, got \(result)")
            return
        }
        #expect(eps.count == 2)
    }

    @Test func `get episode by feed guid`() async throws {
        let db = try makeManager()
        let sub = makeSubscription(id: "sub-1")
        try await db.execute(.upsertSubscription(sub))

        let episode = makeEpisode(subscriptionId: "sub-1", feedGuid: "rss-guid-42", title: "Episode With Specific Guid")
        try await db.execute(.upsertEpisode(episode))

        let result = try await db.execute(
            .getEpisodeByFeedGuid(subscriptionId: "sub-1", feedGuid: "rss-guid-42"),
        )
        guard case let .episode(fetched) = result else {
            Issue.record("Expected .episode, got \(result)")
            return
        }
        #expect(fetched.title == "Episode With Specific Guid")
        #expect(fetched.feedGuid == "rss-guid-42")
    }

    @Test func `update playback status`() async throws {
        let db = try makeManager()
        let sub = makeSubscription(id: "sub-1")
        try await db.execute(.upsertSubscription(sub))

        let episode = makeEpisode(id: "ep-1", subscriptionId: "sub-1")
        try await db.execute(.upsertEpisode(episode))

        try await db.execute(
            .updatePlaybackStatus(
                episodeId: "ep-1", status: .inProgress, positionSecs: 42,
            ),
        )

        let result = try await db.execute(.getEpisode(id: "ep-1"))
        guard case let .episode(fetched) = result else { return }
        #expect(fetched.playbackStatus == .inProgress)
        #expect(fetched.playbackPositionSecs == 42)
    }

    @Test func `update playback status large position round trips`() async throws {
        let db = try makeManager()
        let sub = makeSubscription(id: "sub-1")
        try await db.execute(.upsertSubscription(sub))
        let episode = makeEpisode(id: "ep-1", subscriptionId: "sub-1")
        try await db.execute(.upsertEpisode(episode))

        // UInt32 values above Int32.max would produce negative values via Int32(bitPattern:),
        // violating the >= 0 constraint. Verify the full UInt32 range survives the round-trip.
        let largePosition = UInt32(Int32.max) + 1
        try await db.execute(
            .updatePlaybackStatus(episodeId: "ep-1", status: .inProgress, positionSecs: largePosition),
        )

        let result = try await db.execute(.getEpisode(id: "ep-1"))
        guard case let .episode(fetched) = result else { return }
        #expect(fetched.playbackPositionSecs == largePosition)
    }

    @Test func `update download state records downloaded file metadata`() async throws {
        let db = try makeManager()
        try await db.execute(.upsertSubscription(makeSubscription(id: "sub-1")))
        try await db.execute(.upsertEpisode(makeEpisode(id: "ep-1", subscriptionId: "sub-1")))

        try await db.execute(
            .updateDownloadState(
                episodeId: "ep-1", status: .downloaded,
                localPath: "Downloads/ep-1.mp3", sizeBytes: 4096,
            ),
        )

        let result = try await db.execute(.getEpisode(id: "ep-1"))
        guard case let .episode(fetched) = result else {
            Issue.record("Expected .episode, got \(result)")
            return
        }
        #expect(fetched.downloadStatus == .downloaded)
        #expect(fetched.localPath == "Downloads/ep-1.mp3")
        #expect(fetched.fileSizeBytes == 4096)
    }

    @Test func `update download state clears file metadata on reset`() async throws {
        let db = try makeManager()
        try await db.execute(.upsertSubscription(makeSubscription(id: "sub-1")))
        try await db.execute(.upsertEpisode(makeEpisode(id: "ep-1", subscriptionId: "sub-1")))

        // Download, then delete: the reset must null out the path and size so no
        // stale file reference survives.
        try await db.execute(
            .updateDownloadState(
                episodeId: "ep-1", status: .downloaded,
                localPath: "Downloads/ep-1.mp3", sizeBytes: 4096,
            ),
        )
        try await db.execute(
            .updateDownloadState(
                episodeId: "ep-1", status: .notDownloaded,
                localPath: nil, sizeBytes: nil,
            ),
        )

        let result = try await db.execute(.getEpisode(id: "ep-1"))
        guard case let .episode(fetched) = result else {
            Issue.record("Expected .episode, got \(result)")
            return
        }
        #expect(fetched.downloadStatus == .notDownloaded)
        #expect(fetched.localPath == nil)
        #expect(fetched.fileSizeBytes == nil)
    }

    @Test func `list pending downloads returns only in flight episodes`() async throws {
        let db = try makeManager()
        try await db.execute(.upsertSubscription(makeSubscription(id: "sub-1")))

        // One of each download status; only Downloading + Queued should come back.
        let statuses: [(String, DownloadStatus)] = [
            ("ep-notdl", .notDownloaded),
            ("ep-queued", .queued),
            ("ep-downloading", .downloading),
            ("ep-downloaded", .downloaded),
            ("ep-failed", .failed),
        ]
        for (id, status) in statuses {
            try await db.execute(.upsertEpisode(
                makeEpisode(id: id, subscriptionId: "sub-1", feedGuid: "g-\(id)", downloadStatus: status),
            ))
        }

        let result = try await db.execute(.listPendingDownloads)
        guard case let .episodes(eps) = result else {
            Issue.record("Expected .episodes, got \(result)")
            return
        }
        #expect(Set(eps.map(\.id)) == ["ep-queued", "ep-downloading"])
    }

    @Test func `delete subscription cascades to episodes`() async throws {
        let db = try makeManager()
        let sub = makeSubscription(id: "sub-1")
        try await db.execute(.upsertSubscription(sub))
        try await db.execute(.upsertEpisode(makeEpisode(subscriptionId: "sub-1")))
        try await db.execute(.upsertEpisode(makeEpisode(subscriptionId: "sub-1")))

        try await db.execute(.deleteSubscription(id: "sub-1"))

        let result = try await db.execute(.listEpisodesBySubscription(subscriptionId: "sub-1"))
        guard case let .episodes(eps) = result else { return }
        #expect(eps.isEmpty)
    }

    @Test func `get subscription not found`() async throws {
        let db = try makeManager()
        let result = try await db.execute(.getSubscription(id: "nonexistent"))
        #expect(result == .notFound)
    }

    @Test func `get episode not found`() async throws {
        let db = try makeManager()
        let result = try await db.execute(.getEpisode(id: "nonexistent"))
        #expect(result == .notFound)
    }
}
