import CoreGraphics
import Foundation
import simd

/// Fit a known-size ball to full-resolution preview frames. The contour
/// determines the vertical drop. Either lens or tee height must be known.
enum BallSilhouette {
  private typealias Point = SIMD2<Double>
  private static let side = 81

  static func estimate(_ images: [CGImage], setup: Calibration) -> Calibration? {
    guard setup.foam == nil, setup.up.y > 0.7 else { return nil }
    return measure(images, setup: setup, portrait: false)
  }

  /// Vertical distance from lens to the bottom of the ball, in metres.
  /// The same observation gives lens height only for a ball on the mat.
  static func portraitDrop(_ frame: CGImage, at ball: Pixel, up: V3, focal: Double,
    foam: PracticeBall?) -> Double? {
    portraitFit(frame, at: ball, up: up, focal: focal, foam: foam)?.height
  }

  /// The image is native 1080p. The projection, seed and fitted center use
  /// 960 × 540 pixel centers throughout, including the half-pixel offset.
  static func portraitFit(_ frame: CGImage, at ball: Pixel, up: V3, focal: Double,
    foam: PracticeBall?) -> Calibration? {
    guard up.x < -0.7, foam?.isValid != false else { return nil }
    var setup = Calibration.initial
    setup.up = up
    setup.focal = focal
    setup.foam = foam
    setup.ball = ball
    return measure([frame], setup: setup, portrait: true)
  }

  private static func measure(_ images: [CGImage], setup: Calibration, portrait: Bool) -> Calibration? {
    guard !images.isEmpty, (100...4000).contains(setup.focal),
      abs(simd_length(setup.up) - 1) < 0.01,
      (0...Calibration.maximumTee).contains(setup.tee), (20...939).contains(setup.ball.x),
      (20...519).contains(setup.ball.y), setup.k1.isFinite
    else { return nil }
    let x = Int((2 * setup.ball.x + 0.5).rounded(.toNearestOrEven))
    let y = Int((2 * setup.ball.y + 0.5).rounded(.toNearestOrEven))
    let rect = CGRect(x: x - 40, y: y - 40, width: side, height: side)
    guard let patch = average(images, rect, color: setup.foam != nil) else { return nil }
    let offset = Point(Double(x) - 0.5, Double(y) - 0.5)
    // A tee or hard shadow can hide the lower arc.
    if let full = fit(patch, offset, setup, upper: false) { return full }
    // The partial-arc fallback assumes landscape gravity.
    return portrait ? nil : fit(patch, offset, setup, upper: true)
  }

  private static func average(_ images: [CGImage], _ rect: CGRect, color: Bool) -> [Double]? {
    let area = side * side
    guard
      let ctx = CGContext(
        data: nil, width: side, height: side, bitsPerComponent: 8, bytesPerRow: side * 4,
        space: CGColorSpaceCreateDeviceRGB(),
        bitmapInfo: CGBitmapInfo.byteOrder32Big.rawValue
          | CGImageAlphaInfo.premultipliedLast.rawValue),
      let bytes = ctx.data?.assumingMemoryBound(to: UInt8.self)
    else { return nil }
    var result = [Double](repeating: 0, count: area)
    for frame in images {
      guard frame.width == 1920, frame.height == 1080, let crop = frame.cropping(to: rect)
      else { return nil }
      ctx.draw(crop, in: CGRect(origin: .zero, size: rect.size))
      // Blue separates a white ball from yellow-green turf.
      // Colored foam may be darker than turf. Project RGB onto the
      // difference between the center and the surrounding mat.
      if color {
        func rgb(_ i: Int) -> V3 {
          V3(Double(bytes[4*i]), Double(bytes[4*i+1]), Double(bytes[4*i+2]))
        }
        let core = rgb(area / 2)
        let surround = [0, side-1, area-side, area-1].map(rgb).reduce(V3.zero, +) / 4
        guard simd_length(core - surround) >= 40 else { return nil }
        let axis = simd_normalize(core - surround)
        for i in 0..<area { result[i] += simd_dot(rgb(i), axis) / Double(images.count) }
      } else {
        for i in 0..<area { result[i] += Double(bytes[4 * i + 2]) / Double(images.count) }
      }
    }
    // Separable Gaussian blur with a 0.75 pixel standard deviation.
    let weights = (-3...3).map { exp(-Double($0 * $0) / 1.125) }
    let total = weights.reduce(0, +)
    for step in [1, side] {
      let input = result
      for i in (3 * step)..<(area - 3 * step) {
        var sum = 0.0
        for j in -3...3 { sum += input[i + j * step] * weights[j + 3] }
        result[i] = sum / total
      }
    }
    return result
  }

