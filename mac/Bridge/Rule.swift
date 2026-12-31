import Foundation
import os

// Cache immutable answers from src/app/rules.rs across redraws.
final class Rule<Answer: Decodable & Sendable>: Sendable {
    private let ask: @Sendable (String) -> UnsafeMutablePointer<CChar>?
    private let known = OSAllocatedUnfairLock(initialState: [String: Answer]())

    init(_ ask: @escaping @Sendable (String) -> UnsafeMutablePointer<CChar>?) { self.ask = ask }

    func callAsFunction(_ text: String) -> Answer {
        known.withLock { known in
            if let answer = known[text] { return answer }
            guard let json = ask(text) else { fatalError("There is no answer for \(text)") }
            defer { agentsdash_free(json) }
            do {
                let answer = try JSONDecoder().decode(Answer.self, from: Data(bytes: json, count: strlen(json)))
                known[text] = answer
                return answer
            } catch { fatalError("The rules sent \(String(cString: json)): \(error)") }
        }
    }
}
