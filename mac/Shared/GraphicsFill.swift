import SwiftUI

extension GraphicsContext {
    func fill(_ rects: [CGRect], _ color: Color) {
        guard !rects.isEmpty else { return }
        fill(Path { $0.addRects(rects) }, with: .color(color))
    }
}
