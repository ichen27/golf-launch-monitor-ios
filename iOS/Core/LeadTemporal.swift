import CryptoKit
import Foundation

/// Ultra Wide Lead. Each proposal sees five real luma frames. A shared
/// three-frame kernel recognizes approach/departure across the five samples.
/// Inputs contain no trigger index, club choice or launch priors.
struct LeadTemporal {
  typealias Frame = FlightDetector.Frame
  typealias Tracks = (ball: [SwingObservation], club: [SwingObservation])
  static let installed: LeadTemporal? = {
    guard let url = Bundle.main.url(forResource: "LeadTemporal", withExtension: "json"),
      let data = try? CameraSource.checked(url, lead: true) else { return nil }
    return LeadTemporal(data: data)
  }()
  static var fingerprint: String? { installed?.digest }
  private let digest: String
  private let model: Model

  private struct Layer: Decodable {
    let weights, bias: [Double]

    func valid(_ n: Int, _ m: Int) -> Bool {
      weights.count == n * m && bias.count == m &&
        weights.allSatisfy { abs($0) <= 100 } && bias.allSatisfy { abs($0) <= 100 }
    }

    func apply(_ input: [Double], start: Int = 0, relu: Bool = true) -> [Double] {
      var out = bias
      let width = weights.count / bias.count
      for row in out.indices {
        var sum = bias[row]
        let offset = row * width
        for j in 0..<width { sum += weights[offset + j] * input[start + j] }
        out[row] = relu ? max(0, sum) : sum
      }
      return out
    }
  }

  private struct Model: Decodable {
    let schema: String
    let mean, scale: [Double]
    let temporal, first, second, output: Layer
    let ballThreshold, clubThreshold: Double

    var valid: Bool {
      schema == "dimple-lead-temporal-1" && mean.count == 103 && scale.count == 103
        && mean.allSatisfy { abs($0) < 1e5 } && scale.allSatisfy { $0 > 0 && $0 < 1e6 }
        && temporal.valid(45, 12) && first.valid(64, 48) && second.valid(48, 32)
        && output.valid(32, 8) && (0.05...0.99).contains(ballThreshold)
        && (0.05...0.99).contains(clubThreshold)
    }
  }

  init?(data: Data) {
    guard data.count <= 1_000_000, let model = try? JSONDecoder().decode(Model.self, from: data),
      model.valid else { return nil }
    self.model = model
    digest = SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
  }

  /// Input is the same row used by the training bridge. Convolve the last
  /// 75 channels using the same 45 weights at offsets 0, 15 and 30.
  func predict(_ row: [Double]) -> [Double]? {
    guard row.count == 103, row.allSatisfy(\.isFinite) else { return nil }
    let x = row.indices.map { min(6, max(-6, (row[$0] - model.mean[$0]) * model.scale[$0])) }
    var input = Array(x.prefix(28))
    for offset in [28, 43, 58] {
      input.append(contentsOf: model.temporal.apply(x, start: offset))
    }
    let hidden = model.second.apply(model.first.apply(input))
    var y = model.output.apply(hidden, relu: false)
    guard let peak = y.prefix(3).max() else { return nil }
    var denominator = 0.0
    for i in 0..<3 {
      y[i] = exp(y[i] - peak)
      denominator += y[i]
    }
    for i in 0..<3 { y[i] /= denominator }
    return y
  }

  /// Signed differences along the ray through the address. Small lateral
  /// probes separate the narrow shaft from a ball-size moving object.
  private static func features(_ candidate: FlightDetector.Candidate, rest: Pixel,
    diameter: Double, index: Int, frames: [Frame], baseIndex: Int) -> [Double] {
    let p = candidate.center
    let dx = p.x - rest.x, dy = p.y - rest.y
    let d = max(0.01, hypot(dx, dy))
    let ux = dx / d, uy = dy / d
    var row = candidate.features
    row.reserveCapacity(103)
    row.append(contentsOf: [dx / diameter, dy / diameter, d / diameter, ux, uy,
      candidate.diameter / diameter])
    var offsets = [Int]()
    offsets.reserveCapacity(15)
    func probe(_ a: Double, _ b: Double) {
      let x = Int((p.x + diameter * (a * ux - b * uy)).rounded())
      let y = Int((p.y + diameter * (a * uy + b * ux)).rounded())
      offsets.append(x >= 1 && x < 959 && y >= 1 && y < 539 ? y * 960 + x : -1)
    }
    for a in [-7.0, -5, -4, -3, -2, -1, 0, 1, 2, 3, 4, 5, 7] { probe(a, 0) }
    probe(0, -0.75)
    probe(0, 0.75)
    func value(_ bytes: [UInt8], _ i: Int) -> Int {
      let cross = Int(bytes[i - 1]) + Int(bytes[i + 1]) + Int(bytes[i - 960]) + Int(bytes[i + 960])
      return cross + 4 * Int(bytes[i])
    }
    let base = frames[baseIndex].luma
    for t in (index - 2)...(index + 2) {
      let current = frames[max(0, min(frames.count - 1, t))].luma
      for i in offsets {
        row.append(i < 0 ? 0 : Double(value(current, i) - value(base, i)) / 8)
      }
    }
    return row
  }

