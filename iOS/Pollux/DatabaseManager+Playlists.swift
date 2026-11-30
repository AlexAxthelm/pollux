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
    /// build doesn't know (written by a newer one) is left in place and not returned.
    func loadAllPlaylists() throws -> StorageResult {
        let playlists = try db.read { db -> [StoredPlaylist] in
            let heads = try Row.fetchAll(db, sql: "SELECT id, name FROM playlists ORDER BY rowid")
            return try heads.map { head in
                let id: String = head["id"]
                let sources = try Row.fetchAll(
                    db,
                    sql: """
                    SELECT id, kind, source_id FROM playlist_sources
                    WHERE playlist_id = ? ORDER BY position
                    """,
                    arguments: [id],
                ).compactMap { row -> PlaylistSourceEntry? in
                    guard let source = Self.playlistSource(kind: row["kind"], id: row["source_id"]) else {
                        return nil
                    }
                    return PlaylistSourceEntry(id: row["id"], source: source)
                }
                let rules = try String.fetchAll(
                    db,
                    sql: "SELECT json FROM playlist_rules WHERE playlist_id = ? ORDER BY position",
                    arguments: [id],
                )
                return StoredPlaylist(id: id, name: head["name"], sources: sources, rules: rules)
            }
        }
        return .playlists(playlists)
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
