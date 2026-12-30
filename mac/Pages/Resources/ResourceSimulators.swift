import SwiftUI

extension ResourceSnapshot {
    var booted: Int { devices.filter { $0.state == "Booted" }.count }
    var mounted: String {
        if runtimes.isEmpty || runtimes.contains(where: { $0.mounted == nil }) { return "Mounts unknown" }
        return "\(runtimes.filter { $0.mounted == true }.count) mounted"
    }
}

struct ResourceSimulators: View {
    @ObservedObject var store: ResourceStore
    let snapshot: ResourceSnapshot
    let initial: String
    @State private var section = "devices"

    var body: some View {
        Segments(items: ["devices", "runtimes"], value: $section) {
            $0 == "devices" ? "Devices · \(snapshot.booted) booted" : "Runtimes · \(snapshot.mounted)"
        }.onAppear { section = initial }
        if section == "devices" {
            Note(text: "\(countLabel(snapshot.devices.count, "device")) registered. Only booted devices appear in Processes.")
            ForEach(snapshot.devices, id: \.device) { device in
                Hairline()
                DisclosureGroup {
                    VStack(alignment: .leading, spacing: 9) {
                        Text(device.device).font(.system(size: 12, design: .monospaced)).textSelection(.enabled)
                        if let row = snapshot.rows.first(where: { $0.id == device.process }) {
                            Text("\(resourceSize(row.mb)) RAM · \(row.owner) · \(row.project.known)")
                            Note(text: row.personal ? "Protected by you." : row.reason)
                            ResourceTextButton(title: "Show in Processes", icon: "arrow.up.right") {
                                store.open(.processes, focus: row.id)
                            }
                        } else {
                            Note(text: "No matching running process was found. Device data is retained.")
                        }
                    }.frame(maxWidth: .infinity, alignment: .leading).padding(.vertical, 7)
                } label: {
                    HStack {
                        ResourceLabel(title: device.name, detail: device.tool)
                        Text(device.state).foregroundStyle(device.state == "Booted" ? aqua : secondaryInk)
                    }
                }
            }
        } else {
            Note(text: "Runtime images are shared across devices. Their size is disk storage and is excluded from cleanup.")
            if snapshot.runtimes.isEmpty { Text("No runtime images reported.") }
            ForEach(snapshot.runtimes.indices, id: \.self) { index in
                let runtime = snapshot.runtimes[index]
                Hairline()
                DisclosureGroup {
                    VStack(alignment: .leading, spacing: 9) {
                        let devices = snapshot.devices.filter { $0.tool == runtime.os }
                        Text("\(countLabel(devices.count, "device")) · \(devices.filter { $0.state == "Booted" }.count) booted")
                        Pair(name: "Image", value: runtime.image)
                        if runtime.mounted == true { Pair(name: "Volume", value: runtime.volume.known) }
                        if !runtime.states.isEmpty { Pair(name: "Xcode", value: runtime.states.joined(separator: " · ")) }
                        if runtime.states.count > 1 { Note(text: "This image is counted once.") }
                    }.padding(.vertical, 7)
                } label: {
                    HStack {
                        ResourceLabel(title: runtime.os, detail: "\(resourceSize(runtime.mb)) on disk")
                        Text(runtime.mounted.map { $0 ? "Mounted" : "Not mounted" } ?? "Unknown")
                            .foregroundStyle(runtime.mounted == true ? aqua : secondaryInk)
                    }
                }
            }
        }
    }
}
