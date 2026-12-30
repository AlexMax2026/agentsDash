import SwiftUI

extension AppState {
    private var pageComputers: [Computer] {
        switch page {
        case .overview: overview.report?.computers ?? []
        case .usage: limits.report?.computers ?? []
        case .monitor: live.report?.computers ?? []
        case .request, .fingerprints, .history, .model: computers
        case .annual, .network, .resources, .settings: []
        }
    }

    // The computer that the footer names beside this one. With several, the one that waits longest.
    var pagePeer: Computer? {
        let choice: String
        switch page {
        case .monitor, .usage, .overview: choice = ""
        case .history where isGateway: choice = query.computer
        default: choice = lastQuery?.computer ?? ""
        }
        let peers = pageComputers.filter { !$0.here && (choice.isEmpty || $0.id == choice) }
        let delayed = peers.filter { $0.state != "current" }
        return (delayed.isEmpty ? peers : delayed).min { ($0.updated ?? 0) < ($1.updated ?? 0) }
    }
}

struct ComputerLabel: View {
    @ObservedObject var m: AppState
    // Their reports do not publish through the state of the app.
    @ObservedObject var overview: OverviewStore
    @ObservedObject var limits: LimitsStore

    @ObservedObject private var live: LiveStore
    @ObservedObject private var refreshed: RefreshTime

    init(m: AppState, overview: OverviewStore, limits: LimitsStore) {
        self.m = m
        self.overview = overview
        self.limits = limits
        self.live = m.live
        self.refreshed = m.refreshed
    }

    var body: some View {
        if let scope = m.scope {
            ScopeLabel(scope: scope)
        } else if let peer = m.pagePeer {
            name(peer)
        } else if let hostname = m.host.state?.connection?.name {
            Label(hostname, systemImage: "desktopcomputer")
                .lineLimit(1).truncationMode(.middle).foregroundStyle(secondaryInk).help(hostname)
        }
    }

    private func name(_ peer: Computer) -> some View {
        let words = SessionFreshness(peer, now: Date())
        return Label {
            HStack(spacing: 0) {
                Text(peer.name).truncationMode(.tail)
                Text(" " + words.label).fixedSize()
            }
        } icon: {
            Image(systemName: "desktopcomputer")
        }.foregroundStyle(words.warning ? gold : secondaryInk).help(words.help)
    }
}

struct ScopeLabel: View {
    let scope: ReportScope

    var body: some View {
        let totals = scope.notes(.total).map(\.text).joined(separator: "\n")
        HStack(spacing: 8) {
            if !totals.isEmpty {
                Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(gold)
                    .help(totals).accessibilityLabel(totals)
            }
            Label(scope.label, systemImage: "desktopcomputer").truncationMode(.middle)
                .foregroundStyle(scope.isBehind ? gold : secondaryInk).help(scope.tip)
        }
    }
}

struct ScopeBanner: View {
    @ObservedObject var m: AppState
    // Their reports do not publish through the state of the app.
    @ObservedObject var overview: OverviewStore
    @ObservedObject var limits: LimitsStore
    @ObservedObject var refreshed: RefreshTime

    init(m: AppState) {
        self.m = m
        (overview, limits, refreshed) = (m.overview, m.limits, m.refreshed)
    }

    var body: some View {
        if let scope = m.scope {
            let notes = scope.notes(.page) + scope.notes(.list)
            ForEach(notes.indices, id: \.self) { row(notes[$0]) }
        }
    }

    @ViewBuilder private func row(_ note: ReportScope.Note) -> some View {
        let damaged = note.place == .page
        HStack {
            Image(systemName: damaged ? "exclamationmark.triangle.fill" : "info.circle")
                .foregroundStyle(damaged ? gold : secondaryInk).accessibilityHidden(true)
            Text(note.text).lineLimit(1).truncationMode(.tail).textSelection(.enabled).help(note.text)
                .foregroundStyle(damaged ? gold : secondaryInk)
            Spacer()
            if let settings = note.settings {
                Button("Open Settings") {
                    m.settingsRoute = SettingsRoute(settings == "sources" ? .sources : .computers)
                    m.navigate(.settings)
                }
                    .buttonStyle(GlassCommand()).fixedSize()
            }
        }.bar(34)
        Hairline()
    }
}

struct SessionFreshness {
    let label, help: String
    let warning: Bool

    init(_ peer: Computer, now: Date) {
        warning = peer.state != "current"
        if peer.state == "current" {
            label = "up to date"
            help = "\(peer.name) has shared its latest history."
        } else if peer.state == "behind", let time = peer.updated {
            label = "through " + ago(now.ms - time)
            help = "\(peer.name) last shared its history at \(stamp(time)). You can still use the saved copy."
        } else {
            label = "incomplete"
            help = "The history from \(peer.name) is incomplete."
        }
    }
}
