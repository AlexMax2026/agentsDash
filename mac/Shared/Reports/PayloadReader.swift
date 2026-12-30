import SwiftUI

struct PayloadReader: View {
    let payload: Payload
    @Environment(\.dismiss) private var dismiss
    @State private var offsets = [0]
    @State private var chunk: BodyChunk?
    @State private var missing = false
    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Caption(
                    name: payload.side == "Event"
                        ? "Saved local event" : payload.side == "Up" ? "Request body" : "Response body",
                    icon: "doc.text")
                Spacer()
                if let c = chunk {
                    Text("\(number(offsets.last)) – \(number(c.next)) of \(number(c.size)) B").hintLabel()
                    Button("Previous") { offsets.removeLast() }.disabled(offsets.count == 1)
                    Button("Next") { offsets.append(c.next) }.disabled(c.next >= c.size)
                }
                Button("Done") { dismiss() }.keyboardShortcut(.cancelAction)
            }
            Hairline()
            if let chunk {
                ScrollView {
                    Text(verbatim: chunk.text).font(.system(size: 12, design: .monospaced)).textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }.id(offsets.count)
            } else if missing {
                Text("Body unavailable. Dev may have been off, the review ended, or retention expired.")
                Spacer()
            } else {
                ProgressView()
                Spacer()
            }
        }.padding(20).frame(width: 730, height: 510).foregroundStyle(primaryInk).background(pane)
            .task(id: offsets.last) {
                var request = payload
                request.offset = offsets.last ?? 0
                chunk = nil
                do {
                    let c = try await Bridge.traffic.hub(BodyChunk.self, "body", JSONEncoder().encode(request))
                    if !Task.isCancelled { chunk = c }
                } catch { missing = true }
            }
    }
}
