import SwiftUI
import UniformTypeIdentifiers
import WebKit

struct AnnualPage: View {
    static let repository = URL(string: "https://github.com/AlexMax2026/agentsDash")!
    @ObservedObject var m: AppState
    @Environment(\.colorScheme) private var scheme
    @State private var report: Data?
    @State private var failure: String?

    var body: some View {
        Group {
            if let failure {
                ContentUnavailableView {
                    Label("Annual", systemImage: "exclamationmark.triangle")
                } description: { Text(failure) } actions: {
                    Button("Retry") { m.refresh() }
                }
            } else if let report, let file = Bundle.main.url(forResource: "index", withExtension: "html", subdirectory: "annual") {
                AnnualCanvas(file: file, report: report, light: scheme == .light, model: m) { failure = $0 }
            } else if report != nil {
                Text("Annual resources are missing from the app bundle.")
            } else {
                ProgressView("Reading History…")
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .task(id: m.revision) {
            failure = nil
            do {
                let result = try await Bridge.shared.fetchData(["annual"])
                try Task.checkCancellation()
                report = result
            } catch {
                if !Task.isCancelled { failure = error.localizedDescription }
            }
        }
    }
}

// WebKit runs only the artwork and controls. Native code owns history, navigation and PNG destinations.
private struct AnnualCanvas: NSViewRepresentable {
    let file: URL
    let report: Data
    let light: Bool
    let model: AppState
    let failed: (String) -> Void

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeNSView(context: Context) -> WKWebView {
        let config = WKWebViewConfiguration()
        config.websiteDataStore = .nonPersistent()
        config.userContentController.addScriptMessageHandler(context.coordinator, contentWorld: .page, name: "annual")
        let web = WKWebView(frame: .zero, configuration: config)
        web.navigationDelegate = context.coordinator
        web.loadFileURL(file, allowingReadAccessTo: file.deletingLastPathComponent())
        return web
    }

    func updateNSView(_ web: WKWebView, context: Context) {
        let coordinator = context.coordinator
        let changed = coordinator.page.report != report
        let theme = coordinator.page.light != light
        coordinator.page = self
        if coordinator.ready && (changed || theme) { coordinator.paint(web, includeData: changed) }
    }

    static func dismantleNSView(_ web: WKWebView, coordinator: Coordinator) {
        web.configuration.userContentController.removeScriptMessageHandler(forName: "annual", contentWorld: .page)
        web.navigationDelegate = nil
        web.stopLoading()
    }

    @MainActor final class Coordinator: NSObject, WKNavigationDelegate, WKScriptMessageHandlerWithReply {
        var page: AnnualCanvas
        var ready = false
        init(_ page: AnnualCanvas) { self.page = page }

        func webView(_ web: WKWebView, didFinish navigation: WKNavigation!) {
            ready = true
            paint(web, includeData: true)
        }

        func webView(_ web: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
            page.failed(error.localizedDescription)
        }

        func webView(_ web: WKWebView, decidePolicyFor action: WKNavigationAction) async -> WKNavigationActionPolicy {
            action.request.url == page.file ? .allow : .cancel
        }

        func paint(_ web: WKWebView, includeData: Bool) {
            web.callAsyncJavaScript(
                "AnnualDesktop.render(JSON.parse(payload), light)",
                arguments: ["payload": includeData ? String(decoding: page.report, as: UTF8.self) : "null", "light": page.light],
                in: nil, in: .page
            ) { [weak self] result in
                if case .failure(let error) = result { self?.page.failed(error.localizedDescription) }
            }
        }

        func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage,
                                   replyHandler: @escaping @MainActor @Sendable (Any?, String?) -> Void) {
            guard message.frameInfo.isMainFrame, message.webView?.url == page.file,
                  let values = message.body as? [String: String] else { return replyHandler(nil, "Invalid message") }
            switch values["action"] {
            case "history": page.model.navigate(.history)
            case "refresh": page.model.refresh()
            case "open":
                if let address = values["url"], let url = URL(string: address), url.scheme == "https" {
                    NSWorkspace.shared.open(url)
                }
            case "save":
                guard let name = values["name"], name == (name as NSString).lastPathComponent, name.hasSuffix(".png"),
                      let encoded = values["png"], let data = Data(base64Encoded: encoded),
                      data.starts(with: [137,80,78,71,13,10,26,10]) else { return replyHandler(nil, "Invalid PNG") }
                let panel = NSSavePanel()
                panel.allowedContentTypes = [.png]
                panel.nameFieldStringValue = name
                panel.begin { response in
                    guard response == .OK, let url = panel.url else { return replyHandler(false, nil) }
                    Task {
                        do {
                            try await Task.detached { try data.write(to: url, options: .atomic) }.value
                            if StarInvitation(defaults: .standard).answered {
                                replyHandler(["saved": true, "invite": false], nil)
                            } else {
                                replyHandler(true, nil)
                            }
                        } catch { replyHandler(nil, error.localizedDescription) }
                    }
                }
                return
            default: return replyHandler(nil, "Unknown action")
            }
            replyHandler(true, nil)
        }
    }
}
