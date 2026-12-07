import App
import Foundation
import GRDB
@testable import Pollux
import Testing

private func makeManager() throws -> DatabaseManager {
    let path = FileManager.default.temporaryDirectory
        .appendingPathComponent(UUID().uuidString + ".sqlite").path
    return try DatabaseManager(path: path)
}

/// An entry whose id is derived from its position in a playlist, so tests can compare whole
/// playlists. Real ids are minted by the core.
private func entries(_ playlistId: String, _ sources: [PlaylistSource]) -> [PlaylistSourceEntry] {
    sources.enumerated().map { PlaylistSourceEntry(id: "\(playlistId)-\($0.offset)", source: $0.element) }
}

private func playlist(
    _ id: String,
    name: String = "Mix",
    sources: [PlaylistSource] = [],
    rules: [String] = [],
) -> StoredPlaylist {
    StoredPlaylist(
        id: id, name: name, sources: entries(id, sources), rules: rules, unreadSources: [],
    )
}

/// "p" after its first source was removed: the remaining entry keeps the id it was saved with.
private let pWithOnlyAllShows = StoredPlaylist(
    id: "p", name: "Mix", sources: [PlaylistSourceEntry(id: "p-1", source: .allShows)], rules: [],
    unreadSources: [],
)

/// "Mix" with exactly these source entries and no rules.
private func mix(_ sources: [PlaylistSourceEntry]) -> StoredPlaylist {
    StoredPlaylist(id: "p", name: "Mix", sources: sources, rules: [], unreadSources: [])
}

private func loaded(_ db: DatabaseManager) async throws -> [StoredPlaylist] {
    guard case let .playlists(all) = try await db.execute(.loadAllPlaylists) else {
        Issue.record("Expected .playlists")
        return []
    }
    return all
}

struct PlaylistStorageTests {
    @Test func `nothing saved loads as an empty list`() async throws {
        let db = try makeManager()
        #expect(try await loaded(db).isEmpty)
    }

