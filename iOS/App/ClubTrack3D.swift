import Foundation
import simd

/// Review-only reconstruction in camera meters. Each pair of endpoints
/// describes a straight shaft axis, not the clubface or the amount of flex.
struct ClubTrack3D: Codable {
  let heads: [SwingPoint]
  let grips: [SwingPoint]
  let assumedLengthMeters: Double
  /// Largest head depth shift on the same branch if the grip were 25 mm
  /// farther from the head. This is a sensitivity check, not an error bar.
  let longerClubDepthShiftMeters: Double
  let inputCount: Int
  let missingGripCount: Int
  let ambiguousCount: Int
  var shaftDirections: [V3] {
    zip(heads, grips).map { simd_normalize($0.position - $1.position) }
  }

  // Dimple's simulated bag (vision/curriculum.py) and the 100 mm hand inset
  // in docs/SCENE-FIDELITY.md. A selected club is a prior, not a measurement.
  private static func length(_ club: String) -> Double? {
    let parts = club.split(separator: " ")
    if club == "Driver" { return 1.156 - 0.10 }
    if ["PW", "GW", "SW", "LW"].contains(parts.first.map(String.init) ?? "") {
      guard ClubBag.valid(club) else { return nil }
      return 0.80
    }
    guard parts.count == 2, let index = Int(parts[0]), (2...9).contains(index) else { return nil }
    let n = Double(index)
    switch parts[1] {
    case "iron": return 0.9779 - 0.0127 * (n - 4) - 0.10
    case "hybrid": return 1.035 - 0.0127 * (n - 2) - 0.10
    case "wood" where index >= 3: return 1.092 - 0.008 * (n - 3) - 0.10
    default: return nil
    }
  }

  private struct Frame {
    let head: SwingObservation
    let grip: SwingPoint
    var roots: [V3]
  }

  /// Synchronize to a wrist sample or interpolate within one short observed
  /// pose interval. Do not extrapolate a missing hand across a gap.
  private static func grip(at time: Double, body: [GolferFrame], space: SwingSpace) -> SwingPoint? {
    func anchor(_ frame: GolferFrame) -> (V3, Double)? {
      guard let point = frame.grip, point.z > 0.1, simd_length(point) < 12 else { return nil }
      let hands = ["leftWrist", "rightWrist"].compactMap { frame.joints[$0] }
      guard let confidence = hands.map(\.confidence).min(), (0.2...1).contains(confidence)
      else { return nil }
      return (point, confidence)
    }
    let point: V3
    let quality: Double
    if let frame = body.min(by: { abs($0.time - time) < abs($1.time - time) }),
      abs(frame.time - time) <= 0.0021 {
      guard let (p, c) = anchor(frame) else { return nil }
      point = p
      quality = c
    } else {
      guard let before = body.last(where: { $0.time < time }),
        let after = body.first(where: { $0.time > time }),
        let (a, ca) = anchor(before), let (b, cb) = anchor(after)
      else { return nil }
      let dt = after.time - before.time
      guard dt <= 0.05, simd_distance(a, b) <= 20 * dt + 0.03 else { return nil }
      point = a + (b - a) * ((time - before.time) / dt)
      quality = min(ca, cb) * 0.8
    }
    guard let pixel = space.project(point), inside(pixel) else { return nil }
    return SwingPoint(time: time, position: point, pixel: pixel, confidence: quality)
  }

  private static func inside(_ p: Pixel) -> Bool {
    (0..<960).contains(p.x) && (0..<540).contains(p.y)
  }

  /// A ray intersects the sphere about the hands at zero, one or two
  /// possible depths. Use the floor as a lower bound only. Neither the ball
  /// position nor an assumed contact time anchors the moving head.
  private static func roots(ray: V3, grip: V3, length: Double, space: SwingSpace) -> [V3] {
    let direction = simd_normalize(ray)
    let center = simd_dot(grip, direction)
    let perpendicular = simd_length_squared(grip - center * direction)
    let squared = length * length - perpendicular
    // Reject grazing intersections, where a centimetre of span error
    // can change depth by more than 10 cm or eliminate the solution.
    guard squared > 0.02 else { return [] }
    let offset = sqrt(squared)
    return [center - offset, center + offset].compactMap { depth in
      let point = depth * direction
      guard depth < 12, point.z > 0.1,
        space.height + simd_dot(space.up, point) >= -0.035
      else { return nil }
      return point
    }
  }

