import App
import Foundation
@testable import Pollux
import Testing

// A real `Core` and the real Rust core behind it, against a temporary database: that the
// editor's events reach storage and come back (the Rust tests cover what the core decides).

@MainActor
private func makeCore() throws -> (Core, DatabaseManager) {
    let root = FileManager.default.temporaryDirectory
        .appendingPathComponent(UUID().uuidString, isDirectory: true)
    let db = try DatabaseManager(path: root.appendingPathExtension("sqlite").path)
    let downloads = try DownloadManager(storageRoot: root)
    return (Core(db: db, downloads: downloads, scheduleBackgroundRefresh: {}), db)
}

private struct TimedOut: Error {}

@MainActor
private func waitFor(_ condition: () async throws -> Bool) async throws {
    let deadline = ContinuousClock.now + .seconds(15)
    while try await !condition() {
        if ContinuousClock.now > deadline {
            throw TimedOut()
        }
        try await Task.sleep(for: .milliseconds(10))
    }
}

private func stored(_ db: DatabaseManager) async throws -> [StoredPlaylist] {
    guard case let .playlists(all) = try await db.execute(.loadAllPlaylists) else { return [] }
    return all
}

struct PlaylistEditorWiringTests {
    @Test @MainActor func `a new playlist is saved, renamed and deleted through the core`() async throws {
        let (core, db) = try makeCore()
        try await waitFor { !core.view.library.loading }

        // Create: Save is off until it has a name.
        core.update(.newPlaylist)
        #expect(core.view.playlistEditor?.canSave == false)
        core.update(.renamePlaylistDraft("Morning"))
        #expect(core.view.playlistEditor?.canSave == true)
        core.update(.savePlaylistDraft)
        try await waitFor { core.view.playlistEditor == nil }
        let created = try await stored(db)
        #expect(created.map(\.name) == ["Morning"])
        #expect(created.first?.rules == [#""Deduplicate""#])
        let id = try #require(created.first?.id)
        #expect(core.view.library.playlists.contains { $0.id == id && $0.name == "Morning" })

        // Rename.
        core.update(.editPlaylist(playlistId: id))
        #expect(core.view.playlistEditor?.dirty == false)
        core.update(.renamePlaylistDraft("Evening"))
        core.update(.savePlaylistDraft)
        try await waitFor { core.view.playlistEditor == nil }
        #expect(try await stored(db).map(\.name) == ["Evening"])

        // Delete.
        core.update(.deletePlaylist(playlistId: id))
        try await waitFor { !core.view.library.playlists.contains { $0.id == id } }
        #expect(try await stored(db).isEmpty)
    }

    @Test @MainActor func `a discarded draft saves nothing`() async throws {
        let (core, db) = try makeCore()
        try await waitFor { !core.view.library.loading }
        core.update(.newPlaylist)
        core.update(.renamePlaylistDraft("Nope"))
        core.update(.discardPlaylistDraft)
        #expect(core.view.playlistEditor == nil)
        try await Task.sleep(for: .milliseconds(100))
        #expect(try await stored(db).isEmpty)
    }

    @Test @MainActor func `chosen sources are reordered, removed and saved through the core`() async throws {
        let (core, db) = try makeCore()
        try await waitFor { !core.view.library.loading }
        core.update(.newPlaylist)
        core.update(.renamePlaylistDraft("Mixed"))
        core.update(.choosePlaylistSources(picker: .shows, chosen: [.allShows]))
        core.update(.choosePlaylistSources(picker: .playlists, chosen: [.playlist(id: "other")]))
        let rows = try #require(core.view.playlistEditor?.sources)
        #expect(rows.map(\.kind) == [.allShows, .playlist])

        // Move the playlist first, then remove All shows.
        core.update(.movePlaylistSource(entryId: rows[1].entryId, to: 0))
        #expect(core.view.playlistEditor?.sources.map(\.entryId) == [rows[1].entryId, rows[0].entryId])
        core.update(.removePlaylistSource(entryId: rows[0].entryId))
        core.update(.savePlaylistDraft)
        try await waitFor { core.view.playlistEditor == nil }
        let saved = try #require(try await stored(db).first)
        #expect(saved.sources.map(\.id) == [rows[1].entryId])
    }

