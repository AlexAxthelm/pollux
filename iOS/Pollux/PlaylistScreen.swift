import App
import SwiftUI

/// Where a playlist page is pushed to. Just the id: the page reads everything else live, so a
/// row's numbers changing does not change where it points.
struct PlaylistDestination: Hashable {
    let id: String
}

/// An episode opened from a playlist row. It is shown through its show (`PlaylistEpisodeScreen`),
/// and played from the playlist and by the route the row was reached by, as the row's own play
/// control does.
struct PlaylistEpisodeDestination: Hashable {
    let playlistId: String
    let routeJson: String
    let subscriptionId: String
    let episodeId: String
    let showTitle: String
}

/// A playlist's page: a header with its numbers and a play control, then its episodes.
///
/// The core resolves the whole playlist when the page opens, so it knows how many episodes there
/// are straight away, and sends their rows in batches (ADR-0058). The page draws one row for every
/// episode, and a placeholder of the same height for each one whose row has not arrived, so nothing
/// moves as they fill in (US-0241). A placeholder that scrolls into view asks for its rows.
struct PlaylistScreen: View {
    @ObservedObject var core: Core
    @Environment(\.themeColors) private var themeColors
    let playlistId: String
    @Environment(\.dismiss) private var dismiss

    /// How far past a placeholder that comes into view the page asks for rows. The core reads a
    /// batch at a time, so this only needs to reach the batch that holds them.
    private static let askAhead: UInt32 = 20

    private var detail: PlaylistDetailView {
        core.view.playlistDetail
    }

    /// The core's page, only once it is this playlist's (the page is a single slot, so for an
    /// instant after another playlist was open it can still hold that one).
    private var isOpenHere: Bool {
        detail.playlistId == playlistId
    }

    private var listed: PlaylistSummary? {
        core.view.library.playlists.first { $0.id == playlistId }
    }

    private var title: String {
        isOpenHere ? detail.title : (listed?.name ?? "")
    }

    private var notice: String? {
        guard let notice = core.view.library.playlistNotice, notice.playlistId == playlistId else {
            return nil
        }
        return notice.message
    }

