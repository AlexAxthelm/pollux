import App
import SwiftUI

/// The values of one rule in the editor's stack, pushed from its row. Every change is sent to the
/// core as the whole rule (`SetPlaylistRule`) and the screen shows what the core holds, so the
/// summary and the counts on the Rules section are the core's.
struct PlaylistRuleEditorScreen: View {
    @ObservedObject var core: Core
    let index: Int
    @Environment(\.themeColors) private var themeColors
    /// What is in the title field, kept here and sent as it changes (as the name field is).
    @State private var titleText: String

    init(core: Core, index: Int, rule: PlaylistRule) {
        self.core = core
        self.index = index
        if case let .title(text, _, _) = rule {
            _titleText = State(initialValue: text)
        } else {
            _titleText = State(initialValue: "")
        }
    }

    private var current: EditorRuleView? {
        guard let rules = core.view.playlistEditor?.rules, rules.indices.contains(index) else {
            return nil
        }
        return rules[index]
    }

    private func send(_ rule: PlaylistRule) {
        core.update(.setPlaylistRule(index: UInt32(index), rule: rule))
    }

    var body: some View {
        Form {
            if let current {
                values(of: current.rule)
                Section {
                    Text(current.summary)
                    Text(current.count.map { "→ " + episodeCount(Int($0)) } ?? "→ …")
                        .foregroundStyle(themeColors.secondaryText)
                }
                .listRowBackground(themeColors.secondaryBackground)
            }
        }
        .scrollContentBackground(.hidden)
        .background(themeColors.background)
        .navigationTitle("Rule")
        .navigationBarTitleDisplayMode(.inline)
    }

    @ViewBuilder private func values(of rule: PlaylistRule) -> some View {
        switch rule {
        case let .firstN(count, polarity):
            firstN(count, polarity)
        case let .nPerSource(count, direction, polarity):
            nPerSource(count, direction, polarity)
        case let .playbackStatus(statuses, polarity):
            playbackStatus(statuses, polarity)
        case let .title(_, caseSensitive, polarity):
            title(caseSensitive, polarity)
        case let .sortByAge(direction):
            sortByAge(direction)
        case .deduplicate, .sortBySource:
            EmptyView()
        }
    }

    private func firstN(_ count: UInt32, _ polarity: Polarity) -> some View {
        Section {
            polarityPicker(polarity) { send(.firstN(count: count, polarity: $0)) }
            countStepper("First", count) { send(.firstN(count: $0, polarity: polarity)) }
        }
        .listRowBackground(themeColors.secondaryBackground)
    }

    private func nPerSource(_ count: UInt32, _ direction: AgeEnd, _ polarity: Polarity) -> some View {
        Section {
            polarityPicker(polarity) { send(.nPerSource(count: count, direction: direction, polarity: $0)) }
            Picker("From", selection: Binding(
                get: { direction },
                set: { send(.nPerSource(count: count, direction: $0, polarity: polarity)) },
            )) {
                Text("Newest").tag(AgeEnd.newest)
                Text("Oldest").tag(AgeEnd.oldest)
            }
            countStepper("Per source", count) {
                send(.nPerSource(count: $0, direction: direction, polarity: polarity))
            }
        }
        .listRowBackground(themeColors.secondaryBackground)
    }

    @ViewBuilder private func playbackStatus(_ statuses: [PlaylistStatus], _ polarity: Polarity) -> some View {
        Section {
            polarityPicker(polarity) { send(.playbackStatus(statuses: statuses, polarity: $0)) }
        }
        .listRowBackground(themeColors.secondaryBackground)
        Section("Status") {
            ForEach([PlaylistStatus.notPlayed, .inProgress, .played], id: \.self) { status in
                Toggle(Self.name(of: status), isOn: Binding(
                    get: { statuses.contains(status) },
                    set: { checked in
                        let kept = statuses.filter { $0 != status }
                        send(.playbackStatus(statuses: checked ? kept + [status] : kept, polarity: polarity))
                    },
                ))
            }
        }
        .listRowBackground(themeColors.secondaryBackground)
    }

    private func title(_ caseSensitive: Bool, _ polarity: Polarity) -> some View {
        Section {
            polarityPicker(polarity) {
                send(.title(text: titleText, caseSensitive: caseSensitive, polarity: $0))
            }
            TextField("Title contains", text: $titleText)
                .autocorrectionDisabled()
                .onChange(of: titleText) { _, text in
                    send(.title(text: text, caseSensitive: caseSensitive, polarity: polarity))
                }
            Toggle("Match case", isOn: Binding(
                get: { caseSensitive },
                set: { send(.title(text: titleText, caseSensitive: $0, polarity: polarity)) },
            ))
        }
        .listRowBackground(themeColors.secondaryBackground)
    }

    private func sortByAge(_ direction: SortDirection) -> some View {
        Section {
            Picker("Order", selection: Binding(
                get: { direction },
                set: { send(.sortByAge(direction: $0)) },
            )) {
                Text("Newest first").tag(SortDirection.desc)
                Text("Oldest first").tag(SortDirection.asc)
            }
            .pickerStyle(.inline)
            .labelsHidden()
        }
        .listRowBackground(themeColors.secondaryBackground)
    }

    private func polarityPicker(_ polarity: Polarity, set: @escaping (Polarity) -> Void) -> some View {
        Picker("Kind", selection: Binding(get: { polarity }, set: set)) {
            Text("Include").tag(Polarity.include)
            Text("Exclude").tag(Polarity.exclude)
        }
        .pickerStyle(.segmented)
    }

    private func countStepper(_ label: String, _ count: UInt32, set: @escaping (UInt32) -> Void) -> some View {
        Stepper(value: Binding(get: { Int(count) }, set: { set(UInt32($0)) }), in: 1 ... 100_000) {
            Text("\(label): \(count)")
        }
    }

    private static func name(of status: PlaylistStatus) -> String {
        switch status {
        case .notPlayed: "Not played"
        case .inProgress: "In progress"
        case .played: "Played"
        }
    }
}
