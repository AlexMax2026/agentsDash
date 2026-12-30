import SwiftUI

struct Meter: View {
    let share: Double
    var color: Color = secondaryInk
    var notch: Double?

    var body: some View {
        GeometryReader { geo in
            ZStack(alignment: .leading) {
                Capsule().fill(secondaryInk.opacity(0.2))
                Capsule().fill(color).frame(width: geo.size.width * min(1, max(0, share)))
                if let notch { Rectangle().fill(pane).frame(width: 2).offset(x: geo.size.width * notch) }
            }
        }.frame(height: 4).accessibilityHidden(true)
    }
}
