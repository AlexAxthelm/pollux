import App
import AVFoundation
import Foundation
@testable import Pollux
import Testing

// What the engine tells the core while an item plays: position ticks, the end of the file,
// failures. Nothing is actually played: ticks are driven through `reportTick`, and the
// system's end and failure notifications are posted for the loaded item by hand.

extension EngineRig {
    /// A file under the storage root that is not audio, so the engine can't open it.
    func installGarbage(named name: String = "garbage.mp3") throws -> String {
        let directory = root.appendingPathComponent("Downloads", isDirectory: true)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        try Data("this is not an audio file".utf8).write(to: directory.appendingPathComponent(name))
        return "Downloads/\(name)"
    }
}

@MainActor
private func load(_ rig: EngineRig, session: UInt32, path: String, start: UInt32 = 0) {
    _ = rig.manager.perform(
        .load(session: session, media: .local(localPath: path), startSecs: start, autoplay: false),
    )
}

/// The ticks the core was sent, as (session, position).
@MainActor
private func ticks(_ rig: EngineRig) -> [[UInt32]] {
    rig.log.events.compactMap {
        if case let .playerTick(session, position) = $0 {
            return [session, position]
        }
        return nil
    }
}

@MainActor
private func endNotification(for item: AVPlayerItem?) {
    NotificationCenter.default.post(name: AVPlayerItem.didPlayToEndTimeNotification, object: item)
}

@MainActor
private func failureNotification(for item: AVPlayerItem?, message: String?) {
    let userInfo = message.map {
        [AVPlayerItemFailedToPlayToEndTimeErrorKey: NSError(
            domain: "test", code: 1, userInfo: [NSLocalizedDescriptionKey: $0],
        )]
    }
    NotificationCenter.default.post(
        name: AVPlayerItem.failedToPlayToEndTimeNotification, object: item, userInfo: userInfo,
    )
}

@MainActor struct PlaybackManagerEventTests {
    // MARK: - Position ticks

    @Test func `a tick is reported once the load has settled`() async throws {
        let rig = makeEngineRig()
        try load(rig, session: 3, path: rig.installAudio())
        try await waitUntil { rig.manager.pendingSeeks == 0 }

        rig.manager.reportTick(seconds: 12.9, isPlaying: true)

        #expect(ticks(rig) == [[3, 12]])
    }

    @Test func `ticks are held back while A seek is pending`() async throws {
        let rig = makeEngineRig()
        try load(rig, session: 3, path: rig.installAudio())
        try await waitUntil { rig.manager.pendingSeeks == 0 }

        // A seek is landing: the engine still reports the old spot, which would snap the
        // scrubber back if it were passed on.
        rig.manager.pendingSeeks = 1
        rig.manager.reportTick(seconds: 55, isPlaying: true)
        #expect(ticks(rig).isEmpty)

        // Two overlapping seeks: still held until the last has landed.
        rig.manager.pendingSeeks = 2
        rig.manager.reportTick(seconds: 55, isPlaying: true)
        #expect(ticks(rig).isEmpty)

        rig.manager.pendingSeeks = 0
        rig.manager.reportTick(seconds: 1, isPlaying: true)
        #expect(ticks(rig) == [[3, 1]])
    }

    @Test func `every seek is accounted for once it lands`() async throws {
        let rig = makeEngineRig()
        // A load seeks to where to start; so do explicit seeks, some of them overlapping.
        try load(rig, session: 3, path: rig.installAudio(), start: 1)
        _ = rig.manager.perform(.seek(secs: 1))
        _ = rig.manager.perform(.seek(secs: 0))
        _ = rig.manager.perform(.seek(secs: 1))

        try await waitUntil { rig.manager.pendingSeeks == 0 }
        // Settled at zero, not stuck above it (ticks would be held back for good) and not
        // below it (a later seek would then let stale ticks through).
        try await Task.sleep(for: .milliseconds(200))
        #expect(rig.manager.pendingSeeks == 0)
    }

    @Test func `no tick is reported while not playing`() async throws {
        let rig = makeEngineRig()
        try load(rig, session: 3, path: rig.installAudio())
        try await waitUntil { rig.manager.pendingSeeks == 0 }

        rig.manager.reportTick(seconds: 5, isPlaying: false)

        #expect(ticks(rig).isEmpty)
    }

    @Test func `no tick is reported with nothing loaded`() {
        let rig = makeEngineRig()

        rig.manager.reportTick(seconds: 5, isPlaying: true)

        #expect(ticks(rig).isEmpty)
    }

    @Test func `no tick is reported after the item is unloaded`() async throws {
        let rig = makeEngineRig()
        try load(rig, session: 3, path: rig.installAudio())
        try await waitUntil { rig.manager.pendingSeeks == 0 }
        _ = rig.manager.perform(.stop)

        rig.manager.reportTick(seconds: 5, isPlaying: true)

        #expect(ticks(rig).isEmpty)
    }

    @Test func `a position that is not A time is not reported`() async throws {
        let rig = makeEngineRig()
        try load(rig, session: 3, path: rig.installAudio())
        try await waitUntil { rig.manager.pendingSeeks == 0 }

        for bad in [Double.nan, .infinity, -1, 1e300] {
            rig.manager.reportTick(seconds: bad, isPlaying: true)
        }

        #expect(ticks(rig).isEmpty)
    }

    // MARK: - Durations

