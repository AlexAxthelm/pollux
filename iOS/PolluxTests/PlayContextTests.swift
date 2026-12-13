import App
import Foundation
@testable import Pollux
import Testing

private func makeManager() throws -> DatabaseManager {
    let path = FileManager.default.temporaryDirectory
        .appendingPathComponent(UUID().uuidString + ".sqlite").path
    return try DatabaseManager(path: path)
}

private let feed: EpisodeSource = .subscription(id: "sub-1")

private func seed(_ db: DatabaseManager, episodeId: String) async throws {
    let sub = Subscription(
        id: "sub-1", feedUrl: "https://example.com/sub-1.rss", title: "Feed",
        artworkUrl: nil, description: nil, lastRefreshed: nil, createdAt: 1,
        etag: nil, lastModified: nil, lastRefreshError: nil, retryAfterUntil: nil,
    )
    try await db.execute(.upsertSubscription(sub))
    let episode = Episode(
        id: episodeId, feedGuid: "guid-\(episodeId)", subscriptionId: "sub-1",
        title: "Episode", description: nil, pubDate: 1, durationSecs: 600,
        enclosureUrl: "https://example.com/\(episodeId).mp3", artworkUrl: nil,
        playbackStatus: .inProgress, playbackPositionSecs: 120,
        downloadStatus: .notDownloaded, isFlagged: false, fileSizeBytes: nil, localPath: nil,
    )
    try await db.execute(.upsertEpisode(episode))
}

struct PlayContextTests {
    @Test func `nothing saved is not found`() async throws {
        let db = try makeManager()
        let result = try await db.execute(.loadPlayContext)
        guard case .notFound = result else {
            Issue.record("Expected .notFound, got \(result)")
            return
        }
    }

    @Test func `saved context loads the episode with its position and source`() async throws {
        let db = try makeManager()
        try await seed(db, episodeId: "ep-1")
        try await db.execute(.savePlayContext(episodeId: "ep-1", source: feed, routeJson: "[]"))

        let result = try await db.execute(.loadPlayContext)
        guard case let .playContext(episode, source, _) = result else {
            Issue.record("Expected .playContext, got \(result)")
            return
        }
        #expect(episode.id == "ep-1")
        #expect(episode.playbackPositionSecs == 120)
        #expect(source == feed)
    }

    @Test func `saving replaces the previous context`() async throws {
        let db = try makeManager()
        try await seed(db, episodeId: "ep-1")
        try await seed(db, episodeId: "ep-2")
        try await db.execute(.savePlayContext(episodeId: "ep-1", source: feed, routeJson: "[]"))
        try await db.execute(.savePlayContext(episodeId: "ep-2", source: feed, routeJson: "[]"))

        guard case let .playContext(episode, _, _) = try await db.execute(.loadPlayContext) else {
            Issue.record("Expected a play context")
            return
        }
        #expect(episode.id == "ep-2")
    }

    @Test func `clearing removes it`() async throws {
        let db = try makeManager()
        try await seed(db, episodeId: "ep-1")
        try await db.execute(.savePlayContext(episodeId: "ep-1", source: feed, routeJson: "[]"))
        try await db.execute(.clearPlayContext)

        guard case .notFound = try await db.execute(.loadPlayContext) else {
            Issue.record("Expected .notFound after clearing")
            return
        }
    }

    @Test func `deleting the subscription drops the context`() async throws {
        let db = try makeManager()
        try await seed(db, episodeId: "ep-1")
        try await db.execute(.savePlayContext(episodeId: "ep-1", source: feed, routeJson: "[]"))
        try await db.execute(.deleteSubscription(id: "sub-1"))

        guard case .notFound = try await db.execute(.loadPlayContext) else {
            Issue.record("Expected .notFound after the episode was deleted")
            return
        }
    }

    @Test func `a playlist source and its route come back as saved`() async throws {
        let db = try makeManager()
        try await seed(db, episodeId: "ep-1")
        let route = #"["Queue",{"Playlist":{"playlist_id":"p1","entry_id":"entry-1"}}]"#
        try await db.execute(
            .savePlayContext(episodeId: "ep-1", source: .playlist(id: "p1"), routeJson: route),
        )

        guard case let .playContext(_, source, routeJson) = try await db.execute(.loadPlayContext) else {
            Issue.record("Expected a play context")
            return
        }
        #expect(source == .playlist(id: "p1"))
        #expect(routeJson == route)
    }

    @Test func `a playlists context survives the later deletion of the subscription`() async throws {
        // The context follows its episode, not its source: deleting the show drops it with
        // the episode, as for a show source. (A deleted playlist leaves it alone; see
        // `deletingAPlaylistLeavesTheContextOfItsPlayingEpisode`.)
        let db = try makeManager()
        try await seed(db, episodeId: "ep-1")
        try await db.execute(
            .savePlayContext(episodeId: "ep-1", source: .playlist(id: "p1"), routeJson: "[]"),
        )
        try await db.execute(.deleteSubscription(id: "sub-1"))

        guard case .notFound = try await db.execute(.loadPlayContext) else {
            Issue.record("Expected .notFound after the episode was deleted")
            return
        }
    }

    @Test func `deleting A playlist leaves the context of its playing episode`() async throws {
        // The playing episode finishes with the context it started with (playlists-playback).
        let db = try makeManager()
        try await seed(db, episodeId: "ep-1")
        try await db.execute(
            .savePlaylist(StoredPlaylist(id: "p1", name: "Mix", sources: [], rules: [], unreadSources: [])),
        )
        try await db.execute(
            .savePlayContext(episodeId: "ep-1", source: .playlist(id: "p1"), routeJson: "[]"),
        )
        try await db.execute(.deletePlaylist(id: "p1"))

        guard case let .playContext(episode, source, _) = try await db.execute(.loadPlayContext) else {
            Issue.record("Expected the context to stay")
            return
        }
        #expect(episode.id == "ep-1")
        #expect(source == .playlist(id: "p1"))
    }
}
