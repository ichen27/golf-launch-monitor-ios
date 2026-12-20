import CoreVideo
import Foundation

/// A single ball under the current lighting. Raw sensor coordinates and radius
/// use the same 960 × 540 grid as PortraitTrigger. No color choice is stored
/// in the player's profile. Each stable lock supplies its own reference.
struct FoamAppearance {
  let center: Pixel
  let radius: Double
  private let color: SIMD3<Int>
  private let surround: SIMD3<Int>
  private let contrast: Int
  var lowContrast: Bool { contrast < 22 }

  private typealias RGB = SIMD3<Int>

  private static func distance(_ a: RGB, _ b: RGB) -> Int {
    max(abs(a.x - b.x), abs(a.y - b.y), abs(a.z - b.z))
  }

  /// Compare saturated colors by their channel differences, so the shaded
  /// side of the ball still matches. For neutral balls, intensity matters.
  func matchesColor(_ rgb: SIMD3<Int>) -> Bool {
    // A lighter or darker ball can share the hue of the mat.
    guard Self.distance(rgb, surround) * 3 > contrast else { return false }
    let span = color.max() - color.min()
    if span >= 50 {
      let current = rgb.max() - rgb.min()
      guard current >= max(32, span * 2 / 5) else { return false }
      let a = (rgb &- RGB(repeating: rgb.min())) &* span
      let b = (color &- RGB(repeating: color.min())) &* current
      guard Self.distance(a, b) * 4 <= span * current else { return false }
      if span >= contrast / 2 && contrast >= 60 { return true }
    }
    return Self.distance(rgb, color) <= min(65, max(10, contrast / 2))
  }

  /// Check only the original footprint at sensor cadence. Require a patch of
  /// matching pixels, while allowing small shifts and partial club coverage.
  func matches(_ pixel: CVPixelBuffer, near point: Pixel) -> Bool {
    guard (20...939).contains(point.x), (20...519).contains(point.y) else { return false }
    return Self.read(pixel) { frame in
      let x = Int((2 * point.x).rounded()) + 1
      let y = Int((2 * point.y).rounded()) + 1
      let step = max(2, Int((radius * 0.6).rounded()))
      var hits = 0
      for j in -4...4 {
        for i in -4...4 where i * i + j * j <= 18 {
          if matchesColor(frame[x + i * step, y + j * step]) {
            hits += 1
            if hits >= 8 {
              // A flipped mat can expose a surface the same color as the ball.
              // A returning ball should occupy a limited area around the lock.
              let outer = Int((radius * 3.6).rounded())
              var spread = 0
              for dy in [-outer, 0, outer] {
                for dx in [-outer, 0, outer] where dx != 0 || dy != 0 {
                  if matchesColor(frame[x + dx, y + dy]) { spread += 1 }
                }
              }
              return spread < 6
            }
          }
        }
      }
      return false
    } ?? false
  }

  /// Coarse search runs only while acquiring. Use a projection along the
  /// local mat-to-ball RGB difference instead of assuming a bright center.
  static func find(_ pixel: CVPixelBuffer, in zone: PortraitZone) -> FoamAppearance? {
    guard zone.valid else { return nil }
    return read(pixel) { frame -> FoamAppearance? in
      var best: FoamAppearance?
      var highest = 0
      for v in stride(from: zone.minY - 1, through: zone.maxY + 1, by: 3) {
        for u in stride(from: zone.minX - 1, through: zone.maxX + 1, by: 3) {
          let x = 2 * u + 1
          let y = 2 * v + 1
          let core = frame[x, y]
          let left = frame[x - 21, y]
          let right = frame[x + 21, y]
          if distance(core, left) < 12 && distance(core, right) < 12 { continue }
          let top = frame[x, y - 21]
          let bottom = frame[x, y + 21]
          if distance(core, top) < 12 && distance(core, bottom) < 12 { continue }
          let mat = (left &+ right &+ top &+ bottom) / 4
          guard distance(core, mat) >= 12,
            let disk = frame.disk(x, y, core: core, mat: mat, zone: zone),
            disk.score > highest
          else { continue }
          highest = disk.score
          best = disk.ball
        }
      }
      return best
    } ?? nil
  }

