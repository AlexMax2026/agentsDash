import SwiftUI

// The two examples use their own colors even when the window changes appearance.
private func previewColor(_ rgb: Int) -> Color {
    Color(red: Double(rgb >> 16) / 255, green: Double((rgb >> 8) & 255) / 255, blue: Double(rgb & 255) / 255)
}

struct PreviewWallpaper: View {
    let dark: Bool

    var body: some View {
        Canvas { context, size in
            let colors = dark
                ? [[0x104450, 0x385B87, 0x7863AE], [0x31A6A0, 0x3C67AE, 0x7663CC],
                   [0x116578, 0x253F82, 0x564695], [0x103951, 0x192C57, 0x322656]]
                : [[0xA7E7E0, 0xC9DBFC, 0xF9CBD6], [0x7DD3DF, 0xA4C0FF, 0xDFA7EC],
                   [0x53B9C8, 0x7C9BE3, 0xC488E6], [0x67BBCB, 0x627EC1, 0x8D77C9]]
            let curves: [[CGFloat]] = [[0, 0, 0, 400, 0, 0], [57, 123, -25, 199, 141, 14],
                                       [42, 139, 146, 233, -30, 77], [142, 90, 157, 229, 15, 112]]
            context.scaleBy(x: size.width / 400, y: size.height / 160)
            for (stops, points) in zip(colors, curves) {
                var path = Path()
                path.move(to: CGPoint(x: 0, y: points[0]))
                path.addCurve(to: CGPoint(x: 400, y: points[5]), control1: CGPoint(x: points[1], y: points[2]),
                              control2: CGPoint(x: points[3], y: points[4]))
                path.addLine(to: CGPoint(x: 400, y: 160))
                path.addLine(to: CGPoint(x: 0, y: 160))
                path.closeSubpath()
                context.fill(path, with: .linearGradient(Gradient(colors: stops.map(previewColor)),
                                                        startPoint: .zero, endPoint: CGPoint(x: 400, y: 48)))
            }
        }.clipShape(RoundedRectangle(cornerRadius: 7)).accessibilityHidden(true)
    }
}

struct AppearanceChoice: View {
    let mode: String
    let selected: Bool
    let action: () -> Void
    @Environment(\.settingsHeight) private var height
    private var dark: Bool { mode == "Dark" }

    var body: some View {
        Button(action: action) {
            VStack(spacing: 0) {
                PreviewWallpaper(dark: dark)
                    .frame(height: min(242, max(112, height * 0.26)))
                    .overlay {
                        dashboard.aspectRatio(224 / 117, contentMode: .fit)
                            .frame(maxWidth: min(372, max(172, height * 0.4)))
                            .clipShape(RoundedRectangle(cornerRadius: 8))
                            .shadow(color: .black.opacity(0.25), radius: 9, y: 5)
                    }
                HStack(spacing: 8) {
                    Image(systemName: dark ? "moon" : "sun.max")
                    Text(mode).fontWeight(.medium)
                    Spacer()
                    Image(systemName: selected ? "checkmark.circle.fill" : "circle")
                        .font(.system(size: 17)).foregroundStyle(selected ? aqua : secondaryInk)
                }.padding(.horizontal, 8).padding(.top, height < 560 ? 7 : 10).padding(.bottom, 5)
            }.padding(5)
                .background(selected ? aqua.opacity(0.055) : secondaryInk.opacity(0.05), in: RoundedRectangle(cornerRadius: 11))
                .overlay(RoundedRectangle(cornerRadius: 11).stroke(selected ? aqua : line, lineWidth: selected ? 2 : 1))
                .contentShape(Rectangle())
        }.buttonStyle(.plain).accessibilityLabel(mode).accessibilityAddTraits(selected ? .isSelected : [])
    }

