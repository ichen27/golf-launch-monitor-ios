import CryptoKit
import Foundation

/// The build verifies the full private receipt and ships only its scene
/// identity and weight digest. Also check these when a CLI opens a file.
enum CameraSource {
  // Keep the scene and plan checks in sync with rust/lead/src/venue/check.rs.
  // Offline readers validate these values independently in Swift.
  private static let rig = "8f37e108c64502a3a7b2257b759304e6a1f930b2b9ba7742aa4eed592002a92b"
  private static let components = [
    "flight and motion": "3da0d2d614897febd98a78e30dfe2e3c102c88a02d4f124ae294f1546b756d7c",
    "Fairway": "56540c8c50d148e16acf78296fd97f1c5ee7b38168e2ffa206de5e36f8c9cdb7",
    "Range": "76701c3118b2f4d200353f4e7b9dbb3b2eb8211277ceed1aff9441c1d76051d8",
    "Home": "551c52e6c4231bb4f02ebdbd754ce75795792848bdda91f0635d379a6f326deb",
    "Bay": "39d91e9fffa05b284cf1d2b18b80e94986ccce3a59ebb840958085be942a559d",
  ]
  private static let expansion = "b55931bb24fc6ef9c3e26e07db3161f679e4eff9ea5a8a2e866884cc207be01e"
  private static let sweep = "1baf571c1da177bde83b3a702658c52c7acfa12136bc01278bd72dd191826a71"
  private static let bag: Set<String> = [
    sweep,
    "2a074dd3864b46d23ea988eea179a9de63e2c712d9e089dc494d2ff819144454",
    "91dd1d32213417039c3ae2cd35aeaf5f9a6ee2a41005d8b97a8f32c0e19ad51f",
    "91c4b97503b1a5c3ff0c26cbb7ac8bbcec4d11822513abd3fe6a82c4d76c8a04",
  ]

  private static func approved(_ plans: [String], lead: Bool) -> Bool {
    guard !plans.isEmpty, plans == Set(plans).sorted() else { return false }
    if lead { return Set(plans).isSubset(of: bag) }
    return plans == [expansion] || plans == [expansion, sweep].sorted()
  }

  static func checked(_ url: URL, lead: Bool) throws -> Data? {
    let receipt = url.deletingLastPathComponent().appendingPathComponent(
      lead ? "fit.json" : "flight-detector-receipt.json")
    let raw = try Data(contentsOf: url)
    guard let info = try JSONSerialization.jsonObject(with: Data(contentsOf: receipt))
      as? [String: Any],
      info["training_source"] as? String == "coupled-rtx-only-v1",
      let scene = info["scene"] as? [String: Any],
      scene["release"] as? String == "coupled-7i-1",
      scene["rig"] as? String == rig,
      scene["components"] as? [String: String] == components,
      let plans = info["plans"] as? [String], approved(plans, lead: lead),
      info["optical_seeds"] == nil, info["augmentation_components"] == nil,
      info[lead ? "model" : "detector"] as? String ==
        SHA256.hash(data: raw).map({ String(format: "%02x", $0) }).joined()
    else { return nil }
    return raw
  }
}

/// Learn on the exact same features that run on the phone. All images are
/// unrotated sensor luma. No club, target heading or launch prior is an input.
struct FlightDetector {
  typealias Frame = (time: Double, luma: [UInt8])
  static let width = 960, height = 540
  static let featureCount = 22

  static let installed: FlightDetector? = {
    guard let path = Bundle.main.url(forResource: "FlightDetector", withExtension: "json"),
      let bytes = try? CameraSource.checked(path, lead: false) else { return nil }
    return FlightDetector(data: bytes)
  }()

  private struct Model: Decodable {
    let schema: String
    let detector, refinement: [Tree]
  }

  /// Flat trees exported from the synthetic training run. A leaf stores
  /// probability or [x offset, y offset, diameter / component diameter].
  private struct Tree: Decodable {
    let feature, left, right: [Int]
    let threshold, value: [Double]

