import App
import AVFoundation
import Foundation
@testable import Pollux
import Testing

// These drive the real `PlaybackManager` (and so a real `AVPlayer`) against files in a
// temporary storage root. Nothing is played: loads are paused (`autoplay: false`), which is
// enough to see what the engine has loaded.

/// One second of silence as a minimal PCM WAV file, the smallest valid audio `AVPlayer`
/// will open.
func silentWAV() -> Data {
    let sampleRate: UInt32 = 8000
    let payload = Data(count: Int(sampleRate)) // 8-bit mono: one byte per sample
    var wav = Data()
    func append(_ value: UInt32) {
        withUnsafeBytes(of: value.littleEndian) { wav.append(contentsOf: $0) }
    }
    func append(_ value: UInt16) {
        withUnsafeBytes(of: value.littleEndian) { wav.append(contentsOf: $0) }
    }
    wav.append(Data("RIFF".utf8))
    append(UInt32(36 + payload.count))
    wav.append(Data("WAVEfmt ".utf8))
    append(UInt32(16)) // fmt chunk size
    append(UInt16(1)) // PCM
    append(UInt16(1)) // mono
    append(sampleRate)
    append(sampleRate) // byte rate
    append(UInt16(1)) // block align
    append(UInt16(8)) // bits per sample
    wav.append(Data("data".utf8))
    append(UInt32(payload.count))
    wav.append(payload)
    return wav
}

/// Stands in for claiming the audio session, so tests can see when it is claimed (which
/// takes audio focus from other apps) and make it fail.
final class AudioSessionProbe: @unchecked Sendable {
    struct Refused: Error, LocalizedError {
        var errorDescription: String? {
            "audio is busy"
        }
    }

    var claims = 0
    var refuse = false
    /// How many releases have been attempted, and how many of the coming ones are refused
    /// (the system does this while the stopped item's I/O is still winding down).
    var releases = 0
    var releasesToRefuse = 0

    func claim() throws {
        claims += 1
        if refuse {
            throw Refused()
        }
    }

    func release() throws {
        releases += 1
        if releasesToRefuse > 0 {
            releasesToRefuse -= 1
            throw Refused()
        }
    }
}

/// Collects what the engine reports to the core.
@MainActor
final class EventLog {
    private(set) var events: [Event] = []

    func record(_ event: Event) {
        events.append(event)
    }
}

/// A temporary storage root that removes itself when the last reference to it goes, so test
/// runs don't leave directories (and the audio files in them) behind.
final class TempStorageRoot {
    let url: URL

    init() {
        url = FileManager.default.temporaryDirectory
            .appendingPathComponent(UUID().uuidString, isDirectory: true)
    }

    deinit {
        try? FileManager.default.removeItem(at: url)
    }
}

@MainActor
struct EngineRig {
    let manager: PlaybackManager
    let storage: TempStorageRoot
    let audio: AudioSessionProbe
    let log: EventLog

    var root: URL {
        storage.url
    }

    /// A relative path (as the core stores them) to a real, playable file under the root.
    func installAudio(named name: String = "silence.wav") throws -> String {
        let directory = root.appendingPathComponent("Downloads", isDirectory: true)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        try silentWAV().write(to: directory.appendingPathComponent(name))
        return "Downloads/\(name)"
    }
}

@MainActor
func makeEngineRig() -> EngineRig {
    let storage = TempStorageRoot()
    let audio = AudioSessionProbe()
    let log = EventLog()
    let manager = PlaybackManager(
        storageRoot: storage.url,
        activateAudioSession: audio.claim,
        deactivateAudioSession: audio.release,
        deactivationRetryDelay: .milliseconds(5),
    ) { log.record($0) }
    return EngineRig(manager: manager, storage: storage, audio: audio, log: log)
}

/// Posts what the system posts when the audio session is interrupted or its route changes.
@MainActor
func postInterruption(
    _ type: AVAudioSession.InterruptionType, options: AVAudioSession.InterruptionOptions = [],
) {
    NotificationCenter.default.post(
        name: AVAudioSession.interruptionNotification,
        object: AVAudioSession.sharedInstance(),
        userInfo: [
            AVAudioSessionInterruptionTypeKey: type.rawValue,
            AVAudioSessionInterruptionOptionKey: options.rawValue,
        ],
    )
}

@MainActor
func postRouteChange(_ reason: AVAudioSession.RouteChangeReason) {
    NotificationCenter.default.post(
        name: AVAudioSession.routeChangeNotification,
        object: AVAudioSession.sharedInstance(),
        userInfo: [AVAudioSessionRouteChangeReasonKey: reason.rawValue],
    )
}

/// Polls (on the main actor) until `condition` holds, failing the test if it doesn't within
/// `timeout` seconds. Engine news arrives asynchronously.
@MainActor
func waitUntil(timeout: Double = 5, _ condition: @MainActor () -> Bool) async throws {
    let deadline = Date().addingTimeInterval(timeout)
    while !condition() {
        guard Date() < deadline else {
            Issue.record("timed out waiting for the engine")
            return
        }
        try await Task.sleep(for: .milliseconds(20))
    }
}

@MainActor struct PlaybackManagerTests {
    @Test func `loading A playable file loads it`() throws {
        let rig = makeEngineRig()
        let path = try rig.installAudio()

        let result = rig.manager.perform(
            .load(session: 1, media: .local(localPath: path), startSecs: 0, autoplay: false),
        )

        #expect(result == .ok)
        #expect(rig.manager.hasLoadedItem)
        #expect(rig.manager.currentSession == 1)
    }

