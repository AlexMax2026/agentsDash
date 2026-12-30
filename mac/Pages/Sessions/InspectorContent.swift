import SwiftUI

struct InspectorContent: View {
    let data: Inspector
    let event: Event?
    let pick: (Event?) -> Void
    @State private var sources = false
    @State private var content = false
    @State private var metadata = false
    @State private var developer = false
    // The list still reaches the right edge beside the smallest ring.
    private let contentWidth: CGFloat = 342

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            if let e = event, e.kind != "Turn" {
                HStack {
                    Label(e.displayName, systemImage: e.symbol).font(.headline)
                        .foregroundStyle(statusTint(e.kind)).lineLimit(1)
                    Spacer()
                    Text(e.preciseTime).hintLabel().monospacedDigit().help(stamp(e.time))
                }
                if let origin = e.origin, !origin.here { field("Computer", origin.name) }
                if e.kind == "Usage" {
                    if let parts = data.node(e)?.tokens {
                        TokenBreakdown(usage: e.usage, parts: parts, measured: e.reported_total)
                    }
                    model(e)
                    linked(e)
                } else {
                    activity(e)
                }
                if let localID = e.localID {
                    if ["Prompt", "Reply", "Execution", "Tool result"].contains(e.kind) || e.isCall {
                        LocalText(localID: localID).id(localID)
                    }
                    if e.kind != "Source" { EventCaptures(localID: localID, kind: e.kind).id(localID) }
                } else if let origin = e.origin, !origin.here {
                    Note(text: "Open on \(origin.name) to read the original text and the saved body.")
                } else {
                    Note(text: "No local source record is available for this event.")
                }
                record(e)
            } else if let stats = data.stats {
                turn(stats)
            }
        }.font(.system(size: 12.5)).monospacedDigit()
    }

    private func field(_ title: String, _ value: String, tint: Color = primaryInk) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            Text(title).foregroundStyle(secondaryInk).frame(width: 123, alignment: .leading)
            Text(verbatim: value.isEmpty ? "Not recorded" : value)
                .foregroundStyle(value.isEmpty ? secondaryInk : tint).textSelection(.enabled)
                .frame(maxWidth: .infinity, alignment: .leading).fixedSize(horizontal: false, vertical: true)
        }
    }

    private func section(_ title: String, toggle: Binding<Bool>? = nil, label: String = "") -> some View {
        VStack(spacing: 10) {
            Hairline()
            HStack {
                Text(title).font(.system(size: 13, weight: .semibold))
                Spacer()
                if let toggle {
                    Button {
                        toggle.wrappedValue.toggle()
                    } label: {
                        HStack(spacing: 4) {
                            Text((toggle.wrappedValue ? "Hide " : "Show ") + label)
                            Image(systemName: toggle.wrappedValue ? "chevron.up" : "chevron.down")
                                .font(.system(size: 11))
                        }.foregroundStyle(aqua)
                    }.buttonStyle(.plain)
                }
            }
        }
    }

    @ViewBuilder private func model(_ e: Event) -> some View {
        section("Model", toggle: $sources, label: "sources")
        let chosen = e.observed.isEmpty ? e.requested : e.observed
        field("Agent selected", chosen + (e.effort.isEmpty || chosen.isEmpty ? "" : "   ·   " + e.effort))
        field("Server returned", e.returned)
        if sources {
            VStack(alignment: .leading, spacing: 9) {
                field("Requested", e.requested)
                field("Agent report", e.observed)
                field("Source", e.evidence)
                field("Fingerprint", e.fingerprint)
                field("Provider", e.provider)
                field("Agent version", e.version)
            }.padding(10).background(pane, in: RoundedRectangle(cornerRadius: 8))
        }
    }

    private func jump(_ e: Event, _ text: String) -> some View {
        Button { pick(e) } label: {
            HStack {
                Image(systemName: e.symbol).foregroundStyle(statusTint(e.kind)).frame(width: 15)
                Text(e.displayName).lineLimit(1)
                Spacer()
                Text(text).foregroundStyle(e.inferred ? gold : secondaryInk)
                Image(systemName: "chevron.right").font(.system(size: 11)).foregroundStyle(secondaryInk)
            }.frame(minHeight: 21).contentShape(Rectangle())
        }.buttonStyle(.plain).modifier(HoverRow())
    }

    @ViewBuilder private func linked(_ e: Event) -> some View {
        let branch = data.branch(e)
        section("Linked content", toggle: $content, label: "events")
        if let node = data.node(e), let sent = node.sent, let received = node.received {
            ContentMix(bytes: node.mix, total: sent + received, sent: sent, received: received) {
                Tag(title: node.inferred ? "Inferred" : "Matched", color: node.inferred ? gold : aqua)
                    .help("Logged content for the selected filters. Excludes protocol and network overhead.")
            }.frame(maxWidth: contentWidth)
        } else { Note(text: "No matching content sizes recorded.") }
        if content {
            ForEach(branch) { item in
                jump(item, item.counted == false && item.bytes != nil ? "Filtered" :
                    item.bytes.map(inspectorBytes) ?? item.duration.map(inspectorSeconds) ?? item.preciseTime)
            }
            Note(text: "Sizes measure logged content. Tool results count as input to the model.")
        }
    }

    @ViewBuilder private func activity(_ e: Event) -> some View {
        let parent = data.event(e.parent_id)
        let children = data.children(e.id)
        if e.kind == "Source" {
            field("Source line", e.source_line.map(String.init) ?? "")
            if let n = e.counter {
                field("Last usage", number(n) + " tokens")
                Note(text: "This counter is excluded from totals. Response records already supply usage for this turn.")
            } else {
                Note(text: "Source metadata only. This line has no separate indexed event.")
            }
        }
        if let ms = data.elapsed(e) { score(inspectorSeconds(ms), "to result") }
        else if let n = e.duration { score(inspectorSeconds(n), "duration") }
        else if let bytes = e.bytes { score(number(bytes), "bytes") }
        if e.isCall {
            field("Tool", e.label)
            field("Call ID", e.call)
            if let bytes = e.bytes { field("Input", inspectorBytes(bytes)) }
            if let output = children.first(where: { $0.kind == "Tool result" }) {
                field("Result logged", output.preciseTime)
                if let n = output.bytes { field("Result size", inspectorBytes(n)) }
            } else { field("Result", "No unique match in this range") }
        } else if e.kind == "Execution" {
            field("Status", e.detail)
            if let exit = e.exit { field("Exit code", String(exit), tint: exit == 0 ? aqua : danger) }
            if let ms = e.started_at_ms { field("Started", clockTime(ms) + String(format: ".%03d", ms % 1000)) }
            field("Execution ID", e.call)
            field("Association", parent == nil ? "No unique match" : e.link ?? "")
        } else if e.kind != "Source" {
            field("Event", e.detail)
            if !e.call.isEmpty { field(e.kind == "Subagent" ? "Subagent ID" : "Call ID", e.call) }
            if e.bytes != nil { field("Direction", e.incoming == true ? "Received from model" : "Sent to model") }
            if let blocks = e.blocks {
                ForEach(blocks.indices, id: \.self) { i in field("Text block \(i + 1)", inspectorBytes(blocks[i])) }
            }
        }
        if e.kind == "Approval" {
            Note(text: "Review the permission request in \(agentName(e.app)) using this session ID. Gateway approvals are separate.")
        } else if e.kind == "Decision" {
            Note(text: "Claude Code logs the permission outcome when the tool resolves. Pending calls may still appear to be running.")
        }
        if parent != nil || !children.isEmpty {
            section("Call chain")
            if let parent {
                let root = data.root(e)
                if root.id != parent.id { jump(root, parent.link ?? "") }
                jump(parent, e.link ?? "")
            }
            ForEach(children) { item in jump(item, item.link ?? "") }
        }
        if !e.evidence.isEmpty { field("Evidence", e.evidence) }
        if !e.model.isEmpty { field("Model label", e.model) }
    }

    @ViewBuilder private func turn(_ stats: Stats) -> some View {
        HStack {
            Label(data.title, systemImage: "arrow.triangle.branch").font(.headline)
            Spacer()
            if let end = data.terminal { Tag(title: statusName(end.label), color: statusTint(end.label)) }
        }
        if data.partial == true {
            Note(text: "Totals cover the selected interval. Show all to include the rest of the turn.")
        }
        if data.incomplete == true || stats.missing > 0 {
            score(number(stats.tokens), "tokens recorded")
            field("Input / output", number(stats.input) + " / " + number(stats.output))
            Note(text: "Some usage fields are missing. Only available values are summed.")
        } else if stats.responses > 0, let parts = data.breakdown {
            TokenBreakdown(usage: Usage(total: stats.tokens, input: stats.input, output: stats.output,
                read: stats.cached, write: stats.written, reasoning: data.reasoning), parts: parts, measured: nil)
            if let note = stats.outputNote { Note(text: note) }
        }
        if let end = data.terminal {
            section("Turn timing")
            if let ms = end.started_at_ms { field("Started", clockTime(ms) + String(format: ".%03d", ms % 1000)) }
            field("Ended", end.preciseTime)
            field("Duration", end.duration.map(inspectorSeconds) ?? "")
            field("First token", end.first_token_ms.map(inspectorSeconds) ?? "")
        }
        section("Activity")
        field("Model calls", number(stats.responses))
        field("Tool calls", number(stats.tools))
        field("Executions", number(data.executions))
        field("Failed calls", number(data.failures), tint: data.failures == 0 ? primaryInk : danger)
        if stats.bytes != nil {
            Hairline()
            ContentMix(stats) { Text("Content").font(.system(size: 13, weight: .semibold)) }
                .frame(maxWidth: contentWidth)
        }
        if let end = data.terminal { record(end) }
        else if let turn = data.turn, !turn.isEmpty { field("Turn ID", turn) }
    }

    private func score(_ n: String, _ unit: String) -> some View {
        HStack(alignment: .firstTextBaseline) {
            Text(n).font(.system(size: 24, weight: .semibold)).textSelection(.enabled)
            Text(unit).foregroundStyle(secondaryInk)
        }
    }

    @ViewBuilder private func record(_ e: Event) -> some View {
        Hairline()
        Button { metadata.toggle() } label: {
            HStack {
                Text(e.kind == "Usage" ? "Response ID" : e.kind == "Turn" ? "Turn ID" : "Source record")
                Spacer()
                Text(e.kind == "Usage" ? (e.response_id.isEmpty ? "Not recorded" : e.response_id) :
                    e.kind == "Turn" ? e.turn : e.source_line.map { "Line \($0)" } ?? e.kind)
                    .font(.system(size: 11.5, design: .monospaced)).lineLimit(1).truncationMode(.middle)
                    .frame(maxWidth: 225, alignment: .trailing)
                Image(systemName: metadata ? "chevron.up" : "chevron.down")
            }.foregroundStyle(secondaryInk).contentShape(Rectangle())
        }.buttonStyle(.plain)
        if metadata {
            field("Record type", e.source_type ?? "")
            field("Source line", e.source_line.map(String.init) ?? "")
            field("Session ID", e.thread)
            field("Turn ID", e.turn)
            if !e.root_turn.isEmpty && e.root_turn != e.turn { field("Root turn", e.root_turn) }
            if !e.parent.isEmpty { field("Parent session", e.parent) }
            if !e.source_session.isEmpty { field("Source session", e.source_session) }
            if e.kind == "Usage" || !e.response_id.isEmpty { field("Response ID", e.response_id) }
            if let linked = e.linked_response { field("Linked response", linked) }
            field(e.app == "Codex" ? "HTTP request ID" : "Request reference", e.request)
            Button(developer ? "Hide developer metadata" : "Show developer metadata") {
                developer.toggle()
            }.buttonStyle(GlassCommand())
            if developer {
                Text(recordText(e)).font(.system(size: 12, design: .monospaced)).textSelection(.enabled)
            }
        }
    }

    private func recordText(_ event: Event) -> String {
        let enc = JSONEncoder()
        enc.outputFormatting = [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]
        return (try? String(decoding: enc.encode(event), as: UTF8.self)) ?? "Unavailable"
    }
}

private struct LocalText: View {
    let localID: Int
    @State private var read = false
    @State private var preview: String?

    var body: some View {
        Hairline()
        Button(read ? "Hide text" : "Read local text") {
            read.toggle()
            preview = nil
        }.buttonStyle(GlassCommand())
        if read {
            Text(preview ?? "Reading…").font(.system(size: 12, design: .monospaced)).textSelection(.enabled)
                .task {
                    do {
                        let v = try await Bridge.shared.fetch(Preview.self, ["inspect", String(localID)])
                        if !Task.isCancelled { preview = v.text + (v.truncated ? "\n…" : "") }
                    } catch { if !Task.isCancelled { preview = error.localizedDescription } }
                }
        } else {
            Note(text: "Reads up to 2,000 characters on demand. Text may be sensitive. Preview line breaks between blocks are excluded from byte counts.")
        }
    }
}