  /// One row per observed component. Both polarities are present. The first
  /// four entries are frame index and measured location/diameter, never fed
  /// to the network as absolute position or time. Avoid pathological amounts
  /// of work on a noisy frame without favoring the top-left of the view.
  static func candidates(_ frames: [Frame], rest: Pixel, diameter: Double) -> [[[Double]]] {
    guard (5...64).contains(frames.count), (2...65).contains(diameter),
      (-0.5...959.5).contains(rest.x), (-0.5...539.5).contains(rest.y),
      frames.allSatisfy({ $0.time.isFinite && $0.luma.count == 960 * 540 }),
      zip(frames, frames.dropFirst()).allSatisfy({ $0.time < $1.time }),
      let base = frames.firstIndex(where: { (-0.061 ... -0.006).contains($0.time) })
    else { return [] }
    let background = FlightDetector.Background(frames[base].luma, width: 960)
    var offers = [[[Double]]]()
    for index in frames.indices {
      guard !Task.isCancelled else { return [] }
      let time = frames[index].time
      guard index > base, time <= 0.102 else { offers.append([]); continue }
      let incoming = background.candidates(frames[index].luma, temporal: true).filter { c in
        let r = c.center.distance(rest)
        return r >= 0.3 * diameter && r < (abs(time) + 0.015) * 3000 * diameter
          && c.diameter >= 0.1 * diameter && c.diameter < 5 * diameter
      }
      // A changing shirt or a static edge can dominate peak-contrast
      // ranking. Prefer compact features that change again on the next
      // frame and whose appearance differs from both prior images.
      let baseFrame = frames[base].luma
      let before = frames[index - 1].luma, current = frames[index].luma
      let after = frames[min(index + 1, frames.count - 1)].luma
      func priority(_ c: FlightDetector.Candidate) -> Double {
        let p = c.center
        let center = Int(p.y.rounded()) * 960 + Int(p.x.rounded())
        var novelty = 0
        for offset in [0, 2, -2, 1920, -1920, -962, 962, 958, -958] {
          let i = center + offset
          guard i >= 0 && i < current.count else { continue }
          let value = Int(current[i])
          let prev = abs(value - Int(before[i]))
          let next = index + 1 == frames.count ? prev : abs(value - Int(after[i]))
          novelty += min(abs(value - Int(baseFrame[i])), prev, next)
        }
        let scale = min(1, c.diameter / (0.65 * diameter))
        return (Double(novelty) / 9 + 0.12 * c.features[7]) * scale
      }
      let selected = incoming.count <= 128 ? incoming :
        incoming.map { ($0, priority($0)) }.sorted { $0.1 > $1.1 }.prefix(128).map { $0.0 }
      offers.append(selected.map { c in
        [Double(index), c.center.x, c.center.y, c.diameter] + features(c, rest: rest,
          diameter: diameter, index: index, frames: frames, baseIndex: base)
      })
    }
    return offers
  }

