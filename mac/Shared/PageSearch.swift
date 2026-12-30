import SwiftUI

struct PageSearch: View {
    @ObservedObject var m: AppState
    let prompt: String
    // Set where the field appears on demand and closes when it is empty.
    var open: Binding<Bool>?
    @FocusState private var focused: Bool

    private func close() {
        m.draftSearch = ""
        open?.wrappedValue = false
    }
    // An empty fixed field leaves Escape to the open detail panel or session.
    private var escape: (() -> Void)? {
        if open == nil && (m.page != .model || m.draftSearch.isEmpty) { return nil }
        return { close() }
    }

    var body: some View {
        HStack(spacing: 7) {
            Button { focused = true } label: {
                Image(systemName: "magnifyingglass")
            }.buttonStyle(.plain).keyboardShortcut("k").accessibilityLabel("Search this page")
            TextField(prompt, text: $m.draftSearch).textFieldStyle(.plain).focused($focused)
                .foregroundStyle(primaryInk)
                .onSubmit {
                    m.submitSearch()
                    focused = false
                }
            if m.draftSearch.isEmpty && open == nil {
                Button("⌘K") { focused = true }.buttonStyle(.plain)
            } else {
                if !m.searchesLoadedRows && m.draftSearch != m.query.search {
                    Button { m.submitSearch() } label: {
                        Image(systemName: "return")
                    }.buttonStyle(.plain).help("Press Return to search")
                }
                Button(action: close) {
                    Image(systemName: "xmark.circle.fill")
                }.buttonStyle(.plain).accessibilityLabel("Clear search")
            }
        }.foregroundStyle(secondaryInk).padding(.horizontal, 10).frame(maxWidth: .infinity, minHeight: 28)
            .background(secondaryInk.opacity(0.09), in: RoundedRectangle(cornerRadius: 8))
            .overlay(RoundedRectangle(cornerRadius: 8).stroke(focused ? aqua : line))
            .help(m.searchesLoadedRows ? prompt : "Press Return to search this page")
            .onAppear { if open?.wrappedValue == true { focused = true } }
            .onChange(of: focused) { _, focused in
                if !focused && m.draftSearch.isEmpty { open?.wrappedValue = false }
            }
            .onExitCommand(perform: escape)
    }
}
