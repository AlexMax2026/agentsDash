import Foundation

func byteLabel(_ value: Int?) -> String {
    guard let value else { return "—" }
    return ByteCountFormatter.string(fromByteCount: Int64(value), countStyle: .decimal)
}
func stamp(_ value: Int?) -> String {
    guard let value else { return "—" }
    return Date(timeIntervalSince1970: Double(value) / 1000).formatted(date: .abbreviated, time: .standard)
}
func historyDate(_ d: Date) -> String { d.formatted(.dateTime.month(.abbreviated).day().year()) }
private func isThisYear(_ d: Date) -> Bool { Calendar.current.isDate(d, equalTo: Date(), toGranularity: .year) }
func briefDay(_ ms: Int) -> String {
    let date = Date(ms: ms)
    return isThisYear(date) ? shortDay(date) : date.formatted(.dateTime.month(.abbreviated).year())
}
func exactDay(_ ms: Int) -> String {
    let date = Date(ms: ms)
    return isThisYear(date) ? shortDay(date) : historyDate(date)
}
func dateSpan(_ first: Int, _ last: Int) -> String {
    let a = Date(ms: first), b = Date(ms: last)
    if Calendar.current.isDate(a, inSameDayAs: b) { return historyDate(b) }
    let sameYear = Calendar.current.isDate(a, equalTo: b, toGranularity: .year)
    return (sameYear ? shortDay(a) : historyDate(a)) + " – " + historyDate(b)
}
func fullDay(_ d: Date) -> String { d.formatted(.dateTime.weekday(.abbreviated).month(.abbreviated).day().year()) }
func minutes(_ n: Int) -> String { n < 60 ? "\(n)m" : "\(n/60)h \(n%60)m" }
func shortBytes(_ n: Int?) -> String {
    guard let n else { return "—" }
    let digits = n >= 1_000_000_000 ? 3 : n >= 1_000_000 ? 2 : n >= 1000 ? 1 : 0
    return (Double(n) / pow(1000, Double(digits))).formatted(.number.precision(.fractionLength(0...1))) + " "
        + ["B", "kB", "MB", "GB"][digits]
}
func quantity(_ s: Stats, _ key: String) -> Double {
    switch key {
    case "Tokens": Double(s.tokens ?? 0)
    case "Input": Double(s.input ?? 0)
    case "Output": Double(s.output ?? 0)
    case "Sent": Double(s.sent)
    case "Received": Double(s.received)
    case "Sessions": Double(s.threads)
    case "Responses": Double(s.responses)
    case "Active time": Double(s.minutes)
    case "Models used": Double(s.models)
    case "First token": Double(s.ttft ?? 0)
    case "Output rate": s.outputPerMinute ?? 0
    default: Double(s.bytes ?? 0)
    }
}
func tokenRate(_ perMinute: Double) -> String { compact(Int(perMinute.rounded()), digits: 3) + " tok/min" }
func formatted(_ s: Stats, _ key: String) -> String {
    switch key {
    case "Bytes": shortBytes(s.bytes)
    case "Sent": shortBytes(s.sent)
    case "Received": shortBytes(s.received)
    case "Tokens": compact(s.tokens)
    case "Active time": minutes(s.minutes)
    case "Output rate": s.outputPerMinute.map(tokenRate) ?? "—"
    case "First token": s.ttft.map { "\(number($0)) ms" } ?? "—"
    default: number(Int(quantity(s, key)))
    }
}

func evalMoney(_ value: Double?) -> String {
    value.map { $0.formatted(.currency(code: "USD").precision(.fractionLength(2...6))) } ?? "Unknown"
}
func evalDistance(_ value: Double?) -> String {
    value.map { String(format: "%.4f", $0) } ?? "—"
}
func evalCounts(_ values: [String: Int]) -> String {
    values.keys.sorted().map { "\($0) × \(number(values[$0]))" }.joined(separator: "   ·   ")
}

func dollars(_ value: Double?) -> String {
    guard let value else { return "Unpriced" }
    if value > 0 && value < 0.0005 { return "<$0.001" }
    return "$" + value.formatted(.number.precision(.fractionLength(value >= 100 ? 0 : value >= 1 ? 2 : 3)))
}
func share(_ value: Double?, digits: Int = 1) -> String {
    value.map { $0.formatted(.percent.precision(.fractionLength(digits))) } ?? "—"
}
func portion(_ share: Double) -> String {
    share > 0 && share < 0.01 ? "<1%" : share.formatted(.percent.precision(.fractionLength(0)))
}

func weekday(_ time: Int) -> String { Date(ms: time).formatted(.dateTime.weekday(.abbreviated).day()) }
