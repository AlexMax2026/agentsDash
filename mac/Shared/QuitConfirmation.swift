import AppKit

// Asked once, by whichever app received the request to quit.
@MainActor
func confirmGatewayQuit(alternative: String? = nil) -> Bool {
    confirm(
        "Quit agentsDash and stop the gateway?",
        ["Apps connected through the local gateway will lose their connection.", alternative]
            .compactMap(\.self).joined(separator: " "),
        button: "Quit")
}

@MainActor
func confirm(_ question: String, _ detail: String, button: String) -> Bool {
    let alert = NSAlert()
    alert.messageText = question
    alert.informativeText = detail
    alert.addButton(withTitle: button)
    alert.addButton(withTitle: "Cancel")
    // A quit from the other app must not wait for this answer.
    alert.window.preventsApplicationTerminationWhenModal = false
    NSApp.activate()
    return alert.runModal() == .alertFirstButtonReturn
}