    func valid(outputs: Int) -> Bool {
      let n = feature.count
      guard (1...8191).contains(n), left.count == n, right.count == n,
        threshold.count == n, value.count == n * outputs else { return false }
      for i in 0..<n {
        if feature[i] == -1 {
          guard left[i] == -1, right[i] == -1 else { return false }
          if outputs == 1 {
            guard (0...1).contains(value[i]) else { return false }
          } else {
            guard abs(value[i * 3]) <= 4, abs(value[i * 3 + 1]) <= 4,
              (0.1...5).contains(value[i * 3 + 2]) else { return false }
          }
        } else {
          guard (0..<FlightDetector.featureCount).contains(feature[i]),
            left[i] > i, left[i] < n, right[i] > i, right[i] < n else { return false }
        }
      }
      return true
    }

    func leaf(_ features: [Double]) -> Int {
      var index = 0
      while feature[index] >= 0 {
        let x = Double(Float(features[feature[index]]))
        index = x <= threshold[index] ? left[index] : right[index]
      }
      return index
    }
  }

  static var fingerprint: String? { installed?.digest }

  private let digest: String
  private let model: Model

  init?(data: Data) {
    guard data.count <= 16_000_000, let model = try? JSONDecoder().decode(Model.self, from: data),
      model.schema == "dimple-flight-detector-1", (1...64).contains(model.detector.count),
      (1...64).contains(model.refinement.count),
      model.detector.allSatisfy({ $0.valid(outputs: 1) }),
      model.refinement.allSatisfy({ $0.valid(outputs: 3) }) else { return nil }
    self.model = model
    digest = SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
  }

  struct Candidate {
    let center: Pixel
    let diameter: Double
    let features: [Double]
  }

  /// A signed multi-level difference keeps a bright disk separate from its
  /// moving shadow, the club and connected patches of changing floor texture.
  /// Include the reverse polarity for flight in front of a bright screen.
  struct Background {
    let width: Int
    let smooth: [UInt8]

    init(_ frame: [UInt8], width: Int) {
      self.width = width
      smooth = Self.blur(frame, width: width)
    }

    private static func blur(_ image: [UInt8], width: Int) -> [UInt8] {
      var temp = [Int16](repeating: 0, count: image.count)
      var output = [UInt8](repeating: 0, count: image.count)
      for i in 1..<(image.count - 1) {
        let mid = Int16(image[i]) &* 2
        temp[i] = (Int16(image[i - 1]) &+ mid) &+ Int16(image[i + 1])
      }
      for i in width..<(image.count - width) {
        let mid = temp[i] &* 2
        let sum = (temp[i - width] &+ mid) &+ temp[i + width]
        output[i] = UInt8(truncatingIfNeeded: (sum &+ 8) >> 4)
      }
      return output
    }

