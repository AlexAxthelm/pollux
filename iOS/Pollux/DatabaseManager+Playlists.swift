import App
import GRDB

/// Saved playlists: the definition only (name, sources, rule stack), never episodes
/// (ADR-0027). The rules are JSON written and read by the core and opaque here, as the
/// settings are (ADR-0045). Split from `DatabaseManager` to keep that type under the
/// body-length limit.
extension DatabaseManager {
    /// Stores the playlist's whole definition in one transaction. The name is updated in
    /// place so the playlist keeps its place in the list; its sources and rules are
    /// replaced.
    func savePlaylist(_ playlist: StoredPlaylist) async throws -> StorageResult {
        try await db.write { db in
            try db.execute(
                sql: """
                INSERT INTO playlists (id, name) VALUES (?, ?)
                ON CONFLICT(id) DO UPDATE SET name = excluded.name
                """,
                arguments: [playlist.id, playlist.name],
            )
            try db.execute(sql: "DELETE FROM playlist_sources WHERE playlist_id = ?", arguments: [playlist.id])
            try db.execute(sql: "DELETE FROM playlist_rules WHERE playlist_id = ?", arguments: [playlist.id])
            for (position, entry) in playlist.sources.enumerated() {
                let columns = Self.playlistSourceColumns(entry.source)
                try db.execute(
                    sql: """
                    INSERT INTO playlist_sources (id, playlist_id, position, kind, source_id)
                    VALUES (?, ?, ?, ?, ?)
                    """,
                    arguments: [entry.id, playlist.id, position, columns.kind, columns.id],
                )
            }
            for (position, json) in playlist.rules.enumerated() {
                try db.execute(
                    sql: "INSERT INTO playlist_rules (playlist_id, position, json) VALUES (?, ?, ?)",
                    arguments: [playlist.id, position, json],
                )
            }
        }
        return .success
    }

    /// Every saved playlist, in the order they were first saved. A source of a kind this
    /// build doesn't know (written by a newer one) is left in place, and its kind is returned
    /// in `unreadSources`, so the core can refuse the playlist whole instead of playing or
    /// saving it without that source (ADR-0055).
    func loadAllPlaylists() throws -> StorageResult {
        let playlists = try db.read { db -> [StoredPlaylist] in
            let heads = try Row.fetchAll(db, sql: "SELECT id, name FROM playlists ORDER BY rowid")
            return try heads.map { head in
                let id: String = head["id"]
                let sourceRows = try Row.fetchAll(
                    db,
                    sql: """
                    SELECT id, kind, source_id FROM playlist_sources
                    WHERE playlist_id = ? ORDER BY position
                    """,
                    arguments: [id],
                )
                var sources: [PlaylistSourceEntry] = []
                var unreadSources: [String] = []
                for row in sourceRows {
                    if let source = Self.playlistSource(kind: row["kind"], id: row["source_id"]) {
                        sources.append(PlaylistSourceEntry(id: row["id"], source: source))
                    } else {
                        unreadSources.append(row["kind"])
                    }
                }
                let rules = try String.fetchAll(
                    db,
                    sql: "SELECT json FROM playlist_rules WHERE playlist_id = ? ORDER BY position",
                    arguments: [id],
                )
                return StoredPlaylist(
                    id: id, name: head["name"], sources: sources, rules: rules, unreadSources: unreadSources,
                )
            }
        }
        return .playlists(playlists)
    }

    /// The whole episodes with these ids, in the order asked, leaving out any that no longer
    /// exist. A window of a playlist's rows is built from this (ADR-0058).
    func getEpisodes(ids: [String]) throws -> StorageResult {
        guard !ids.isEmpty else { return .episodes([]) }
        let rows = try db.read { db -> [Row] in
            try Row.fetchAll(
                db,
                sql: "SELECT * FROM episodes WHERE id IN (\(databaseQuestionMarks(count: ids.count)))",
                arguments: StatementArguments(ids),
            )
        }
        let byId = Dictionary(uniqueKeysWithValues: rows.map { ($0["id"] as String, Self.episode(from: $0)) })
        return .episodes(ids.compactMap { byId[$0] })
    }

    /// The slim rows a playlist is resolved from (ADR-0056): the episodes of these shows, or of
    /// every show for `nil`. Episodes removed from their feed are included. Unordered; the core
    /// orders them. A show with no episodes, or an unknown id, adds nothing.
    func listEpisodesForResolution(subscriptionIds: [String]?) throws -> StorageResult {
        let columns = """
        id, subscription_id, title, pub_date, duration_secs, playback_status,
        playback_position_secs, download_status
        """
        let rows = try db.read { db -> [Row] in
            guard let subscriptionIds else {
                return try Row.fetchAll(db, sql: "SELECT \(columns) FROM episodes")
            }
            // A show per placeholder; a library has far fewer than SQLite's variable limit.
            let marks = databaseQuestionMarks(count: subscriptionIds.count)
            return try Row.fetchAll(
                db,
                sql: "SELECT \(columns) FROM episodes WHERE subscription_id IN (\(marks))",
                arguments: StatementArguments(subscriptionIds),
            )
        }
        return .resolverEpisodes(
            rows.map { row in
                ResolverEpisode(
                    id: row["id"],
                    subscriptionId: row["subscription_id"],
                    title: row["title"],
                    pubDate: row["pub_date"],
                    durationSecs: row["duration_secs"],
                    playbackStatus: Self.playbackStatus(from: row["playback_status"]),
                    playbackPositionSecs: row["playback_position_secs"],
                    downloadStatus: Self.downloadStatus(from: row["download_status"]),
                )
            },
        )
    }

    /// Removes the playlist, its own settings, and it as a source of every other playlist.
    func deletePlaylist(id: String) async throws -> StorageResult {
        try await db.write { db in
            // Sources and rules go with the row (ON DELETE CASCADE).
            try db.execute(sql: "DELETE FROM playlists WHERE id = ?", arguments: [id])
            try db.execute(
                sql: "DELETE FROM playlist_sources WHERE kind = 'playlist' AND source_id = ?",
                arguments: [id],
            )
            try db.execute(
                sql: "DELETE FROM settings WHERE scope_kind = 'playlist' AND scope_id = ?",
                arguments: [id],
            )
        }
        return .success
    }

    /// A `PlaylistSource` as the `(kind, id)` pair stored in `playlist_sources`.
    static func playlistSourceColumns(_ source: PlaylistSource) -> (kind: String, id: String) {
        switch source {
        case let .subscription(id): ("subscription", id)
        case let .playlist(id): ("playlist", id)
        case .allShows: ("all_shows", "")
        }
    }

    /// The inverse of `playlistSourceColumns`, or `nil` for a kind this build doesn't know.
    static func playlistSource(kind: String, id: String) -> PlaylistSource? {
        switch kind {
        case "subscription": .subscription(id: id)
        case "playlist": .playlist(id: id)
        case "all_shows": .allShows
        default: nil
        }
    }
}
