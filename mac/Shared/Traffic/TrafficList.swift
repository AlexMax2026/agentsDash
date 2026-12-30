import SwiftUI

struct GatewayFields: Equatable {
    var model = "", session = ""
}

struct TrafficList: View {
    @ObservedObject var m: AppState
    @Environment(\.dashboardHeight) private var height
    @Environment(\.dashboardWidth) private var width
    var day = false
    // Requests that the calendar counts for this day, including those whose details have expired.
    var recorded = 0
    // Shown in place of the list, which keeps its loaded rows and position meanwhile.
    var replacement: AnyView?
    @State private var page: (filter: FlowFilter, value: FlowPage)?
    @State private var dayPage: FlowSnapshot<FlowPage>?
    @State private var selected: Flow?
    @State private var offset = 0
    private var period: String { m.view.networkPeriod }
    @State private var failed = false
    var filter: FlowFilter {
        let scope = m.query
        if day {
            return FlowFilter(
                app: scope.app, model: scope.model, project: scope.project, search: scope.search,
                start: m.chosen.ms, end: m.chosen.days(1).ms, offset: offset)
        }
        let start =
            period == "Today" ? m.captured.midnight.ms : period == "7 days" ? m.captured.midnight.days(-6).ms : 0
        return FlowFilter(
            app: scope.app, model: m.gatewayFields.model, session: m.gatewayFields.session,
            search: scope.search, start: start, offset: offset)
    }
    private func emptyReason(_ key: FlowFilter) -> (title: String, icon: String, note: String, reset: Bool) {
        let filtered = !key.app.isEmpty || !key.model.isEmpty || !key.search.isEmpty || !key.project.isEmpty || !key.session.isEmpty
        if day {
            let expired = m.hub.map { key.start < m.captured.ms - $0.config.days * 86_400_000 } ?? false
            // Search and project filters only see retained details, so their totals cannot establish expiry.
            if expired, recorded > 0, key.search.isEmpty, key.project.isEmpty {
                return (
                    "Request details of this day have expired", "clock",
                    "Its recorded totals stay in the calendar above.", false)
            }
            if filtered {
                return (
                    "No matching gateway requests", "globe",
                    expired ? "Try a more recent day." : "Try another day or clear the current filters.", !expired)
            }
            return (
                "No gateway traffic recorded on this day", "globe",
                "Only agents started with a launch command from Capture & approvals go through the gateway.", false)
        }
        if filtered {
            return ("No matching gateway requests", "globe", "Try a different search or clear the filters.", true)
        }
        if m.hub?.config.enabled == false {
            return ("Gateway is off", "globe", "Enable the gateway in Capture & approvals to start recording requests.", false)
        }
        if m.hub?.state != "Listening" {
            return ("No recorded requests", "globe", "Start the collector to resume gateway monitoring.", false)
        }
        return (
            "Waiting for gateway traffic", "globe",
            "Use a launch command from Capture & approvals. Live connections appear under Sockets.", false)
    }
    var body: some View {
        if let replacement {
            replacement
        } else {
            let key = filter
            let visible = day
                ? (dayPage?.filter == key ? dayPage?.value : nil)
                : (page?.filter == key ? page?.value : nil)
            VStack(alignment: .leading, spacing: 0) {
                HStack {
                    Caption(
                        name: day ? fullDay(m.chosen) : "Provider connections", icon: "arrow.up.arrow.down",
                        count: day && visible?.count == 0 ? nil : visible?.count)
                    if let state = m.hub?.state { Tag(title: state, color: state == "Listening" ? aqua : secondaryInk) }
                    Spacer()
                    if day {
                        DayStepper(m: m)
                    } else {
                        Text("Retained requests only").hintLabel()
                    }
                    Button("Capture & approvals") { m.showCapture() }.buttonStyle(GlassCommand())
                }.bar()
                Hairline()
                if let p = visible, p.count > 0 {
                    HStack(spacing: 0) {
                        stat("Sent", shortBytes(p.sent), aqua)
                        Hairline(vertical: true)
                        stat("Received", shortBytes(p.received), peach)
                        Hairline(vertical: true)
                        stat("Sites", number(p.hosts), primaryInk)
                        Hairline(vertical: true)
                        stat("Peer IPs", number(p.ips), primaryInk)
                        Hairline(vertical: true)
                        stat("With session", "\(p.linked) / \(p.count)", primaryInk)
                    }.frame(height: height <= 820 ? 54 : 68)
                        .help("TCP payload · includes HTTP and TLS overhead")
                    Hairline()
                }
                if failed {
                    Text("Could not load gateway traffic.").foregroundStyle(danger).padding()
                } else if let p = visible {
                    if p.records.isEmpty {
                        let reason = emptyReason(key)
                        VStack(alignment: .leading, spacing: 10) {
                            Label(reason.title, systemImage: reason.icon).font(.headline)
                            Note(text: reason.note)
                            if reason.reset {
                                Button("Clear filters") {
                                    m.draftSearch = ""
                                    m.clearFilters()
                                }.buttonStyle(GlassCommand())
                            }
                        }.padding(20)
                    } else {
                        LazyVStack(spacing: 0, pinnedViews: [.sectionHeaders]) {
                            Section {
                                ForEach(p.records) { f in
                                    Button { selected = f } label: { row(f) }.buttonStyle(.plain)
                                }
                            } header: {
                                if !day { headings }
                            }
                        }
                    }
                    if p.count > 60 {
                        HStack {
                            Spacer()
                            Button("Previous") { offset -= 60 }.disabled(offset == 0)
                            Text("\(offset+1) – \(min(p.count,offset+60)) of \(p.count)")
                            Button("Next") { offset += 60 }.disabled(offset + 60 >= p.count)
                            Spacer()
                        }.padding(12)
                    }
                } else {
                    ProgressView().padding()
                }
            }
            .sheet(item: $selected) { flow in
                FlowDetail(f: flow) {
                    selected = nil
                    m.detail = Trace(app: flow.app, thread: flow.session, anchor: .number(flow.event))
                }
            }
            .task(id: key) {
                do { try await Task.sleep(for: .milliseconds(160)) } catch { return }
                await load()
            }
            .onChange(of: [key.app, key.project, key.model, key.session, key.search, period]) { _, _ in
                offset = 0
            }
            .onReceive(m.refreshed.$date.dropFirst()) { _ in Task { await load() } }
        }
    }
    func load() async {
        let key = filter
        do {
            let result: FlowPage
            if day {
                let snapshot = try await FlowSnapshot<FlowPage>.fetch(key, previous: dayPage)
                guard !Task.isCancelled, filter == key else { return }
                if dayPage?.filter != key || dayPage?.revision != snapshot.revision { dayPage = snapshot }
                result = snapshot.value
            } else {
                result = try await Bridge.traffic.hub(FlowPage.self, "flows", JSONEncoder().encode(key))
            }
            guard !Task.isCancelled, filter == key else { return }
            if result.count <= offset && offset > 0 {
                offset = 0
                return
            }
            if !day && (page?.filter != key || page?.value != result) { page = (key, result) }
            failed = false
        } catch { if !Task.isCancelled && filter == key { failed = true } }
    }
    func stat(_ name: String, _ value: String, _ color: Color) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(name).hintLabel()
            Text(value).font(.system(size: height <= 820 ? 18 : 20, weight: .semibold)).monospacedDigit().foregroundStyle(color)
        }.padding(.horizontal, 19).frame(maxWidth: .infinity, alignment: .leading)
    }
    // Same five proportional tracks as the gateway table, after margins, gaps and disclosure.
    private var unit: CGFloat { (width - 38 - 5 * 14 - 12) / 5.15 }
    private var headings: some View {
        HStack(spacing: 14) {
            Text("Agent / Time").frame(width: unit * 0.8, alignment: .leading)
            Text("Host / IP").frame(width: unit * 1.1, alignment: .leading)
            Text("Model / Session").frame(width: unit * 1.7, alignment: .leading)
            Text("Sent / Received").frame(width: unit * 0.75, alignment: .trailing)
            Text("Status").frame(width: unit * 0.8, alignment: .trailing)
            Color.clear.frame(width: 12)
        }.hintLabel().padding(.horizontal, 19).frame(height: 32).background(pane)
            .overlay(alignment: .bottom) { Hairline() }
    }

    func row(_ f: Flow) -> some View {
        HStack(spacing: 14) {
            VStack(alignment: .leading, spacing: height <= 820 ? 3 : 5) {
                Text(agentName(f.app)).bold()
                Text(clockTime(f.ts)).hintLabel()
            }.frame(width: unit * 0.8, alignment: .leading)
            VStack(alignment: .leading, spacing: height <= 820 ? 3 : 5) {
                Text(f.host).fontWeight(.medium)
                Text(f.ip.isEmpty ? "No connection" : "\(f.ip)  ·  \(String(f.port))").hintLabel()
            }.frame(width: unit * 1.1, alignment: .leading)
            VStack(alignment: .leading, spacing: height <= 820 ? 3 : 5) {
                ModelName(id: f.model)
                Text(
                    f.session.isEmpty
                        ? (f.run.isEmpty ? "Unmatched" : "Launch  " + String(f.run.prefix(10)))
                        : (f.link.hasPrefix("Inferred") ? "≈ " : "") + f.session
                )
                .hintLabel().truncationMode(.middle)
            }.frame(width: unit * 1.7, alignment: .leading)
            VStack(alignment: .trailing, spacing: height <= 820 ? 3 : 5) {
                Text("↑ " + shortBytes(f.sent)).foregroundStyle(aqua)
                Text("↓ " + shortBytes(f.received)).foregroundStyle(peach)
            }.frame(width: unit * 0.75, alignment: .trailing).monospacedDigit()
            Tag(title: f.status, color: f.status == "Delivered" ? aqua : gold).frame(width: unit * 0.8, alignment: .trailing)
            Image(systemName: "chevron.right").foregroundStyle(secondaryInk).frame(width: 12)
        }.lineLimit(1).padding(.horizontal, 19).frame(height: height <= 820 ? 49 : 58).contentShape(Rectangle()).modifier(HoverRow())
    }
}
