import CoreVideo
import Foundation
import simd

/// Independent track for regulation shots. A timed driver recovery or a
/// corroborated fast departure may replace a failed or implausibly slow fit.
struct ContrastTrack {
  private var background: ContrastFrame?
  private var references = [ContrastFrame]()
  var frames = [[ContrastHit]]()
  var times = [Double]()

  mutating func observe(_ buffer: CVPixelBuffer, time: Double, duration: Double) {
    let beforeEnd = (duration - time) * 240
    if (63.5...66.5).contains(beforeEnd), background == nil, let frame = ContrastFrame(buffer) {
      references.append(frame)
      if references.count == 3 {
        background = ContrastFrame.median(references[0], references[1], references[2])
        references.removeAll()
      }
    }
    if beforeEnd < 63.5, background == nil {
      background = references.first
      references.removeAll()
    }
    guard (39.5...57.5).contains(beforeEnd), frames.count < 18,
      let background, let frame = ContrastFrame(buffer) else { return }
    frames.append(frame.candidates(against: background))
    times.append(time)
  }

  private struct Point {
    let offset: SIMD2<Double>
    let hit: ContrastHit
    let t, weight: Double
  }

  func linked(rest: Pixel, readout: Double) -> [Detection] {
    guard frames.count == times.count, let first = times.first,
      zip(times, times.dropFirst()).allSatisfy({ $0 < $1 }) else { return [] }
    var count = 0
    var starts = [Point]()
    var groups = [[Point]]()
    for (frame, time) in zip(frames, times) {
      var group = [Point]()
      for h in frame {
        let u = SIMD2(h.pixel.x - rest.x, h.pixel.y - rest.y)
        let distance = simd_length(u)
        guard h.diameter > 3.1, h.diameter < 19, h.major < h.diameter * 2.45,
          abs(h.contrast) >= 21, distance >= 13, u.y < 2 else { continue }
        let weight = min(1, max(0.5, abs(h.contrast) / 55)) * min(1, max(0.55, h.diameter / 9))
        let point = Point(offset: u, hit: h, t: (time - first) * 240,
          weight: h.threshold > 30 ? weight * 0.84 : weight)
        if point.t <= 9, distance < 220, h.contrast > 0, h.diameter > 6, h.green > 122 {
          starts.append(point)
        }
        group.append(point)
        count += 1
      }
      if !group.isEmpty { groups.append(group) }
    }
    guard groups.count >= 5, count <= 500, (1...80).contains(starts.count) else { return [] }
    var best = [Point]()
    var high = 2.6
    // Search perspective contraction, launch onset and a bright initial
    // departure. Each frame has at most one vote regardless of threshold.
    for start in starts {
      for step in -6...26 {
        let onset = Double(step) * 0.2
        let lag = start.t - onset
        if lag <= 0.1 { continue }
        for rate in [0.021, 0.038, 0.055, 0.072, 0.09, 0.11] {
          let velocity = start.offset * (1 / lag + rate)
          guard (5...100).contains(simd_length(velocity)) else { continue }
          var total = 0.0
          var picks = [Point]()
          for group in groups {
            let t = group[0].t - onset
            if t <= 0 { continue }
            let expected = velocity * (t / (1 + rate * t))
            var weight = 0.0
            var pick: Point?
            for p in group {
              let score = (1 - simd_distance_squared(expected, p.offset) / 36) * p.weight
              if score > weight { weight = score; pick = p }
            }
            total += weight
            if let pick, weight > 0.1 { picks.append(pick) }
          }
          if total > high { high = total; best = picks }
        }
      }
    }
    // Refit distance as (a + bt) / (1 + ct), then bridge contrast reversals.
    for _ in 0..<2 {
      guard best.count >= 5 else { return [] }
      var matrix = simd_double3x3()
      var rhs = V3.zero
      var axis = SIMD2<Double>.zero
      for p in best {
        let length = simd_length(p.offset)
        let row = V3(1, p.t, -p.t * length)
        for k in 0..<3 { matrix[k] += row * row[k] }
        rhs += row * length
        axis += p.offset
      }
      guard abs(matrix.determinant) > 1e-8, simd_length(axis) > 1 else { break }
      let fit = matrix.inverse * rhs
      axis = simd_normalize(axis)
      for _ in 0..<2 {
        let prior = axis
        axis = simd_normalize(best.reduce(SIMD2<Double>.zero) {
          $0 + $1.offset * simd_dot(prior, $1.offset)
        })
      }
      var refined = [Point]()
      for group in groups {
        let t = group[0].t
        let distance = (fit.x + fit.y * t) / (1 + min(0.18, max(0, fit.z)) * t)
        guard distance > 0 else { continue }
        var weight = 0.1
        var pick: Point?
        for p in group {
          let w = (1 - simd_distance_squared(axis * distance, p.offset) / 25) * p.weight
          if w > weight { weight = w; pick = p }
        }
        if let pick { refined.append(pick) }
      }
      best = refined
    }
    return best.map { point in
      let h = point.hit
      let time = first + point.t / 240 + readout * ((h.pixel.y + 0.5) / 540 - 0.5)
      return Detection(pixel: h.pixel, diameter: h.diameter, time: time, probability: point.weight)
    }
  }

