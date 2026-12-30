import SwiftUI

// A mark that moves while something runs. Core Animation repeats it without waking the app, so the
// page can stay open all day.
struct LiveMark: NSViewRepresentable {
    enum Shape { case ring, beacon }
    let shape: Shape
    let color: Color

    func makeNSView(context: Context) -> LiveMarkView { LiveMarkView(shape) }

    func updateNSView(_ view: LiveMarkView, context: Context) {
        let resolved = color.resolve(in: context.environment).cgColor
        view.update(resolved, moving: context.environment.dashboardActive && !context.environment.accessibilityReduceMotion)
    }
}

final class LiveMarkView: NSView {
    private let shape: LiveMark.Shape
    private let base = CAShapeLayer(), mover = CAShapeLayer()
    private var moving = false

    init(_ shape: LiveMark.Shape) {
        self.shape = shape
        super.init(frame: .zero)
        wantsLayer = true
        layer?.masksToBounds = false
        // The beacon spreads from behind its dot. The arc runs over its ring.
        for part in shape == .beacon ? [mover, base] : [base, mover] { layer?.addSublayer(part) }
        setAccessibilityElement(false)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("Not used") }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    func update(_ color: CGColor, moving: Bool) {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        switch shape {
        case .ring:
            for part in [base, mover] {
                part.fillColor = nil
                part.lineWidth = 1.8
                part.lineCap = .round
            }
            base.strokeColor = color.copy(alpha: 0.28)
            mover.strokeColor = color
        case .beacon:
            base.fillColor = color
            mover.fillColor = color
            mover.opacity = 0
        }
        CATransaction.commit()
        self.moving = moving
        animate()
    }

    override func layout() {
        super.layout()
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        for part in [base, mover] {
            part.frame = bounds
            let center = CGPoint(x: bounds.midX, y: bounds.midY)
            let path = CGMutablePath()
            let end: CGFloat = shape == .ring && part === mover ? .pi / 2 : 2 * .pi
            path.addArc(center: center, radius: shape == .ring ? 5.6 : 3, startAngle: 0, endAngle: end, clockwise: false)
            part.path = path
        }
        CATransaction.commit()
    }

    // A layer loses its animations when it leaves the window.
    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        animate()
    }

    private func animate() {
        guard moving, window != nil else { return mover.removeAllAnimations() }
        guard mover.animationKeys()?.isEmpty != false else { return }
        let motion: CAAnimation
        switch shape {
        case .ring:
            let turn = CABasicAnimation(keyPath: "transform.rotation.z")
            turn.fromValue = 0
            turn.toValue = -2 * Double.pi
            turn.duration = 2.4
            motion = turn
        case .beacon:
            let spread = CABasicAnimation(keyPath: "transform.scale")
            spread.fromValue = 1
            spread.toValue = 3.2
            let fade = CABasicAnimation(keyPath: "opacity")
            fade.fromValue = 0.7
            fade.toValue = 0
            let both = CAAnimationGroup()
            both.animations = [spread, fade]
            both.duration = 1.8
            both.timingFunction = CAMediaTimingFunction(name: .easeOut)
            motion = both
        }
        motion.repeatCount = .infinity
        mover.add(motion, forKey: "live")
    }
}
