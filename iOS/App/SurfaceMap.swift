import CoreVideo
import Foundation
import simd

/// A connected patch of similar-looking ground on the assumed level plane.
/// This is a visual placement guide. It never supplies depth or flight data.
struct SurfaceMap {
  static let columns = 64, rows = 36
  static let step = 15
  private var mask = [Bool](repeating: false, count: columns * rows)
  private(set) var count = 0
  var visible: Bool { count >= 24 }

  func contains(_ point: Pixel) -> Bool {
    guard point.x >= 0, point.y >= 0, point.x < 960, point.y < 540 else { return false }
    return mask[Int(point.y) / Self.step * Self.columns + Int(point.x) / Self.step]
  }

  /// Take sparse samples off the capture queue. A median of five points per
  /// tile suppresses small reflections, dimples and gaps between floorboards.
  struct Samples {
    let colors: [SIMD3<Float>]
    init?(luma: UnsafePointer<UInt8>, width: Int, height: Int, stride: Int) {
      guard width >= columns, height >= rows, stride >= width else { return nil }
      colors = (0..<(columns * rows)).map { index in
        let x = index % columns * step + 7
        let y = index / columns * step + 7
        func sample(_ dx: Int, _ dy: Int) -> UInt8 {
          luma[((y + dy) * height / 540) * stride + (x + dx) * width / 960]
        }
        let a = sample(-4, -4), b = sample(0, 0), c = sample(4, 4)
        return SIMD3(repeating: Float(max(min(a, b), min(max(a, b), c))))
      }
    }

    init?(_ image: CVPixelBuffer) {
      guard CVPixelBufferGetPixelFormatType(image) == kCVPixelFormatType_32BGRA,
        CVPixelBufferLockBaseAddress(image, .readOnly) == kCVReturnSuccess
      else { return nil }
      defer { CVPixelBufferUnlockBaseAddress(image, .readOnly) }
      guard let data = CVPixelBufferGetBaseAddress(image)?.assumingMemoryBound(to: UInt8.self)
      else { return nil }
      let w = CVPixelBufferGetWidth(image)
      let h = CVPixelBufferGetHeight(image)
      let stride = CVPixelBufferGetBytesPerRow(image)
      func read(_ x: Int, _ y: Int) -> SIMD3<Float> {
        let i = (y * h / 540) * stride + 4 * (x * w / 960)
        return SIMD3(Float(data[i + 2]), Float(data[i + 1]), Float(data[i]))
      }
      colors = (0..<(columns * rows)).map { index in
        let x = index % columns * step + 7
        let y = index / columns * step + 7
        let samples = [
          read(x, y), read(x - 4, y - 4), read(x + 4, y - 4), read(x - 4, y + 4),
          read(x + 4, y + 4),
        ]
        return samples.sorted { $0.sum() < $1.sum() }[2]
      }
    }
  }

  init() {}
  init(_ samples: Samples, zone: PlacementZone, calibration: Calibration) {
    self.init(samples, center: zone.center, calibration: calibration)
  }

  init(_ samples: Samples, center: Pixel, calibration: Calibration) {
    guard calibration.focal > 100, abs(simd_length(calibration.up) - 1) < 0.025,
      calibration.height > 0 else { return }
    // The lower half of the preview is +X on an upright phone. Near a
    // straight-down mount use the image rows as the sampling direction.
    let vertical = SIMD2(-calibration.up.x, calibration.up.y)
    let downImage = simd_length(vertical) > 0.05 ? simd_normalize(vertical) : SIMD2(0, 1)
    let acrossImage = SIMD2(downImage.y, -downImage.x)
    let colors = samples.colors
    var eligible = [Bool](repeating: false, count: colors.count)
    var seeds = [Int]()
    for i in colors.indices {
      let point = Self.point(i)
      let ray = calibration.ray(point)
      let down = -simd_dot(ray, calibration.up)
      guard down > 0.01, calibration.height * simd_length(ray) / down < 6,
        colors[i].max() > 24
      else { continue }
      eligible[i] = true
      let delta = SIMD2(point.x - center.x, point.y - center.y)
      if abs(simd_dot(acrossImage, delta)) < 55 && (18...76).contains(simd_dot(downImage, delta)) {
        seeds.append(i)
      }
    }
    guard seeds.count >= 6 else { return }
    // Use the lower interior of the square as the surface sample. Reject
    // dissimilar neighbors even when the overall color is close to the seed.
    let median = seeds.sorted { colors[$0].sum() < colors[$1].sum() }[seeds.count / 2]
    let base = colors[median]
    func similar(_ a: SIMD3<Float>, _ b: SIMD3<Float>, brightness: Float, tint: Float) -> Bool {
      let diff = a - b
      let mean = diff.sum() / 3
      return abs(mean) < brightness && simd_abs(diff - mean).max() < tint
    }
    var queue = [median]
    mask[median] = true
    while let i = queue.popLast() {
      count += 1
      for n in [i - Self.columns, i + Self.columns, i - 1, i + 1] {
        guard mask.indices.contains(n), !mask[n], eligible[n],
          abs(n % Self.columns - i % Self.columns) <= 1,
          similar(colors[n], colors[i], brightness: 36, tint: 22),
          similar(colors[n], base, brightness: 80, tint: 36)
        else { continue }
        mask[n] = true
        queue.append(n)
      }
    }
  }
  static func point(_ i: Int) -> Pixel {
    Pixel(Double(i % columns * step + 7), Double(i / columns * step + 7))
  }

  /// Project evenly spaced 15 cm intervals into the estimated ground patch.
  func grid(_ calibration: Calibration, zone: PlacementZone) -> [Pixel] {
    guard visible else { return [] }
    let up = calibration.up
    let ray = calibration.ray(zone.center)
    let down = -simd_dot(up, ray)
    guard down > 0.01 else { return [] }
    let center = ray * (calibration.height / down)
    let right = simd_normalize(simd_cross(up, V3(0, 0, 1)))
    let forward = simd_cross(right, up)
    var points = [Pixel]()
    for row in -28...28 {
      let origin = center + forward * (Double(row) * 0.15)
      for col in -22...22 {
        let p = origin + right * (Double(col) * 0.15)
        guard p.z > 0.1 else { continue }
        let mark = calibration.project(p)
        if contains(mark) { points.append(mark) }
      }
    }
    return points
  }
}
