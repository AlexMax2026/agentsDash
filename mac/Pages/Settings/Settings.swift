import SwiftUI

struct SettingsPage: View {
    @ObservedObject var m: AppState

    var body: some View {
        GeometryReader { geo in
            ScrollViewReader { reader in
                ScrollView {
                    let wide = geo.size.width >= 1190 && m.activeSettings == .general
                    let limit = wide ? CGFloat(1320) : min(1248, max(1056, geo.size.width * 0.73))
                    SettingsColumns(m: m, generalWidth: wide ? min(limit, geo.size.width) : nil)
                        .environment(\.settingsHeight, geo.size.height)
                        .frame(maxWidth: limit, alignment: .top)
                        .frame(maxWidth: .infinity, alignment: .top)
                        .id(m.activeSettings)
                }
                .onChange(of: m.updates.revealRelease) {
                    guard m.activeSettings == .general else { return }
                    reader.scrollTo(SettingsCategory.general, anchor: .top)
                }
                .onChange(of: m.settingsRoute, initial: true) {
                    if let target = m.settingsRoute?.target {
                        reader.scrollTo(target, anchor: .center)
                    } else {
                        reader.scrollTo(m.activeSettings, anchor: .top)
                    }
                }
            }
        }
    }
}

struct SettingsColumns: View {
    @ObservedObject var m: AppState
    var generalWidth: CGFloat?
    @AppStorage("interval") private var interval = 3
    @AppStorage("dev") private var dev = false
    @AppStorage("theme") private var theme = "Dark"
    @Environment(\.settingsHeight) private var height

    private var gap: CGFloat { height < 560 ? 12 : min(28, max(16, height * 0.03)) }
    var body: some View {
        VStack(alignment: .leading, spacing: gap) {
            switch m.activeSettings {
            case .general:
                let showUpdateFirst = m.updates.status?.release != nil
                if showUpdateFirst { SoftwareUpdate(model: m.updates) }
                if let generalWidth {
                    let leftWidth = (generalWidth - 38 - gap) / 2.1
                    HStack(alignment: .top, spacing: gap) {
                        appearance.frame(width: leftWidth)
                        dashboard
                    }
                    HStack(alignment: .top, spacing: gap) {
                        startup.frame(width: leftWidth)
                        monitoring
                    }
                } else {
                    appearance
                    dashboard
                    startup
                    monitoring
                }
                if !showUpdateFirst { SoftwareUpdate(model: m.updates) }
            case .island: IslandSettings(m: m)
            case .computers:
                LinkSettings(host: m.host, visible: m.windowVisible, data: false)
            case .data:
                LinkSettings(host: m.host, visible: m.windowVisible, data: true)
            case .sources:
                HStack(alignment: .top, spacing: 19) {
                    SourceSettings(m: m)
                    history.frame(maxWidth: .infinity, alignment: .leading)
                }
            }
        }
        .environment(\.settingsRequest, m.settingsRoute)
        .padding(.horizontal, 19).padding(.vertical, min(20, max(12, height * 0.02)))
    }

    private var appearance: some View {
        SettingsBlock("Appearance") {
            HStack(spacing: 16) {
                ForEach(["Light", "Dark"], id: \.self) { mode in
                    AppearanceChoice(mode: mode, selected: theme == mode) { theme = mode }
                }
            }.settingAnchor("Appearance")
        }
    }

    private var dashboard: some View {
        SettingsBlock("Dashboard") {
            SettingsGroup {
                SettingsRow("Refresh interval", "Time between activity checks.") {
                    Segments(
                        items: ["1s", "2s", "3s", "5s", "10s"],
                        value: Binding(
                            get: { "\(interval)s" },
                            set: {
                                interval = Int($0.dropLast()) ?? 3
                                m.refresh()
                            }))
                }
                Hairline()
                SettingsRow("Event fields", "Only affects the event inspector. Recording stays the same.") {
                    Segments(
                        items: ["Summary", "JSON"],
                        value: Binding(get: { dev ? "JSON" : "Summary" }, set: { dev = $0 == "JSON" }))
                }
                Hairline()
                SettingsRow("Saved views", "Clear filters, time ranges and page selections.", anchor: "Reset view") {
                    Button { m.resetView() } label: {
                        Label("Reset view", systemImage: "arrow.clockwise")
                    }.buttonStyle(GlassCommand())
                }
            }
        }
    }

    private var startup: some View {
        SettingsBlock("Startup") {
            SettingsGroup { LoginSetting(m: m) }
        }
    }

    private var monitoring: some View {
        MonitoringSettings(m: m, helper: m.powerHelper)
    }

    private var history: some View {
        SettingsBlock("History") {
            SettingsGroup {
                VStack(alignment: .leading, spacing: 8) {
                    HStack {
                        Text("History calibration").fontWeight(.semibold)
                        Spacer()
                        Button(m.calibrating ? "Calibrating…" : "Calibrate history") { m.control(.calibrate) }
                            .buttonStyle(GlassCommand(fill: m.calibrationDue ? attention : nil))
                            .disabled(m.busy || m.calibrating || m.host.lost)
                    }
                    if let status = m.calibration {
                        CalibrationProgress(status: status)
                    } else if m.host.lost {
                        Note(text: "Restart monitoring below to calibrate.")
                    } else {
                        Note(text: "Checks every supported source. Only new or changed files are parsed again.")
                    }
                }.padding(.vertical, 12).settingAnchor("History calibration")
                Hairline()
                DataLocation()
            }
            Note(text: "agentsDash compares usage with each client’s totals daily and after calibration.")
        }
    }
}

private struct DataLocation: View {
    @Environment(\.settingsRequest) private var request
    @State private var expanded = false
    var body: some View {
        DisclosureGroup(isExpanded: $expanded) {
            VStack(alignment: .leading, spacing: 8) {
                Text("~/Library/Application Support/agentsDash").font(.system(size: 12, design: .monospaced))
                    .textSelection(.enabled)
                Note(text: "Monitoring scans logs at startup and follows changes in the menu bar until you quit. Removing a log file keeps its indexed history.")
            }.padding(.top, 8)
        } label: {
            Label("Local data folder", systemImage: "folder")
        }
        .padding(.vertical, 13).settingAnchor("Local data folder")
        .onChange(of: request, initial: true) { if request?.target == "Local data folder" { expanded = true } }
    }
}

struct SettingsBlock<Content: View>: View {
    @Environment(\.settingsHeight) private var height
    let title: String
    let content: Content
    init(_ title: String, @ViewBuilder content: () -> Content) {
        self.title = title
        self.content = content()
    }
    var body: some View {
        VStack(alignment: .leading, spacing: height < 560 ? 5 : 9) {
            Text(title).font(.system(size: 14, weight: .semibold)).frame(height: 24)
            content
        }.frame(maxWidth: .infinity, alignment: .leading)
    }
}

struct SettingsGroup<Content: View>: View {
    @ViewBuilder let content: () -> Content
    var body: some View {
        VStack(alignment: .leading, spacing: 0, content: content)
            .padding(.horizontal, 16).frame(maxWidth: .infinity, alignment: .leading)
            .background(secondaryInk.opacity(0.055), in: RoundedRectangle(cornerRadius: 8))
            .overlay(RoundedRectangle(cornerRadius: 8).stroke(line, lineWidth: 0.7))
    }
}