  /// Locate the center of a blurred ball from transient image changes. A
  /// streak can be split into several components when the background
  /// changes across it. Limit the support along flight by the measured
  /// inter-frame travel. Never invent a point or change an observed size.
  private static func center(_ track: [SwingObservation], frames: [Frame],
    rest: Pixel, readout: Double) -> [SwingObservation] {
    guard track.count >= 3, let base = frames.first(where: { (-0.061 ... -0.006).contains($0.time) })
    else { return track }
    return track.indices.map { index in
      let hit = track[index], p = hit.pixel
      let time = hit.time - readout * ((p.y + 0.5) / 540 - 0.5)
      guard let d = hit.diameter, d >= 4, d <= 45,
        let i = frames.firstIndex(where: { abs($0.time - time) < 1e-6 }) else { return hit }
      let dx = p.x - rest.x, dy = p.y - rest.y, r = hypot(dx, dy)
      let a = track[max(0, index - 1)], b = track[min(index + 1, track.count - 1)]
      let travel = a.pixel.distance(b.pixel) / max(1, 240 * (b.time - a.time))
      let half = max(0.6 * d, min(2.5 * d, 0.55 * travel))
      guard r > d + half else { return hit }
      let ux = dx / r, uy = dy / r
      let image = frames[i].luma, background = base.luma
      let previous = frames[max(0, i - 1)].luma
      let next = frames[min(i + 1, frames.count - 1)].luma
      var x = p.x, y = p.y
      for _ in 0..<2 {
        var sum = 0.0, sx = 0.0, sy = 0.0
        let bound = Int(ceil(half + d / 2))
        let cx = Int(x.rounded()), cy = Int(y.rounded())
        guard cx - bound >= 0, cx + bound < 960, cy - bound >= 0, cy + bound < 540 else { return hit }
        for v in (cy - bound)...(cy + bound) {
          for u in (cx - bound)...(cx + bound) {
            let du = Double(u) - x, dv = Double(v) - y
            guard abs(du * ux + dv * uy) <= half, abs(dv * ux - du * uy) <= d * 0.55 else { continue }
            let j = v * 960 + u, value = Int(image[j])
            let delta = abs(value - Int(background[j]))
            let prev = abs(value - Int(previous[j]))
            let after = i + 1 == frames.count ? prev : abs(value - Int(next[j]))
            let q = Double(min(delta, prev, after) - 7)
            if q <= 0 { continue }
            let weight = q * Double(value + Int(background[j]) + 40)
            sum += weight
            sx += weight * Double(u)
            sy += weight * Double(v)
          }
        }
        guard sum > 140 * d * d else { return hit }
        x = sx / sum
        y = sy / sum
      }
      let corrected = Pixel(x, y)
      guard corrected.distance(p) <= 0.95 * d,
        abs((x - p.x) * uy - (y - p.y) * ux) <= 0.35 * d else { return hit }
      let t = time + readout * ((y + 0.5) / 540 - 0.5)
      return SwingObservation(time: t, pixel: corrected, confidence: hit.confidence, diameter: d)
    }
  }

  /// The club curves toward the address. Preserve multiple competing
  /// velocities at each observation so a straight segment of the shaft
  /// doesn't win just because it points at the ball.
  static func approach(_ offers: [[SwingObservation]], rest: Pixel, diameter: Double)
    -> [SwingObservation] {
    struct Path {
      let score: Double
      let samples: [SwingObservation]
      let velocity: SIMD2<Double>?
      let interval: Double
    }
    struct Node {
      let t, r: Double
      let p: SIMD2<Double>
      let paths: [Path]
    }
    var nodes = [Node]()
    var best: Path?
    for frame in offers.reversed() {
      let end = nodes.count
      for hit in frame {
        let t = 240 * hit.time
        let p = SIMD2(hit.pixel.x - rest.x, hit.pixel.y - rest.y) / diameter
        let r = hypot(p.x, p.y)
        guard r > 0.3 && t <= 1.5 else { continue }
        var paths = [Path]()
        let reward = hit.confidence + 0.25
        if t >= -5, r <= 21 {
          paths.append(Path(score: reward - 0.035 * r, samples: [hit], velocity: nil, interval: 0))
        }
        for i in 0..<end {
          let prior = nodes[i], dt = prior.t - t
          guard (0.45...3.35).contains(dt), r - prior.r > 0.1 * dt else { continue }
          let v = (p - prior.p) / dt, speed = hypot(v.x, v.y)
          guard speed < 13, abs(v.x) >= max(0.6, 0.7 * abs(v.y)) else { continue }
          var choice: Path?
          var score = -Double.infinity
          for path in prior.paths {
            let cost: Double
            if let u = path.velocity {
              guard u.x * v.x + u.y * v.y > 0 else { continue }
              let acceleration = 2 * (v - u) / (dt + path.interval)
              let change = hypot(acceleration.x, acceleration.y)
              guard change <= 2 + 0.45 * speed else { continue }
              // A side-on downswing usually arcs downward, then levels
              // near the ball. Allow either direction across the image.
              cost = 0.29 * change + 0.35 * max(0, acceleration.y)
                + 0.3 * max(0, hypot(u.x, u.y) - speed)
            } else {
              guard prior.p.x * v.x + prior.p.y * v.y >= -0.35 * speed else { continue }
              let lateral = abs(prior.p.x * v.y - prior.p.y * v.x) / speed
              cost = 0.14 * max(0, lateral - 0.5) / (1 + prior.r / 8)
            }
            let s = path.score + reward - cost - 0.24 * max(0, dt - 1)
            if s > score {
              score = s
              choice = path
            }
          }
          guard let choice else { continue }
          let next = Path(score: score, samples: choice.samples + [hit], velocity: v, interval: dt)
          paths.append(next)
          if next.samples.count >= 3, score > (best?.score ?? 0) { best = next }
        }
        if !paths.isEmpty { nodes.append(Node(t: t, r: r, p: p, paths: paths)) }
      }
    }
    return best.map { $0.samples.reversed() } ?? []
  }

