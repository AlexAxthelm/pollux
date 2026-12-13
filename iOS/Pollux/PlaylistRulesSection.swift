import App
import SwiftUI

/// The editor's **Rules** section: the stack of operations applied top to bottom, each with the
/// number of episodes left after it. Rows drag to reorder and remove; a row with values opens its
/// editor (`PlaylistRuleEditorScreen`); **Add filter** and **Add sort** add one at the bottom.
struct PlaylistRulesSection: View {
    @ObservedObject var core: Core
    let editor: PlaylistEditorView
    /// The rule being edited, owned by the screen: its editor is pushed there, not presented here.
    @Binding var editing: Int?
    @Environment(\.themeColors) private var themeColors

    var body: some View {
        Section {
            if let count = editor.sourcesCount {
                Text("Sources give \(episodeCount(count))")
                    .font(.caption)
                    .foregroundStyle(themeColors.secondaryText)
            }
            ForEach(Array(editor.rules.enumerated()), id: \.offset) { index, rule in
                row(index: index, rule: rule)
            }
            .onMove { from, destination in
                guard let index = from.first else { return }
                let target = index < destination ? destination - 1 : destination
                core.update(.movePlaylistRule(index: UInt32(index), to: UInt32(target)))
            }
            .onDelete { offsets in
                // From the bottom, so the places still to remove do not shift.
                for index in offsets.sorted(by: >) {
                    core.update(.removePlaylistRule(index: UInt32(index)))
                }
            }
            HStack {
                addMenu("Add filter", kinds: filterKinds)
                Spacer()
                addMenu("Add sort", kinds: [(.sortByAge, "By age"), (.sortBySource, "By source")])
            }
            .buttonStyle(.borderless)
        } header: {
            Text("Rules")
        } footer: {
            Text(
                "Rules apply top to bottom. With several sorts, the last one is the main order "
                    + "and the ones above it break ties.",
            )
        }
        .disabled(editor.saving)
        .listRowBackground(themeColors.secondaryBackground)
    }

    private var filterKinds: [(RuleKind, String)] {
        var kinds: [(RuleKind, String)] = [
            (.playbackStatus, "Playback status"),
            (.title, "Title"),
            (.firstN, "First N episodes"),
            (.nPerSource, "N per source"),
        ]
        if !editor.rules.contains(where: { $0.rule == .deduplicate }) {
            kinds.append((.deduplicate, "Remove duplicates"))
        }
        return kinds
    }

    private func addMenu(_ title: String, kinds: [(RuleKind, String)]) -> some View {
        Menu {
            ForEach(kinds, id: \.0) { kind, name in
                Button(name) {
                    let next = editor.rules.count
                    core.update(.addPlaylistRule(kind: kind))
                    if Self.hasValues(kind) {
                        editing = next
                    }
                }
            }
        } label: {
            Label(title, systemImage: "plus")
        }
    }

    private func row(index: Int, rule: EditorRuleView) -> some View {
        let content = VStack(alignment: .leading, spacing: 2) {
            Text(rule.summary)
            Text(rule.count.map { "→ " + episodeCount(Int($0)) } ?? "→ …")
                .font(.caption)
                .foregroundStyle(themeColors.secondaryText)
        }
        .accessibilityElement(children: .combine)
        return Group {
            if Self.hasValues(rule.rule.kind) {
                Button { editing = index } label: {
                    HStack {
                        content
                        Spacer()
                        Image(systemName: "chevron.right")
                            .font(.caption)
                            .foregroundStyle(themeColors.secondaryText)
                    }
                }
                .foregroundStyle(themeColors.text)
            } else {
                content
            }
        }
    }

    /// Whether a rule of this kind has values to edit.
    static func hasValues(_ kind: RuleKind) -> Bool {
        kind != .deduplicate && kind != .sortBySource
    }
}

extension PlaylistRule {
    var kind: RuleKind {
        switch self {
        case .deduplicate: .deduplicate
        case .firstN: .firstN
        case .nPerSource: .nPerSource
        case .playbackStatus: .playbackStatus
        case .title: .title
        case .sortByAge: .sortByAge
        case .sortBySource: .sortBySource
        }
    }
}

/// "1 episode", "1949 episodes": the count as plain digits, as the library rows show it.
func episodeCount(_ count: some BinaryInteger) -> String {
    count == 1 ? "1 episode" : "\(count) episodes"
}
