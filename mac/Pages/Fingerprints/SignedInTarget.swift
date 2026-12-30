import SwiftUI

struct EntryPicker: View {
    @ObservedObject var store: EvalStore
    var body: some View {
        Picker(
            "Entry",
            selection: Binding(get: { store.form.entry }, set: { store.choose(entry: $0) })
        ) {
            Section("Run here") {
                ForEach(EvalConfig.clients + ["Direct API"], id: \.self) { Text($0) }
            }
            Section("Import only") {
                ForEach(["Codex desktop", "agy"], id: \.self) { Text(agentName($0)) }
            }
        }.labelsHidden()
    }
}

struct SignedInTarget: View {
    @ObservedObject var m: AppState
    @ObservedObject var store: EvalStore
    @State private var typed = ""
    private var models: [EvalClients.Model] {
        let offered = store.client?.models ?? []
        let ids = Set(offered.map(\.id))
        return offered + store.picked.filter { !ids.contains($0) }.map { .init(id: $0, isPublic: nil) }
    }
    var body: some View {
        Grid(alignment: .leading, horizontalSpacing: 14, verticalSpacing: 10) {
            GridRow {
                Text("Entry").hintLabel()
                EntryPicker(store: store)
            }
            GridRow {
                Text("Client").hintLabel()
                status
            }
            GridRow {
                Text("Effort").hintLabel()
                Picker("Effort", selection: $store.form.effort) {
                    ForEach(["low", "medium", "high"], id: \.self) { Text($0.capitalized).tag(String?.some($0)) }
                }.labelsHidden().pickerStyle(.segmented).fixedSize()
                    .help("Low keeps a test short. Compare tests that used the same effort.")
            }
        }
        HStack(spacing: 10) {
            Caption(name: "Models", icon: "square.stack.3d.up", count: store.picked.count)
            Spacer()
            Button("Select all") { store.picked = models.map(\.id) }.disabled(models.isEmpty)
            Button("Clear") { store.picked = [] }.disabled(store.picked.isEmpty)
        }.buttonStyle(GlassCommand())
        LazyVGrid(columns: [GridItem(.flexible()), GridItem(.flexible())], alignment: .leading, spacing: 9) {
            ForEach(models) { model in
                Toggle(isOn: selection(model.id)) {
                    HStack(spacing: 8) {
                        ModelName(id: model.id)
                        if store.form.usesPublicBank && model.isPublic == false {
                            Text("Not in bank").hintLabel()
                                .help("The public bank has no samples of this model. A test shows only which known models it resembles.")
                        }
                    }
                }.toggleStyle(.checkbox)
            }
        }
        HStack {
            TextField("Another model ID", text: $typed).onSubmit(add)
            Button("Add", action: add).buttonStyle(GlassCommand())
                .disabled(typed.trimmingCharacters(in: .whitespaces).isEmpty)
        }
    }
    @ViewBuilder private var status: some View {
        if let version = store.client?.version {
            Label("Installed · \(version)", systemImage: "checkmark.circle").foregroundStyle(aqua)
                .help("Tests use the sign-in that \(store.form.entry) already has.")
        } else if store.clients == nil {
            HStack(spacing: 8) {
                ProgressView().controlSize(.small)
                Text("Looking for \(store.form.entry)…").hintLabel()
            }
        } else {
            HStack(spacing: 10) {
                Text("Not found. Install \(store.form.entry) and sign in.").foregroundStyle(gold)
                Button("Check again") { Task { await store.loadClients(m) } }.buttonStyle(GlassCommand())
            }
        }
    }
    private func selection(_ id: String) -> Binding<Bool> {
        Binding(
            get: { store.picked.contains(id) },
            set: { on in
                if on { store.picked.append(id) } else { store.picked.removeAll { $0 == id } }
            })
    }
    private func add() {
        let id = typed.trimmingCharacters(in: .whitespaces)
        guard !id.isEmpty else { return }
        if !store.picked.contains(id) { store.picked.append(id) }
        typed = ""
    }
}