    func candidates(_ frame: [UInt8], temporal: Bool = false) -> [Candidate] {
      guard frame.count == smooth.count else { return [] }
      let image = Self.blur(frame, width: width)
      var active = [UInt8](repeating: 0, count: frame.count)
      var seeds = [Int]()
      let count = frame.count
      // Lead's temporal model also sees small dark heads next to a shaft
      // and faint streaks. Disable the faint mask on high-noise frames.
      let faint: UInt8
      if temporal {
        var noise = 0
        for i in stride(from: width, to: count - width, by: 211) {
          if abs(Int(image[i]) - Int(smooth[i])) >= 5 { noise += 1 }
        }
        faint = noise * 211 * 8 < count ? 128 : 0
      } else { faint = 0 }
      for i in width..<(count - width) {
        let change = Int(image[i]) - Int(smooth[i])
        if change >= 9 {
          var level: UInt8 = change >= 60 ? 7 : (change >= 28 ? 3 : 1)
          if image[i] >= 201 { level |= 16 }
          active[i] = level | faint
        } else if change <= -11 {
          var level: UInt8 = 8
          if temporal {
            if change <= -28 { level |= 32 }
            if change <= -60 { level |= 64 }
          }
          active[i] = level | faint
        } else if faint != 0 && abs(change) >= 5 {
          active[i] = faint
        } else { continue }
        seeds.append(i)
      }
      // Never join the left and right edges of adjacent rows.
      for i in stride(from: 0, to: count, by: width) {
        active[i] = 0
        active[i + width - 1] = 0
      }
      guard seeds.count < count / 2 else { return [] }
      let offsets = [-width - 1, -width, -width + 1, -1, 1, width - 1, width, width + 1]
      var queue = [Int](), result = [Candidate]()
      for start in seeds {
        while active[start] != 0 {
          let mask: UInt8 = 1 << active[start].trailingZeroBitCount
          queue.removeAll(keepingCapacity: true)
          queue.append(start)
          active[start] &= ~mask
          var head = 0
          while head < queue.count {
            let current = queue[head]
            head += 1
            for offset in offsets {
              let next = current + offset
              if active[next] & mask != 0 {
                active[next] &= ~mask
                queue.append(next)
              }
            }
          }
          guard (7...3800).contains(queue.count) else { continue }
          if let proposal = measure(queue, mask: mask, image: image) {
            result.append(proposal)
          }
        }
      }
      return result
    }

    private func measure(_ cells: [Int], mask: UInt8, image: [UInt8]) -> Candidate? {
      var xmin = width, xmax = 0, ymin = image.count / width, ymax = 0
      var sx = 0.0, sy = 0.0, sxx = 0.0, syy = 0.0, sxy = 0.0
      var total = 0.0, peak = 0.0, sum = 0.0, sum2 = 0.0, bright = 0.0, change2 = 0.0
      for i in cells {
        let u = i % width, v = i / width
        xmin = min(xmin, u); xmax = max(xmax, u)
        ymin = min(ymin, v); ymax = max(ymax, v)
        let x = Double(u), y = Double(v), value = Double(image[i])
        let delta = abs(value - Double(smooth[i]))
        let weight = mask == 16 ? value : delta
        total += weight
        sx += weight * x; sy += weight * y
        sxx += weight * x * x; syy += weight * y * y; sxy += weight * x * y
        sum += value; sum2 += value * value; bright = max(bright, value)
        peak = max(peak, delta); change2 += delta * delta
      }
      let w = Double(xmax - xmin + 1), h = Double(ymax - ymin + 1)
      guard min(w, h) >= 3, max(w, h) <= 88, max(w, h) < 4 * min(w, h) else { return nil }
      let n = Double(cells.count), x = sx / total, y = sy / total
      let xx = sxx / total - x * x, yy = syy / total - y * y, xy = sxy / total - x * y
      let trace = xx + yy, spread = hypot(xx - yy, 2 * xy)
      let minor = 4 * sqrt(max(0, (trace - spread) / 2))
      let diameter = sqrt(4 * n / .pi)
      let mean = sum / n, sigma = sqrt(max(0, sum2 / n - mean * mean))
      let cx = Int(x.rounded()), cy = Int(y.rounded())
      let middle = Double(image[cy * width + cx])
      let r = max(2, Int((0.85 * diameter).rounded()))
      var edge = 0.0, samples = 0.0
      for (u, v) in [(cx - r, cy), (cx + r, cy), (cx, cy - r), (cx, cy + r)] {
        if u >= 0 && u < width && v >= 0 && v < image.count / width {
          edge += Double(image[v * width + u]); samples += 1
        }
      }
      let contrast = middle - edge / max(1, samples)
      let features = [w, h, diameter, n / (w * h), spread / max(1e-5, trace),
        (x - Double(xmin)) / (w - 1), (y - Double(ymin)) / (h - 1),
        peak, sqrt(change2 / n), mean, sigma, bright, middle, contrast, minor, minor / diameter,
        sqrt(max(0, trace)) / diameter, Double(mask), xx, yy, xy, bright - mean]
      return Candidate(center: Pixel(x, y), diameter: diameter, features: features)
    }
  }