    @Test @MainActor func `a rule's values are set through the core and counted`() async throws {
        let (core, _) = try makeCore()
        try await waitFor { !core.view.library.loading }
        core.update(.newPlaylist)
        core.update(.addPlaylistRule(kind: .playbackStatus))
        let statuses: [PlaylistStatus] = [.notPlayed, .inProgress]
        core.update(.setPlaylistRule(index: 1, rule: .playbackStatus(statuses: statuses, polarity: .include)))
        // Setting values does not count; the shell asks when the listener pauses.
        #expect(core.view.playlistEditor?.rules.map(\.count) == [nil, nil])
        core.update(.resolvePlaylistDraft)
        let rules = try #require(core.view.playlistEditor?.rules)
        #expect(rules.map(\.summary) == [
            "Remove duplicates",
            "Include · playback status · not played, in progress",
        ])
        // No sources yet: nothing is counted as left, and the counts are known at once.
        #expect(rules.map(\.count) == [0, 0])
    }

    @Test @MainActor func `a playlist's next episode setting is saved with it, in its own document`() async throws {
        let (core, db) = try makeCore()
        try await waitFor { !core.view.library.loading }
        core.update(.newPlaylist)
        core.update(.renamePlaylistDraft("Top"))
        core.update(.setPlaylistDraftSetting(.nextEpisode(.fromTheTop)))
        #expect(core.view.playlistEditor?.settings.nextEpisode.isSet == true)
        core.update(.savePlaylistDraft)
        try await waitFor { core.view.playlistEditor == nil }
        let id = try #require(try await stored(db).first?.id)

        // The setting follows the playlist into storage, as the playlist's own document.
        try await waitFor {
            guard case let .allSettings(saved) = try await db.execute(.loadAllSettings) else { return false }
            return saved.contains { $0.scope == .playlist(id) && $0.json.contains("from_the_top") }
        }

        // Opening it again shows the value, and clean.
        core.update(.editPlaylist(playlistId: id))
        #expect(core.view.playlistEditor?.settings.nextEpisode.value == .fromTheTop)
        #expect(core.view.playlistEditor?.dirty == false)
    }

    @Test @MainActor func `a playlist including this one is asked about, and confirming saves the loop`() async throws {
        let (core, db) = try makeCore()
        try await waitFor { !core.view.library.loading }

        // A is saved, then B, which includes A: no loop yet, so no question.
        core.update(.newPlaylist)
        core.update(.renamePlaylistDraft("A"))
        core.update(.savePlaylistDraft)
        try await waitFor { core.view.playlistEditor == nil }
        let idA = try #require(try await stored(db).first { $0.name == "A" }?.id)

        core.update(.newPlaylist)
        core.update(.renamePlaylistDraft("B"))
        core.update(.choosePlaylistSources(picker: .playlists, chosen: [.playlist(id: idA)]))
        #expect(core.view.playlistEditor?.loopPrompt == nil)
        core.update(.savePlaylistDraft)
        try await waitFor { core.view.playlistEditor == nil }
        let idB = try #require(try await stored(db).first { $0.name == "B" }?.id)

        // Adding B to A would make a loop: the choice waits for an answer.
        core.update(.editPlaylist(playlistId: idA))
        core.update(.choosePlaylistSources(picker: .playlists, chosen: [.playlist(id: idB)]))
        let prompt = try #require(core.view.playlistEditor?.loopPrompt)
        #expect(prompt.playlistNames == ["B"])
        #expect(core.view.playlistEditor?.sources.isEmpty == true)

        core.update(.confirmPlaylistLoop)
        #expect(core.view.playlistEditor?.loopPrompt == nil)
        #expect(core.view.playlistEditor?.sources.map(\.targetId) == [idB])
        core.update(.savePlaylistDraft)
        try await waitFor { core.view.playlistEditor == nil }
        let savedA = try #require(try await stored(db).first { $0.id == idA })
        #expect(savedA.sources.map(\.source) == [.playlist(id: idB)])
    }

    @Test @MainActor func `undo and redo walk the draft back and forward through the real core`() async throws {
        let (core, _) = try makeCore()
        try await waitFor { !core.view.library.loading }
        core.update(.newPlaylist)
        for typed in ["T", "To", "Top"] {
            core.update(.renamePlaylistDraft(typed))
        }
        core.update(.addPlaylistRule(kind: .sortBySource))
        #expect(core.view.playlistEditor?.canUndo == true)
        #expect(core.view.playlistEditor?.canRedo == false)

        core.update(.undoPlaylistEdit)
        #expect(core.view.playlistEditor?.rules.count == 1)
        #expect(core.view.playlistEditor?.name == "Top")
        #expect(core.view.playlistEditor?.canRedo == true)
        core.update(.undoPlaylistEdit)
        #expect(core.view.playlistEditor?.name == "", "the typing is one step")
        core.update(.redoPlaylistEdit)
        core.update(.redoPlaylistEdit)
        #expect(core.view.playlistEditor?.name == "Top")
        #expect(core.view.playlistEditor?.rules.count == 2)
        #expect(core.view.playlistEditor?.canRedo == false)
    }

    @Test @MainActor func `a playlist's skip and rewind are saved in its settings document`() async throws {
        let (core, db) = try makeCore()
        try await waitFor { !core.view.library.loading }
        core.update(.newPlaylist)
        core.update(.renamePlaylistDraft("Commute"))
        // Unset, a playlist's playback settings follow each source.
        #expect(core.view.playlistEditor?.settings.skipForwardSecs.isSet == false)
        core.update(.setPlaylistDraftSetting(.skipForwardSecs(60)))
        core.update(.setPlaylistDraftSetting(.resumeRewindSecs(0)))
        core.update(.setPlaylistDraftSetting(.skipBackSecs(0))) // not accepted: no change
        #expect(core.view.playlistEditor?.settings.skipBackSecs.isSet == false)
        core.update(.savePlaylistDraft)
        try await waitFor { core.view.playlistEditor == nil }
        let id = try #require(try await stored(db).first?.id)

        try await waitFor {
            guard case let .allSettings(saved) = try await db.execute(.loadAllSettings) else { return false }
            return saved.contains {
                $0.scope == .playlist(id) && $0.json.contains("\"skip_forward_secs\":60")
                    && $0.json.contains("\"resume_rewind_secs\":0")
            }
        }
        core.update(.editPlaylist(playlistId: id))
        #expect(core.view.playlistEditor?.settings.skipForwardSecs.value == 60)
        #expect(core.view.playlistEditor?.settings.skipForwardSecs.isSet == true)
        #expect(core.view.playlistEditor?.dirty == false)
    }

    @Test @MainActor func `the global next episode and show advanced settings are saved and shown`() async throws {
        let (core, db) = try makeCore()
        try await waitFor { !core.view.library.loading }
        #expect(core.view.settings.nextEpisode.value == .playNext)
        #expect(core.view.settings.nextEpisode.isSet == false)
        #expect(core.view.showAdvanced == false)

        core.update(.setGlobalSetting(.nextEpisode(.fromTheTop)))
        core.update(.setGlobalSetting(.showAdvanced(true)))
        #expect(core.view.settings.nextEpisode.value == .fromTheTop)
        #expect(core.view.showAdvanced == true)

        // The editor of a playlist follows the global value for what it does not set.
        core.update(.newPlaylist)
        #expect(core.view.playlistEditor?.settings.nextEpisode.value == .fromTheTop)
        #expect(core.view.playlistEditor?.settings.nextEpisode.isSet == false)
        core.update(.discardPlaylistDraft)

        try await waitFor {
            guard case let .allSettings(saved) = try await db.execute(.loadAllSettings) else { return false }
            return saved.contains {
                $0.scope == .global && $0.json.contains("from_the_top") && $0.json.contains("\"show_advanced\":true")
            }
        }
        // Resetting puts them back to the defaults.
        core.update(.setGlobalSetting(.nextEpisode(nil)))
        core.update(.setGlobalSetting(.showAdvanced(nil)))
        #expect(core.view.settings.nextEpisode.isSet == false)
        #expect(core.view.showAdvanced == false)
    }

    @Test @MainActor func `a failed settings write is shown and trying again writes it for real`() async throws {
        let (core, db) = try makeCore()
        try await waitFor { !core.view.library.loading }
        core.update(.setGlobalSetting(.skipForwardSecs(60)))
        try await waitFor {
            guard case let .allSettings(saved) = try await db.execute(.loadAllSettings) else { return false }
            return saved.contains { $0.scope == .global }
        }
        #expect(core.view.settingsSaveError == nil)

        // The storage layer says the write failed: the user is told and the change stays in effect.
        core.update(.settingsSaved(scope: .global, result: .error("disk full")))
        #expect(core.view.settingsSaveError != nil)
        #expect(core.view.settings.skipForwardSecs.value == 60)

        // Trying again writes the level through the real storage, and the notice clears.
        core.update(.retrySettingsSave)
        try await waitFor { core.view.settingsSaveError == nil }
    }

    @Test @MainActor func `the global episode order is saved and a reset puts it back`() async throws {
        let (core, db) = try makeCore()
        try await waitFor { !core.view.library.loading }
        #expect(core.view.settings.episodeOrder.value == .pubDateDesc)
        #expect(core.view.settings.episodeOrder.isSet == false)

        core.update(.setGlobalSetting(.episodeOrder(.pubDateAsc)))
        #expect(core.view.settings.episodeOrder.value == .pubDateAsc)
        #expect(core.view.settings.episodeOrder.isSet == true)
        try await waitFor {
            guard case let .allSettings(saved) = try await db.execute(.loadAllSettings) else { return false }
            return saved.contains { $0.scope == .global && $0.json.contains("oldest_first") }
        }
        core.update(.setGlobalSetting(.episodeOrder(nil)))
        #expect(core.view.settings.episodeOrder.value == .pubDateDesc)
        #expect(core.view.settings.episodeOrder.isSet == false)
    }

    @Test @MainActor func `a show's next episode is saved with the show and a reset clears it`() async throws {
        let (core, db) = try makeCore()
        try await waitFor { !core.view.library.loading }

        core.update(.setSubscriptionSetting(subscriptionId: "s", change: .nextEpisode(.fromTheTop)))
        try await waitFor {
            guard case let .allSettings(saved) = try await db.execute(.loadAllSettings) else { return false }
            return saved.contains { $0.scope == .subscription("s") && $0.json.contains("from_the_top") }
        }
        core.update(.setSubscriptionSetting(subscriptionId: "s", change: .nextEpisode(nil)))
        try await waitFor {
            guard case let .allSettings(saved) = try await db.execute(.loadAllSettings) else { return false }
            return saved.contains { $0.scope == .subscription("s") && !$0.json.contains("from_the_top") }
        }
    }
}