    @Test func `a failed load leaves nothing loaded not the old item`() throws {
        let rig = makeEngineRig()
        let path = try rig.installAudio()
        #expect(
            rig.manager.perform(
                .load(session: 1, media: .local(localPath: path), startSecs: 0, autoplay: false),
            ) == .ok,
        )

        // The next episode's file is gone: the engine must not keep the previous one.
        let result = rig.manager.perform(
            .load(session: 2, media: .local(localPath: "Downloads/missing.mp3"), startSecs: 0, autoplay: true),
        )

        #expect(result == .mediaUnusable("The downloaded file is missing"))
        #expect(!rig.manager.hasLoadedItem)
        #expect(rig.manager.currentSession == nil)
    }

    @Test func `an unusable stream URL also unloads the previous item`() throws {
        let rig = makeEngineRig()
        let path = try rig.installAudio()
        _ = rig.manager.perform(
            .load(session: 1, media: .local(localPath: path), startSecs: 0, autoplay: false),
        )

        let result = rig.manager.perform(
            .load(session: 2, media: .stream(url: ""), startSecs: 0, autoplay: true),
        )

        #expect(result == .mediaUnusable("Invalid episode URL"))
        #expect(!rig.manager.hasLoadedItem)
        #expect(rig.manager.currentSession == nil)
    }

    @Test func `a failed load with nothing loaded is harmless`() {
        let rig = makeEngineRig()

        let result = rig.manager.perform(
            .load(session: 1, media: .local(localPath: "Downloads/missing.mp3"), startSecs: 0, autoplay: false),
        )

        #expect(result == .mediaUnusable("The downloaded file is missing"))
        #expect(!rig.manager.hasLoadedItem)
    }

    // MARK: - Test housekeeping

    @Test func `a rig removes its storage root when it is released`() throws {
        let location: URL
        do {
            let rig = makeEngineRig()
            _ = try rig.installAudio()
            location = rig.root
            #expect(FileManager.default.fileExists(atPath: location.path))
        }
        #expect(!FileManager.default.fileExists(atPath: location.path))
    }

    // MARK: - Releasing the audio session

    @Test func `stopping releases the audio session`() throws {
        let rig = makeEngineRig()
        _ = try rig.manager.perform(
            .load(session: 1, media: .local(localPath: rig.installAudio()), startSecs: 0, autoplay: true),
        )

        _ = rig.manager.perform(.stop)

        #expect(rig.audio.releases == 1)
    }

    @Test func `a refused release is tried again until it works`() async throws {
        // The system refuses to deactivate while the stopped item's I/O is winding down; if the
        // refusal were dropped, other apps would never be told they may resume.
        let rig = makeEngineRig()
        rig.audio.releasesToRefuse = 2

        _ = rig.manager.perform(.stop)
        try await waitUntil { rig.audio.releases == 3 }

        // It worked on the third try, so it stops there.
        try await Task.sleep(for: .milliseconds(100))
        #expect(rig.audio.releases == 3)
    }

    @Test func `a release that keeps failing is given up on`() async throws {
        let rig = makeEngineRig()
        rig.audio.releasesToRefuse = .max

        _ = rig.manager.perform(.stop)
        try await waitUntil { rig.audio.releases == PlaybackManager.deactivationAttempts }

        try await Task.sleep(for: .milliseconds(100))
        #expect(rig.audio.releases == PlaybackManager.deactivationAttempts)
    }

    @Test func `playing again cancels A try to release the session`() async throws {
        // Releasing the session after the listener has started something else would cut the
        // new audio off.
        let rig = makeEngineRig()
        rig.audio.releasesToRefuse = .max
        let path = try rig.installAudio()
        _ = rig.manager.perform(.stop)

        _ = rig.manager.perform(
            .load(session: 2, media: .local(localPath: path), startSecs: 0, autoplay: true),
        )
        let releasesWhenPlayingResumed = rig.audio.releases
        try await Task.sleep(for: .milliseconds(150))

        #expect(rig.audio.releases == releasesWhenPlayingResumed)
    }

    @Test func `a new stop starts the tries afresh`() async throws {
        let rig = makeEngineRig()
        rig.audio.releasesToRefuse = .max
        _ = rig.manager.perform(.stop)
        try await waitUntil { rig.audio.releases == PlaybackManager.deactivationAttempts }

        _ = rig.manager.perform(.stop)

        try await waitUntil { rig.audio.releases == 2 * PlaybackManager.deactivationAttempts }
    }

    // MARK: - Paused loads

    @Test func `a paused load leaves the player paused even if it was running`() throws {
        // AVPlayer keeps its rate when the item is replaced, so a paused load that arrived
        // while the player was running would otherwise start playing the new item.
        let rig = makeEngineRig()
        let path = try rig.installAudio()
        _ = rig.manager.perform(
            .load(session: 1, media: .local(localPath: path), startSecs: 0, autoplay: true),
        )
        #expect(rig.manager.isPlayRequested)

        _ = rig.manager.perform(
            .load(session: 2, media: .local(localPath: path), startSecs: 0, autoplay: false),
        )

        #expect(!rig.manager.isPlayRequested)
    }

    @Test func `a playing load starts the player`() throws {
        let rig = makeEngineRig()
        let path = try rig.installAudio()

        _ = rig.manager.perform(
            .load(session: 1, media: .local(localPath: path), startSecs: 0, autoplay: true),
        )

        #expect(rig.manager.isPlayRequested)
    }

    @Test func `a paused load from idle stays paused`() throws {
        let rig = makeEngineRig()

        _ = try rig.manager.perform(
            .load(session: 1, media: .local(localPath: rig.installAudio()), startSecs: 0, autoplay: false),
        )

        #expect(!rig.manager.isPlayRequested)
    }

    // MARK: - Audio focus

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