  /// Sample the strongest consistent boundary along a ray from a proposed
  /// centre. Bright balls only here. For reverse contrast the trained diameter
  /// remains available but this independent geometry check declines to estimate.
  private static func edge(_ image: [UInt8], center: Pixel, expected: Double,
    unit: SIMD2<Double>) -> Double? {
    let width = image.count == 1920 * 1080 ? 1920 : Self.width
    func sample(_ offset: Double) -> Double {
      let x = center.x + offset * unit.x, y = center.y + offset * unit.y
      let u = Int(x), v = Int(y), i = v * width + u
      let dx = x - Double(u), dy = y - Double(v)
      let a = Double(image[i]) * (1 - dx) + Double(image[i + 1]) * dx
      let b = Double(image[i + width]) * (1 - dx) + Double(image[i + width + 1]) * dx
      return a * (1 - dy) + b * dy
    }
    let centerValue = sample(0)
    var best = 0.0, radius = 0.0
    let span = min(1.8, max(0.9, expected * 0.072))
    var r = 0.24 * expected
    while r <= 0.79 * expected {
      let outside = sample(r + span)
      let drop = sample(r - span) - outside
      if drop > best && centerValue - outside >= 10 { best = drop; radius = r }
      r += 0.25
    }
    guard best >= 14 else { return nil }
    guard width == 1920 else { return radius }
    // A sharp step can maximize contrast across a whole band. Choosing its
    // first sample systematically shrinks a clear native silhouette. Resolve
    // the half-intensity crossing inside the strongest bracket instead.
    var low = radius - span, high = radius + span
    let middle = (sample(low) + sample(high)) / 2
    for _ in 0..<7 {
      let at = (low + high) / 2
      if sample(at) >= middle { low = at } else { high = at }
    }
    return (low + high) / 2
  }

  private static func inside(_ image: [UInt8], _ center: Pixel, _ diameter: Double) -> Bool {
    let scale = image.count == 1920 * 1080 ? 2 : 1
    let margin = 0.8 * diameter + 3
    return image.count == width * height * scale * scale && (5...65).contains(diameter / Double(scale))
      && center.x >= margin && center.x < Double(width * scale) - margin
      && center.y >= margin && center.y < Double(height * scale) - margin
  }

  /// Return a robust, independent check of a stationary bright silhouette.
  /// A partial boundary, a nearby edge or a shadow must not define the scale.
  static func restFit(_ image: [UInt8], center: Pixel, expected: Double)
    -> (center: Pixel, diameter: Double)? {
    guard inside(image, center, expected) else { return nil }
    var edges = [SIMD2<Double>]()
    for i in 0..<40 {
      let a = Double(i) * .pi / 20
      let ray = SIMD2(cos(a), sin(a))
      if let r = edge(image, center: center, expected: expected, unit: ray) {
        edges.append(r * ray)
      }
    }
    guard edges.count >= 28 else { return nil }
    var shift = SIMD2<Double>.zero
    var radius = expected / 2
    for step in 0..<4 {
      let radii = edges.map { hypot($0.x - shift.x, $0.y - shift.y) }.sorted()
      radius = radii[radii.count / 2]
      let band = step == 0 ? 0.26 * expected : max(0.9, 0.068 * expected)
      var xx = 0.0, yy = 0.0, xy = 0.0, bx = 0.0, by = 0.0
      var count = 0, sectors = Set<Int>()
      for p in edges {
        let v = p - shift
        let distance = hypot(v.x, v.y)
        guard distance > 0, abs(distance - radius) <= band else { continue }
        let u = v / distance
        xx += u.x * u.x; yy += u.y * u.y; xy += u.x * u.y
        bx += u.x * (distance - radius); by += u.y * (distance - radius)
        count += 1
        sectors.insert((u.x >= 0 ? 1 : 0) + (u.y >= 0 ? 2 : 0))
      }
      let determinant = xx * yy - xy * xy
      guard count >= 27, sectors.count == 4, determinant > 10 else { return nil }
      shift += SIMD2(yy * bx - xy * by, xx * by - xy * bx) / determinant
    }
    guard (0.66...1.48).contains(2 * radius / expected), hypot(shift.x, shift.y) < 0.24 * expected
    else { return nil }
    return (Pixel(center.x + shift.x, center.y + shift.y), 2 * radius)
  }

