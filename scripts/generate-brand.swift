// Run from the repository root. See brand/README.md for the build command.
import AppKit
import CoreText
import ImageIO
import UniformTypeIdentifiers

private let ink = 0x101010
private let lime = 0xC3F96D
private let white = 0xFFFFFF
private let space = CGColorSpace(name: CGColorSpace.sRGB)!
private let base = URL(fileURLWithPath: "brand", isDirectory: true)

private struct Layer {
  let path: CGPath
  let color: Int

  init(_ path: CGPath, _ color: Int) {
    self.path = path
    self.color = color
  }

  init(_ rect: CGRect, _ color: Int) {
    self.init(CGPath(rect: rect, transform: nil), color)
  }
}

private func output(_ name: String) throws -> URL {
  let url = base.appendingPathComponent(name)
  try FileManager.default.createDirectory(
    at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
  return url
}

private func pathData(_ path: CGPath) -> String {
  var data = ""
  path.applyWithBlock { part in
    let element = part.pointee
    let (command, count): (String, Int)
    switch element.type {
    case .moveToPoint: (command, count) = ("M", 1)
    case .addLineToPoint: (command, count) = ("L", 1)
    case .addQuadCurveToPoint: (command, count) = ("Q", 2)
    case .addCurveToPoint: (command, count) = ("C", 3)
    case .closeSubpath: (command, count) = ("Z", 0)
    @unknown default: fatalError("Unknown path component")
    }
    data += command
    for index in 0..<count {
      let point = element.points[index]
      if index > 0 { data += " " }
      data += String(format: "%.2f %.2f", Double(point.x), Double(point.y))
    }
  }
  return data
}

private func draw(_ name: String, width: Int, height: Int, layers: [Layer], vector: Bool = true)
  throws
{
  guard
    let ctx = CGContext(
      data: nil, width: width, height: height, bitsPerComponent: 8,
      bytesPerRow: 0, space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
  else { throw CocoaError(.fileWriteUnknown) }
  ctx.translateBy(x: 0, y: CGFloat(height))
  ctx.scaleBy(x: 1, y: -1)
  for layer in layers {
    let rgb = [16, 8, 0].map { CGFloat((layer.color >> $0) & 255) / 255 }
    ctx.setFillColor(red: rgb[0], green: rgb[1], blue: rgb[2], alpha: 1)
    ctx.addPath(layer.path)
    ctx.fillPath(using: .evenOdd)
  }
  guard let image = ctx.makeImage(),
    let destination = CGImageDestinationCreateWithURL(
      try output(name + ".png") as CFURL, UTType.png.identifier as CFString, 1, nil)
  else { throw CocoaError(.fileWriteUnknown) }
  CGImageDestinationAddImage(destination, image, nil)
  guard CGImageDestinationFinalize(destination) else { throw CocoaError(.fileWriteUnknown) }
  if vector {
    var svg =
      #"<svg xmlns="http://www.w3.org/2000/svg" width="\#(width)" height="\#(height)" viewBox="0 0 \#(width) \#(height)" fill-rule="evenodd" role="img" aria-label="DroidNest">"#
      + "\n"
    for layer in layers {
      let color = String(format: "%06X", layer.color)
      svg += ##"  <path fill="#\##(color)" d="\##(pathData(layer.path))"/>"## + "\n"
    }
    try (svg + "</svg>\n").write(to: output(name + ".svg"), atomically: true, encoding: .utf8)
  }
}

private func wordmark(in rect: CGRect) -> CGPath {
  let font = CTFontCreateWithName("AvenirNext-Bold" as CFString, 128, nil)
  precondition(CTFontCopyPostScriptName(font) as String == "AvenirNext-Bold")
  let line = CTLineCreateWithAttributedString(
    NSAttributedString(
      string: "DroidNest",
      attributes: [.font: font, .kern: -1.8]))
  let path = CGMutablePath()
  for run in CTLineGetGlyphRuns(line) as! [CTRun] {
    let count = CTRunGetGlyphCount(run)
    var glyphs = [CGGlyph](repeating: 0, count: count)
    var points = [CGPoint](repeating: .zero, count: count)
    CTRunGetGlyphs(run, CFRange(), &glyphs)
    CTRunGetPositions(run, CFRange(), &points)
    for (glyph, point) in zip(glyphs, points) {
      let letter = CTFontCreatePathForGlyph(font, glyph, nil)!
      path.addPath(letter, transform: CGAffineTransform(translationX: point.x, y: point.y))
    }
  }
  let box = path.boundingBoxOfPath
  let scale = min(rect.width / box.width, rect.height / box.height)
  var transform = CGAffineTransform(
    a: scale, b: 0, c: 0, d: -scale,
    tx: rect.midX - scale * box.midX, ty: rect.midY + scale * box.midY)
  return path.copy(using: &transform)!
}

private func horizontal(in rect: CGRect, symbol: Int, text: Int) -> [Layer] {
  let scale = min(rect.width / 1200, rect.height / 180)
  let center = rect.midY
  let left = rect.midX - 600 * scale
  let mark = CGRect(x: left, y: center - 90 * scale, width: 264 * scale, height: 180 * scale)
  let word = CGRect(
    x: left + 318 * scale, y: center - 90 * scale, width: 882 * scale, height: 180 * scale)
  return [Layer(DroidNestMark.path(in: mark), symbol), Layer(wordmark(in: word), text)]
}

private func icon(in rect: CGRect, mac: Bool) -> [Layer] {
  let side = rect.width
  let inset = mac ? (side * 0.09765625).rounded() : 0
  let tile = rect.insetBy(dx: inset, dy: inset)
  let mask = CGMutablePath()
  // A continuous corner with long straight sections on all four edges.
  var transform = CGAffineTransform(translationX: tile.minX, y: tile.minY)
    .scaledBy(x: tile.width / 1000, y: tile.height / 1000)
  mask.move(to: CGPoint(x: 320, y: 0))
  var turn = CGAffineTransform.identity
  for _ in 0..<4 {
    mask.addLine(to: CGPoint(x: 680, y: 0), transform: turn)
    mask.addCurve(
      to: CGPoint(x: 1000, y: 320), control1: CGPoint(x: 918, y: 0),
      control2: CGPoint(x: 1000, y: 82), transform: turn)
    turn = turn.translatedBy(x: 1000, y: 0).rotated(by: .pi / 2)
  }
  mask.closeSubpath()
  let bounds = tile.insetBy(dx: tile.width * (side <= 32 ? 0.10 : 0.125), dy: 0)
  return [
    Layer(mask.copy(using: &transform)!, ink),
    Layer(DroidNestMark.path(in: bounds, compact: side <= 32), lime),
  ]
}

@main private enum Generate {
  static func main() throws {
    for (variant, symbol, text) in [
      ("black", ink, ink), ("white", white, white), ("lime", lime, white),
    ] {
      try draw(
        "logo/mark-" + variant, width: 1000, height: 640,
        layers: [
          Layer(DroidNestMark.path(in: CGRect(x: 0, y: 0, width: 1000, height: 640)), symbol)
        ])
      try draw(
        "logo/horizontal-" + variant, width: 2400, height: 360,
        layers: horizontal(
          in: CGRect(x: 0, y: 0, width: 2400, height: 360), symbol: symbol, text: text))
      try draw(
        "logo/stacked-" + variant, width: 1200, height: 800,
        layers: [
          Layer(DroidNestMark.path(in: CGRect(x: 230, y: 15, width: 740, height: 480)), symbol),
          Layer(wordmark(in: CGRect(x: 24, y: 565, width: 1152, height: 220)), text),
        ])
      if variant != "lime" {
        try draw(
          "logo/wordmark-" + variant, width: 1800, height: 330,
          layers: [
            Layer(wordmark(in: CGRect(x: 0, y: 0, width: 1800, height: 330)), text)
          ])
      }
    }
    let square = CGRect(x: 0, y: 0, width: 1024, height: 1024)
    try draw("app-icon", width: 1024, height: 1024, layers: icon(in: square, mac: false))
    try draw(
      "github/avatar", width: 1024, height: 1024,
      layers: [
        Layer(square, ink), Layer(DroidNestMark.path(in: square.insetBy(dx: 160, dy: 0)), lime),
      ])
    let banner = CGRect(x: 0, y: 0, width: 1600, height: 400)
    try draw(
      "github/banner", width: 1600, height: 400,
      layers: [
        Layer(banner, ink)
      ] + horizontal(in: banner.insetBy(dx: 340, dy: 0), symbol: lime, text: white))
    let top = CGRect(x: 0, y: 0, width: 1440, height: 400)
    let tiles = [
      Layer(top, ink),
      Layer(CGRect(x: 0, y: 400, width: 480, height: 400), 0xEFF1F3),
      Layer(CGRect(x: 480, y: 400, width: 480, height: 400), white),
      Layer(CGRect(x: 960, y: 400, width: 480, height: 400), lime),
      Layer(DroidNestMark.path(in: CGRect(x: 632, y: 506, width: 176, height: 116)), ink),
      Layer(wordmark(in: CGRect(x: 565, y: 643, width: 310, height: 62)), ink),
      Layer(DroidNestMark.path(in: CGRect(x: 1072, y: 510, width: 256, height: 180)), ink),
    ]
    try draw(
      "preview", width: 1440, height: 800,
      layers: tiles
        + horizontal(in: top.insetBy(dx: 300, dy: 0), symbol: lime, text: white)
        + icon(in: CGRect(x: 80, y: 440, width: 320, height: 320), mac: true), vector: false)
    for size in [16, 32, 128, 256, 512] {
      for scale in [1, 2] {
        let suffix = scale == 2 ? "@2x" : ""
        let pixels = size * scale
        let frame = CGRect(x: 0, y: 0, width: pixels, height: pixels)
        try draw(
          "macOS/DroidNest.iconset/icon_\(size)x\(size)" + suffix, width: pixels, height: pixels,
          layers: icon(in: frame, mac: true), vector: false)
      }
    }
    for scale in [1, 2] {
      let edge = 18 * scale
      try draw(
        "macOS/DroidNestTemplate" + (scale == 2 ? "@2x" : ""), width: edge, height: edge,
        layers: [
          Layer(
            DroidNestMark.path(in: CGRect(x: 0, y: 0, width: edge, height: edge), compact: true), 0)
        ], vector: false)
    }
    let iconutil = Process()
    iconutil.executableURL = URL(fileURLWithPath: "/usr/bin/iconutil")
    iconutil.arguments = ["-c", "icns", try output("macOS/DroidNest.iconset").path]
    try iconutil.run()
    iconutil.waitUntilExit()
    guard iconutil.terminationStatus == 0 else { throw CocoaError(.fileWriteUnknown) }
  }
}