  private static func read<T>(_ pixel: CVPixelBuffer, _ body: (Raster) -> T) -> T? {
    guard CVPixelBufferGetWidth(pixel) == 1920, CVPixelBufferGetHeight(pixel) == 1080,
      CVPixelBufferGetPixelFormatType(pixel) == kCVPixelFormatType_32BGRA,
      CVPixelBufferLockBaseAddress(pixel, .readOnly) == kCVReturnSuccess
    else { return nil }
    defer { CVPixelBufferUnlockBaseAddress(pixel, .readOnly) }
    guard let bytes = CVPixelBufferGetBaseAddress(pixel)?.assumingMemoryBound(to: UInt8.self)
    else { return nil }
    return body(Raster(bytes: bytes, row: CVPixelBufferGetBytesPerRow(pixel)))
  }

  private struct Raster {
    let bytes: UnsafePointer<UInt8>
    let row: Int

    subscript(_ x: Int, _ y: Int) -> RGB {
      let p = row * y + 4 * x
      return RGB(Int(bytes[p + 2]), Int(bytes[p + 1]), Int(bytes[p]))
    }

    private static let rays = (0..<16).map { i in
      let angle = Double(i) * .pi / 8
      return (cos(angle), sin(angle))
    }

    func disk(_ x: Int, _ y: Int, core: RGB, mat: RGB, zone: PortraitZone)
      -> (ball: FoamAppearance, score: Int)?
    {
      let direction = core &- mat
      func projection(_ rgb: RGB) -> Int {
        let d = rgb &- mat
        return d.x * direction.x + d.y * direction.y + d.z * direction.z
      }
      let cutoff = projection(core) / 3
      func chord(_ dx: Int, _ dy: Int) -> (offset: Int, width: Int)? {
        var a = 1
        var b = 1
        while a <= 23 && projection(self[x - dx * a, y - dy * a]) >= cutoff { a += 1 }
        while b <= 23 && projection(self[x + dx * b, y + dy * b]) >= cutoff { b += 1 }
        let width = a + b - 1
        guard a <= 23, b <= 23, (10...35).contains(width) else { return nil }
        return (b - a, width)
      }
      guard let h = chord(1, 0), let v = chord(0, 1), abs(h.width - v.width) <= 6 else {
        return nil
      }
      let cx = Double(x) + Double(h.offset) / 2
      let cy = Double(y) + Double(v.offset) / 2
      let center = Pixel(((cx - 0.5) / 2).rounded(), ((cy - 0.5) / 2).rounded())
      guard zone.contains(center) else { return nil }
      // The zone's 20-pixel margin accommodates the longest spoke, even
      // with subpixel chord midpoints and a 35-native-pixel diameter.
      let r = Double(h.width + v.width) / 4
      var inside = RGB.zero
      var outside = RGB.zero
      var edges = 0
      var innerMisses = 0
      var outerHits = 0
      for (dx, dy) in Self.rays {
        func sample(_ scale: Double) -> RGB {
          self[Int((cx + scale * r * dx).rounded()), Int((cy + scale * r * dy).rounded())]
        }
        // An angled mat label can pass the horizontal and vertical chords.
        // Check the outline in all 16 directions, allowing two noisy samples
        // on either side of the expected rim.
        if projection(sample(0.75)) < cutoff { innerMisses += 1 }
        if projection(sample(1.23)) >= cutoff { outerHits += 1 }
        guard innerMisses <= 2, outerHits <= 2 else { return nil }
        let a = sample(0.53)
        let b = sample(1.34)
        let c = sample(1.85)
        guard projection(a) - max(projection(b), projection(c)) >= cutoff else { continue }
        edges += 1
        inside &+= a
        outside &+= b
      }
      guard edges >= (r < 8 ? 14 : 12) else { return nil }
      let color = inside / edges
      let surround = outside / edges
      let contrast = FoamAppearance.distance(color, surround)
      guard contrast >= 12 else { return nil }
      let score =
        10 * edges + min(120, contrast) - 3 * abs(h.width - v.width)
        - abs(Int(2 * r) - 22)
      return (
        FoamAppearance(
          center: center, radius: r / 2, color: color, surround: surround, contrast: contrast),
        score
      )
    }
  }
}
