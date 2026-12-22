import Foundation
import simd

/// Extend a short Behind replay track only while the images support the same
/// moving disk. Frame times are raw event-relative PTS. Observation times
/// already include row exposure time. All coordinates are native 960 × 540.
enum BallContinuation {
  private typealias XY = SIMD2<Double>
  private struct Template {
    let values: [Double]
    let contrast: Double

    init?(_ image: [UInt8], center: Pixel, diameter: Double) {
      var patch = [Double]()
      var disk = 0.0, ring = 0.0
      var inner = 0, outer = 0
      for j in -4...4 {
        for i in -4...4 {
          let x = Int((center.x + Double(i) * diameter / 5).rounded())
          let y = Int((center.y + Double(j) * diameter / 5).rounded())
          guard (0..<960).contains(x), (0..<540).contains(y) else { return nil }
          let value = Double(image[960 * y + x])
          let r2 = i * i + j * j
          if r2 <= 4 { disk += value; inner += 1 }
          if r2 >= 12 { ring += value; outer += 1 }
          patch.append(value)
        }
      }
      contrast = disk / Double(inner) - ring / Double(outer)
      guard abs(contrast) >= 22 else { return nil }
      let mean = patch.reduce(0, +) / Double(patch.count)
      let centered = patch.map { $0 - mean }
      let norm = sqrt(centered.reduce(0) { $0 + $1 * $1 })
      values = centered.map { $0 / norm }
    }

    func matches(_ other: Template) -> Bool {
      guard contrast * other.contrast > 0, abs(other.contrast) > 0.3 * abs(contrast) else { return false }
      var dot = 0.0
      for i in values.indices { dot += values[i] * other.values[i] }
      return dot > 0.65
    }
  }

  private static func center(_ observation: SwingObservation) -> XY {
    XY(observation.pixel.x, observation.pixel.y)
  }

  static func extend(_ original: [SwingObservation], frames: [(time: Double, luma: [UInt8])],
    readout: Double) -> [SwingObservation] {
    guard abs(readout) <= 1.0 / 240, original.count >= 3, frames.count >= 4,
      frames.allSatisfy({ $0.time.isFinite && $0.luma.count == 960 * 540 }),
      zip(frames, frames.dropFirst()).allSatisfy({ $0.time < $1.time }),
      zip(original, original.dropFirst()).allSatisfy({ $0.time < $1.time }),
      original.suffix(3).allSatisfy({ $0.usable && $0.confidence >= 0.25 }),
      let anchor = original.last, let diameter = anchor.diameter, (3...30).contains(diameter)
    else { return original }
    func offset(_ y: Double) -> Double { readout * ((y + 0.5) / 540 - 0.5) }
    let pts = anchor.time - offset(anchor.pixel.y)
    guard let index = frames.firstIndex(where: { abs($0.time - pts) < 0.0005 }),
      frames[0].time <= pts - 0.006, index + 2 < frames.count,
      let template = Template(frames[index].luma, center: anchor.pixel, diameter: diameter)
    else { return original }

    let a = original[original.count - 3], b = original[original.count - 2]
    let dt0 = b.time - a.time, dt1 = anchor.time - b.time
    guard (0.002...0.009).contains(dt0), (0.002...0.009).contains(dt1) else { return original }
    let old = (center(b) - center(a)) / dt0
    var velocity = (center(anchor) - center(b)) / dt1
    let speed = simd_length(velocity)
    guard (650...18000).contains(speed), (0.45...1.55).contains(speed / simd_length(old)),
      simd_dot(simd_normalize(old), simd_normalize(velocity)) > 0.88 else { return original }
    let direction = simd_normalize(velocity + old)
    var size = diameter, last = anchor
    var result = original
    for i in (index + 1)..<frames.count {
      let frame = frames[i]
      guard !Task.isCancelled, frame.time <= 0.070,
        (0.003...0.0056).contains(frame.time - frames[i - 1].time) else { break }
      let position = center(last)
      let interval = frame.time + offset(position.y) - last.time
      let dt = interval / (1 - velocity.y * readout / 540)
      let step = velocity * dt
      guard (0.002...0.006).contains(dt),
        let hit = locate(frame.luma, background: frames[0].luma, template: template,
          prediction: position + step, travel: simd_length(step), diameter: size)
      else { break }
      let time = frame.time + offset(hit.pixel.y)
      let observation = SwingObservation(time: time, pixel: hit.pixel,
        confidence: min(0.55, anchor.confidence), diameter: hit.diameter)
      let elapsed = time - last.time
      guard (0.002...0.006).contains(elapsed) else { break }
      let next = (center(observation) - position) / elapsed
      guard (0.52...1.35).contains(simd_length(next) / simd_length(velocity)),
        simd_dot(simd_normalize(next), simd_normalize(velocity)) > 0.91,
        simd_dot(simd_normalize(next), direction) > 0.89,
        (0.30...1.35).contains(hit.diameter / diameter)
      else { break }
      result.append(observation)
      velocity = 0.75 * next + 0.25 * velocity
      size = 0.7 * hit.diameter + 0.3 * size
      last = observation
    }
    // A single glint at the edge of the detector crop is insufficient.
    return result.count >= original.count + 2 ? result : original
  }

