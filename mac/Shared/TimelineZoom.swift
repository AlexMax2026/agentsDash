import SwiftUI

// Only the axis and its toolbar title follow the gesture. Commit once so the helper and
// saved preferences never have to keep up with every movement of the pointer.
@MainActor @Observable
final class TimelineZoom {
    private let page: Page
    private let limits: ClosedRange<Int>
    private(set) var preview: Int?
    private var wheel: Double?
    private var pending: Task<Void, Never>?

    init(page: Page, limits: ClosedRange<Int>) {
        self.page = page
        self.limits = limits
    }

    private func bounded(_ value: Double) -> Double {
        min(Double(limits.upperBound), max(Double(limits.lowerBound), value))
    }

    func magnify(_ scale: Double, from minutes: Int) {
        guard scale > 0, scale.isFinite else { return }
        pending?.cancel()
        wheel = nil
        preview = Int(bounded(Double(minutes) / scale).rounded())
    }

    func drag(_ distance: CGFloat, from minutes: Int) {
        magnify(exp2(distance / 160), from: minutes)
    }

    func scroll(_ delta: Double, precise: Bool, in m: AppState) {
        guard delta != 0, delta.isFinite, preview == nil || wheel != nil else { return }
        // Keep fractional trackpad deltas. One mouse notch always changes at least one minute.
        let base = wheel ?? Double(m.minutes)
        let scaled = base * exp(-delta * (precise ? 0.003 : 0.048))
        let value = bounded(!precise && abs(scaled - base) < 1 ? base + (delta > 0 ? -1 : 1) : scaled)
        wheel = value
        preview = Int(value.rounded())
        pending?.cancel()
        pending = Task { [weak self, weak m] in
            do { try await Task.sleep(for: .milliseconds(140)) } catch { return }
            if let m { self?.finish(in: m) }
        }
    }

    func finish(in m: AppState) {
        guard let preview, m.page == page else { return cancel() }
        m.setMinutes(preview)
    }

    func cancel() {
        pending?.cancel()
        pending = nil
        wheel = nil
        preview = nil
    }
}

// Scrolling always moves the page. A mouse cannot pinch, so ⌘ turns its wheel into a zoom.
// SwiftUI hands wheel events to the list first, so observe them for just this window's timeline.
struct TimelineWheel: NSViewRepresentable {
    let zoom: (Double, Bool) -> Void

    func makeNSView(context: Context) -> WheelArea { WheelArea() }
    func updateNSView(_ area: WheelArea, context: Context) { area.input = self }
    static func dismantleNSView(_ area: WheelArea, coordinator: ()) { area.stop() }

    final class WheelArea: NSView {
        var input: TimelineWheel?
        private var monitor: Any?
        override func hitTest(_ point: NSPoint) -> NSView? { nil }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            stop()
            guard window != nil else { return }
            monitor = NSEvent.addLocalMonitorForEvents(matching: .scrollWheel) { [weak self] event in
                guard let self else { return event }
                return handle(event)
            }
        }

        // Nil keeps the event from the page.
        func handle(_ event: NSEvent) -> NSEvent? {
            guard let input, let window, event.window === window,
                event.modifierFlags.contains(.command), event.scrollingDeltaY != 0,
                !isHiddenOrHasHiddenAncestor,
                visibleRect.contains(convert(event.locationInWindow, from: nil)) else { return event }
            if event.momentumPhase.isEmpty {
                input.zoom(event.scrollingDeltaY, event.hasPreciseScrollingDeltas)
            }
            return nil
        }

        func stop() {
            if let monitor { NSEvent.removeMonitor(monitor) }
            monitor = nil
        }
    }
}
