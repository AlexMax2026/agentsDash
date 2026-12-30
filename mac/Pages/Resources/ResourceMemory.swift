import SwiftUI

struct ResourceMemory: View {
    @ObservedObject var store: ResourceStore
    let snapshot: ResourceSnapshot
    let filter: (String, String) -> Void
    @State private var showDetails = false
    @Environment(\.dashboardWidth) private var width
    @Environment(\.dashboardHeight) private var height
    @State private var ranking = ResourceProjection<Int, [Entry]>()
    private var compact: Bool { height <= 820 }

    private struct Entry {
        let name: String
        let mb: Int
        let clickable: Bool
        let sections: [(Color, Double)]
    }

    private func entries() -> [Entry] {
        ranking.value(store.dataVersion) {
            snapshot.ranks.prefix(12).map { rank in
                let rows = snapshot.rows.filter { $0.name == rank.name || $0.tool == rank.name }
                var sections = ResourceKind.allCases.map { kind in
                    (kind.tint, Double(rows.filter { $0.kind == kind }.reduce(0) { $0 + $1.mb }))
                }
                sections.append((mauve, Double(max(0, rank.mb - rows.reduce(0) { $0 + $1.mb }))))
                return Entry(name: rank.name, mb: rank.mb, clickable: !rows.isEmpty, sections: sections)
            }
        }
    }

    private func amount(_ kind: ResourceKind) -> Int {
        snapshot.rows.filter { $0.kind == kind }.reduce(0) { $0 + $1.mb }
    }
    private var used: Int? {
        guard let total = snapshot.total, let free = snapshot.available else { return nil }
        return max(0, total - free)
    }
    private var parts: [(Color, Double)] {
        var items = ResourceKind.allCases.map { ($0.tint, Double(amount($0))) }
        if let used { items.append((mauve, Double(used - snapshot.rows.reduce(0) { $0 + $1.mb }))) }
        if let free = snapshot.available { items.append((highlight, Double(free))) }
        return items
    }

    private var totals: some View {
        HStack(spacing: 5) {
            Button { filter("Ready", "") } label: {
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    Text(resourceSize(amount(.ready))).font(.system(size: width <= 1110 ? 19 : 21, weight: .semibold))
                    Text("ready").font(.system(size: 12))
                }.foregroundStyle(aqua)
            }.buttonStyle(.plain)
            Spacer()
            Button { showDetails = true } label: {
                Label("\(resourceSize(used)) / \(resourceSize(snapshot.total))", systemImage: "info.circle")
                    .hintLabel()
            }.buttonStyle(.plain).help("Memory in use").popover(isPresented: $showDetails) {
                VStack(alignment: .leading, spacing: 10) {
                    Text("Memory in process groups").font(.headline)
                    ForEach(ResourceKind.allCases, id: \.self) { kind in
                        Button {
                            filter(kind.label, "")
                            showDetails = false
                        } label: {
                            HStack {
                                Text(kind.groupTitle).foregroundStyle(kind.tint)
                                Spacer()
                                Text(resourceSize(amount(kind)))
                            }.contentShape(Rectangle())
                        }.buttonStyle(.plain)
                    }
                    Hairline()
                    Pair(name: "Available", value: resourceSize(snapshot.available))
                    Pair(name: "Total", value: resourceSize(snapshot.total))
                    Note(text: "Processes can share memory. Their combined estimates may exceed memory in use.")
                }.padding(16).frame(width: 295)
            }
        }
    }

    var body: some View {
        VStack(spacing: 0) {
            VStack(spacing: 7) {
                totals.lineLimit(1).minimumScaleFactor(0.94)
                PartsBar(parts: parts).frame(height: 12)
            }.padding(.horizontal, 19).frame(height: compact ? 72 : 76)
            Hairline()
            HStack {
                Text("Top memory users").font(.system(size: 15, weight: .semibold))
                Spacer(minLength: 4)
                ResourceTextButton(title: "Login items") {
                    let url = URL(string: "x-apple.systempreferences:com.apple.LoginItems-Settings.extension")!
                    if !NSWorkspace.shared.open(url) {
                        store.issue = "Open System Settings → General → Login Items & Extensions to review startup apps."
                    }
                }
            }.padding(.horizontal, 19).frame(height: height <= 650 ? 38 : 44)
            let ranks = entries()
            if ranks.isEmpty {
                Note(text: "Process memory is unavailable.").padding(.horizontal, 19)
                Spacer()
            } else {
                GeometryReader { geo in
                    let minimum: CGFloat = height <= 650 ? 31 : compact ? 33 : 39
                    let step = max(minimum, min(compact ? 52 : 58, (geo.size.height - (height <= 650 ? 0 : 8)) / 12))
                    ScrollView {
                        VStack(spacing: 0) {
                            ForEach(ranks.indices, id: \.self) { index in
                                row(ranks[index], number: index + 1, maximum: max(1, ranks[0].mb))
                                    .frame(height: step)
                            }
                        }
                    }
                }.frame(maxHeight: (compact ? 52 : 58) * 12 + 8)
                Text("Top 12 · Includes protected groups").font(.system(size: 11)).foregroundStyle(secondaryInk)
                    .frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 19)
                    .frame(height: height <= 650 ? 28 : compact ? 30 : 43)
            }
        }.frame(maxHeight: .infinity, alignment: .top)
    }

    @ViewBuilder private func row(_ entry: Entry, number: Int, maximum: Int) -> some View {
        let label = HStack(spacing: width <= 1110 ? 6 : 9) {
            Text(String(number)).font(.system(size: 11)).foregroundStyle(secondaryInk).frame(width: 20, alignment: .trailing)
            VStack(spacing: compact ? 4 : 7) {
                HStack {
                    Text(entry.name).lineLimit(1)
                    Spacer(minLength: 4)
                    Text(resourceSize(entry.mb)).monospacedDigit().fontWeight(.semibold).fixedSize()
                }
                GeometryReader { bar in
                    PartsBar(parts: entry.sections, floor: 0)
                        .frame(width: bar.size.width * CGFloat(entry.mb) / CGFloat(maximum))
                }.frame(height: 5).background(secondaryInk.opacity(0.10), in: RoundedRectangle(cornerRadius: 2))
            }
        }.padding(.horizontal, 19).contentShape(Rectangle())
        if entry.clickable {
            Button { filter("All", entry.name) } label: { label }.buttonStyle(.plain).help("Filter by \(entry.name)")
        } else {
            label.help(entry.name)
        }
    }
}
