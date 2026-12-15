import CoreGraphics
import Foundation

enum ScreenHem {
  static func fit(_ frame: CGImage, left: Pixel, right: Pixel) -> (Pixel, Pixel)? {
    guard let context = CGContext(data: nil, width: 960, height: 540, bitsPerComponent: 8,
      bytesPerRow: 960, space: CGColorSpaceCreateDeviceGray(), bitmapInfo: 0),
      let data = context.data else { return nil }
    context.draw(frame, in: CGRect(x: 0, y: 0, width: 960, height: 540))
    let gray = data.assumingMemoryBound(to: UInt8.self)
    return fit(left: left, right: right) { x, y in Double(gray[y * 960 + x]) }
  }

  // Find the onset of the floor in each column and robustly fit the physical seam.
  static func fit(left: Pixel, right: Pixel, level: (Int, Int) -> Double) -> (Pixel, Pixel)? {
    let width = right.x - left.x
    guard width >= 100, left.x >= 0, right.x <= 959,
      (12...525).contains(left.y), (12...525).contains(right.y) else { return nil }
    var points = [Pixel]()
    for x in Int(left.x.rounded(.up))..<Int(right.x.rounded()) {
      let t = (Double(x) - left.x) / width
      let y = Int((left.y + (right.y - left.y) * t).rounded())
      let profile = (-11...13).map { i in
        0.2 * level(x, y + i - 1) + 0.6 * level(x, y + i) + 0.2 * level(x, y + i + 1)
      }
      let floor = profile.suffix(5).reduce(0, +) / 5
      guard let i = profile.firstIndex(where: { $0 < floor + 5 }), i > 0, i < 24 else { continue }
      points.append(Pixel(t, Double(y + i - 11)))
    }
    guard Double(points.count) >= 0.6 * width else { return nil }
    var a = left.y, b = right.y - left.y
    for _ in 0..<12 {
      var w = 0.0, x = 0.0, y = 0.0, xx = 0.0, xy = 0.0
      for p in points {
        let weight = 1 / hypot(0.75, a + b * p.x - p.y)
        w += weight
        x += weight * p.x
        y += weight * p.y
        xx += weight * p.x * p.x
        xy += weight * p.x * p.y
      }
      guard xx * w > x * x else { return nil }
      b = (xy * w - x * y) / (xx * w - x * x)
      a = (y - b * x) / w
    }
    let residual = points.map { abs(a + b * $0.x - $0.y) }.sorted()
    guard residual[residual.count / 2] <= 1.5, abs(a - left.y) <= 10,
      abs(a + b - right.y) <= 10 else { return nil }
    return (Pixel(left.x, a), Pixel(right.x, a + b))
  }
}