  /// A change of depth branch cannot teleport the head through the hands.
  /// The broad limits include tracking jitter and are not speed estimates.
  private static func connected(_ a: V3, _ b: V3, dt: Double) -> Bool {
    simd_distance(a, b) <= 80 * dt + 0.035
  }

  static func fit(_ heads: [SwingObservation], body: [GolferFrame], club: String,
    space: SwingSpace) -> ClubTrack3D? {
    guard heads.count >= 3, !body.isEmpty, let length = length(club),
      abs(simd_length(space.up) - 1) < 0.025, (0.1...2.5).contains(space.height),
      heads.allSatisfy({ $0.time.isFinite }), body.allSatisfy({ $0.time.isFinite })
    else { return nil }
    let poses = body.sorted { $0.time < $1.time }
    let ordered = heads.sorted { $0.time < $1.time }
    guard zip(ordered, ordered.dropFirst()).allSatisfy({ $1.time - $0.time >= 0.001 }) else { return nil }
    var run = [Frame](), best = [Frame]()
    var missing = 0, ambiguous = 0

    // Forward and reverse reachability retain every feasible path, even
    // when two paths are equally smooth. Only show one contiguous segment
    // where each depth is uniquely supported by the neighboring frames.
    func finish() {
      defer { run.removeAll(keepingCapacity: true) }
      guard run.count >= 3 else { return }
      for i in (1..<run.count).reversed() {
        let next = run[i]
        let dt = next.head.time - run[i - 1].head.time
        run[i - 1].roots = run[i - 1].roots.filter { a in
          next.roots.contains { connected(a, $0, dt: dt) }
        }
      }
      var segment = [Frame]()
      for frame in run {
        guard frame.roots.count == 1 else {
          ambiguous += 1
          segment.removeAll(keepingCapacity: true)
          continue
        }
        if segment.count >= 2 {
          let a = segment[segment.count - 2], b = segment[segment.count - 1]
          let dt = b.head.time - a.head.time, next = frame.head.time - b.head.time
          let fraction = dt / (dt + next)
          let middle = a.roots[0] + (frame.roots[0] - a.roots[0]) * fraction
          // Reject single-frame spikes while allowing a curved downswing.
          if simd_distance(b.roots[0], middle) > 0.05 + 2000 * dt * next {
            segment.removeAll(keepingCapacity: true)
          }
        }
        segment.append(frame)
        if segment.count > best.count, segment.count >= 3,
          segment.first!.head.pixel.distance(frame.head.pixel) >= 4 {
          best = segment
        }
      }
    }

    for observation in ordered {
      guard observation.usable, inside(observation.pixel), observation.confidence >= 0.25 else {
        finish()
        continue
      }
      guard let hand = grip(at: observation.time, body: poses, space: space) else {
        missing += 1
        finish()
        continue
      }
      let possible = roots(ray: space.ray(observation.pixel), grip: hand.position,
        length: length, space: space)
      guard !possible.isEmpty else { finish(); continue }
      var available = possible
      if let last = run.last {
        let dt = observation.time - last.head.time
        available = possible.filter { b in last.roots.contains { connected($0, b, dt: dt) } }
        if dt > 0.021 || simd_distance(hand.position, last.grip.position) > 20 * dt + 0.03
          || available.isEmpty {
          finish()
          available = possible
        }
      }
      run.append(Frame(head: observation, grip: hand, roots: available))
    }
    finish()
    guard best.count >= 3 else { return nil }
    let output = best.map { frame in
      SwingPoint(time: frame.head.time, position: frame.roots[0], pixel: frame.head.pixel,
        confidence: 0.75 * min(frame.head.confidence, frame.grip.confidence))
    }
    let longer = length + 0.025
    let depthChange = best.map { frame in
      let r = simd_normalize(frame.roots[0])
      let offset = abs(simd_dot(frame.grip.position - frame.roots[0], r))
      return r.z * (sqrt(offset * offset + longer * longer - length * length) - offset)
    }.max() ?? 0
    return ClubTrack3D(heads: output, grips: best.map(\.grip), assumedLengthMeters: length,
      longerClubDepthShiftMeters: depthChange, inputCount: heads.count,
      missingGripCount: missing, ambiguousCount: ambiguous)
  }
}

