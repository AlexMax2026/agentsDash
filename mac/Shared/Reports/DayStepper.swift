import SwiftUI

struct DayStepper: View {
    @ObservedObject var m: AppState
    var body: some View {
        HStack(spacing: 4) {
            if m.chosen > m.start {
                Glyph(name: "chevron.left", label: "Previous day") { m.select(m.chosen.days(-1), explore: m.view.explored) }
            }
            if m.chosen < m.end {
                Glyph(name: "chevron.right", label: "Next day") { m.select(m.chosen.days(1), explore: m.view.explored) }
            }
        }
    }
}
