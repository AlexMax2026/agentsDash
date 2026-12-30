import SwiftUI

struct LostEvents: View {
    let count: Int?

    var body: some View {
        if let count {
            HStack {
                Label("\(countLabel(count, "event")) could not be read", systemImage: "exclamationmark.triangle.fill")
                    .foregroundStyle(gold).fixedSize()
                Text("The numbers here miss them. agentsDash repairs them on its own when it finds them again")
                Spacer()
            }.bar(34)
            Hairline()
        }
    }
}