    /// The (session, seconds) durations the core was sent.
    private func durations(_ rig: EngineRig) -> [[UInt32]] {
        rig.log.events.compactMap {
            if case let .playerDuration(session, secs) = $0 {
                return [session, secs]
            }
            return nil
        }
    }

    @Test func `a duration that becomes known later is reported`() async throws {
        // A stream can be ready to play while its length is still unknown, and learn it
        // without another status change.
        let rig = makeEngineRig()
        try load(rig, session: 3, path: rig.installAudio())
        try await waitUntil { durations(rig).contains([3, 1]) }

        rig.manager.reportDuration(95.4, session: 3)

        #expect(durations(rig).contains([3, 95]))
    }

    @Test func `a duration that changes is reported again`() async throws {
        let rig = makeEngineRig()
        try load(rig, session: 3, path: rig.installAudio())
        try await waitUntil { durations(rig).contains([3, 1]) }

        rig.manager.reportDuration(60, session: 3)
        rig.manager.reportDuration(61, session: 3)

        #expect(durations(rig).filter { $0 == [3, 60] || $0 == [3, 61] }.count == 2)
    }

    @Test func `the same duration is not sent twice`() async throws {
        let rig = makeEngineRig()
        try load(rig, session: 3, path: rig.installAudio())
        try await waitUntil { durations(rig).contains([3, 1]) }

        rig.manager.reportDuration(60, session: 3)
        rig.manager.reportDuration(60.4, session: 3)
        rig.manager.reportDuration(60, session: 3)

        #expect(durations(rig).filter { $0 == [3, 60] }.count == 1)
    }

    @Test func `a duration the engine does not yet know is not reported`() async throws {
        let rig = makeEngineRig()
        try load(rig, session: 3, path: rig.installAudio())
        try await waitUntil { durations(rig).contains([3, 1]) }
        let before = durations(rig).count

        for unknown in [Double.nan, .infinity, 0, -1, 1e300] {
            rig.manager.reportDuration(unknown, session: 3)
        }

        #expect(durations(rig).count == before)
    }

    @Test func `a duration for A replaced load is ignored`() throws {
        let rig = makeEngineRig()
        let path = try rig.installAudio()
        load(rig, session: 1, path: path)
        load(rig, session: 2, path: path)

        rig.manager.reportDuration(77, session: 1)

        #expect(!durations(rig).contains([1, 77]))
    }

    @Test func `a new load may report the same duration again`() async throws {
        let rig = makeEngineRig()
        let path = try rig.installAudio()
        load(rig, session: 1, path: path)
        try await waitUntil { durations(rig).contains([1, 1]) }

        load(rig, session: 2, path: path)

        try await waitUntil { durations(rig).contains([2, 1]) }
    }

    // MARK: - End of the file and failures

    @Test func `the end of the file is reported with its session`() throws {
        let rig = makeEngineRig()
        try load(rig, session: 4, path: rig.installAudio())

        endNotification(for: rig.manager.loadedItem)

        #expect(rig.log.events.contains(.playerEnded(session: 4)))
    }

    @Test func `a failure mid play is reported with the systems message`() throws {
        let rig = makeEngineRig()
        try load(rig, session: 4, path: rig.installAudio())

        failureNotification(for: rig.manager.loadedItem, message: "network lost")

        #expect(rig.log.events.contains(.playerFailed(session: 4, message: "network lost")))
    }

    @Test func `a failure with no message still says something`() throws {
        let rig = makeEngineRig()
        try load(rig, session: 4, path: rig.installAudio())

        failureNotification(for: rig.manager.loadedItem, message: nil)

        #expect(rig.log.events.contains(
            .playerFailed(session: 4, message: "Playback stopped unexpectedly"),
        ))
    }

    @Test func `a file the engine cant open is reported unusable`() async throws {
        let rig = makeEngineRig()
        try load(rig, session: 6, path: rig.installGarbage())

        try await waitUntil {
            rig.log.events.contains {
                if case let .playerMediaUnusable(session, _) = $0 {
                    return session == 6
                }
                return false
            }
        }
    }

    // MARK: - Items that are no longer current

    @Test func `the end of A replaced item is ignored`() throws {
        let rig = makeEngineRig()
        let path = try rig.installAudio()
        load(rig, session: 1, path: path)
        let replaced = rig.manager.loadedItem
        load(rig, session: 2, path: path)

        endNotification(for: replaced)
        #expect(!rig.log.events.contains(.playerEnded(session: 1)))

        endNotification(for: rig.manager.loadedItem)
        #expect(rig.log.events.contains(.playerEnded(session: 2)))
    }

    @Test func `the end of an unloaded item is ignored`() throws {
        let rig = makeEngineRig()
        try load(rig, session: 5, path: rig.installAudio())
        let item = rig.manager.loadedItem
        _ = rig.manager.perform(.stop)

        endNotification(for: item)
        failureNotification(for: item, message: "late")

        #expect(!rig.log.events.contains(.playerEnded(session: 5)))
        #expect(!rig.log.events.contains(.playerFailed(session: 5, message: "late")))
    }

    @Test func `the end of an item unloaded by A failed load is ignored`() throws {
        let rig = makeEngineRig()
        let path = try rig.installAudio()
        load(rig, session: 7, path: path)
        let item = rig.manager.loadedItem
        // The next load fails up front, which unloads the engine.
        _ = rig.manager.perform(
            .load(session: 8, media: .local(localPath: "Downloads/missing.mp3"), startSecs: 0, autoplay: false),
        )

        endNotification(for: item)

        #expect(!rig.log.events.contains(.playerEnded(session: 7)))
    }
}