    private var dashboard: some View {
        Canvas { context, size in
            context.scaleBy(x: size.width / 224, y: size.height / 117)
            let accent = previewColor(dark ? 0x58E2CB : 0x169787)
            let blue = previewColor(dark ? 0x8FB9FF : 0x508ADD), lilac = previewColor(dark ? 0xC5A0FF : 0x9560CE)
            let orange = previewColor(dark ? 0xFFA56A : 0xE58543)
            let ink = previewColor(dark ? 0xCCD1DB : 0x525969), bar = previewColor(dark ? 0x30313A : 0xEDEDF4)
            func fill(_ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat, _ color: Color, radius: CGFloat = 0) {
                context.fill(Path(roundedRect: CGRect(x: x, y: y, width: w, height: h), cornerRadius: radius), with: .color(color))
            }
            fill(0, 0, 224, 117, previewColor(dark ? 0x1C1D24 : 0xFAFAFD))
            fill(0, 0, 44, 117, previewColor(dark ? 0x26282F : 0xE6E9F0))
            for (i, color) in [Color.red, .yellow, .green].enumerated() {
                fill(6 + 6 * CGFloat(i), 5, 4, 4, color, radius: 2)
            }
            var y: CGFloat = 15
            for page in Page.allCases {
                if page.group != nil { fill(6, y, 13, 1, ink); y += 7.5 }
                if page == .overview { fill(3, y - 3, 38, 7, accent.opacity(0.2), radius: 2) }
                fill(6, y - 2, 4, 4, ink, radius: 1)
                fill(14, y - 1, min(CGFloat(page.title.count * 2), 23), 2, page == .overview ? accent : ink)
                y += 7.5
            }
            fill(44, 0, 180, 14, bar)
            fill(44, 109, 180, 8, bar)
            fill(51, 6, 21, 3, ink)
            fill(84, 3, 47, 8, ink.opacity(0.18), radius: 2)
            fill(85, 4, 21, 6, ink, radius: 2)
            fill(44, 74, 180, 1, bar)
            fill(156, 26, 1, 83, bar)
            for (i, color) in [accent, blue, lilac, orange].enumerated() {
                let x = 52 + CGFloat(i * 44)
                fill(x, 18, 4, 4, color, radius: 2)
                fill(x + 7, 19, 21, 2, ink)
            }
            var graph = Path()
            graph.move(to: CGPoint(x: 53, y: 66))
            for (i, y) in [61, 63, 52, 54, 47, 52, 43, 46, 40, 42, 33].enumerated() {
                graph.addLine(to: CGPoint(x: 61 + 8 * i, y: y))
            }
            context.stroke(graph, with: .color(accent), lineWidth: 1.7)
            for (start, end, color) in [(-90.0, 66.0, accent), (74, 178, lilac), (186, 264, orange)] {
                var arc = Path()
                arc.addArc(center: CGPoint(x: 190, y: 51), radius: 13, startAngle: .degrees(start), endAngle: .degrees(end), clockwise: false)
                context.stroke(arc, with: .color(color), lineWidth: 6)
            }
            for (i, value) in [10, 13, 8, 17, 12, 16, 22, 14, 19].enumerated() {
                let x = CGFloat(i * 5), h = CGFloat(value)
                fill(52 + x, 105 - h, 3, h, blue)
                fill(167 + x, 105 - h, 3, h, lilac)
            }
            for (i, color) in [lilac, orange, accent].enumerated() {
                fill(111, 84 + CGFloat(7 * i), [36, 22, 30][i], 4, color, radius: 2)
            }
        }.accessibilityHidden(true)
    }
}

struct IslandPreview: View {
    let scene: IslandState.Scene
    let opens: Bool
    @Environment(\.colorScheme) private var scheme
    private let bars: [CGFloat] = [6, 9, 5, 11, 8, 14, 12, 7, 9, 4, 8, 10, 13, 8]

    private var reading: String {
        switch scene {
        case .agents: "578K tok/min"
        case .day: "648M · 24h"
        case .mac: "CPU 34%"
        }
    }

    private func chart(_ count: Int, power: Bool = false) -> some View {
        Canvas { context, size in
            let step = size.width / CGFloat(count)
            let stacked = scene == .day || (scene == .agents && opens)
            for i in 0..<count {
                let value = bars[(i + (power ? 4 : 0)) % bars.count]
                let h = value * size.height / 14
                let base = stacked ? h * (i.isMultiple(of: 3) ? 0.45 : 0.68) : h
                let x = step * CGFloat(i), w = step - (step < 5 ? 1 : 2)
                let tone = power ? 0xE6A3E8 : stacked ? 0xFF8549 : 0x58E2CB
                context.fill(Path(CGRect(x: x, y: size.height - base, width: w, height: base)), with: .color(previewColor(tone)))
                if stacked {
                    let top = CGRect(x: x, y: size.height - h, width: w, height: h - base)
                    context.fill(Path(top), with: .color(previewColor(scene == .day ? 0x65E9A8 : 0x1EC9FF)))
                }
            }
        }
    }

    var body: some View {
        PreviewWallpaper(dark: scheme == .dark).frame(height: 152)
            .overlay(alignment: .top) {
                VStack(spacing: 6) {
                    HStack(spacing: 5) {
                        if opens {
                            Image(systemName: "hand.raised.fill").foregroundStyle(previewColor(0xFFD066))
                            Text("2 · " + scene.label)
                            Spacer()
                        } else { Text(reading) }
                        Circle().fill(Color(white: 0.11)).frame(width: 10, height: 10).padding(.horizontal, 20)
                        if opens {
                            Spacer()
                            Text(scene == .mac ? "34% · 20 W" : reading)
                        } else {
                            chart(scene == .day ? 24 : 20).frame(width: 64, height: 18)
                        }
                    }.frame(height: 31)
                    if opens {
                        HStack(spacing: 14) {
                            chart(scene == .day ? 24 : scene == .mac ? 30 : 60)
                            if scene == .mac { chart(30, power: true) }
                        }.frame(height: 54)
                        Text(scene == .mac ? "GPU 12% · 29 GB RAM · 64 °C" : scene.detail)
                            .font(.system(size: 11)).foregroundStyle(previewColor(0xC2C2CC))
                    }
                }.foregroundStyle(.white).font(.system(size: 12, weight: .semibold)).padding(.horizontal, opens ? 20 : 12)
                    .frame(width: opens ? 376 : nil, height: opens ? 127 : 31)
                    .background(.black, in: RoundedRectangle(cornerRadius: opens ? 40 : 16))
                    .padding(.top, 10)
            }.accessibilityLabel("Dynamic Island preview")
    }
}
