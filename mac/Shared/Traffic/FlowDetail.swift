import SwiftUI

struct FlowDetail: View {
    let f: Flow
    var openTrace: (() -> Void)?
    @Environment(\.dismiss) private var dismiss
    @State private var payload: Payload?
    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Caption(name: f.app, icon: "globe")
                Tag(title: f.status)
                Spacer()
                Text(stamp(f.ts)).hintLabel()
                Button("Done") { dismiss() }.keyboardShortcut(.cancelAction)
            }
            Hairline()
            ScrollView {
                Grid(alignment: .leading, horizontalSpacing: 20, verticalSpacing: 12) {
                    field("Site", "\(f.host):\(f.port)")
                    field("Peer IP", f.ip)
                    field("Endpoint", f.endpoint)
                    field("Provider status", f.code == 0 ? "No response" : "HTTP \(f.code)")
                    field("Connection", "↑ \(number(f.sent)) B    ↓ \(number(f.received)) B")
                    field("Body", "\(number(f.upload)) B proposed    \(number(f.download)) B received")
                    field("To client", "\(number(f.delivered)) B queued")
                    field("Elapsed", f.elapsed > 0 ? "\(number(f.elapsed)) ms" : "In progress")
                    field("Model", f.model.known + "  →  " + f.returned.known)
                    field("Response", f.response)
                    if let tokens = f.providerTokens {
                        field("API usage", number(tokens) + " tokens · separate from the activity total")
                    }
                    field("Session", f.session)
                    field("Evidence", f.link.isEmpty ? "Unmatched" : f.link)
                    field("Project", f.project)
                    field("Launch", f.run)
                    if !f.decisions.isEmpty { field("Decisions", f.decisions) }
                    if !f.detail.isEmpty { field("Policy", f.detail) }
                }.textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
            }
            Hairline()
            HStack {
                Button("Request body") { payload = Payload(id: f.id, side: "Up") }.disabled(f.hasUp == 0)
                Button("Response body") { payload = Payload(id: f.id, side: "Down") }.disabled(f.hasDown == 0)
                Spacer()
                if let openTrace, f.event > 0 {
                    Button("Open call chain", action: openTrace).prominentCommand()
                }
            }
        }.padding(22).frame(width: 660, height: 545).foregroundStyle(primaryInk).background(pane)
            .sheet(item: $payload) { PayloadReader(payload: $0) }
    }
    func field(_ name: String, _ value: String) -> some View {
        GridRow {
            Text(name).foregroundStyle(secondaryInk)
            Text(verbatim: value.isEmpty ? "—" : value)
        }
    }
}