    @Test func `a playlist comes back as saved, sources and rules in order`() async throws {
        let db = try makeManager()
        let saved = playlist(
            "p",
            name: "Morning",
            sources: [.playlist(id: "q"), .allShows, .subscription(id: "a")],
            rules: [#""Deduplicate""#, #"{"FirstN":{"count":3,"polarity":"Include"}}"#],
        )
        try await db.execute(.savePlaylist(saved))
        #expect(try await loaded(db) == [saved])
    }

    @Test func `saving again replaces the sources and rules and keeps the place`() async throws {
        let db = try makeManager()
        try await db.execute(.savePlaylist(playlist("p", sources: [.allShows], rules: [#""Deduplicate""#])))
        try await db.execute(.savePlaylist(playlist("q")))
        let edited = playlist("p", name: "Renamed", sources: [.subscription(id: "a")])
        try await db.execute(.savePlaylist(edited))
        #expect(try await loaded(db).map(\.id) == ["p", "q"])
        #expect(try await loaded(db).first == edited)
    }

    @Test func `deleting a playlist removes it and it as a source of the others`() async throws {
        let db = try makeManager()
        try await db.execute(.savePlaylist(playlist("p", sources: [.playlist(id: "q"), .allShows])))
        try await db.execute(.savePlaylist(playlist("q", rules: [#""Deduplicate""#])))
        // There is no playlist settings level in the core yet; seed the row it will use.
        try await db.db.write { db in
            try db.execute(sql: "INSERT INTO settings VALUES ('playlist', 'q', '{}')")
        }
        try await db.execute(.deletePlaylist(id: "q"))
        #expect(try await loaded(db) == [pWithOnlyAllShows])
        guard case let .allSettings(settings) = try await db.execute(.loadAllSettings) else {
            Issue.record("Expected .allSettings")
            return
        }
        #expect(settings.isEmpty)
    }

    @Test func `deleting a subscription removes it as a source`() async throws {
        let db = try makeManager()
        let sub = Subscription(
            id: "a", feedUrl: "https://example.com/a.rss", title: "A", artworkUrl: nil,
            description: nil, lastRefreshed: nil, createdAt: 0, etag: nil, lastModified: nil,
            lastRefreshError: nil, retryAfterUntil: nil,
        )
        try await db.execute(.upsertSubscription(sub))
        try await db.execute(.savePlaylist(playlist("p", sources: [.subscription(id: "a"), .allShows])))
        try await db.execute(.deleteSubscription(id: "a"))
        #expect(try await loaded(db) == [pWithOnlyAllShows])
    }

    @Test func `a source of an unknown kind is kept, and its kind is reported with the playlist`() async throws {
        let db = try makeManager()
        try await db.execute(.savePlaylist(playlist("p", sources: [.allShows])))
        try await db.db.write { db in
            try db.execute(sql: "INSERT INTO playlist_sources VALUES ('p-future', 'p', 5, 'tag', 'x')")
        }
        let all = try await loaded(db)
        #expect(all.count == 1)
        #expect(all[0].sources == playlist("p", sources: [.allShows]).sources)
        #expect(all[0].unreadSources == ["tag"])
        let count = try await db.db.read { db in
            try Int.fetchOne(db, sql: "SELECT COUNT(*) FROM playlist_sources") ?? 0
        }
        #expect(count == 2)
    }

    @Test func `an entry keeps its id when the playlist is reordered and saved`() async throws {
        let db = try makeManager()
        let first = PlaylistSourceEntry(id: "e1", source: .allShows)
        let second = PlaylistSourceEntry(id: "e2", source: .subscription(id: "a"))
        try await db.execute(.savePlaylist(mix([first, second])))
        // Reordered: the same entries, swapped.
        try await db.execute(.savePlaylist(mix([second, first])))
        #expect(try await loaded(db).first?.sources.map(\.id) == ["e2", "e1"])
    }

    @Test func `removing a source and adding it again is a new entry`() async throws {
        let db = try makeManager()
        let original = PlaylistSourceEntry(id: "e1", source: .allShows)
        try await db.execute(.savePlaylist(mix([original])))
        try await db.execute(.savePlaylist(mix([])))
        let again = PlaylistSourceEntry(id: "e2", source: .allShows)
        try await db.execute(.savePlaylist(mix([again])))
        #expect(try await loaded(db).first?.sources.map(\.id) == ["e2"])
    }

    @Test func `two playlists may use the same entry id`() async throws {
        // A route names the playlist and the entry, so a duplicated playlist can keep ids.
        let db = try makeManager()
        let entry = PlaylistSourceEntry(id: "e1", source: .allShows)
        try await db.execute(.savePlaylist(mix([entry])))
        let copy = StoredPlaylist(id: "copy", name: "Mix copy", sources: [entry], rules: [], unreadSources: [])
        try await db.execute(.savePlaylist(copy))
        #expect(try await loaded(db).map { $0.sources.map(\.id) } == [["e1"], ["e1"]])
    }

    @Test func `saving a playlist deletes a source of a kind this build does not know`() async throws {
        // Storage replaces every source on a save. The core never saves a playlist that came
        // back with `unreadSources` (ADR-0055), so this does not happen in the app.
        let db = try makeManager()
        try await db.execute(.savePlaylist(playlist("p", sources: [.allShows])))
        try await db.db.write { db in
            try db.execute(sql: "INSERT INTO playlist_sources VALUES ('p-future', 'p', 5, 'tag', 'x')")
        }
        // Saved again from what was loaded, which does not include the unknown source.
        try await db.execute(.savePlaylist(playlist("p", name: "Renamed", sources: [.allShows])))
        let count = try await db.db.read { db in
            try Int.fetchOne(db, sql: "SELECT COUNT(*) FROM playlist_sources") ?? 0
        }
        #expect(count == 1)
    }

    private func seedShows(_ db: DatabaseManager) async throws {
        for (id, title) in [("a", "A"), ("b", "B"), ("c", "C")] {
            let sub = Subscription(
                id: id, feedUrl: "https://example.com/\(id).rss", title: title, artworkUrl: nil,
                description: nil, lastRefreshed: nil, createdAt: 0, etag: nil, lastModified: nil,
                lastRefreshError: nil, retryAfterUntil: nil,
            )
            try await db.execute(.upsertSubscription(sub))
        }
        for (episode, show, status, position) in [
            ("a1", "a", PlaybackStatus.unplayed, nil as UInt32?),
            ("a2", "a", .inProgress, 90),
            ("b1", "b", .played, 0),
            ("c1", "c", .unplayed, nil),
        ] {
            try await db.execute(.upsertEpisode(Episode(
                id: episode, feedGuid: "guid-\(episode)", subscriptionId: show,
                title: "Title \(episode)", description: "long show notes", pubDate: 100,
                durationSecs: 600, enclosureUrl: "https://example.com/\(episode).mp3",
                artworkUrl: nil, playbackStatus: status, playbackPositionSecs: position,
                downloadStatus: .notDownloaded, isFlagged: false, fileSizeBytes: nil,
                localPath: nil,
            )))
        }
    }

    private func resolverRows(
        _ db: DatabaseManager, _ ids: [String]?,
    ) async throws -> [ResolverEpisode] {
        guard case let .resolverEpisodes(rows) = try await db.execute(
            .listEpisodesForResolution(subscriptionIds: ids),
        )
        else {
            Issue.record("Expected .resolverEpisodes")
            return []
        }
        return rows.sorted { $0.id < $1.id }
    }

    @Test func `resolution reads only the asked-for shows, as slim rows`() async throws {
        let db = try makeManager()
        try await seedShows(db)
        let rows = try await resolverRows(db, ["a", "c"])
        #expect(rows.map(\.id) == ["a1", "a2", "c1"])
        let started = rows.first { $0.id == "a2" }
        #expect(started?.playbackStatus == .inProgress)
        #expect(started?.playbackPositionSecs == 90)
        #expect(started?.title == "Title a2")
        #expect(started?.subscriptionId == "a")
        #expect(started?.pubDate == 100)
        // What a playlist's playtime and "ready to play" counts need.
        #expect(started?.durationSecs == 600)
        #expect(started?.downloadStatus == .notDownloaded)
    }

    @Test func `resolution rows carry the download status`() async throws {
        let db = try makeManager()
        try await seedShows(db)
        try await db.execute(.updateDownloadState(
            episodeId: "a1", status: .downloaded, localPath: "/tmp/a1.mp3", sizeBytes: 10,
        ))
        let rows = try await resolverRows(db, ["a"])
        #expect(rows.first { $0.id == "a1" }?.downloadStatus == .downloaded)
        #expect(rows.first { $0.id == "a2" }?.downloadStatus == .notDownloaded)
    }

    @Test func `resolution with no show list reads every show`() async throws {
        let db = try makeManager()
        try await seedShows(db)
        #expect(try await resolverRows(db, nil).map(\.id) == ["a1", "a2", "b1", "c1"])
    }

    @Test func `an empty or unknown show list reads nothing`() async throws {
        let db = try makeManager()
        try await seedShows(db)
        #expect(try await resolverRows(db, []).isEmpty)
        #expect(try await resolverRows(db, ["gone"]).isEmpty)
    }

    @Test func `episodes are read whole, in the order asked, leaving out missing ones`() async throws {
        let db = try makeManager()
        try await seedShows(db)
        guard case let .episodes(found) = try await db.execute(
            .getEpisodes(ids: ["c1", "gone", "a2", "a1"]),
        )
        else {
            Issue.record("Expected .episodes")
            return
        }
        #expect(found.map(\.id) == ["c1", "a2", "a1"])
        // Whole episodes, not slim rows: the description is there.
        #expect(found.first?.description == "long show notes")
    }

    @Test func `reading no episodes reads nothing`() async throws {
        let db = try makeManager()
        guard case let .episodes(found) = try await db.execute(.getEpisodes(ids: [])) else {
            Issue.record("Expected .episodes")
            return
        }
        #expect(found.isEmpty)
    }
}
