import SwiftUI

// One turn of a session as a table. A row opens in place to show its call chain and details.
struct SessionCalls: View {
    let data: Inspector
    let raw, scoped: Bool
    let selection: EventName?
    let summary: Bool
    @Binding var mode: String
    let pick: (Event?) -> Void
    let close: () -> Void
    let move: (Int) -> Void
    let turn: (EventName) -> Void
    let showAll: () -> Void
    @Environment(\.sessionLayout) private var layout
    private var narrow: Bool { layout.narrow }

    var body: some View {
        VStack(spacing: 0) {
            bar
            Hairline()
            if summary {
                InspectorContent(data: data, event: nil, pick: pick).padding(.horizontal, 19).padding(.vertical, 16)
                    .background(secondaryInk.opacity(0.035))
                Hairline()
            }
            columns
            Hairline()
            LazyVStack(spacing: 0) {
                ForEach(data.rows, id: \.self) { id in
                    if let e = data.event(id) { row(e) }
                }
            }
            footer
        }.frame(minWidth: 0, maxWidth: .infinity)
    }

    private var bar: some View {
        HStack(spacing: narrow ? 7 : 12) {
            Caption(name: "Calls", icon: Page.request.icon)
            HStack(spacing: 2) {
                Glyph(name: "chevron.left", label: "Older turn") { if let id = data.older { turn(id) } }
                    .disabled(data.older == nil)
                Button { if summary { close() } else { pick(nil) } } label: {
                    Text(data.title).font(.system(size: 13, weight: .medium)).foregroundStyle(aqua)
                        .contentShape(Rectangle())
                }.buttonStyle(.plain).help(summary ? "Hide turn details" : "Show turn details")
                Glyph(name: "chevron.right", label: "Newer turn") { if let id = data.newer { turn(id) } }
                    .disabled(data.newer == nil)
            }.fixedSize()
            if data.partial == true {
                Tag(title: "Partial", color: gold).help("Part of this turn is outside the selected range")
            } else if let end = data.terminal {
                Tag(title: statusName(end.label), color: statusTint(end.label))
            }
            totals.hintLabel().monospacedDigit().lineLimit(1)
            Spacer(minLength: 0)
            if scoped {
                Button("Show all", action: showAll).buttonStyle(.plain).foregroundStyle(aqua)
                    .font(.system(size: 12, weight: .medium)).fixedSize()
                    .help("List calls outside the selected range and filters")
            }
            Segments(items: ["Call tree", "Raw events"], value: $mode)
        }.padding(.horizontal, 19).frame(height: layout.callBar).background(secondaryInk.opacity(0.055))
    }

    private var totals: some View {
        let failures = data.failures ?? 0
        let parts = [
            data.stats.map { countLabel($0.responses, "model call") },
            data.stats.map { countLabel($0.tools, "tool call") },
            data.stats?.tokens.map { compact($0) + " tokens" },
            data.terminal?.duration.map(inspectorDuration),
        ].compactMap { $0 }.joined(separator: " · ")
        let concise = [
            data.stats.map { "\($0.responses) model" },
            data.stats.map { "\($0.tools) tool" },
            data.stats?.tokens.map { compact($0) + " tokens" },
        ].compactMap { $0 }.joined(separator: " · ")
        let failed = failures > 0 ? countLabel(failures, "failed call") : ""
        // The failure count comes first so a narrow window cannot cut it off.
        let totalsLayout = layout.detail < 744 && failures > 0
            ? AnyLayout(VStackLayout(alignment: .leading, spacing: 1)) : AnyLayout(HStackLayout(spacing: 8))
        return totalsLayout {
            if failures > 0 { Text(failed).foregroundStyle(danger).layoutPriority(1) }
            Text(narrow ? concise : parts)
        }.help([failed, parts].filter { !$0.isEmpty }.joined(separator: " · "))
    }

    private var columns: some View {
        HStack(spacing: layout.gap) {
            if raw {
                Text("Event").frame(width: layout.lead, alignment: .leading)
                Text("Detail").frame(maxWidth: .infinity, alignment: .leading)
                Text("Time").frame(width: 92, alignment: .trailing)
                Text("Direction").padding(.leading, 10).frame(width: 92, alignment: .leading)
                Text("Size").frame(width: 84, alignment: .trailing)
            } else {
                Text("Model call").frame(width: layout.lead, alignment: .leading)
                Text("Activity").frame(maxWidth: .infinity, alignment: .leading)
                Text("Time").frame(width: 62, alignment: .trailing)
                Text("Tokens").frame(width: layout.tokens, alignment: .trailing)
                Text("Cached").frame(width: 54, alignment: .trailing)
                    .help("Share of input tokens read from the prompt cache")
                Text("Sent / Received").frame(width: 96, alignment: .trailing)
                    .help("Logged content linked to the model call")
            }
            Color.clear.frame(width: 12, height: 1)
        }.hintLabel().lineLimit(1).padding(.horizontal, 19).frame(height: layout.callHead)
    }