  /// Bicubic interpolation of the smoothed patch at subpixel offsets.
  private static func sample(_ image: [Double], _ p: Point) -> Double {
    func cubic(_ a: Double, _ b: Double, _ c: Double, _ d: Double, _ t: Double) -> Double {
      let quadratic = 2 * a - 5 * b + 4 * c - d
      let cubic = 3 * (b - c) + d - a
      return b + 0.5 * t * (c - a + t * (quadratic + t * cubic))
    }
    let x = p.x + 40
    let y = p.y + 40
    let i = Int(x)
    let j = Int(y)
    func row(_ k: Int) -> Double {
      let b = k * side + i
      return cubic(image[b - 1], image[b], image[b + 1], image[b + 2], x - Double(i))
    }
    return cubic(row(j - 1), row(j), row(j + 1), row(j + 2), y - Double(j))
  }

  // Robust least squares in center x, center y and apparent radius.
  private static func refine(_ seed: V3, _ errors: (V3) -> [Double]) -> V3? {
    var q = seed
    for _ in 0..<12 {
      let r = errors(q)
      let dx = errors(q + V3(0.001, 0, 0))
      let dy = errors(q + V3(0, 0.001, 0))
      var a = matrix_identity_double3x3 * 0.0001
      var b = V3.zero
      for i in r.indices {
        let row = V3(1000 * (dx[i] - r[i]), 1000 * (dy[i] - r[i]), -1)
        let weight = 1 / hypot(0.4, r[i])
        for k in 0..<3 { a[k] += row * (row[k] * weight) }
        b += row * (r[i] * weight)
      }
      let step = a.inverse * b
      q -= step
      guard hypot(q.x, q.y) <= 8, (8...20).contains(q.z) else { return nil }
      if simd_length(step) < 0.001 { break }
    }
    return q
  }

  private static func fit(_ patch: [Double], _ offset: Point, _ setup: Calibration, upper: Bool)
    -> Calibration?
  {
    let angles = upper ? 165..<375 : 0..<360
    let directions = stride(from: angles.lowerBound, to: angles.upperBound, by: 2).map {
      let a = Double($0) * .pi / 180
      return Point(cos(a), sin(a))
    }
    var q = upper ? V3(1, 4, 14) : V3(0, 2, 14)
    var contour = [Point]()
    for span in [6, 3, 2] {
      contour.removeAll(keepingCapacity: true)
      let center = Point(q.x, q.y)
      for direction in directions {
        let start = q.z - Double(span)
        var previous = sample(patch, center + direction * start)
        var current = sample(patch, center + direction * (start + 0.1))
        var peak = 0.0
        var edge = 0.0
        for j in 1..<(span * 20) {
          let distance = start + Double(j) * 0.1
          let next = sample(patch, center + direction * (distance + 0.1))
          let slope = (previous - next) * 5
          if slope > peak {
            peak = slope
            edge = distance
          }
          previous = current
          current = next
        }
        if peak > 12, abs(edge - q.z) < Double(span) - 0.11 {
          contour.append(center + direction * edge)
        }
      }
      guard contour.count * 5 >= directions.count * 3,
        let fitted = refine(
          q,
          { candidate in
            let c = Point(candidate.x, candidate.y)
            return contour.map { simd_length($0 - c) - candidate.z }
          })
      else { return nil }
      q = fitted
    }

    func pixel(_ p: Point) -> Pixel {
      let xy = (p + offset) * 0.5
      return Pixel(xy.x, xy.y)
    }
    func ray(_ p: Point) -> V3 { simd_normalize(setup.ray(pixel(p))) }
    let rays = contour.map(ray)
    // Tangent rays lie on a cone with sin(half-angle) = radius / range.
    // Fit the cone in full-resolution focal units, allowing lens distortion.
    let focal = setup.focal * 2
    func errors(_ p: V3) -> [Double] {
      let axis = ray(Point(p.x, p.y))
      return rays.map { simd_length(simd_cross($0, axis)) * focal - p.z }
    }
    guard let sphere = refine(q, errors) else { return nil }
    let residual = errors(sphere)
    guard residual.reduce(0, { $0 + $1 * $1 }) <= 0.75 * 0.75 * Double(residual.count)
    else { return nil }
    let center = Point(sphere.x, sphere.y)
    let radius = setup.ballRadius
    let distance = radius * focal / sphere.z
    let down = -simd_dot(ray(center), simd_normalize(setup.up))
    let height = setup.tee + radius + down * distance
    guard down > 0, (0.1...2).contains(height),
      (0.8...5).contains(distance * sqrt(max(0, 1 - down * down)))
    else { return nil }
    var answer = setup
    answer.ball = pixel(center)
    answer.height = height
    return answer
  }
}

