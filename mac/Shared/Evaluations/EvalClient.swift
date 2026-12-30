import Foundation

private struct EvalError: Decodable { let error: String }
extension Bridge {
    static let evaluations = Bridge()
    func evaluation(_ operation: String, _ request: EvalRequest, file: Data? = nil) throws -> Data {
        let data = try run(["eval", operation], input: file ?? JSONEncoder().encode(request))
        if let problem = try? JSONDecoder().decode(EvalError.self, from: data) {
            throw Failure(message: problem.error)
        }
        return data
    }
    func eval<T: Decodable & Sendable>(
        _ type: T.Type, _ op: String, _ request: EvalRequest, file: Data? = nil
    ) throws -> T {
        let refresh = op == "list" || op == "jobs"
        if refresh { try Task.checkCancellation() }
        let data = try evaluation(op, request, file: file)
        if refresh { try Task.checkCancellation() }
        return try JSONDecoder().decode(type, from: data)
    }
}
