import SwiftUI

struct InspectorTree: View {
    let data: Inspector
    let raw, scoped: Bool
    let selection: EventName?
    @Binding var expanded: Set<EventName>
    let pick: (Event?) -> Void
    let move: (Int) -> Void
    let turn: (EventName) -> Void
    let showAll: () -> Void

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 4) {
                Glyph(name: "chevron.left", label: "Older turn") { if let id = data.older { turn(id) } }
                    .disabled(data.older == nil)
                Glyph(name: "chevron.right", label: "Newer turn") { if let id = data.newer { turn(id) } }
                    .disabled(data.newer == nil)
                Spacer()
                if scoped {
                    Button("Show all", action: showAll).buttonStyle(.plain).foregroundStyle(aqua)
                }
            }.bar(34)
            if let stats = data.stats {
                Button { pick(nil) } label: {
                    VStack(alignment: .leading, spacing: 6) {
                        HStack {
                            Image(systemName: "arrow.triangle.branch").foregroundStyle(aqua)
                            Text(data.title).fontWeight(.semibold)
                            Spacer()
                            if data.partial == true { Text("Partial").foregroundStyle(gold) }
                            else if let ms = data.terminal?.duration {
                                Text(inspectorDuration(ms))
                                    .hintLabel().monospacedDigit()
                            }
                        }
                        Text(raw ? countLabel(data.count, data.source == true ? "source event" : "indexed event")
                            : countLabel(stats.responses, "model call") + "  ·  " + countLabel(stats.tools, "tool call"))
                            .hintLabel()
                    }.padding(.horizontal, 14).padding(.vertical, 12)
                        .background(selection == nil ? aqua.opacity(0.1) : .clear).contentShape(Rectangle())
                }.buttonStyle(.plain)
            }
            Hairline()
            ScrollViewReader { reader in
                ScrollView {
                    LazyVStack(spacing: 0) {
                        ForEach(data.rows, id: \.self) { id in
                            if let e = data.event(id) {
                                row(e, depth: 0)
                                if !raw && expanded.contains(id) {
                                    ForEach(data.children(id)) { child in
                                        row(child, depth: 1)
                                        ForEach(data.children(child.id)) { row($0, depth: 2) }
                                    }
                                }
                                Hairline()
                            }
                        }
                    }
                }.onChange(of: selection, initial: true) { _, id in
                    if let id { reader.scrollTo(id) }
                }
            }
            Hairline()
            InspectorPager(data: data, raw: raw, move: move).padding(.horizontal, 8)
        }
    }

    private func row(_ e: Event, depth: Int) -> some View {
        let active = selection == e.id
        let tint = e.kind == "Execution" && (e.exit ?? 0) != 0 ? danger : statusTint(e.kind)
        let open = expanded.contains(e.id)
        return HStack(spacing: 5) {
            if depth == 0 && !raw {
                if data.children(e.id).isEmpty { Color.clear.frame(width: 16, height: 1) }
                else {
                    Button {
                        if open { expanded.remove(e.id) } else { expanded.insert(e.id) }
                    } label: {
                        Image(systemName: open ? "chevron.down" : "chevron.right")
                            .font(.system(size: 11, weight: .medium)).frame(width: 16, height: 26)
                            .foregroundStyle(secondaryInk).contentShape(Rectangle())
                    }.buttonStyle(.plain).accessibilityLabel(open ? "Collapse" : "Expand")
                }
            } else if depth > 0 {
                Hairline(vertical: true).padding(.leading, CGFloat(depth * 16)).padding(.trailing, 5)
            }
            Button { pick(e) } label: {
                HStack(spacing: 8) {
                    Image(systemName: e.symbol).foregroundStyle(tint).frame(width: 16)
                    VStack(alignment: .leading, spacing: 4) {
                        HStack(spacing: 4) {
                            Text(raw && e.kind != "Source" ? e.kind : e.displayName).fontWeight(depth == 0 ? .semibold : .regular)
                            Spacer(minLength: 0)
                            if depth == 0 { Text(clockTime(e.time)).hintLabel().monospacedDigit() }
                            else if let ms = data.elapsed(e) ?? e.duration {
                                Text(inspectorSeconds(ms)).hintLabel()
                            } else if let bytes = e.bytes { Text(inspectorBytes(bytes)).hintLabel() }
                        }
                        if raw {
                            Text((e.source_line.map { "L\($0)  " } ?? "") + (e.source_type ?? e.label)).hintLabel()
                        } else if depth == 0 {
                            Text(e.kind == "Usage" ? "\(number(e.usage.total)) tokens" : e.detail).hintLabel()
                        }
                    }
                }.lineLimit(1).frame(height: depth == 0 ? 53 : 32).contentShape(Rectangle())
            }.buttonStyle(.plain)
        }.padding(.leading, 9).padding(.trailing, 12)
            .background(active ? tint.opacity(0.11) : .clear)
            .overlay(alignment: .leading) { if active { Rectangle().fill(tint).frame(width: 3) } }
            .modifier(HoverRow()).id(e.id)
    }
}

struct InspectorPager: View {
    let data: Inspector
    let raw: Bool
    let move: (Int) -> Void

    var body: some View {
        HStack(spacing: 4) {
            let end = data.offset + data.rows.count
            Glyph(name: "chevron.left", label: "Older page") { move(end) }.disabled(end >= data.count)
            Spacer(minLength: 0)
            if data.count > 0 {
                let units = raw ? "events" : (data.count == data.stats?.responses ? "model calls" : "groups")
                Text("\(data.count - end + 1)–\(data.count - data.offset) of \(data.count) \(units)")
                    .hintLabel().monospacedDigit().lineLimit(1)
            }
            Spacer(minLength: 0)
            Glyph(name: "chevron.right", label: "Newer page") {
                move(max(0, data.offset - (raw ? 100 : 6)))
            }.disabled(data.offset == 0)
        }.frame(height: 38)
    }
}
