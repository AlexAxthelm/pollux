import App
import Foundation
@testable import Pollux
import Testing

// MARK: - Test doubles

/// A stub `URLProtocol` so download tests never touch the network. A test configures
/// the canned response (status, whether a Content-Length is advertised, body bytes,
/// and whether to stall mid-flight for cancellation), and the loader delivers it in
/// small chunks so byte-progress callbacks fire.
private final class MockURLProtocol: URLProtocol, @unchecked Sendable {
    struct Stub: Sendable {
        var statusCode = 200
        var advertiseContentLength = true
        var body = Data()
        /// Deliver the response + body but never finish, so the request stays in
        /// flight until the test cancels it.
        var stall = false
    }

    private static let lock = NSLock()
    private nonisolated(unsafe) static var stub = Stub()
    private nonisolated(unsafe) static var onStart: (@Sendable () -> Void)?

    static func configure(_ stub: Stub, onStart: (@Sendable () -> Void)? = nil) {
        lock.lock()
        defer { lock.unlock() }
        self.stub = stub
        self.onStart = onStart
    }

    override static func canInit(with _: URLRequest) -> Bool {
        true
    }

    override static func canonicalRequest(for request: URLRequest) -> URLRequest {
        request
    }

    override func startLoading() {
        Self.lock.lock()
        let stub = Self.stub
        let onStart = Self.onStart
        Self.lock.unlock()

        guard let url = request.url, let client else { return }
        var headers: [String: String] = [:]
        if stub.advertiseContentLength {
            headers["Content-Length"] = String(stub.body.count)
        }
        guard let response = HTTPURLResponse(
            url: url, statusCode: stub.statusCode, httpVersion: "HTTP/1.1", headerFields: headers,
        ) else { return }
        client.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)

        // Chunk the body so more than one write callback can fire.
        let chunkSize = 64
        var offset = 0
        while offset < stub.body.count {
            let end = min(offset + chunkSize, stub.body.count)
            client.urlProtocol(self, didLoad: stub.body.subdata(in: offset ..< end))
            offset = end
        }

        onStart?()
        if stub.stall {
            return
        }
        client.urlProtocolDidFinishLoading(self)
    }

    override func stopLoading() {}
}

/// Thread-safe collector for the `onProgress` callbacks, which arrive on the session's
/// delegate queue.
private final class ProgressRecorder: @unchecked Sendable {
    private let lock = NSLock()
    private var storage: [(received: UInt64, total: UInt64?)] = []

    func record(_ received: UInt64, _ total: UInt64?) {
        lock.lock()
        defer { lock.unlock() }
        storage.append((received, total))
    }

    var samples: [(received: UInt64, total: UInt64?)] {
        lock.lock()
        defer { lock.unlock() }
        return storage
    }
}

/// One-shot signal a test awaits to learn the stub has begun loading (so it can cancel
/// the request while it is genuinely in flight).
private final class StartSignal: @unchecked Sendable {
    private let lock = NSLock()
    private var continuation: CheckedContinuation<Void, Never>?
    private var fired = false

    func fire() {
        lock.lock()
        let waiter = continuation
        continuation = nil
        fired = true
        lock.unlock()
        waiter?.resume()
    }

    func wait() async {
        await withCheckedContinuation { continuation in
            lock.lock()
            if fired {
                lock.unlock()
                continuation.resume()
            } else {
                self.continuation = continuation
                lock.unlock()
            }
        }
    }
}

// MARK: - Helpers

private func makeTempRoot() -> URL {
    FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
}

private func makeManager(root: URL, reportInterval: TimeInterval = 0) throws -> DownloadManager {
    let configuration = URLSessionConfiguration.ephemeral
    configuration.protocolClasses = [MockURLProtocol.self]
    return try DownloadManager(
        storageRoot: root, sessionConfiguration: configuration, reportInterval: reportInterval,
    )
}

private let noProgress: @Sendable (UInt64, UInt64?) -> Void = { _, _ in }

/// The stored path a download for `episodeId`/`url` resolves to, derived from the
/// same helper the manager uses so tests don't hard-code the (digest-based) name.
private func downloadsRelativePath(episodeId: String, url: URL) -> String {
    "Downloads/" + DownloadManager.fileName(episodeId: episodeId, url: url)
}

// MARK: - Tests

@Suite("DownloadManager", .serialized)
struct DownloadManagerTests {
    @Test func `successful download stores the file and reports its size`() async throws {
        let root = makeTempRoot()
        let manager = try makeManager(root: root)
        let body = Data((0 ..< 300).map { UInt8($0 % 251) })
        MockURLProtocol.configure(.init(body: body))
        let url = try #require(URL(string: "https://example.com/a.mp3"))

        let result = await manager.perform(
            .download(episodeId: "ep-1", url: url.absoluteString), onProgress: noProgress,
        )

        let rel = downloadsRelativePath(episodeId: "ep-1", url: url)
        #expect(result == .completed(localPath: rel, sizeBytes: UInt64(body.count)))
        let stored = try Data(contentsOf: root.appendingPathComponent(rel))
        #expect(stored == body)
    }