  /// Extract connected components from the signed temporal change in a
  /// small search window only. A point comes from the changed pixels or
  /// is omitted. Never choose between two compatible moving disks.
  private static func locate(_ frame: [UInt8], background: [UInt8], template: Template,
    prediction: XY, travel: Double, diameter: Double) -> (pixel: Pixel, diameter: Double)? {
    let search = min(33, max(1.6 * diameter, 0.55 * travel + 2))
    let r = Int(ceil(search + diameter))
    let x0 = Int(prediction.x.rounded()) - r, y0 = Int(prediction.y.rounded()) - r
    let n = 2 * r + 1
    guard x0 >= 0, y0 >= 0, x0 + n <= 960, y0 + n <= 540 else { return nil }
    let sign = template.contrast > 0 ? 1 : -1
    var change = [Int](repeating: 0, count: n * n)
    for y in 0..<n {
      for x in 0..<n {
        let k = (y0 + y) * 960 + x0 + x
        let delta = sign * (Int(frame[k]) - Int(background[k]))
        if delta >= 20 { change[y * n + x] = delta }
      }
    }
    var found: (Pixel, Double)?
    for seed in change.indices where change[seed] > 0 {
      var stack = [seed], area = 0, mass = 0.0, peak = 0.0
      var centroid = XY.zero
      var lo = XY(repeating: Double(n)), hi = XY.zero
      while let k = stack.popLast() {
        guard change[k] > 0 else { continue }
        let weight = Double(change[k])
        change[k] = 0
        area += 1
        let x = k % n, y = k / n
        let p = XY(Double(x), Double(y))
        lo = simd_min(lo, p)
        hi = simd_max(hi, p)
        mass += weight
        peak = max(peak, weight)
        centroid += weight * p
        if x > 0 { stack.append(k - 1) }
        if x + 1 < n { stack.append(k + 1) }
        if y > 0 { stack.append(k - n) }
        if y + 1 < n { stack.append(k + n) }
      }
      let span = hi - lo + 1
      // Blur spreads the ball over more pixels. Estimate the equivalent
      // disk area from integrated contrast, not the motion mask's extent.
      let measured = 2 * sqrt((mass / peak) / .pi)
      let point = centroid / mass + XY(Double(x0), Double(y0))
      guard min(lo.x, lo.y) > 0, max(hi.x, hi.y) < Double(n - 1),
        (0.64...1.35).contains(measured / diameter), measured >= 2.8,
        min(span.x, span.y) >= 0.55 * max(span.x, span.y),
        Double(area) >= 0.51 * span.x * span.y, simd_distance(point, prediction) <= search
      else { continue }
      let pixel = Pixel(point.x, point.y)
      guard let patch = Template(frame, center: pixel, diameter: measured), template.matches(patch)
      else { continue }
      if found != nil { return nil }
      found = (pixel, measured)
    }
    return found
  }
}