  func estimate(_ setup: Calibration) -> Launch? {
    let path = linked(rest: setup.ball, readout: setup.readout)
    guard path.count >= 9, let fit = Estimator.fitCenters(path, setup),
      fit.medianPixelError < 1.0 else { return nil }
    return fit
  }
}

extension ContrastTrack {
  // Blurred high-speed streaks can fool the diameter-based depth fit.
  // An ambiguous second track must not displace a plausible first reading.
  static func recoversDriver(
    primary: Launch?, alternative: Launch, points: [Detection], duration: Double
  ) -> Bool {
    guard points.count >= 9, let first = points.first, let last = points.last,
      (90...205).contains(alternative.mph), alternative.medianPixelError < 1,
      abs(duration - alternative.impactSeconds - 0.23) <= 0.025,
      first.time > alternative.impactSeconds,
      last.pixel.distance(first.pixel) >= 55,
      zip(points, points.dropFirst()).allSatisfy({
        $1.time > $0.time && $1.time - $0.time < 0.014
      })
    else { return false }
    guard let primary else { return true }
    return primary.mph < alternative.mph * 0.5 && primary.medianPixelError > 1
      && primary.medianPixelError > alternative.medianPixelError * 2
      && abs(primary.impactSeconds - alternative.impactSeconds) <= 0.025
  }
}

extension ContrastTrack {
  /// Four consecutive classifier detections in the departure window. These
  /// may request corroboration, but cannot satisfy the launch fit alone.
  static func fastDeparture(_ points: [Detection], duration: Double) -> Bool {
    guard points.count == 4, let first = points.first, let last = points.last,
      abs(duration - first.time - 0.22) <= 0.025,
      last.pixel.distance(first.pixel) >= 100,
      points.allSatisfy({ $0.probability >= 0.7 })
    else { return false }
    return zip(points, points.dropFirst()).allSatisfy {
      (0.7...1.3).contains(($1.time - $0.time) * 240)
    }
  }

  /// A competing, slower motion can be the club follow-through. A fitted
  /// track that overlaps the departure, or already reaches half the minimum
  /// recovery speed, always retains priority.
  static func needsConfirmation(
    departure: [Detection], selected: [Detection], launch: Launch?
  ) -> Bool {
    guard let last = departure.last else { return false }
    guard let launch else { return true }
    guard let first = selected.first else { return false }
    return first.time > last.time && launch.mph < 45
  }

  /// Independent foreground subtraction must continue the early trajectory
  /// across the screen, even if the ball has changed contrast polarity.
  func confirmedLaunch(
    departure: [Detection], calibration: Calibration, duration: Double
  ) -> (path: [Detection], launch: Launch)? {
    guard calibration.foam == nil, Self.fastDeparture(departure, duration: duration) else {
      return nil
    }
    let path = linked(rest: calibration.ball, readout: calibration.readout)
    guard path.count >= 8, let first = path.first, let last = path.last,
      last.pixel.distance(first.pixel) >= 150,
      zip(path, path.dropFirst()).allSatisfy({ $1.time - $0.time <= 0.018 }),
      departure.allSatisfy({ point in
        path.contains { abs($0.time - point.time) < 0.001 && $0.pixel.distance(point.pixel) < 3 }
      }),
      let fit = Estimator.fitCenters(path, calibration), (90...205).contains(fit.mph),
      fit.medianPixelError < 1, first.time > fit.impactSeconds,
      abs(duration - fit.impactSeconds - 0.23) <= 0.025,
      let check = Estimator.fit(path, calibration),
      abs(check.mph - fit.mph) <= 3, abs(check.elevation - fit.elevation) <= 1.5,
      abs(check.direction - fit.direction) <= 1.5
    else { return nil }
    return (path, fit)
  }
}