    @Test func `non success status fails without leaving A file`() async throws {
        let root = makeTempRoot()
        let manager = try makeManager(root: root)
        MockURLProtocol.configure(.init(statusCode: 404, body: Data("not found".utf8)))
        let url = try #require(URL(string: "https://example.com/b.mp3"))

        let result = await manager.perform(
            .download(episodeId: "ep-2", url: url.absoluteString), onProgress: noProgress,
        )

        guard case let .error(message) = result else {
            Issue.record("expected .error, got \(result)")
            return
        }
        #expect(message.contains("404"))
        #expect(!FileManager.default.fileExists(
            atPath: root.appendingPathComponent(
                downloadsRelativePath(episodeId: "ep-2", url: url),
            ).path,
        ))
    }

    @Test func `cancelling an in flight download returns cancelled and leaves no file`() async throws {
        let root = makeTempRoot()
        let manager = try makeManager(root: root)
        let started = StartSignal()
        MockURLProtocol.configure(
            .init(advertiseContentLength: false, body: Data(count: 128), stall: true),
            onStart: { started.fire() },
        )
        let url = try #require(URL(string: "https://example.com/c.mp3"))

        let download = Task {
            await manager.perform(
                .download(episodeId: "ep-3", url: url.absoluteString),
                onProgress: noProgress,
            )
        }
        await started.wait()
        _ = await manager.perform(.cancel(episodeId: "ep-3"), onProgress: noProgress)

        let result = await download.value
        #expect(result == .cancelled)
        #expect(!FileManager.default.fileExists(
            atPath: root.appendingPathComponent(
                downloadsRelativePath(episodeId: "ep-3", url: url),
            ).path,
        ))
    }

    @Test func `deleting A stored file is idempotent`() async throws {
        let root = makeTempRoot()
        let manager = try makeManager(root: root)
        let relativePath = "Downloads/keep.mp3"
        let fileURL = root.appendingPathComponent(relativePath)
        try FileManager.default.createDirectory(
            at: fileURL.deletingLastPathComponent(), withIntermediateDirectories: true,
        )
        try Data("audio".utf8).write(to: fileURL)

        let first = await manager.perform(.delete(localPath: relativePath), onProgress: noProgress)
        #expect(first == .deleted)
        #expect(!FileManager.default.fileExists(atPath: fileURL.path))

        // Deleting the now-absent file still succeeds.
        let second = await manager.perform(.delete(localPath: relativePath), onProgress: noProgress)
        #expect(second == .deleted)
    }

    @Test func `progress is reported with monotonic bytes and the known total`() async throws {
        let root = makeTempRoot()
        let manager = try makeManager(root: root)
        let body = Data(count: 5000)
        MockURLProtocol.configure(.init(body: body))
        let recorder = ProgressRecorder()
        let url = try #require(URL(string: "https://example.com/p.mp3"))

        let result = await manager.perform(
            .download(episodeId: "ep-p", url: url.absoluteString),
        ) { @Sendable received, total in
            recorder.record(received, total)
        }

        let rel = downloadsRelativePath(episodeId: "ep-p", url: url)
        #expect(result == .completed(localPath: rel, sizeBytes: UInt64(body.count)))
        let samples = recorder.samples
        #expect(!samples.isEmpty)
        // Every report carries the advertised total, and received bytes never go backwards.
        #expect(samples.allSatisfy { $0.total == UInt64(body.count) })
        #expect(samples.map(\.received) == samples.map(\.received).sorted())
        #expect(samples.last?.received == UInt64(body.count))
    }

    @Test func `file name avoids collisions between similar ids`() throws {
        let url = try #require(URL(string: "https://example.com/a.mp3"))
        // Ids that a lossy char-replacement scheme would collapse to the same name.
        let first = DownloadManager.fileName(episodeId: "ep-1", url: url)
        let second = DownloadManager.fileName(episodeId: "ep_1", url: url)
        #expect(first != second, "distinct ids must map to distinct files")
        // Deterministic for the same id, and the extension is preserved.
        #expect(DownloadManager.fileName(episodeId: "ep-1", url: url) == first)
        #expect(first.hasSuffix(".mp3"))
    }

    @Test func `file name omits extension when the url has none`() throws {
        let url = try #require(URL(string: "https://example.com/audio"))
        let name = DownloadManager.fileName(episodeId: "ep-1", url: url)
        #expect(!name.contains("."), "no URL extension means no dotted suffix")
    }

    @Test func `unknown size progress is throttled`() async throws {
        let root = makeTempRoot()
        // A long interval means the time throttle should let at most the first report
        // through, no matter how many write callbacks a chunked body produces.
        let manager = try makeManager(root: root, reportInterval: 1000)
        // ~1600 chunks of 64 bytes: without throttling this would report constantly.
        MockURLProtocol.configure(.init(advertiseContentLength: false, body: Data(count: 100_000)))
        let recorder = ProgressRecorder()
        let url = try #require(URL(string: "https://example.com/u.mp3"))

        let result = await manager.perform(
            .download(episodeId: "ep-u", url: url.absoluteString),
        ) { @Sendable received, total in
            recorder.record(received, total)
        }

        let rel = downloadsRelativePath(episodeId: "ep-u", url: url)
        #expect(result == .completed(localPath: rel, sizeBytes: 100_000))
        let samples = recorder.samples
        // The throttle caps reporting at the single initial callback.
        #expect(samples.count <= 1)
        // Any report that did fire carries no total (the size was unknown).
        #expect(samples.allSatisfy { $0.total == nil })
    }
}
