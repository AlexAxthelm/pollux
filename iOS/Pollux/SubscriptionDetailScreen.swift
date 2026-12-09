import App
import SwiftUI

/// The subscription details page: the episode list for one feed. Data flows the
/// same way as the subscribe flow — selecting a subscription dispatches an Event,
/// the core runs `ListEpisodesBySubscription`, and the result comes back through
/// `core.view.subscriptionDetail`. The sort menu is a real feature (pure core
/// logic); the playback/download controls in each row are placeholders.
struct SubscriptionDetailScreen: View {
    @ObservedObject var core: Core
    @Environment(\.themeColors) private var themeColors
    let subscription: SubscriptionSummary

    private var detail: SubscriptionDetailView {
        core.view.subscriptionDetail
    }

    var body: some View {
        VStack(spacing: 0) {
            header
            // The Sort menu on this page writes the show's Episode order.
            SettingsSaveNotice(core: core)
            Divider()
            content
        }
        .background(themeColors.background)
        .navigationTitle(liveSummary.title)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItemGroup(placement: .primaryAction) {
                sortMenu
                NavigationLink {
                    SubscriptionSettingsScreen(core: core, subscription: liveSummary)
                } label: {
                    Label("Podcast settings", systemImage: "gearshape")
                }
            }
        }
        .navigationDestination(for: EpisodeSummary.self) { episode in
            EpisodeDetailView(core: core, episode: episode, feedTitle: liveSummary.title)
        }
        .task(id: subscription.id) {
            core.update(.selectSubscription(subscription.id))
        }
    }

    /// Dispatches a refresh and holds the pull-to-refresh spinner until the core reports
    /// the feed is no longer queued or in flight. The core owns the work (and any
    /// serial queue ordering), so this only observes it.
    private func refresh() async {
        core.update(.refreshSubscription(subscription.id))
        await Polling.waitWhileBusy { detail.refreshing }
    }

    /// The live library row for this feed. `subscription` is a snapshot from when the
    /// screen was pushed (only its id is stable), so everything a refresh can change —
    /// title, artwork, the failure line — is read from here instead.
    private var liveSummary: SubscriptionSummary {
        core.view.library.subscriptions.first { $0.id == subscription.id } ?? subscription
    }

    private var header: some View {
        HStack(spacing: 12) {
            ArtworkView(urlString: liveSummary.artworkUrl, size: 72)
            VStack(alignment: .leading, spacing: 4) {
                Text(liveSummary.title)
                    .font(.headline)
                    .foregroundStyle(themeColors.text)
                    .lineLimit(2)
                Text(episodeCountText)
                    .font(.caption)
                    .foregroundStyle(themeColors.secondaryText)
                if let refreshError = liveSummary.refreshError {
                    Label("Couldn't refresh: \(refreshError)", systemImage: "exclamationmark.triangle")
                        .font(.caption)
                        .foregroundStyle(themeColors.warning)
                        .lineLimit(2)
                }
            }
            Spacer(minLength: 0)
        }
        .padding()
    }

    @ViewBuilder private var content: some View {
        if detail.loading {
            centered { ProgressView() }
        } else if let error = detail.error {
            centered {
                Text(error)
                    .foregroundStyle(themeColors.error)
                    .font(.callout)
                    .multilineTextAlignment(.center)
                    .padding()
            }
        } else if detail.episodes.isEmpty {
            centered {
                Text("No episodes")
                    .foregroundStyle(themeColors.secondaryText)
            }
        } else {
            VStack(spacing: 0) {
                // The list may be out of date because reloading it after a refresh failed.
                // A banner, not an error screen: the rows are still valid.
                if let listNotice = detail.listNotice {
                    NoticeBanner(message: listNotice)
                }
                // The list spans every episode, so show a notice for any of them.
                if let notice = detail.downloadNotice {
                    NoticeBanner(message: notice.message)
                }
                List(detail.episodes, id: \.id) { episode in
                    NavigationLink(value: episode) {
                        EpisodeRow(
                            episode: episode,
                            onPlay: { core.update(.playEpisode($0)) },
                            onDownload: { core.update(.downloadEpisode($0)) },
                            onDeleteDownload: { core.update(.deleteDownload($0)) },
                            onCancelDownload: { core.update(.cancelDownload($0)) },
                        )
                    }
                    // Spec default: short swipe-right → Download / Delete. This is the
                    // one actionable swipe today (flag / mark-played have no engine yet);
                    // it becomes user-configurable when Settings lands.
                    .swipeActions(edge: .leading, allowsFullSwipe: fullSwipeAllowed(episode)) {
                        downloadSwipeButton(for: episode)
                    }
                    .listRowBackground(themeColors.background)
                }
                .listStyle(.plain)
                .scrollContentBackground(.hidden)
                .refreshable { await refresh() }
            }
        }
    }

    /// Leading-swipe download action, mirroring the row's menu: Download when absent,
    /// Retry after a failure, Delete when stored, Cancel while queued or downloading,
    /// and nothing once removed from the feed.
    @ViewBuilder private func downloadSwipeButton(for episode: EpisodeSummary) -> some View {
        switch episode.downloadStatus {
        case .notDownloaded:
            Button { core.update(.downloadEpisode(episode.id)) } label: {
                Label("Download", systemImage: "arrow.down.circle")
            }
            .tint(themeColors.accent)
        case .failed:
            Button { core.update(.downloadEpisode(episode.id)) } label: {
                Label("Retry", systemImage: "arrow.clockwise.circle")
            }
            .tint(themeColors.warning)
        case .downloaded:
            Button(role: .destructive) { core.update(.deleteDownload(episode.id)) } label: {
                Label("Delete", systemImage: "trash")
            }
        case .queued, .downloading:
            Button(role: .destructive) { core.update(.cancelDownload(episode.id)) } label: {
                Label {
                    Text("Cancel\nDownload")
                } icon: {
                    Image(systemName: "xmark.circle")
                }
            }
        case .removedFromFeed:
            EmptyView()
        }
    }

    /// Full-swipe commits the action without tapping. Allowed for downloading (safe,
    /// re-downloadable) but not for deleting, so a stray long swipe can't wipe a file.
    private func fullSwipeAllowed(_ episode: EpisodeSummary) -> Bool {
        switch episode.downloadStatus {
        case .notDownloaded, .failed: true
        default: false
        }
    }

    private var sortMenu: some View {
        Menu {
            Picker("Sort", selection: sortBinding) {
                ForEach(EpisodeOrderRow.orders, id: \.self) { order in
                    Text(EpisodeOrderRow.name(of: order)).tag(order)
                }
            }
        } label: {
            Label("Sort", systemImage: "arrow.up.arrow.down")
        }
        .disabled(detail.episodes.isEmpty)
    }

    private var sortBinding: Binding<EpisodeSortOrder> {
        Binding(
            get: { detail.sortOrder },
            set: { core.update(.setEpisodeSort($0)) },
        )
    }

    private var episodeCountText: String {
        let count = detail.episodes.count
        return count == 1 ? "1 episode" : "\(count) episodes"
    }

    private func centered(@ViewBuilder _ body: () -> some View) -> some View {
        body()
            .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}
