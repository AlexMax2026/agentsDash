import Foundation
import Security

// The root daemon behind "Power per agent". It answers one question, changes nothing on this Mac,
// and ends ten seconds after its last client. launchd starts it again for the next one.
final class PowerListener: NSObject, NSXPCListenerDelegate, PowerService, @unchecked Sendable {
    private let queue = DispatchQueue(label: PowerIdentity.service + ".clients")
    private var clients = 0
    private let sampler = PowerSampler()

    func listener(_ listener: NSXPCListener, shouldAcceptNewConnection connection: NSXPCConnection) -> Bool {
        connection.exportedInterface = NSXPCInterface(with: (any PowerService).self)
        connection.exportedObject = self
        connection.invalidationHandler = { [weak self] in self?.left() }
        queue.sync { clients += 1 }
        connection.resume()
        return true
    }

    func read(reply: @escaping @Sendable (Data?) -> Void) {
        reply(sampler.latest().flatMap { try? JSONEncoder().encode($0) })
    }

    private func left() {
        queue.async {
            self.clients -= 1
            guard self.clients <= 0 else { return }
            self.sampler.stop()
            self.queue.asyncAfter(deadline: .now() + 10) {
                if self.clients <= 0 { exit(0) }
            }
        }
    }
}

@main
enum PowerHelperMain {
    static func main() {
        guard let requirement = requirement() else {
            FileHandle.standardError.write(Data("This copy has no signing team.\n".utf8))
            exit(EXIT_FAILURE)
        }
        let listener = NSXPCListener(machServiceName: PowerIdentity.service)
        listener.setConnectionCodeSigningRequirement(requirement)
        // The listener does not keep its delegate.
        let service = PowerListener()
        listener.delegate = service
        listener.resume()
        withExtendedLifetime(service) { dispatchMain() }
    }

    // Only the menu bar app signed by the same team may ask. A helper without a team trusts nobody.
    private static func requirement() -> String? {
        var code: SecCode?
        var file: SecStaticCode?
        var details: CFDictionary?
        guard SecCodeCopySelf([], &code) == errSecSuccess, let code,
            SecCodeCopyStaticCode(code, [], &file) == errSecSuccess, let file,
            SecCodeCopySigningInformation(file, SecCSFlags(rawValue: kSecCSSigningInformation), &details) == errSecSuccess,
            let team = (details as? [String: Any])?[kSecCodeInfoTeamIdentifier as String] as? String else { return nil }
        return "identifier \"\(PowerIdentity.client)\" and anchor apple generic"
            + " and certificate leaf[subject.OU] = \"\(team)\""
    }
}