  /// Multiple thresholds can find the same club edge. Fuse only same-frame
  /// observations before linking. Never synthesize a missed frame.
  private static func headClusters(_ hits: [SwingObservation], diameter: Double)
    -> [SwingObservation] {
    var groups = [[SwingObservation]]()
    for hit in hits.sorted(by: { $0.confidence > $1.confidence }) {
      if let index = groups.firstIndex(where: {
        $0[0].pixel.distance(hit.pixel) < 0.6 * diameter && hit.confidence > 0.4 * $0[0].confidence
      }) {
        groups[index].append(hit)
      } else if groups.count < 8 {
        groups.append([hit])
      }
    }
    return groups.map { group in
      let sum = group.reduce(0) { $0 + $1.confidence }
      let x = group.reduce(0) { $0 + $1.pixel.x * $1.confidence }
      let y = group.reduce(0) { $0 + $1.pixel.y * $1.confidence }
      let t = group.reduce(0) { $0 + $1.time * $1.confidence }
      return SwingObservation(time: t / sum, pixel: Pixel(x / sum, y / sum),
        confidence: group[0].confidence)
    }
  }

  func observe(_ frames: [Frame], in space: SwingSpace, readout: Double) -> Tracks {
    guard let p = space.project(space.rest) else { return ([], []) }
    let diameter = 2 * space.radius * sqrt(space.fx * space.fy) / space.rest.z
    guard let forward = space.forward, let target = space.project(space.rest + 0.1 * forward),
      target.x < p.x else { return observe(frames, rest: p, diameter: diameter, readout: readout) }
    // Training uses target-right Lead. Reflect rows without changing time,
    // then put both observations back in the original sensor coordinates.
    guard (5...64).contains(frames.count), frames.allSatisfy({ $0.luma.count == 960 * 540 })
    else { return ([], []) }
    let mirrored = frames.map { frame -> Frame in
      var image = frame.luma
      for y in stride(from: 0, to: image.count, by: 960) {
        image[y..<(y + 960)].reverse()
      }
      return (frame.time, image)
    }
    let result = observe(mirrored, rest: Pixel(959 - p.x, p.y), diameter: diameter, readout: readout)
    func restore(_ hit: SwingObservation) -> SwingObservation {
      SwingObservation(time: hit.time, pixel: Pixel(959 - hit.pixel.x, hit.pixel.y),
        confidence: hit.confidence, diameter: hit.diameter)
    }
    return (result.ball.map(restore), result.club.map(restore))
  }

  func observe(_ frames: [Frame], rest: Pixel, diameter: Double, readout: Double) -> Tracks {
    let rows = Self.candidates(frames, rest: rest, diameter: diameter)
    guard rows.count == frames.count, abs(readout) <= 1.0 / 240 else { return ([], []) }
    var balls = [[SwingObservation]](), heads = [[SwingObservation]]()
    for (index, offers) in rows.enumerated() {
      var ball = [SwingObservation](), club = [SwingObservation]()
      let frame = frames[index]
      for row in offers {
        guard let y = predict(Array(row.dropFirst(4))) else { continue }
        if y[1] >= model.ballThreshold, frame.time >= -0.012,
          abs(y[3]) <= 4, abs(y[4]) <= 4, (0.25...3.5).contains(y[5]) {
          let p = Pixel(row[1] + y[3], row[2] + y[4])
          let d = row[3] * y[5]
          let t = frame.time + readout * ((p.y + 0.5) / 540 - 0.5)
          let hit = SwingObservation(time: t, pixel: p, confidence: y[1], diameter: d)
          if hit.usable, t <= 0.1, (0.15...2.8).contains(d / diameter), p.distance(rest) > max(3, 0.45 * diameter) {
            ball.append(hit)
          }
        }
        if y[2] >= model.clubThreshold, frame.time <= 0.008,
          hypot(y[6], y[7]) <= 1.6 {
          let p = Pixel(row[1] + y[6] * diameter, row[2] + y[7] * diameter)
          let t = frame.time + readout * ((p.y + 0.5) / 540 - 0.5)
          let hit = SwingObservation(time: t, pixel: p, confidence: y[2])
          if hit.usable { club.append(hit) }
        }
      }
      func unique(_ proposals: [SwingObservation]) -> [SwingObservation] {
        var result = [SwingObservation]()
        for hit in proposals.sorted(by: { $0.confidence > $1.confidence }) {
          if !result.contains(where: { $0.pixel.distance(hit.pixel) < max(3, 0.5 * (hit.diameter ?? diameter)) }) {
            result.append(hit)
            if result.count == 8 { break }
          }
        }
        return result
      }
      balls.append(unique(ball).map { FlightDetector.perpendicular(frame.luma, hit: $0, rest: rest) })
      heads.append(Self.headClusters(club, diameter: diameter))
    }
    let club = Self.approach(heads, rest: rest, diameter: diameter)
    let ball = FlightDetector.link(balls, rest: rest, diameter: diameter)
    return (Self.center(ball, frames: frames, rest: rest, readout: readout), club)
  }
}
