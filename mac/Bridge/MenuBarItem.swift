import Foundation
import ServiceManagement

enum MenuBarItem {
    static let url = Bundle.main.bundleURL
        .appendingPathComponent("Contents/Library/LoginItems/agentsDash Menu Bar.app")
    static var login: SMAppService { .loginItem(identifier: "local.agentsdash.monitor.menubar") }
}
