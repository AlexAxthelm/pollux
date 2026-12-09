import App
import SwiftUI

struct ContentView: View {
    @ObservedObject var core: Core
    @Binding var path: NavigationPath
    @Environment(\.themeColors) private var themeColors
    @State private var feedUrl = ""
    @State private var isSubscribing = false
    private var trimmedFeedUrl: String {
        feedUrl.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    /// Dispatches a refresh of every feed and holds the pull-to-refresh spinner until
    /// the core reports the queue has drained.
    private func refreshAll() async {
        core.update(.refreshAll)
        await Polling.waitWhileBusy { core.view.library.refreshing }
    }

    private static let playlistsSectionId = "playlists"

    /// The library: the playlists (the convenience ones among them), then the shows. Each
    /// section's header stays at the top while its rows scroll beneath, and tapping it scrolls
    /// back to the start of that section (`library`).
    private var libraryList: some View {
        ScrollViewReader { proxy in
            List {
                Section {
                    if core.view.library.playlistsError != nil {
                        playlistsFailedRow
                            .listRowBackground(themeColors.secondaryBackground)
                    }
                    ForEach(core.view.library.playlists, id: \.id) { playlist in
                        playlistRow(playlist)
                            .listRowBackground(themeColors.secondaryBackground)
                    }
                } header: {
                    HStack {
                        sectionHeader("Playlists", id: Self.playlistsSectionId, proxy: proxy)
                        Button {
                            core.update(.newPlaylist)
                        } label: {
                            Image(systemName: "plus")
                        }
                        .buttonStyle(.borderless)
                        .accessibilityLabel("New playlist")
                    }
                }
                Section {
                    if core.view.library.subscriptions.isEmpty {
                        Text("No podcasts yet. Add your first podcast with the field below.")
                            .foregroundStyle(themeColors.secondaryText)
                            .listRowBackground(themeColors.secondaryBackground)
                    }
                    ForEach(core.view.library.subscriptions, id: \.id) { sub in
                        NavigationLink(value: sub) {
                            SubscriptionRow(subscription: sub)
                        }
                        .listRowBackground(themeColors.secondaryBackground)
                    }
                } header: {
                    sectionHeader("Shows", id: "shows", proxy: proxy)
                }
            }
            .listStyle(.plain)
            .scrollContentBackground(.hidden)
            .refreshable { await refreshAll() }
        }
    }

    /// The saved playlists could not be read: say so (the convenience ones above do not depend on
    /// it), and let the listener try again.
    private var playlistsFailedRow: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text("Your saved playlists could not be loaded")
                .font(.subheadline)
                .foregroundStyle(themeColors.error)
            Button("Try again") { core.update(.retryPlaylistsLoad) }
                .buttonStyle(.borderless)
        }
        .accessibilityElement(children: .combine)
    }

    /// A playlist row. One this version cannot read is shown but not opened.
    @ViewBuilder private func playlistRow(_ playlist: PlaylistSummary) -> some View {
        if playlist.readable {
            NavigationLink(value: PlaylistDestination(id: playlist.id)) {
                PlaylistRow(playlist: playlist)
            }
        } else {
            PlaylistRow(playlist: playlist)
        }
    }

    private func sectionHeader(_ title: String, id: String, proxy: ScrollViewProxy) -> some View {
        Button {
            withAnimation { proxy.scrollTo(id, anchor: .top) }
        } label: {
            Text(title)
                .font(.subheadline)
                .fontWeight(.semibold)
                .foregroundStyle(themeColors.secondaryText)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .buttonStyle(.plain)
        .id(id)
        .accessibilityAddTraits(.isHeader)
    }

    var body: some View {
        NavigationStack(path: $path) {
            VStack(spacing: 0) {
                SettingsSaveNotice(core: core)
                Group {
                    if core.view.library.loading {
                        ProgressView()
                    } else {
                        libraryList
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)

                if let error = core.view.library.error {
                    Text(error)
                        .foregroundStyle(themeColors.error)
                        .font(.caption)
                        .padding(.horizontal)
                }

                HStack {
                    TextField("Feed URL", text: $feedUrl)
                        .textFieldStyle(.roundedBorder)
                        .autocorrectionDisabled()
                        .textInputAutocapitalization(.never)
                    Button("Add") {
                        isSubscribing = true
                        core.update(.fetchFeed(trimmedFeedUrl))
                    }
                    .disabled(trimmedFeedUrl.isEmpty || core.view.library.loading)
                }
                .padding()
            }
            .background(themeColors.background)
            .navigationTitle("Library")
            .toolbar {
                ToolbarItemGroup(placement: .primaryAction) {
                    Button {
                        core.update(.refreshAll)
                    } label: {
                        if core.view.library.refreshing {
                            ProgressView()
                        } else {
                            Label("Refresh all", systemImage: "arrow.clockwise")
                        }
                    }
                    .disabled(core.view.library.subscriptions.isEmpty || core.view.library.refreshing)
                    .accessibilityLabel(core.view.library.refreshing ? "Refreshing" : "Refresh all")
                    NavigationLink {
                        SettingsScreen(core: core)
                    } label: {
                        Label("Settings", systemImage: "gearshape")
                    }
                }
            }
            .navigationDestination(for: SubscriptionSummary.self) { sub in
                SubscriptionDetailScreen(core: core, subscription: sub)
            }
            .navigationDestination(for: PlaylistDestination.self) { destination in
                PlaylistScreen(core: core, playlistId: destination.id)
            }
            // The playlist editor: open for as long as the core holds a draft. A swipe down
            // that is allowed (no changes) discards it.
            .sheet(isPresented: Binding(
                get: { core.view.playlistEditor != nil },
                set: { shown in
                    if !shown {
                        core.update(.discardPlaylistDraft)
                    }
                },
            )) {
                if let editor = core.view.playlistEditor {
                    PlaylistEditorScreen(core: core, editor: editor)
                        .environment(\.themeColors, themeColors)
                        .tint(themeColors.accent)
                }
            }
            // The library is on screen (and again when a screen pushed above it is popped): the
            // core counts the playlist rows. A refresh that finishes while it is shown can have
            // changed what they hold, so that asks again too (ADR-0058).
            .onAppear { core.update(.libraryShown) }
            .onChange(of: core.view.library.refreshing) { _, isRefreshing in
                if !isRefreshing {
                    core.update(.libraryShown)
                }
            }
            // Back at the library, no playlist page is open: stop keeping one up to date.
            .onChange(of: path.count) { _, count in
                if count == 0 {
                    core.update(.closePlaylist)
                }
            }
            .onChange(of: core.view.library.loading) { _, isLoading in
                // Keep the typed URL until a subscribe actually succeeds, so a
                // failed attempt can be corrected instead of retyped.
                switch SubscribeFlow.outcome(
                    isSubscribing: isSubscribing,
                    isLoading: isLoading,
                    error: core.view.library.error,
                ) {
                case .pending:
                    break
                case .succeeded:
                    isSubscribing = false
                    feedUrl = ""
                case .failed:
                    isSubscribing = false
                }
            }
        }
    }
}

#Preview {
    ContentView(core: Core(), path: .constant(NavigationPath()))
}
