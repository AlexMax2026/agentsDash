import Foundation

func number(_ value: Int?) -> String { value.map { $0.formatted() } ?? "—" }
func compact(_ value: Int?, digits: Int = 4) -> String {
    guard let value else { return "—" }
    return value.formatted(.number.notation(.compactName).precision(.significantDigits(1...digits)))
}
func countLabel(_ count: Int, _ singular: String) -> String { number(count) + " " + singular + (count == 1 ? "" : "s") }

func gigabytes(_ bytes: Double) -> String {
    let value = bytes / 1_073_741_824
    return value.formatted(.number.precision(.fractionLength(value < 10 ? 1 : 0))) + " GB"
}

func transferRate(_ bytes: Double) -> String {
    let (value, unit) = bytes >= 1e6 ? (bytes / 1e6, " MB/s") : bytes >= 1e3 ? (bytes / 1e3, " kB/s") : (bytes, " B/s")
    return value.formatted(.number.precision(.fractionLength(bytes >= 1e6 && value < 10 ? 1 : 0))) + unit
}

extension String {
    var known: String { isEmpty ? "Unknown" : self }
}

func limitPeriod(_ minutes: Int) -> String {
    minutes % 1440 == 0 ? "\(minutes / 1440)d" : minutes % 60 == 0 ? "\(minutes / 60)h" : "\(minutes)m"
}

func timeLeft(_ ms: Int) -> String {
    let total = max(0, ms) / 60_000
    let (days, hours) = (total / 1440, total / 60 % 24)
    return days > 0 ? "\(days)d \(hours)h" : hours > 0 ? "\(hours)h \(total % 60)m" : "\(total)m"
}
