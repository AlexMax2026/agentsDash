import SwiftUI

struct ResourceAutomation: View {
    @ObservedObject var store: ResourceStore
    let snapshot: ResourceSnapshot

    private var prefs: ResourcePreferences { snapshot.prefs }
    private var status: ResourceStatus { snapshot.status }

    var body: some View {
        ScrollView {
            HStack(alignment: .top, spacing: 0) {
                VStack(spacing: 0) {
                    wake
                    Hairline()
                    alerts
                }.frame(maxWidth: .infinity)
                Hairline(vertical: true)
                VStack(spacing: 0) {
                    scans
                    Hairline()
                    cleanup
                }.frame(maxWidth: .infinity)
            }
            .disabled(store.busy)
        }
    }

    private var wake: some View {
        VStack(alignment: .leading, spacing: 13) {
            HStack {
                Caption(name: "Keep awake", icon: "desktopcomputer")
                Spacer()
                Segments(items: ["auto", "until", "timer", "off"], value: value(\.wake)) {
                    $0 == "until" ? "Until done" : $0.capitalized
                }
            }
            HStack(spacing: 12) {
                Image(systemName: status.awake ? "waveform.path.ecg" : "pause.circle")
                    .font(.title2).foregroundStyle(status.awake ? aqua : secondaryInk)
                VStack(alignment: .leading, spacing: 4) {
                    Text(status.wakeLabel).fontWeight(.semibold)
                    let power = status.plugged.map { $0 ? "Plugged in" : "On battery" } ?? "Power source unknown"
                    Note(text: "\(countLabel(status.working, "agent")) working · \(power)")
                }
                Spacer()
                if prefs.wake == "timer" {
                    ResourceTextButton(title: "Restart timer") { store.configure(prefs, restart: true) }
                }
            }.padding(12).background(secondaryInk.opacity(0.065), in: RoundedRectangle(cornerRadius: 10))
            VStack(spacing: 5) {
                toggle("Only when plugged in", \.acOnly)
                toggle("Allow display sleep", \.displaySleep)
                if prefs.wake == "timer" {
                    menu("Timer duration", \.duration, [30, 60, 120], " min", "\(status.remaining) min remaining")
                } else if prefs.wake == "until" {
                    Pair(name: "Release after the last task", value: "Immediately").frame(minHeight: 30)
                } else {
                    menu("Release after the last task", \.grace, [0, 2, 5, 10, 15], " min")
                }
            }.disabled(prefs.wake == "off")
        }.padding(18)
    }

    private var alerts: some View {
        let ready = snapshot.rows.filter(\.selectable).reduce(0) { $0 + $1.mb }
        return VStack(alignment: .leading, spacing: 12) {
            HStack {
                Caption(name: "Resource alerts", icon: "waveform.path.ecg")
                Spacer()
                control("Resource alerts", \.alerts)
            }
            VStack(spacing: 5) {
                menu("Free disk space below", \.disk, [20, 40, 50, 60, 80, 100], " GB", "\(resourceSize(snapshot.diskFree)) free")
                HStack {
                    Text("Memory pressure at")
                    Spacer()
                    Text(status.pressure ?? "Unavailable").hintLabel()
                    Picker("Memory pressure threshold", selection: value(\.pressure)) {
                        Text("Warning").tag("Warning")
                        Text("Critical").tag("Critical")
                    }.labelsHidden().controlSize(.small).frame(width: 110)
                }.frame(minHeight: 30)
                menu("Ready groups above", \.threshold, [1, 2, 4, 8, 16], " GB", "\(resourceSize(ready)) ready")
            }.disabled(!prefs.alerts)
            ForEach(status.alerts.indices, id: \.self) { index in
                Label(status.alerts[index], systemImage: "exclamationmark.triangle").foregroundStyle(gold)
            }
            if status.alerts.isEmpty {
                Note(text: prefs.alerts ? "No current alerts." : "Resource alerts are off.")
            }
        }.padding(18)
    }

    private var scans: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Caption(name: "Background checks", icon: "clock")
                Spacer()
                control("Background checks", \.background)
            }
            VStack(spacing: 5) {
                menu("Scan every", \.interval, [5, 10, 15, 30, 60], " min")
                toggle("Check after each task", \.postTask)
            }.disabled(!prefs.background)
            HStack {
                VStack(alignment: .leading, spacing: 4) {
                    Note(text: prefs.background ? "The menu bar monitor runs background checks." : "Manual scans remain available.")
                    if status.lastCheck > 0 {
                        Text("Last check · \(stamp(status.lastCheck * 1000))").hintLabel()
                    }
                }
                Spacer()
                if prefs.background && prefs.postTask {
                    ResourceTextButton(title: "Review processes", icon: "arrow.up.right") {
                        store.open(.processes)
                        store.scan()
                    }
                }
            }
        }.padding(18)
    }

    private var cleanup: some View {
        let eligible = ResourceReview(.clean, visible: snapshot.rows, selected: Set(snapshot.eligible))
        let enabled = prefs.background && (prefs.browsers || prefs.devices)
        return VStack(alignment: .leading, spacing: 14) {
            HStack {
                Caption(name: "Automatic cleanup", icon: "shield")
                Spacer()
                Tag(title: enabled ? "\(countLabel(eligible.rows.count, "group")) eligible" : "Off", color: enabled ? aqua : secondaryInk)
            }
            VStack(spacing: 5) {
                menu("Minimum idle time", \.idle, [15, 30, 60, 120], " min")
                toggle("Close leftover headless browsers", \.browsers)
                toggle("Shut down unused test simulators", \.devices)
            }.disabled(!prefs.background)
            HStack {
                VStack(alignment: .leading, spacing: 5) {
                    Text("\(resourceSize(eligible.mb)) in eligible groups").fontWeight(.medium)
                    Note(text: "Activity is checked again before cleanup.")
                }
                Spacer()
                Button("Preview cleanup") { store.sheet = .preview }.buttonStyle(GlassCommand()).fixedSize()
            }
            Label(
                "Active tests, unverified processes, protected services and session logs stay untouched.",
                systemImage: "shield"
            ).hintLabel().fixedSize(horizontal: false, vertical: true)
        }.padding(18)
    }

    // Each edit sends the whole validated configuration, including preferences owned by the other platform.
    private func value<T>(_ key: WritableKeyPath<ResourcePreferences, T>) -> Binding<T> {
        Binding(get: { prefs[keyPath: key] }, set: { newValue in
            var next = prefs
            next[keyPath: key] = newValue
            store.configure(next)
        })
    }

    private func control(_ label: String, _ key: WritableKeyPath<ResourcePreferences, Bool>) -> some View {
        Toggle(label, isOn: value(key)).toggleStyle(.switch).controlSize(.small).labelsHidden()
    }

    private func toggle(_ label: String, _ key: WritableKeyPath<ResourcePreferences, Bool>) -> some View {
        HStack {
            Text(label)
            Spacer()
            control(label, key)
        }.frame(minHeight: 30)
    }

    private func menu(
        _ label: String, _ key: WritableKeyPath<ResourcePreferences, Int>, _ choices: [Int],
        _ unit: String, _ reading: String = ""
    ) -> some View {
        HStack {
            Text(label)
            Spacer()
            if !reading.isEmpty { Text(reading).hintLabel() }
            Picker(label, selection: value(key)) {
                ForEach(choices, id: \.self) { choice in
                    Text("\(choice)\(unit)").tag(choice)
                }
            }.labelsHidden().controlSize(.small).frame(width: 110)
        }.frame(minHeight: 30)
    }
}
