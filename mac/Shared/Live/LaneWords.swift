import Foundation

func timer(_ ms: Int) -> String {
    let s = max(0, ms / 1000)
    return s < 3600 ? String(format: "%d:%02d", s / 60, s % 60) : String(format: "%dh %02dm", s / 3600, s / 60 % 60)
}

func duration(_ ms: Int) -> String {
    func digits(_ value: Double) -> String { value.formatted(.number.precision(.fractionLength(0...1))) }
    let s = Double(max(0, ms)) / 1000
    if s < 10 { return digits(s) + " s" }
    if s < 90 { return "\(Int(s.rounded())) s" }
    if s < 600 { return digits(s / 60) + " min" }
    return s < 3600 ? "\(Int((s / 60).rounded())) min" : timer(ms)
}

func ago(_ ms: Int) -> String {
    let s = Double(max(0, ms)) / 1000
    if s < 90 { return "\(Int(s)) s ago" }
    if s < 5400 { return "\(Int((s / 60).rounded())) min ago" }
    return (s / 3600).formatted(.number.precision(.fractionLength(0...1))) + " h ago"
}

func needsLabel(_ count: Int) -> String { "\(count) session\(count == 1 ? " needs" : "s need") you" }
