import SwiftUI

struct GatewayHistory: View {
    private struct ReadKey: Hashable {
        let filter: FlowFilter
        let traffic: String?
        let revision: Int
    }

    @ObservedObject var m: AppState
    @State private var snapshot: FlowSnapshot<WireSeries>?
    @State private var failed = false
    var filter: FlowFilter {
        FlowFilter(
            app: m.query.app, model: m.query.model, project: m.query.project, search: m.query.search,
            start: m.start.ms, end: m.end.days(1).ms, edges: boundaries(m.start, m.end.days(1)),
            computer: m.query.computer)
    }
    var body: some View {
        let key = filter
        VStack(spacing: 0) {
            if failed {
                Text("Could not load measured traffic.").padding()
            } else if let snapshot, snapshot.filter == key, let edges = key.edges {
                ActivityCalendar(m: m, wire: snapshot.value, edges: edges)
                if let config = m.hub?.config {
                    Text(
                        "Request details are kept for \(countLabel(config.days, "day")) · "
                            + (key.project.isEmpty && key.search.isEmpty
                                ? "Daily totals stay · Empty days have no recorded traffic."
                                : "Project filters and search include only that retained period.")
                    )
                    .hintLabel().padding(.bottom, 12)
                }
                Hairline()
                let chosen = edges.dropLast().firstIndex(of: m.chosen.ms)
                let shared = (snapshot.value.computers?.count ?? 0) > 1
                if shared {
                    Note(text: "Requests are listed only on the computer that sent them.").padding(.vertical, 8)
                }
                if shared, let choice = key.computer, !choice.isEmpty, choice != Computer.this {
                    let owner = snapshot.value.computers?.first { $0.id == choice }?.name ?? "the selected computer"
                    HStack {
                        Caption(name: fullDay(m.chosen), icon: "arrow.up.arrow.down",
                                count: chosen.map { snapshot.value.counts[$0] })
                        Spacer()
                        DayStepper(m: m)
                    }.bar()
                    Blank(title: "Request details are on \(owner)",
                          reason: "Open this day on \(owner) to inspect individual requests.")
                } else {
                    TrafficList(m: m, day: true, recorded: chosen.map { snapshot.value.counts[$0] } ?? 0)
                        .id(m.chosen.ms)
                }
            } else {
                ProgressView().padding()
            }
        }
        // The stamp comes with the first refresh. Until then a read would only be the first of two.
        .task(id: ReadKey(filter: key, traffic: m.traffic, revision: m.revision)) {
            if m.traffic != nil { await fetch(key) }
        }
        .onReceive(m.refreshed.$date.dropFirst()) { _ in
            if m.traffic == nil || failed { Task { await fetch(filter) } }
        }
    }
    func fetch(_ key: FlowFilter) async {
        do {
            let incoming = try await FlowSnapshot<WireSeries>.fetch(key, previous: snapshot)
            guard filter == key && !Task.isCancelled else { return }
            let series = incoming.value
            let n = (key.edges?.count ?? 0) - 1
            guard n > 0, series.values.count == n, series.counts.count == n,
                series.charts.answers(key.edges ?? [], [.content]) else {
                failed = true
                return
            }
            guard m.keep(series.computers, asked: key.computer ?? "", scope: incoming.scope) else { return }
            m.refreshed.traffic = incoming.scope
            if snapshot?.filter != key || snapshot?.revision != incoming.revision { snapshot = incoming }
            failed = false
        } catch { if !Task.isCancelled && filter == key { failed = true } }
    }
}
