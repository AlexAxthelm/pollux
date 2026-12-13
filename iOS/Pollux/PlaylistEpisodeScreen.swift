import App
import SwiftUI

/// An episode opened from a playlist row. The episode page works on the episodes of the show
/// that is open (its play and download controls look the episode up there), so this opens the
/// show and shows the episode once the show's list has loaded.
struct PlaylistEpisodeScreen: View {
    @ObservedObject var core: Core
    @Environment(\.themeColors) private var themeColors
    let destination: PlaylistEpisodeDestination

    private var detail: SubscriptionDetailView {
        core.view.subscriptionDetail
    }

    private var episode: EpisodeSummary? {
        guard detail.subscriptionId == destination.subscriptionId else { return nil }
        return detail.episodes.first { $0.id == destination.episodeId }
    }

    var body: some View {
        Group {
            if let episode {
                EpisodeDetailView(
                    core: core, episode: episode, feedTitle: destination.showTitle,
                    playAction: {
                        core.update(.playFromPlaylist(
                            playlistId: destination.playlistId,
                            episodeId: destination.episodeId,
                            routeJson: destination.routeJson,
                        ))
                    },
                )
            } else if detail.subscriptionId == destination.subscriptionId, !detail.loading {
                if let error = detail.error {
                    // The read failed, which is not the same as the episode being gone.
                    VStack(spacing: 12) {
                        Text(error)
                            .font(.callout)
                            .foregroundStyle(themeColors.error)
                            .multilineTextAlignment(.center)
                        // Selecting the show again reloads it when its last load failed.
                        Button("Try again") {
                            core.update(.selectSubscription(destination.subscriptionId))
                        }
                    }
                    .padding()
                } else {
                    Text("This episode is no longer available")
                        .foregroundStyle(themeColors.secondaryText)
                }
            } else {
                ProgressView()
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(themeColors.background)
        .task(id: destination.subscriptionId) {
            core.update(.selectSubscription(destination.subscriptionId))
        }
    }
}
