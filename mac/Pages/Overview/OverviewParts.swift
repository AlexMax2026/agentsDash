import SwiftUI

struct PageLink: View {
    let title: String
    let page: Page
    let open: () -> Void

    var body: some View {
        Button(action: open) {
            HStack(spacing: 5) {
                Text(title).font(.system(size: 14, weight: .semibold))
                Image(systemName: "arrow.up.right").font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(secondaryInk)
            }.fixedSize().padding(.horizontal, 6).frame(height: 24).modifier(ToolFill()).contentShape(Rectangle())
        }.buttonStyle(.plain).padding(.leading, -6).help("Open " + page.title)
            .accessibilityLabel("Open " + page.title)
    }
}

struct OverviewLegend: View {
    let series: [OverviewSeries]

    var body: some View {
        ForEach(series, id: \.self) { item in
            HStack(spacing: 5) {
                RoundedRectangle(cornerRadius: 2).fill(item.tone.color).frame(width: 9, height: 9)
                Text(item.name).foregroundStyle(secondaryInk)
            }.font(.system(size: 12)).fixedSize()
        }
    }
}