  /// Exposure stretches the image along the flight direction. When several
  /// opposed edges agree, measure across motion to remove that length bias.
  static func perpendicular(_ image: [UInt8], hit: SwingObservation, rest: Pixel)
    -> SwingObservation {
    let p = hit.pixel
    guard let d = hit.diameter, d >= 8, p.distance(rest) >= 1.5 * d, inside(image, p, d)
    else { return hit }
    let angle = atan2(p.y - rest.y, p.x - rest.x) + .pi / 2
    var widths = [Double]()
    for j in -4...4 {
      let a = angle + Double(j) * 0.065
      let ray = SIMD2(cos(a), sin(a))
      if let a = edge(image, center: p, expected: d, unit: ray),
        let b = edge(image, center: p, expected: d, unit: -ray),
        abs(a - b) <= 0.22 * d { widths.append(a + b) }
    }
    guard widths.count >= 6 else { return hit }
    widths.sort()
    let width = widths[widths.count / 2]
    guard (0.65...1.3).contains(width / d),
      widths[widths.count - 2] - widths[1] <= max(1, d * 0.12) else { return hit }
    return SwingObservation(time: hit.time, pixel: p, confidence: hit.confidence, diameter: width)
  }

  private func rank(_ candidates: [Candidate], time: Double, readout: Double,
    rest: Pixel, diameter: Double) -> [SwingObservation] {
    var hits = [SwingObservation]()
    for c in candidates {
      let distance = c.center.distance(rest)
      let maxTravel = (max(0, time) + 0.014) * 2700 * diameter
      guard distance > max(3, 0.45 * diameter), distance < maxTravel,
        c.diameter >= 0.105 * diameter, c.diameter <= 3.6 * diameter else { continue }
      let f = c.features
      var probability = 0.0
      for tree in model.detector { probability += tree.value[tree.leaf(f)] }
      probability /= Double(model.detector.count)
      guard probability >= 0.35 else { continue }
      var dx = 0.0, dy = 0.0, ratio = 0.0
      for tree in model.refinement {
        let index = 3 * tree.leaf(f)
        dx += tree.value[index]; dy += tree.value[index + 1]; ratio += tree.value[index + 2]
      }
      let count = Double(model.refinement.count)
      let p = Pixel(c.center.x + dx / count, c.center.y + dy / count)
      let d = c.diameter * ratio / count
      let t = time + readout * ((p.y + 0.5) / 540 - 0.5)
      let sample = SwingObservation(time: t, pixel: p, confidence: probability, diameter: d)
      if sample.usable, (0.10...2.8).contains(d / diameter), t <= 0.1 { hits.append(sample) }
    }
    // The same disk often occurs at several levels. Keep just the strongest.
    var result = [SwingObservation]()
    for item in hits.sorted(by: { $0.confidence > $1.confidence }) {
      if !result.contains(where: { $0.pixel.distance(item.pixel) < max(3, 0.5 * (item.diameter ?? 0)) }) {
        result.append(item)
        if result.count == 8 { break }
      }
    }
    return result
  }

