import SwiftUI

struct NetworkPage: View {
    @ObservedObject var m: AppState

    var body: some View {
        TrafficList(m: m, replacement: m.view.networkTab == "Process sockets" ? AnyView(SocketsView(m: m)) : nil)
    }
}
