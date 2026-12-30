import SwiftUI

struct CollectorBadge: View {
    @ObservedObject var m: AppState

    private var title: String {
        if m.host.lost { return "Monitoring stopped" }
        guard let collection = m.collection else { return "Connecting to the menu bar app…" }
        return collection.state == .running && m.calibrating ? "Collector indexing" : collection.title
    }
    private var warning: Bool {
        m.host.lost || m.collection?.state == .delayed || m.collection?.state == .failed
    }

    var body: some View {
        HStack(spacing: 7) {
            if warning {
                Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(gold)
            } else if m.busy || m.collection == nil {
                ProgressView().controlSize(.small)
            } else {
                Circle().fill(m.active ? aqua : secondaryInk).frame(width: 8, height: 8)
            }
            Text(title).fontWeight(.semibold).foregroundStyle(warning ? gold : primaryInk)
        }.fixedSize().accessibilityElement(children: .combine)
            .help(m.collection?.issue
                ?? "The collector runs in the menu bar app. It keeps indexing while this window is closed and stops when you quit.")
    }
}

struct CollectorControls: View {
    @ObservedObject var m: AppState

    var body: some View {
        HStack(spacing: 8) {
            if m.host.lost {
                action("Restart monitoring", "arrow.clockwise", gold) { m.host.restart() }
                    .help("Open the menu bar app again.")
            } else if m.active || m.collection?.state == .stopping {
                Button { m.control(.stop) } label: {
                    Label("Stop collector", systemImage: "stop.fill")
                }.buttonStyle(GlassCommand()).help("Stop indexing and disconnect the gateway.")
            } else if m.collection != nil {
                action("Start collector", "play.fill", aqua) { m.control(.start) }
                    .help("Index Codex, Claude Code and Antigravity logs locally and follow changes in the background.")
            }
        }.fixedSize().disabled(m.busy)
    }

    private func action(
        _ title: String, _ symbol: String, _ color: Color, perform: @escaping () -> Void
    ) -> some View {
        Button(action: perform) {
            Label(title, systemImage: symbol).fontWeight(.semibold)
                .foregroundStyle(ink(0x151722, 0xFFFFFF))
                .padding(.horizontal, 12).padding(.vertical, 5)
                .background(color, in: Capsule()).contentShape(Capsule())
        }.buttonStyle(.plain)
    }
}