extension ClubTrack3D {
  /// Supplement missing detections in the original 960 × 540 luma image.
  /// Search for a compact moving patch, then require a visible moving shaft
  /// in the current frame to reject ghosts left by the reference frame.
  static func detect(luma: [UInt8], reference: [UInt8], time: Double, grip: V3?,
    space: SwingSpace) -> SwingObservation? {
    guard luma.count == 960 * 540, reference.count == luma.count, time.isFinite,
      let grip, let hand = space.project(grip), inside(hand), (0.25...10).contains(grip.z),
      (100...3000).contains(space.fx) else { return nil }
    // SwingShaft's search widths are expressed in regulation ball diameters.
    // Scale them at the wrist depth, without using the resting ball position.
    let d = min(24.0, max(4.0, space.fx * 0.04267 / grip.z))
    let r = Int((1.25 * d).rounded())
    let step = max(2, Int(d / 2))
    let stride = 481
    var integral = [Int](repeating: 0, count: stride * 271)
    for y in 0..<270 {
      var row = 0
      for x in 0..<480 {
        let k = y * 1920 + 2 * x
        row += min(50, max(0, abs(Int(luma[k]) - Int(reference[k])) - 20))
        integral[(y + 1) * stride + x + 1] = integral[y * stride + x + 1] + row
      }
    }
    func motion(_ x: Int, _ y: Int, _ radius: Int) -> Int {
      let a = (x - radius) / 2, b = (x + radius) / 2 + 1
      let top = (y - radius) / 2 * stride, bottom = ((y + radius) / 2 + 1) * stride
      return integral[bottom + b] - integral[bottom + a] - integral[top + b] + integral[top + a]
    }
    var peaks = [(x: Int, y: Int, score: Int)]()
    for y in Swift.stride(from: 2 * r, to: 540 - 2 * r, by: step) {
      for x in Swift.stride(from: 2 * r, to: 960 - 2 * r, by: step) {
        let energy = motion(x, y, r)
        guard energy > Int(7 * d * d) else { continue }
        let span = hand.distance(Pixel(Double(x), Double(y)))
        guard span > 7 * d, span < 35 * d else { continue }
        let ring = motion(x, y, 2 * r) - energy
        guard ring < energy * 2 else { continue }
        peaks.append((x, y, energy - ring / 2))
      }
    }

    var tested = [Pixel]()
    var winner: (pixel: Pixel, score: Int)?
    for peak in peaks.sorted(by: { $0.score > $1.score }) {
      if let winner, Double(peak.score) < 0.85 * Double(winner.score) { break }
      let center = Pixel(Double(peak.x), Double(peak.y))
      if tested.contains(where: { $0.distance(center) < 1.6 * d }) { continue }
      guard tested.count < 10 else { return nil }
      tested.append(center)
      // The central moments reject thin lines and ball-sized changes.
      var n = 0.0, x = 0.0, y = 0.0, xx = 0.0, yy = 0.0, xy = 0.0
      for j in -r...r {
        for i in -r...r {
          let k = (peak.y + j) * 960 + peak.x + i
          guard abs(Int(luma[k]) - Int(reference[k])) >= 28 else { continue }
          n += 1
          x += Double(i)
          y += Double(j)
          xx += Double(i * i)
          yy += Double(j * j)
          xy += Double(i * j)
        }
      }
      guard n > d * d, n < 5 * d * d else { continue }
      x /= n
      y /= n
      xx = xx / n - x * x
      yy = yy / n - y * y
      xy = xy / n - x * y
      guard xx + yy - hypot(xx - yy, 2 * xy) > 0.09 * d * d else { continue }
      let head = Pixel(center.x + x, center.y + y)
      guard let shaft = SwingShaft.detect(luma: luma, head: head, grip: hand,
        ballDiameter: d, width: 960, height: 540) else { continue }
      var support = 0
      for i in 0..<16 {
        let f = Double(i) / 15
        let u = Int((shaft.bottom.x + f * (shaft.top.x - shaft.bottom.x)).rounded())
        let v = Int((shaft.bottom.y + f * (shaft.top.y - shaft.bottom.y)).rounded())
        let k = v * 960 + u
        if abs(Int(luma[k]) - Int(reference[k])) >= 18 { support += 1 }
      }
      guard support >= 4 else { continue }
      if let winner {
        if winner.pixel.distance(head) > 1.5 * d { return nil }
      } else { winner = (head, peak.score) }
    }
    guard let winner else { return nil }
    return SwingObservation(time: time, pixel: winner.pixel, confidence: 0.55)
  }
}