/// Three agreeing preview frames reject transient occlusion and noisy edges.
/// Consistency cannot rule out a biased contour or an incorrect ball size.
struct PortraitHeightSamples {
  enum Status: Equatable {
    case assumed, sampling, checkHeight, estimated(Int)

    var teeMM: Int? {
      if case .estimated(let mm) = self { return mm }
      return nil
    }
  }

  private(set) var status = Status.assumed
  private var values: [Double] = []
  private var contradiction: Double?

  // Only a valid measurement can replace the fallback tee. A stable
  // discrepancy well beyond any supported tee is a setup hint, never
  // enough evidence to infer or change the user's lens height.
  mutating func observe(lens: Double, drop: Double?) {
    guard lens.isFinite, let stable = add(drop) else {
      if values.isEmpty { contradiction = nil }
      return
    }
    if Self.incompatible(lens: lens, drop: stable) {
      // A bad early contour can look like a plausible high tee. Require
      // two disjoint, mutually consistent triples before revoking a lock.
      if status.teeMM != nil {
        values.removeAll()
        guard let prior = contradiction, abs(prior - stable) <= 0.010 else {
          contradiction = stable
          return
        }
      }
      contradiction = nil
      status = .checkHeight
    } else {
      contradiction = nil
      if status.teeMM == nil, let estimate = Self.clearance(lens: lens, drop: stable) {
        status = .estimated(estimate)
      }
    }
  }

  mutating func add(_ drop: Double?) -> Double? {
    guard let drop, drop.isFinite, (0.1...1.7).contains(drop) else {
      values.removeAll()
      return nil
    }
    values.append(drop)
    if values.count > 3 { values.removeFirst() }
    let sorted = values.sorted()
    guard sorted.count == 3, sorted[2] - sorted[0] <= 0.010 else { return nil }
    return sorted[1]
  }

  static func incompatible(lens: Double, drop: Double) -> Bool {
    let mm = (lens - drop) * 1000
    return mm < -30 || mm > Double(Calibration.teeRangeMM.upperBound) + 30
  }

  static func clearance(lens: Double, drop: Double) -> Int? {
    let mm = (lens - drop) * 1000
    guard mm.isFinite, mm >= -8, mm.rounded() <= Double(Calibration.teeRangeMM.upperBound) else { return nil }
    return mm < 8 ? 0 : Int(mm.rounded())
  }
}

/// A setup suggestion for a regulation ball directly on the mat. The player
/// must confirm the measured height before it can replace a saved setting.
struct PortraitMatCheck {
  private var drops: [Double] = []
  private var last: TimeInterval?
  private(set) var meters: Double?

  // Reject a stalled preview or a measurement that changed while tapping.
  func current(_ displayed: Double, at now: TimeInterval) -> Bool {
    guard let last, let meters, (0...0.5).contains(now - last) else { return false }
    return abs(displayed - meters) <= 0.005
  }

  mutating func observe(_ drop: Double?, at time: TimeInterval = ProcessInfo.processInfo.systemUptime) {
    guard time.isFinite, let drop, drop.isFinite, (0.30...1.60).contains(drop) else {
      self = Self()
      return
    }
    if let last, !(0...0.5).contains(time - last) { drops.removeAll() }
    last = time
    drops.append(drop)
    if drops.count > 6 { drops.removeFirst() }
    let sorted = drops.sorted()
    guard sorted.count == 6, sorted[5] - sorted[0] <= 0.010 else {
      meters = nil
      return
    }
    meters = (sorted[2] + sorted[3]) / 2
  }
}