    var body: some View {
        VStack(spacing: 0) {
            header
            if let notice {
                NoticeBanner(message: notice)
            }
            // A playlist's settings are written when its editor saves, which can be from this page.
            SettingsSaveNotice(core: core)
            Divider()
            content
        }
        .background(themeColors.background)
        .navigationTitle(title)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            // Convenience playlists are built by the app: not edited or deleted.
            if let listed, !listed.system, listed.readable {
                ToolbarItem(placement: .primaryAction) {
                    PlaylistOptionsMenu(core: core, playlistId: playlistId)
                }
            }
        }
        // Gone from the library once the delete has landed: leave the page.
        .onChange(of: listed == nil) { _, gone in
            if gone {
                dismiss()
            }
        }
        .navigationDestination(for: PlaylistEpisodeDestination.self) { destination in
            PlaylistEpisodeScreen(core: core, destination: destination)
        }
        .onAppear {
            // Opening a page that is already open refreshes it, so this is safe when the screen
            // appears again after one pushed above it is popped.
            core.update(.openPlaylist(playlistId: playlistId))
        }
    }

    // MARK: - Header

    private var header: some View {
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 4) {
                Text(title)
                    .font(.headline)
                    .foregroundStyle(themeColors.text)
                    .lineLimit(2)
                summaryText
            }
            Spacer(minLength: 0)
            playControl
        }
        .padding()
    }

    /// The numbers, or a placeholder of the same size until they are known.
    @ViewBuilder private var summaryText: some View {
        if isOpenHere, let stats = detail.stats {
            Text(PlaylistFormatting.summaryLine(stats))
                .font(.caption)
                .foregroundStyle(themeColors.secondaryText)
        } else {
            Text(PlaylistFormatting.placeholderLine)
                .font(.caption)
                .redacted(reason: .placeholder)
                .accessibilityHidden(true)
        }
    }

    /// The playlist's own play control: it starts the playlist at its first episode, or, when it
    /// is the playlist playing, pauses and resumes it (ADR-0029).
    private var playControl: some View {
        let active = isOpenHere && detail.isActive
        let playing = active && detail.isPlaying
        return Button {
            if active {
                core.update(.togglePlay)
            } else {
                core.update(.playFromPlaylist(playlistId: playlistId, episodeId: nil, routeJson: nil))
            }
        } label: {
            Image(systemName: playing ? "pause.circle.fill" : "play.circle.fill")
                .font(.system(size: 40))
        }
        .buttonStyle(.borderless)
        .disabled(!PlaylistFormatting.canPlay(
            isOpenHere: isOpenHere, isActive: detail.isActive,
            isReady: detail.status == .ready, total: detail.total,
        ))
        .accessibilityLabel(playing ? "Pause" : (active ? "Resume" : "Play playlist"))
    }

    // MARK: - Content

    @ViewBuilder private var content: some View {
        if !isOpenHere || detail.status == .loading || detail.status == .closed {
            ProgressView()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else if detail.status == .failed {
            VStack(spacing: 12) {
                Text(detail.message ?? "This playlist could not be loaded")
                    .foregroundStyle(themeColors.error)
                Button("Try again") {
                    core.update(.openPlaylist(playlistId: playlistId))
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else if detail.total == 0 {
            Text("This playlist is empty")
                .foregroundStyle(themeColors.secondaryText)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            rows
        }
    }

    private var rows: some View {
        let loaded = Dictionary(detail.rows.map { (Int($0.index), $0) }, uniquingKeysWith: { _, last in last })
        return List {
            ForEach(0 ..< Int(detail.total), id: \.self) { index in
                if let row = loaded[index] {
                    NavigationLink(value: PlaylistEpisodeDestination(
                        playlistId: playlistId, routeJson: row.routeJson,
                        subscriptionId: row.subscriptionId, episodeId: row.episodeId,
                        showTitle: row.showTitle,
                    )) {
                        PlaylistEpisodeRow(
                            row: row,
                            isCurrent: row.isCurrent,
                            isPlaying: detail.isPlaying && row.isCurrent,
                            onPlay: { play(row) },
                        )
                    }
                    .listRowBackground(rowBackground(for: row))
                } else {
                    PlaylistRowPlaceholder()
                        .listRowBackground(themeColors.secondaryBackground)
                        .onAppear {
                            core.update(.playlistRowsNeeded(
                                from: UInt32(index), to: UInt32(index) + Self.askAhead,
                            ))
                        }
                }
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
    }

    private func rowBackground(for row: PlaylistRowView) -> Color {
        row.isCurrent
            ? themeColors.accent.opacity(0.12)
            : themeColors.secondaryBackground
    }

    /// The play button on a row: the episode playing from this playlist pauses and resumes;
    /// any other row starts that episode, by the route the row was reached by, so that with
    /// Deduplicate off the right copy starts.
    private func play(_ row: PlaylistRowView) {
        if row.isCurrent, detail.isActive {
            core.update(.togglePlay)
        } else {
            core.update(.playFromPlaylist(
                playlistId: playlistId, episodeId: row.episodeId, routeJson: row.routeJson,
            ))
        }
    }
}

/// One episode in a playlist page. Slim, like the row it shows: the art, the title, the show it
/// is from, and the date, duration and status, with a play control. The download actions live on
/// the episode's own page, opened by tapping the row.
struct PlaylistEpisodeRow: View {
    @Environment(\.themeColors) private var themeColors
    let row: PlaylistRowView
    /// This episode is the one playing from this playlist (playing or paused).
    let isCurrent: Bool
    let isPlaying: Bool
    /// Starts or pauses the episode. `nil` for a row that is not playable (the editor's preview).
    let onPlay: (() -> Void)?

    var body: some View {
        HStack(alignment: .center, spacing: 12) {
            ArtworkView(urlString: row.artworkUrl, size: 56)
            VStack(alignment: .leading, spacing: 3) {
                Text(row.title)
                    .font(.subheadline)
                    .fontWeight(.semibold)
                    .foregroundStyle(themeColors.text)
                    .lineLimit(2)
                Text(row.showTitle)
                    .font(.caption)
                    .foregroundStyle(themeColors.secondaryText)
                    .lineLimit(1)
                statusLine
            }
            Spacer(minLength: 8)
            if let onPlay {
                Button(action: onPlay) {
                    Image(systemName: isPlaying ? "pause.circle.fill" : "play.circle.fill")
                        .font(.title2)
                }
                .buttonStyle(.borderless)
                .accessibilityLabel(isPlaying ? "Pause" : "Play")
            }
        }
        .padding(.vertical, 4)
        .accessibilityElement(children: .contain)
        .accessibilityValue(isCurrent ? "Now playing" : "")
    }

    /// Date and duration, with what has happened to the episode ahead of them: a glyph for its
    /// download, or a progress bar while it downloads, and how far in it is.
    @ViewBuilder private var statusLine: some View {
        if row.downloadStatus == .downloading {
            downloadingLine
        } else {
            HStack(spacing: 4) {
                if let glyph = downloadGlyph {
                    Image(systemName: glyph.icon)
                        .font(.caption)
                        .foregroundStyle(glyph.tint)
                        .accessibilityLabel(glyph.label)
                }
                if let played = playedGlyph {
                    Image(systemName: played.icon)
                        .font(.caption)
                        .foregroundStyle(themeColors.secondaryText)
                        .accessibilityLabel(played.label)
                }
                Text(metaText)
                    .font(.caption)
                    .lineLimit(1)
                    .foregroundStyle(themeColors.secondaryText)
            }
        }
    }

    private var metaText: String {
        if row.downloadStatus == .failed, let error = row.downloadError {
            return error
        }
        var parts = [EpisodeFormatting.metaLine(pubDate: row.pubDate, durationSecs: row.durationSecs)]
        parts.append(positionText)
        return parts.compactMap(\.self).joined(separator: " · ")
    }

    /// How far in an episode that has been started is.
    private var positionText: String? {
        guard row.playbackStatus == .inProgress,
              let position = EpisodeFormatting.formatDuration(row.playbackPositionSecs)
        else {
            return nil
        }
        return "at \(position)"
    }

    @ViewBuilder private var downloadingLine: some View {
        let progress = EpisodeFormatting.downloadProgress(
            received: row.downloadReceivedBytes, total: row.downloadTotalBytes,
        )
        if let progress, let fraction = progress.fraction {
            ProgressView(value: fraction)
                .accessibilityLabel("Downloading \(Int(fraction * 100)) percent")
        } else {
            HStack(spacing: 6) {
                ProgressView()
                Text(progress?.label ?? "Downloading…")
                    .font(.caption)
                    .foregroundStyle(themeColors.secondaryText)
            }
        }
    }

    private var downloadGlyph: DownloadGlyph? {
        switch row.downloadStatus {
        case .downloaded:
            DownloadGlyph(icon: "arrow.down.circle.fill", tint: themeColors.secondaryText, label: "Downloaded")
        case .queued:
            DownloadGlyph(icon: "clock", tint: themeColors.secondaryText, label: "Queued for download")
        case .failed:
            DownloadGlyph(icon: "exclamationmark.triangle.fill", tint: themeColors.error, label: "Download failed")
        case .removedFromFeed:
            DownloadGlyph(icon: "xmark.circle", tint: themeColors.secondaryText, label: "Removed from feed")
        case .notDownloaded, .downloading:
            nil
        }
    }

    private var playedGlyph: (icon: String, label: String)? {
        switch row.playbackStatus {
        case .played: ("checkmark.circle.fill", "Played")
        case .inProgress: ("pause.circle", "In progress")
        case .unplayed: nil
        }
    }
}

/// The inline download-status glyph on a playlist row.
private struct DownloadGlyph {
    let icon: String
    let tint: Color
    let label: String
}

/// The place of a row whose episode has not been read yet: the same height as a real row, drawn
/// redacted, so the list is the right length from the start and nothing shifts as rows arrive.
struct PlaylistRowPlaceholder: View {
    @Environment(\.themeColors) private var themeColors

    var body: some View {
        HStack(alignment: .center, spacing: 12) {
            RoundedRectangle(cornerRadius: 8)
                .fill(themeColors.secondaryText.opacity(0.15))
                .frame(width: 56, height: 56)
            VStack(alignment: .leading, spacing: 3) {
                Text("Episode title placeholder")
                    .font(.subheadline)
                    .fontWeight(.semibold)
                Text("Show title")
                    .font(.caption)
                Text("Aug 29, 2026 · 45m")
                    .font(.caption)
            }
            .redacted(reason: .placeholder)
            Spacer(minLength: 8)
        }
        .padding(.vertical, 4)
        .accessibilityHidden(true)
    }
}