  /// Find a single outward-moving chain. A physical path projects close to a
  /// line through the address for these short intervals. Allow curvature from
  /// gravity, changing apparent speed, frame loss and an uncertain trigger.
  /// A chain contains only observed samples. No velocity or position is filled in.
  static func link(_ offers: [[SwingObservation]], rest: Pixel, diameter: Double) -> [SwingObservation] {
    struct Path {
      let sample: SwingObservation
      let distance, score: Double
      let parent: Int?
      let count: Int
      let speed: Double?
    }
    var paths = [Path]()
    for frame in offers {
      let end = paths.count
      for hit in frame {
        let x = hit.pixel.x - rest.x, y = hit.pixel.y - rest.y, dist = hypot(x, y)
        let q = hit.confidence
        // Later hits may extend a launch, but must never start a competing
        // track that displaces valid observations near contact.
        var best: Path?
        if hit.time <= 0.029 {
          best = Path(sample: hit, distance: dist, score: q, parent: nil, count: 1, speed: nil)
        }
        for i in 0..<end {
          let prev = paths[i], dt = hit.time - prev.sample.time
          guard (0.001...0.027).contains(dt), dist - prev.distance > 100 * dt else { continue }
          let px = prev.sample.pixel.x - rest.x, py = prev.sample.pixel.y - rest.y
          let lateral = abs(px * y - py * x) / max(1, dist)
          let tolerance = 2.5 + 0.22 * diameter + diameter * 110 * max(0, hit.time) * dt
          guard lateral < tolerance, px * x + py * y > 0 else { continue }
          let speed = (dist - prev.distance) / dt
          let initial = dist / max(0.001, hit.time + 0.012)
          guard speed > initial * 0.11, speed < 3000 * diameter else { continue }
          let ratio = (speed + 120) / ((prev.speed ?? speed) + 120)
          guard (0.33...2.4).contains(ratio) else { continue }
          let sizeRatio = (hit.diameter ?? diameter) / (prev.sample.diameter ?? diameter)
          guard (0.4...2.4).contains(sizeRatio) else { continue }
          let score = prev.score + q - 0.24 * lateral / tolerance
            - 0.15 * abs(log(ratio)) - 0.21 * abs(log(sizeRatio)) - 6 * dt
          if score > (best?.score ?? -.infinity) {
            best = Path(sample: hit, distance: dist, score: score, parent: i,
              count: prev.count + 1, speed: speed)
          }
        }
        if let best { paths.append(best) }
      }
    }
    guard var path = paths.filter({ $0.count >= 3 }).max(by: { $0.score < $1.score }) else { return [] }
    var result = [path.sample]
    while let i = path.parent {
      path = paths[i]
      result.append(path.sample)
    }
    return result.reversed()
  }

  func observe(_ frames: [Frame], in space: SwingSpace, readout: Double) -> [SwingObservation] {
    guard let p = space.project(space.rest) else { return [] }
    let diameter = 2 * space.radius * sqrt(space.fx * space.fy) / space.rest.z
    return observe(frames, rest: p, diameter: diameter, readout: readout)
  }

  func observe(_ frames: [Frame], rest: Pixel, diameter: Double, readout: Double) -> [SwingObservation] {
    guard (5...128).contains(frames.count), (2...65).contains(diameter),
      (-0.5...959.5).contains(rest.x), (-0.5...539.5).contains(rest.y),
      abs(readout) <= 1.0 / 240,
      frames.allSatisfy({ $0.time.isFinite && $0.luma.count == Self.width * Self.height }),
      zip(frames, frames.dropFirst()).allSatisfy({ $0.time < $1.time }),
      let base = frames.last(where: { $0.time <= -0.006 && $0.time >= -0.060 }) else { return [] }
    let scene = Background(base.luma, width: Self.width)
    var offers = [[SwingObservation]]()
    for frame in frames where frame.time > base.time && frame.time <= 0.102 {
      guard !Task.isCancelled else { return [] }
      let candidates = scene.candidates(frame.luma)
      let hits = rank(candidates, time: frame.time, readout: readout, rest: rest, diameter: diameter)
      offers.append(hits.map { Self.perpendicular(frame.luma, hit: $0, rest: rest) })
    }
    return Self.link(offers, rest: rest, diameter: diameter)
  }
}
