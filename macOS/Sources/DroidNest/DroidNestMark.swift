import AppKit

enum DroidNestMark {
  // Normalized artwork in top-left coordinates. The eyes are even-odd cutouts.
  static func path(in rect: CGRect, compact: Bool = false) -> CGPath {
    let head = CGMutablePath()
    let center = CGPoint(x: 500, y: 640)
    let tip = CGPoint(x: 780, y: 42)
    let angle = atan2(tip.y - center.y, tip.x - center.x)
    let thickness: CGFloat = compact ? 51 : 40
    let gap = asin(thickness / 500)

    head.move(to: CGPoint(x: 0, y: 640))
    head.addArc(
      center: center, radius: 500, startAngle: -.pi, endAngle: angle - gap, clockwise: false)
    head.addArc(
      center: tip, radius: thickness, startAngle: angle - .pi / 2, endAngle: angle + .pi / 2,
      clockwise: false)
    head.addArc(center: center, radius: 500, startAngle: angle + gap, endAngle: 0, clockwise: false)
    head.closeSubpath()

    let radius: CGFloat = compact ? 75 : 63
    for x: CGFloat in [325, 675] {
      head.addEllipse(
        in: CGRect(x: x - radius, y: 440 - radius, width: radius * 2, height: radius * 2))
    }
    let scale = min(rect.width / 1000, rect.height / 640)
    var transform = CGAffineTransform(
      a: scale, b: 0, c: 0, d: scale,
      tx: rect.midX - 500 * scale, ty: rect.midY - 320 * scale)
    return head.copy(using: &transform)!
  }

  @MainActor static let menuIcon: NSImage = {
    let image = NSImage(size: NSSize(width: 18, height: 18), flipped: true) { rect in
      guard let context = NSGraphicsContext.current?.cgContext else { return false }
      context.setFillColor(NSColor.black.cgColor)
      context.addPath(path(in: rect, compact: true))
      context.fillPath(using: .evenOdd)
      return true
    }
    image.isTemplate = true
    return image
  }()
}