    @ViewBuilder private func row(_ e: Event) -> some View {
        let picked = data.event(selection)
        let open = e.kind == "Turn" ? summary : raw ? picked?.id == e.id : picked.map { data.root($0).id } == e.id
        Button { if open { close() } else { pick(e) } } label: {
            HStack(spacing: layout.gap) {
                if raw { RawColumns(event: e, layout: layout) } else { CallColumns(data: data, event: e, layout: layout) }
                Image(systemName: open ? "chevron.up" : "chevron.down").font(.system(size: 11, weight: .medium))
                    .foregroundStyle(secondaryInk).frame(width: 12)
            }.font(.system(size: 12.5)).monospacedDigit().lineLimit(1).padding(.horizontal, 19)
                .frame(height: raw ? 38 : layout.callRow).background(open ? statusTint(e.kind).opacity(0.09) : .clear)
                .contentShape(Rectangle())
        }.buttonStyle(.plain).modifier(HoverRow()).accessibilityHint(open ? "Hides details" : "Shows details")
        if open, let picked, e.kind != "Turn" {
            HStack(alignment: .top, spacing: 0) {
                if !raw {
                    CallChain(data: data, root: e, selection: picked.id, pick: pick)
                        .frame(width: narrow ? 256 : 290)
                        .frame(maxHeight: .infinity, alignment: .top)
                        .overlay(alignment: .trailing) { Hairline(vertical: true) }
                }
                InspectorContent(data: data, event: picked, pick: pick).id(picked.id)
                    .padding(.horizontal, 19).padding(.vertical, 16)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }.fixedSize(horizontal: false, vertical: true).background(secondaryInk.opacity(0.035))
            Hairline()
        }
    }

    private var footer: some View {
        HStack(spacing: 12) {
            let note = "Logged content only · ↑ toward model · ↓ from model · Status inferred from recent events"
            Text(note).hintLabel().lineLimit(1).help(note)
            Spacer(minLength: 0)
            InspectorPager(data: data, raw: raw, move: move).frame(width: 230)
        }.padding(.leading, 19).padding(.trailing, 11)
    }
}

private struct CallColumns: View {
    let data: Inspector
    let event: Event
    let layout: SessionLayout

    var body: some View {
        let usage = event.kind == "Usage"
        let node = data.node(event)
        HStack(spacing: 9) {
            Image(systemName: event.symbol).foregroundStyle(statusTint(event.kind)).frame(width: 16)
            VStack(alignment: .leading, spacing: 4) {
                Text(event.displayName).fontWeight(.semibold)
                Text(usage ? model : event.detail).hintLabel().truncationMode(.middle)
                    .help(usage ? event.model.known : event.detail)
            }
        }.frame(width: layout.lead, alignment: .leading)
        activity.frame(maxWidth: .infinity, alignment: .leading)
        Text(clockTime(event.time)).foregroundStyle(secondaryInk).frame(width: 62, alignment: .trailing)
            .help(stamp(event.time))
        Group {
            if usage {
                VStack(spacing: 4) {
                    metric("In", compact(event.usage.input), label: 24)
                    metric("Out", compact(event.usage.output), label: 24)
                }.help("\(number(event.usage.input)) in · \(number(event.usage.output)) out")
            } else { missing }
        }.frame(width: layout.tokens, alignment: .trailing)
        Text(cached).frame(width: 54, alignment: .trailing)
        Group {
            if let sent = node?.sent, let received = node?.received {
                VStack(spacing: 4) {
                    metric("↑", shortBytes(sent), label: 12)
                    metric("↓", shortBytes(received), label: 12)
                }.help("\(inspectorBytes(sent)) sent · \(inspectorBytes(received)) received")
            } else {
                missing
            }
        }.frame(width: 96, alignment: .trailing)
    }

    private var missing: some View { Text("—").foregroundStyle(secondaryInk) }

    private var model: String {
        ModelFamily.shortName(event.model).known + (event.effort.isEmpty ? "" : " · " + event.effort)
    }

    private var cached: String {
        guard let read = event.usage.read, let input = event.usage.input, input > 0, read <= input else { return "—" }
        return (Double(read) / Double(input)).formatted(.percent.precision(.fractionLength(1)))
    }

    private func metric(_ name: String, _ value: String, label: CGFloat) -> some View {
        HStack(spacing: 4) {
            Spacer(minLength: 0)
            Text(name).foregroundStyle(secondaryInk).frame(width: label, alignment: .leading)
            Text(value).frame(minWidth: 52, alignment: .trailing)
        }
    }

