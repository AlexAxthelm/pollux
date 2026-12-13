import Foundation
@testable import Pollux
import Testing

struct StorageRootTests {
    @Test func `is the application support directory`() throws {
        let root = try #require(StorageRoot.applicationSupport())
        let expected = try #require(
            FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first,
        )
        #expect(root == expected)
    }

    @Test func `downloaded files resolve under it`() throws {
        // Playback opens what downloads stored, so a stored (relative) path must resolve to the
        // same place whichever of them does the resolving.
        let root = try #require(StorageRoot.applicationSupport())
        let url = DownloadManager.absoluteURL(for: "Downloads/abc.mp3", root: root)
        #expect(url == root.appendingPathComponent("Downloads/abc.mp3"))
    }
}
