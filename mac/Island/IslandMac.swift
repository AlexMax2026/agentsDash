import SwiftUI

extension MacScene {
    func cpuBars(count: Int, width: CGFloat, height: CGFloat, color: Color = .islandAqua) -> IslandBars {
        IslandBars(series: [(color, total)], count: count, width: width, height: height,
                   ceiling: 100 * (total.count / count))
    }
}

struct MacDetail: View {
    let mac: MacScene

    var body: some View {
        VStack(spacing: 6) {
            HStack(spacing: 14) {
                mac.cpuBars(count: 30, width: 162, height: 54)
                IslandBars(series: [(Color(rgb: 0xE6A3E8), mac.power)], count: 30, width: 162, height: 54)
            }
            HStack(spacing: 6) {
                Small((mac.gpu.map { "GPU \($0)% · " } ?? "") + mac.memory + " RAM")
                Spacer(minLength: 0)
                Small((mac.temperature.map { "\($0) °C · " } ?? "") + "↓ " + mac.download)
            }.frame(width: 324)
        }
    }
}
