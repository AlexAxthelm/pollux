import App
import AVFoundation
import Foundation
@testable import Pollux
import Testing

// Audio focus, system notifications and session tagging for the real `PlaybackManager`; split from
// `PlaybackManagerTests` to keep each file and suite a reasonable size. Rig helpers are in that file.

@MainActor struct PlaybackManagerFocusTests {
    @Test func `a paused load does not claim the audio session`() throws {
        // A source swap that finishes while the listener has paused (and moved on to another
        // app's music) must not cut that audio off.
        let rig = makeEngineRig()
        let path = try rig.installAudio()

        let result = rig.manager.perform(
            .load(session: 1, media: .local(localPath: path), startSecs: 0, autoplay: false),
        )

        #expect(result == .ok)
        #expect(rig.audio.claims == 0)
    }

    @Test func `a load that will play claims the audio session`() throws {
        let rig = makeEngineRig()
        let path = try rig.installAudio()

        let result = rig.manager.perform(
            .load(session: 1, media: .local(localPath: path), startSecs: 0, autoplay: true),
        )

        #expect(result == .ok)
        #expect(rig.audio.claims == 1)
    }

    @Test func `playing after A paused load claims the audio session then`() throws {
        let rig = makeEngineRig()
        let path = try rig.installAudio()
        _ = rig.manager.perform(
            .load(session: 1, media: .local(localPath: path), startSecs: 0, autoplay: false),
        )
        #expect(rig.audio.claims == 0)

        let result = rig.manager.perform(.play)

        #expect(result == .ok)
        #expect(rig.audio.claims == 1)
    }

    @Test func `pausing and seeking do not claim the audio session`() throws {
        let rig = makeEngineRig()
        let path = try rig.installAudio()
        _ = rig.manager.perform(
            .load(session: 1, media: .local(localPath: path), startSecs: 0, autoplay: false),
        )

        _ = rig.manager.perform(.seek(secs: 0))
        _ = rig.manager.perform(.pause)

        #expect(rig.audio.claims == 0)
    }

    @Test func `a refused session fails A playing load and unloads the item`() throws {
        let rig = makeEngineRig()
        let path = try rig.installAudio()
        rig.audio.refuse = true

        let result = rig.manager.perform(
            .load(session: 1, media: .local(localPath: path), startSecs: 0, autoplay: true),
        )

        #expect(result == .error("Couldn't start audio: audio is busy"))
        #expect(!rig.manager.hasLoadedItem)
    }

    @Test func `a refused session fails play but keeps the loaded item`() throws {
        let rig = makeEngineRig()
        let path = try rig.installAudio()
        _ = rig.manager.perform(
            .load(session: 1, media: .local(localPath: path), startSecs: 0, autoplay: false),
        )
        rig.audio.refuse = true

        let result = rig.manager.perform(.play)

        #expect(result == .error("Couldn't start audio: audio is busy"))
        // Nothing is wrong with the item; a later play (once audio is free) can use it.
        #expect(rig.manager.hasLoadedItem)
    }

    @Test func `a successful load after A failed one works`() throws {
        // The core falls back to another source right after a failed load.
        let rig = makeEngineRig()
        let path = try rig.installAudio()
        _ = rig.manager.perform(
            .load(session: 1, media: .local(localPath: "Downloads/missing.mp3"), startSecs: 0, autoplay: false),
        )

        let result = rig.manager.perform(
            .load(session: 2, media: .local(localPath: path), startSecs: 0, autoplay: false),
        )

        #expect(result == .ok)
        #expect(rig.manager.hasLoadedItem)
        #expect(rig.manager.currentSession == 2)
    }

    // MARK: - System notifications → core events

    @Test func `an interruption beginning is reported as resumable`() {
        let rig = makeEngineRig()
        postInterruption(.began)
        #expect(rig.log.events == [.interrupted(resumable: true)])
    }

    @Test func `an interruption ending reports whether the system allows resuming`() {
        let rig = makeEngineRig()
        postInterruption(.ended, options: [.shouldResume])
        postInterruption(.ended)
        #expect(rig.log.events == [
            .interruptionEnded(shouldResume: true),
            .interruptionEnded(shouldResume: false),
        ])
    }

    @Test func `unplugging headphones is an interruption that never resumes`() {
        let rig = makeEngineRig()
        postRouteChange(.oldDeviceUnavailable)
        #expect(rig.log.events == [.interrupted(resumable: false)])
    }

    @Test func `other route changes are not reported`() {
        let rig = makeEngineRig()
        postRouteChange(.newDeviceAvailable)
        postRouteChange(.categoryChange)
        postRouteChange(.override)
        #expect(rig.log.events.isEmpty)
    }

    @Test func `notifications from other objects are ignored`() {
        let rig = makeEngineRig()
        NotificationCenter.default.post(
            name: AVAudioSession.interruptionNotification,
            object: NSObject(),
            userInfo: [AVAudioSessionInterruptionTypeKey: AVAudioSession.InterruptionType.began.rawValue],
        )
        #expect(rig.log.events.isEmpty)
    }

    // MARK: - Session tagging

    @Test func `engine news carries the session of the load that produced it`() async throws {
        let rig = makeEngineRig()
        let path = try rig.installAudio()

        _ = rig.manager.perform(
            .load(session: 7, media: .local(localPath: path), startSecs: 0, autoplay: false),
        )
        try await waitUntil { rig.log.events.contains(.playerDuration(session: 7, durationSecs: 1)) }

        // A newer load replaces it; its news must carry the new session.
        _ = rig.manager.perform(
            .load(session: 8, media: .local(localPath: path), startSecs: 0, autoplay: false),
        )
        try await waitUntil { rig.log.events.contains(.playerDuration(session: 8, durationSecs: 1)) }
    }

    @Test func `a load replaced before it is ready reports nothing for the old session`() async throws {
        let rig = makeEngineRig()
        let path = try rig.installAudio()

        // Replaced in the same turn, before the first item can report anything.
        _ = rig.manager.perform(
            .load(session: 1, media: .local(localPath: path), startSecs: 0, autoplay: false),
        )
        _ = rig.manager.perform(
            .load(session: 2, media: .local(localPath: path), startSecs: 0, autoplay: false),
        )
        try await waitUntil { rig.log.events.contains(.playerDuration(session: 2, durationSecs: 1)) }

        let stale = rig.log.events.filter {
            if case let .playerDuration(session, _) = $0 {
                return session == 1
            }
            return false
        }
        #expect(stale.isEmpty)
    }
}
