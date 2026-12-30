import SwiftUI

struct TokenBreakdown: View {
    let usage: Usage
    let parts: TokenParts
    let measured: Bool?

    var body: some View {
        VStack(alignment: .leading, spacing: 13) {
            HStack {
                HStack(alignment: .firstTextBaseline) {
                    Text(number(usage.total)).font(.system(size: 25, weight: .semibold)).textSelection(.enabled)
                    Text("tokens").foregroundStyle(secondaryInk)
                }
                Spacer()
                if parts.inconsistent { Tag(title: "Check totals", color: gold) }
                else if let measured, usage.total != nil {
                    Tag(title: measured ? "Recorded" : "Calculated", color: measured ? aqua : secondaryInk)
                }
            }
            HStack(alignment: .top, spacing: 24) {
                column("Input", usage.input, [
                    ("Cached", usage.read, mauve), ("Uncached", parts.uncached, mauve.opacity(0.55)),
                    ("Cache write", usage.write, peach),
                ])
                column("Output", usage.output, [
                    ("Reasoning", usage.reasoning, aqua), ("Other", parts.other, aqua.opacity(0.55)),
                ])
            }
            if parts.inconsistent { Note(text: "The reported components disagree. Unverified differences are omitted.") }
        }
    }

    private func column(_ label: String, _ total: Int?, _ shares: [(String, Int?, Color)]) -> some View {
        VStack(spacing: 7) {
            HStack {
                Text(label).foregroundStyle(secondaryInk)
                Spacer()
                Text(number(total)).fontWeight(.semibold)
            }
            GeometryReader { bounds in
                ZStack(alignment: .leading) {
                    Rectangle().fill(line)
                    if let total, total > 0, !parts.inconsistent, shares.allSatisfy({ $0.1 != nil }) {
                        HStack(spacing: 0) {
                            ForEach(shares.indices, id: \.self) { i in
                                Rectangle().fill(shares[i].2)
                                    .frame(width: bounds.size.width * CGFloat(shares[i].1 ?? 0) / CGFloat(total))
                            }
                        }
                    }
                }
            }.frame(height: 5).clipShape(Capsule()).accessibilityHidden(true)
            ForEach(shares.indices, id: \.self) { i in
                HStack(spacing: 6) {
                    Circle().fill(shares[i].2).frame(width: 7, height: 7)
                    Text(shares[i].0).foregroundStyle(secondaryInk)
                    Spacer(minLength: 0)
                    Text(number(shares[i].1))
                }.font(.system(size: 12))
            }
        }.frame(maxWidth: .infinity)
    }
}
