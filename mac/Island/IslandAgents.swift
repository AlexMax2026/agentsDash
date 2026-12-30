import SwiftUI

struct AgentsDetail: View {
    let agents: AgentsScene

    var body: some View {
        if agents.mood == .paused {
            Message("Collector stopped", "Start it in the menu bar.")
        } else if let trend = agents.trend {
            if trend.series.isEmpty {
                Message(agents.day ? "No tokens in the last 24 hours" : "No tokens in the last hour", "")
            } else {
                VStack(spacing: 6) {
                    IslandBars(series: trend.series.map { (Color(rgb: $0.rgb), $0.bars) },
                               count: agents.day ? 24 : 60, width: 336, height: 54)
                    HStack(spacing: 6) {
                        ForEach(trend.series.indices, id: \.self) { i in
                            let row = trend.series[i]
                            if i > 0 { Spacer(minLength: 0) }
                            HStack(spacing: 3) {
                                Circle().fill(Color(rgb: row.rgb)).frame(width: 6, height: 6)
                                Text(row.name).foregroundStyle(Color.islandDim).truncationMode(.tail)
                                Text(row.amount).fixedSize()
                            }.font(.system(size: 11, weight: .medium))
                        }
                    }.frame(width: 324)
                }
            }
        } else {
            Message("Waiting for usage", "")
        }
    }
}
