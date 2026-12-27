import CoreGraphics
import Foundation
import ImageIO

extension RuntimeViewNode {
  /// An update needs a visible first frame without any compatibility diagnostic.
  public var hasVisibleContent: Bool {
    visibility == .content
  }

  private enum Visibility {
    case empty, diagnostic, content
  }

  private var visibility: Visibility {
    switch self {
    case .empty, .spacer:
      return .empty
    case .diagnostic:
      return .diagnostic
    case .text(let value), .button(let value, _), .image(let value):
      return value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? .empty : .content
    case .column(let children, _, _), .row(let children, _, _):
      var result = Visibility.empty
      for child in children {
        switch child.visibility {
        case .diagnostic: return .diagnostic
        case .content: result = .content
        case .empty: continue
        }
      }
      return result
    case .scroll(let child, _), .layout(let child, _, _, _):
      return child.visibility
    case .frame(_, _, _, let png):
      return Self.hasVisiblePixels(png) ? .content : .empty
    }
  }

  private static func hasVisiblePixels(_ data: Data) -> Bool {
    guard let source = CGImageSourceCreateWithData(data as CFData, nil),
      let image = CGImageSourceCreateThumbnailAtIndex(
        source, 0,
        [
          kCGImageSourceCreateThumbnailFromImageAlways: true,
          kCGImageSourceThumbnailMaxPixelSize: 64,
        ] as CFDictionary),
      let context = CGContext(
        data: nil, width: 32, height: 64, bitsPerComponent: 8,
        bytesPerRow: 128, space: CGColorSpaceCreateDeviceRGB(),
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
          | CGBitmapInfo.byteOrder32Big.rawValue),
      let pixels = context.data?.assumingMemoryBound(to: UInt8.self)
    else { return false }
    context.draw(image, in: CGRect(x: 0, y: 0, width: 32, height: 64))
    var first: Int?
    for index in stride(from: 0, to: 32 * 64 * 4, by: 4) where pixels[index + 3] > 0 {
      if let first {
        if (0..<3).contains(where: { abs(Int(pixels[index + $0]) - Int(pixels[first + $0])) > 8 }) {
          return true
        }
      } else {
        first = index
      }
    }
    return false
  }
}