    @ViewBuilder private var activity: some View {
        let items = data.children(event.id).filter { !["Request", "Context"].contains($0.kind) }
        if items.isEmpty {
            Text(event.kind == "Usage" ? "No linked activity" : "—").foregroundStyle(secondaryInk)
        } else {
            VStack(alignment: .leading, spacing: 4) {
                // Two lines fit. When there are more, lead with a failure or a tool rather than the reply.
                if items.count <= 2 {
                    ForEach(items) { item($0) }
                } else {
                    let lead = items.first(where: data.failed) ?? items.first(where: \.isCall) ?? items[0]
                    let rest = items.filter { $0.id != lead.id }
                    item(lead)
                    let failed = rest.filter(data.failed).count
                    HStack(spacing: 6) {
                        Text("+\(rest.count) more").foregroundStyle(secondaryInk)
                        if failed > 0 { Text("\(failed) failed").foregroundStyle(danger) }
                    }.padding(.leading, 23).help(rest.map(\.fullName).joined(separator: "\n"))
                }
            }
        }
    }

    private func item(_ e: Event) -> some View {
        let failed = data.failed(e)
        return HStack(spacing: 7) {
            Image(systemName: e.symbol).foregroundStyle(failed ? danger : statusTint(e.kind)).frame(width: 16)
            Text(e.displayName)
            HStack(spacing: 5) {
                if failed { Text("failed").foregroundStyle(danger) }
                if let ms = data.elapsed(e) ?? e.duration { Text(inspectorDuration(ms)) }
                else if let bytes = e.bytes { Text(shortBytes(bytes)) }
            }.foregroundStyle(secondaryInk).fixedSize()
        }.help(e.fullName)
    }
}

private struct RawColumns: View {
    let event: Event
    let layout: SessionLayout

    var body: some View {
        HStack(spacing: 9) {
            Image(systemName: event.symbol).foregroundStyle(statusTint(event.kind)).frame(width: 16)
            Text(event.kind == "Source" ? event.displayName : event.kind).fontWeight(.medium)
        }.frame(width: layout.lead, alignment: .leading)
        Text((event.source_line.map { "L\($0)  " } ?? "") + (event.source_type ?? event.label))
            .foregroundStyle(secondaryInk).truncationMode(.middle).frame(maxWidth: .infinity, alignment: .leading)
            .help(event.label)
        Text(event.preciseTime).frame(width: 92, alignment: .trailing).help(stamp(event.time))
        Text(event.bytes == nil ? "—" : event.incoming == true ? "↓ Received" : "↑ Sent")
            .foregroundStyle(secondaryInk).padding(.leading, 10).frame(width: 92, alignment: .leading)
        Text(event.bytes.map(inspectorBytes) ?? "—").frame(width: 84, alignment: .trailing)
    }
}

private struct CallChain: View {
    let data: Inspector
    let root: Event
    let selection: EventName
    let pick: (Event?) -> Void

    var body: some View {
        VStack(spacing: 0) {
            link(root, depth: 0)
            ForEach(data.children(root.id)) { child in
                link(child, depth: 1)
                ForEach(data.children(child.id)) { link($0, depth: 2) }
            }
        }.padding(.vertical, 6)
    }

    private func link(_ e: Event, depth: Int) -> some View {
        let active = e.id == selection
        let tint = data.failed(e) ? danger : statusTint(e.kind)
        return Button { pick(e) } label: {
            HStack(spacing: 8) {
                Image(systemName: e.symbol).font(.system(size: 12)).foregroundStyle(tint).frame(width: 15)
                Text(e.displayName).fontWeight(depth == 0 ? .semibold : .regular).truncationMode(.middle)
                Spacer(minLength: 4)
                Text(measure(e)).foregroundStyle(secondaryInk).fixedSize()
            }.font(.system(size: 12.5)).monospacedDigit().lineLimit(1)
                .padding(.leading, 19 + CGFloat(depth) * 16).padding(.trailing, 14).frame(height: 30)
                .background(active ? tint.opacity(0.11) : .clear)
                .overlay(alignment: .leading) { if active { Rectangle().fill(tint).frame(width: 3) } }
                .contentShape(Rectangle())
        }.buttonStyle(.plain).accessibilityAddTraits(active ? .isSelected : []).help(e.fullName)
    }

    private func measure(_ e: Event) -> String {
        if e.kind == "Usage" { return compact(e.usage.total) + " tokens" }
        if let ms = data.elapsed(e) ?? e.duration { return inspectorDuration(ms) }
        return e.bytes.map { shortBytes($0) } ?? clockTime(e.time)
    }
}
