import ActivityKit
import SwiftUI
import WidgetKit

@main
struct IslandWidgets: WidgetBundle {
    var body: some Widget { IslandWidget() }
}

struct IslandWidget: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: IslandAttributes.self) { context in
            let view = IslandView(scene: context.state.scene, stale: context.isStale)
            HStack(spacing: 10) {
                view.head
                view.trailing
                view.aside
            }.padding(12)
        } dynamicIsland: { context in
            let view = IslandView(scene: context.state.scene, stale: context.isStale)
            return DynamicIsland {
                DynamicIslandExpandedRegion(.leading) {
                    view.head.frame(height: IslandSize.head).padding(.leading, 5)
                }
                DynamicIslandExpandedRegion(.trailing) {
                    view.aside.frame(height: IslandSize.head).padding(.trailing, 5)
                }
                DynamicIslandExpandedRegion(.bottom) {
                    view.detail.frame(width: IslandSize.width, height: IslandSize.detail, alignment: .top)
                }
            } compactLeading: {
                view.leading.padding(.leading, 2)
            } compactTrailing: {
                view.trailing.padding(.trailing, 2)
            } minimal: {
                view.minimal
            }
            .widgetURL(URL(string: "agentsdash://" + context.state.scene.destination))
        }
    }
}

// The opened island takes the size of its content, so a fixed one keeps it still.
enum IslandSize {
    static let width: CGFloat = 344, head: CGFloat = 22, detail: CGFloat = 76
}

@MainActor
struct IslandView {
    let scene: IslandScene
    let stale: Bool

    @ViewBuilder private var alert: some View {
        HStack(spacing: 4) {
            Mark(.hand, color: .islandGold)
            Text("\(scene.needs)").foregroundStyle(Color.islandGold)
        }
    }

    @ViewBuilder var leading: some View {
        Group {
            if stale {
                Small("Offline")
            } else if scene.needs > 0 {
                alert
            } else {
                switch scene {
                case .mac(let mac): Text("CPU \(mac.cpu)%")
                case .agents(let agents):
                    if agents.mood == .done && !agents.day {
                        Text("Ready").foregroundStyle(Color.islandAqua)
                    } else if let trend = agents.trend {
                        Text(trend.amount + (agents.day ? " 24h" : " tok/min"))
                    } else {
                        Small(agents.mood == .paused ? "Paused" : "Reading")
                    }
                }
            }
        }.modifier(IslandText())
    }

    @ViewBuilder private func bars(small: Bool) -> some View {
        let width: CGFloat = small ? 20 : 64
        let height: CGFloat = small ? 14 : 18
        let tint = small && scene.needs > 0 ? Color.islandGold : .islandAqua
        if stale {
            Small("—")
        } else {
            switch scene {
            case .mac(let mac):
                mac.cpuBars(count: small ? 6 : 20, width: width, height: height, color: tint)
            case .agents(let agents):
                if let trend = agents.trend {
                    let series = trend.series.map { row in
                        (agents.day && !(small && scene.needs > 0) ? Color(rgb: row.rgb) : tint, row.bars)
                    }
                    IslandBars(series: series, count: agents.day ? (small ? 8 : 24) : (small ? 6 : 20),
                               width: width, height: height)
                } else {
                    Mark(agents.mood)
                }
            }
        }
    }

    var trailing: some View { bars(small: false) }
    var minimal: some View { bars(small: true) }

    var head: some View {
        HStack(spacing: 5) {
            if stale {
                Small("Offline")
            } else {
                if scene.needs > 0 { alert }
                switch scene {
                case .mac(let mac):
                    Text("CPU").foregroundStyle(Color.islandAqua)
                    Text("\(mac.cpu)%").font(.system(size: 16, weight: .semibold))
                    Small("1h")
                case .agents(let agents):
                    if agents.mood == .paused {
                        Small("Paused")
                    } else if agents.day {
                        Text("24h").foregroundStyle(Color.islandAqua)
                        if agents.needs == 0 { Small("Tokens / hour") }
                    } else {
                        Text("Live").foregroundStyle(Color.islandAqua)
                        Small(agents.trend?.behind ?? "1h")
                        switch agents.mood {
                        case .working: Small("\(agents.working) working")
                        case .idle: Small("Idle")
                        case .done: Small("Ready")
                        case .needs: Small(agents.needs == 1 ? "needs you" : "need you")
                        case .paused, .reading: EmptyView()
                        }
                    }
                }
            }
        }.modifier(IslandText())
    }

    var aside: some View {
        HStack(alignment: .firstTextBaseline, spacing: 5) {
            if !stale {
                switch scene {
                case .mac(let mac):
                    Text("Power").foregroundStyle(Color(rgb: 0xE6A3E8))
                    Text(mac.watts.map { "\($0) W" } ?? "—").font(.system(size: 16, weight: .semibold))
                case .agents(let agents):
                    if let trend = agents.trend {
                        Text(trend.amount).font(.system(size: 16, weight: .semibold))
                        Small(agents.day ? "tokens" : "tok/min")
                    }
                }
            }
        }.modifier(IslandText())
    }

    @ViewBuilder var detail: some View {
        Group {
            if stale {
                Message("agentsDash is not answering.", "Open it to see your agents.")
            } else {
                switch scene {
                case .mac(let mac): MacDetail(mac: mac)
                case .agents(let agents): AgentsDetail(agents: agents)
                }
            }
        }.modifier(IslandText())
    }
}

// Rolling digits and faded text cost the system more per update than a plain change.
struct IslandText: ViewModifier {
    func body(content: Content) -> some View {
        content.font(.system(size: 12, weight: .semibold, design: .rounded)).monospacedDigit().lineLimit(1)
            .foregroundStyle(Color.islandInk).contentTransition(.identity)
    }
}
