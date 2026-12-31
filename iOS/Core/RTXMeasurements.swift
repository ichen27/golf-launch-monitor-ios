import Foundation

/// Single-camera estimates for an already registered strike. These forests do not detect
/// contact. Their predictions on practice swings and whiffs have no physical meaning.
final class RTXMeasurements: Sendable {
  static let fields = [
    "ball_mph", "elevation_deg", "direction_deg", "spin_rpm", "axis_deg", "club_mph",
    "path_deg", "attack_deg", "face_deg", "loft_deg", "lateral_mm", "height_mm",
    "carry_yd", "offline_yd",
  ]
  private static let width = 108
  private static let trees = 48
  private static let side = 192
  private static let area = side * side
  private static let pixels = 3 * area

  private struct Header: Decodable, Sendable {
    let view: String
    let fields: [String]
    let clubs: [String]
    let centers: [[Float]]
    let baseline: [[Double]]
    let minimum: [Double]
    let maximum: [Double]
    let roots: [Int]
    let depth: Int
  }

  private let header: Header
  private let nodes: Data
  var clubs: [String] { header.clubs }
  enum Failure: Error { case invalidModel }

  convenience init(directory: URL, view: String) throws {
    guard ["behind", "trail", "lead"].contains(view) else { throw Failure.invalidModel }
    let file = directory.appendingPathComponent("metrics").appendingPathComponent(view + ".bin")
    try self.init(data: Data(contentsOf: file, options: .mappedIfSafe), view: view)
  }

  init(data: Data, view: String) throws {
    guard data.count >= 12, data.prefix(8) == Data("RTXMEAS1".utf8) else {
      throw Failure.invalidModel
    }
    let size = data.withUnsafeBytes { Int($0.loadUnaligned(fromByteOffset: 8, as: UInt32.self)) }
    guard size <= 256_000, size < data.count - 12 else { throw Failure.invalidModel }
    let info = try JSONDecoder().decode(Header.self, from: data.dropFirst(12).prefix(size))
    let count = Self.fields.count
    guard
      info.view == view, ["behind", "trail", "lead"].contains(view),
      info.fields == Self.fields, info.depth == 11, info.clubs.count == 39,
      Set(info.clubs).count == 39, !info.clubs.contains(""),
      info.centers.count == info.clubs.count, info.baseline.count == info.clubs.count,
      info.centers.allSatisfy({ $0.count == Self.width && $0.allSatisfy(\.isFinite) }),
      info.baseline.allSatisfy({ $0.count == count && $0.allSatisfy(\.isFinite) }),
      info.minimum.count == count, info.maximum.count == count,
      zip(info.minimum, info.maximum).allSatisfy({ $0.isFinite && $1.isFinite && $0 <= $1 }),
      info.roots.count == Self.trees * count
    else { throw Failure.invalidModel }

    // Pre-order nodes: UInt16 feature, UInt16 right jump (zero for a leaf),
    // then a Float32 cut rounded down by the exporter or a Float32 leaf value.
    let payload = data.dropFirst(12 + size)
    try payload.withUnsafeBytes { (bytes: UnsafeRawBufferPointer) in
      func endOfTree(_ node: Int, depth: Int) throws -> Int {
        guard node < bytes.count / 8 else { throw Failure.invalidModel }
        let offset = node * 8
        let column = Int(bytes.loadUnaligned(fromByteOffset: offset, as: UInt16.self))
        let jump = Int(bytes.loadUnaligned(fromByteOffset: offset + 2, as: UInt16.self))
        let value = bytes.loadUnaligned(fromByteOffset: offset + 4, as: Float.self)
        guard column <= 2 * Self.width, value.isFinite else { throw Failure.invalidModel }
        if jump == 0 { return node + 1 }
        guard depth < info.depth, jump >= 2,
          try endOfTree(node + 1, depth: depth + 1) == node + jump
        else { throw Failure.invalidModel }
        return try endOfTree(node + jump, depth: depth + 1)
      }
      var cursor = 0
      for root in info.roots {
        guard root == cursor else { throw Failure.invalidModel }
        cursor = try endOfTree(root, depth: 0)
      }
      guard cursor * 8 == bytes.count else { throw Failure.invalidModel }
    }
    header = info
    nodes = payload
  }

  /// Pass frames are RGB at 240 Hz, in order from contact −7 through +8.
  /// Optional measured disks are (x, y, diameter) in 192 × 192 pixels. The
  /// tracked array corresponds to +1 through +8 and never bridges missing frames.
  func infer(
    seated: [UInt8], empty: [UInt8]?, pass: [[UInt8]], club: String, teeMM: Double,
    address: SIMD3<Double>? = nil, tracked: [SIMD3<Double>?] = []
  ) -> [String: Double]? {
    guard let clubIndex = clubs.firstIndex(of: club), (0...102).contains(teeMM),
      let raw = Self.features(
        seated: seated, empty: empty, pass: pass, address: address, tracked: tracked)
    else { return nil }
    let centered = zip(raw, header.centers[clubIndex]).map(-)
    let x = [Float(teeMM)] + raw + centered
    return nodes.withUnsafeBytes { (bytes: UnsafeRawBufferPointer) in
      var result: [String: Double] = [:]
      for (i, name) in Self.fields.enumerated() {
        var total = 0.0
        for tree in 0..<Self.trees {
          var offset = header.roots[i * Self.trees + tree] * 8
          while true {
            let jump = Int(bytes.loadUnaligned(fromByteOffset: offset + 2, as: UInt16.self))
            let value = bytes.loadUnaligned(fromByteOffset: offset + 4, as: Float.self)
            if jump == 0 {
              total += Double(value)
              break
            }
            let column = Int(bytes.loadUnaligned(fromByteOffset: offset, as: UInt16.self))
            offset += x[column] <= value ? 8 : jump * 8
          }
        }
        let value = header.baseline[clubIndex][i] + total / Double(Self.trees)
        result[name] = min(header.maximum[i], max(header.minimum[i], value))
      }
      return result
    }
  }
}

extension RTXMeasurements {
  private typealias Point = SIMD2<Double>

  private struct Disk {
    let point: Point
    let radius: Double
    let color: SIMD3<Double>

    init(_ image: [UInt8], _ center: Point, _ radius: Double) {
      self.point = center
      self.radius = radius
      let at =
        3
        * (Int(center.y.rounded(.toNearestOrEven)) * side + Int(center.x.rounded(.toNearestOrEven)))
      color = SIMD3(Double(image[at]), Double(image[at + 1]), Double(image[at + 2]))
    }

    init?(_ image: [UInt8], measured: SIMD3<Double>?, anchor: Disk? = nil) {
      guard let d = measured, (3...28).contains(d.z),
        (0...191).contains(d.x), (0...191).contains(d.y)
      else { return nil }
      if let anchor {
        guard d.y <= anchor.point.y + 10, d.z <= 3 * anchor.radius else { return nil }
      } else {
        guard (16..<176).contains(d.x), (16..<176).contains(d.y) else { return nil }
      }
      self.init(image, Point(d.x, d.y), d.z / 2)
    }
  }

  /// Eight-connected components of the red-channel foreground mask. Unlike an
  /// absolute brightness threshold, the empty mat suppresses the tee and turf.
  private static func disk(_ frame: [UInt8], over background: [UInt8], anchor: Disk? = nil) -> Disk?
  {
    var mask = [UInt8](repeating: 0, count: area)
    for p in 0..<area {
      let red = Int(frame[3 * p])
      if red > 106, red - Int(background[3 * p]) > 50 { mask[p] = 1 }
    }
    var pending: [Int] = []
    var best = 0.45
    var result: Disk?
    for p in 0..<area where mask[p] != 0 {
      pending.append(p)
      mask[p] = 0
      var left = side
      var top = side
      var right = 0
      var bottom = 0
      var sx = 0
      var sy = 0
      var count = 0
      while let k = pending.popLast() {
        let x = k % side
        let y = k / side
        left = min(left, x)
        right = max(right, x)
        top = min(top, y)
        bottom = max(bottom, y)
        sx += x
        sy += y
        count += 1
        for v in max(0, y - 1)...min(side - 1, y + 1) {
          for u in max(0, x - 1)...min(side - 1, x + 1) {
            let i = v * side + u
            if mask[i] == 1 {
              pending.append(i)
              mask[i] = 0
            }
          }
        }
      }
      let w = right - left + 1
      let h = bottom - top + 1
      guard min(w, h) >= 3, max(w, h) <= 28, (17...380).contains(count) else { continue }
      let mass = Double(count)
      let center = Point(Double(sx), Double(sy)) / mass
      let current = Disk(frame, center, sqrt(mass / .pi))
      var score = Double(min(w, h)) / Double(max(w, h)) + mass / Double(w * h)
      if let anchor {
        guard center.y <= anchor.point.y + 10, current.radius <= 1.5 * anchor.radius else {
          continue
        }
        let d = current.color - anchor.color
        score -= abs(current.radius / anchor.radius - 1) + (abs(d.x) + abs(d.y) + abs(d.z)) / 270
      } else {
        guard (16..<176).contains(center.x), (16..<176).contains(center.y) else { continue }
        score += min(mass / 80, 1)
      }
      if score > best {
        result = current
        best = score
      }
    }
    return result
  }
}

extension RTXMeasurements {
  private struct Head {
    let point: Point
    let mass: Double
    let xx: Double
    let xy: Double
    let yy: Double
  }

  // OpenCV's default reflect-101 border for a centered 9 × 9 box filter.
  private static let padded = (-4..<(side + 4)).map {
    $0 < side ? abs($0) : 2 * (side - 1) - $0
  }

  private static func erase(_ disk: Disk, in mask: inout [UInt8]) {
    let x = Int(disk.point.x.rounded(.toNearestOrEven))
    let y = Int(disk.point.y.rounded(.toNearestOrEven))
    let r = Int((disk.radius + 1).rounded(.toNearestOrEven))
    for v in max(0, y - r)...min(side - 1, y + r) {
      for u in max(0, x - r)...min(side - 1, x + r) {
        if (v - y) * (v - y) + (u - x) * (u - x) <= r * r { mask[v * side + u] = 0 }
      }
    }
  }

  /// Motion centroid and second moments, restricted to a 35 px square around
  /// the densest moving region. The green-tint test rejects most cast shadows.
  private static func head(
    _ frame: [UInt8], over reference: [UInt8], ball: Disk?, vacated: Disk?
  ) -> Head? {
    var mask = [UInt8](repeating: 0, count: area)
    for p in 0..<area {
      let k = 3 * p
      let r = Int(frame[k])
      let g = Int(frame[k + 1])
      let b = Int(frame[k + 2])
      if g - max(r, b) < 14,
        abs(r - Int(reference[k])) > 30 || abs(g - Int(reference[k + 1])) > 30
          || abs(b - Int(reference[k + 2])) > 30
      {
        mask[p] = 1
      }
    }
    if let ball { erase(ball, in: &mask) }
    // When a phone has no empty reference, the missing address ball alone is
    // a large change. Do not treat that change as the post-impact clubhead.
    if let vacated { erase(vacated, in: &mask) }

    let width = padded.count + 1
    var integral = [Int](repeating: 0, count: width * width)
    for y in padded.indices {
      let row = padded[y] * side
      let line = y * width + 1
      var sum = 0
      for x in padded.indices {
        sum += Int(mask[row + padded[x]])
        integral[line + x + width] = sum + integral[line + x]
      }
    }
    @inline(__always) func weight(_ x: Int, _ y: Int) -> Int {
      let a = y * width + x
      let b = a + 9 * width
      let count = integral[b + 9] - integral[b] - integral[a + 9] + integral[a]
      return (255 * count + 40) / 81
    }

    var peak = 0
    var cx = 0
    var cy = 0
    for y in 0..<side {
      for x in 0..<side {
        let value = weight(x, y)
        if value > peak {
          peak = value
          cx = x
          cy = y
        }
      }
    }
    guard peak >= 45 else { return nil }
    let left = max(0, cx - 17)
    let top = max(0, cy - 17)
    var mass = 0
    var sx = 0
    var sy = 0
    var sxx = 0
    var sxy = 0
    var syy = 0
    for y in top...min(side - 1, cy + 17) {
      for x in left...min(side - 1, cx + 17) where mask[y * side + x] == 1 {
        let value = weight(x, y)
        let u = x - left
        let v = y - top
        mass += value
        sx += u * value
        sy += v * value
        sxx += u * u * value
        sxy += u * v * value
        syy += v * v * value
      }
    }
    guard mass > 0 else { return nil }
    let m = Double(mass)
    let x = Double(sx) / m
    let y = Double(sy) / m
    return Head(
      point: Point(x + Double(left), y + Double(top)), mass: m / 255,
      xx: (Double(sxx) - x * Double(sx)) / m, xy: (Double(sxy) - x * Double(sy)) / m,
      yy: (Double(syy) - y * Double(sy)) / m)
  }

  private static func median(_ values: [Double]) -> Double {
    let v = values.sorted()
    let n = v.count
    return (v[(n - 1) / 2] + v[n / 2]) / 2
  }

  private static func motion(_ points: [Point?], scale: Double) -> [Double] {
    var dx: [Double] = []
    var dy: [Double] = []
    var length: [Double] = []
    for (a, b) in zip(points, points.dropFirst()) {
      guard let a, let b else { continue }
      let v = b - a
      dx.append(v.x)
      dy.append(v.y)
      length.append(hypot(v.x, v.y))
    }
    guard !dx.isEmpty else { return Array(repeating: 0, count: 8) }
    let x = median(dx)
    let y = median(dy)
    return [
      Double(dx.count), x, y, x * scale, y * scale, hypot(x, y) * scale,
      median(length) * scale, atan2(-y, x) * 180 / .pi,
    ]
  }

  /// Check a missing joint-encoder return against observed foreground at the
  /// same exposure. The disk is a spatial witness, never a new network score.
  static func confirms(_ center: SIMD2<Double>, in frame: [UInt8], seated: [UInt8],
    address: SIMD3<Double>) -> Bool {
    guard frame.count == pixels, seated.count == pixels,
      let anchor = Disk(seated, measured: address),
      let observed = disk(frame, over: seated, anchor: anchor) else { return false }
    return hypot(center.x - observed.point.x, center.y - observed.point.y) <= 5
  }

  /// Same 108 observations and missing-value encoding as lead::venue::rtx_metrics.
  /// An absent empty frame requires a separate measured address disk.
  static func features(
    seated: [UInt8], empty: [UInt8]?, pass: [[UInt8]], address: SIMD3<Double>? = nil,
    tracked: [SIMD3<Double>?] = []
  ) -> [Float]? {
    guard seated.count == pixels, empty == nil || empty?.count == pixels,
      pass.count == 16, pass.allSatisfy({ $0.count == pixels }),
      tracked.isEmpty || tracked.count == 8
    else { return nil }
    let background = empty ?? seated
    guard let anchor = Disk(seated, measured: address) ?? empty.flatMap({ disk(seated, over: $0) })
    else { return nil }
    let r = anchor.radius
    // Scale assumes a regulation ball and 240 Hz. It measures image-plane
    // displacement at the original depth and is not an observed 3D speed.
    let scale = 0.04267 * 240 / (2 * r * 0.44704)
    let flight: [Disk?] = (0..<8).map { k in
      let frame = pass[k + 8]
      let measured = tracked.isEmpty ? nil : tracked[k]
      return Disk(frame, measured: measured, anchor: anchor)
        ?? disk(frame, over: background, anchor: anchor)
    }
    let heads = (0..<16).map { k in
      k < 8
        ? head(pass[k], over: seated, ball: nil, vacated: nil)
        : head(pass[k], over: background, ball: flight[k - 8], vacated: empty == nil ? anchor : nil)
    }
    let departed = flight.contains { disk in
      guard let disk else { return false }
      let v = disk.point - anchor.point
      return hypot(v.x, v.y) > r
    }
    guard departed || heads.contains(where: { $0 != nil }) else { return nil }
    var out = [anchor.point.x, anchor.point.y, r]
    let centers = flight.map { $0?.point }
    out += motion([anchor.point] + centers.prefix(3), scale: scale)
    out += motion(Array(centers.prefix(5)), scale: scale)
    for k in 0..<4 {
      guard let ball = flight[k] else {
        out += Array(repeating: 0, count: 5)
        continue
      }
      let d = (ball.point - anchor.point) * scale / Double(k + 1)
      out += [d.x, d.y, hypot(d.x, d.y), ball.radius / r, atan2(-d.y, d.x) * 180 / .pi]
    }
    out.append(Double(flight.compactMap { $0 }.count))
    for window in [0..<8, 4..<8, 7..<12] {
      out += motion(heads[window].map { $0?.point }, scale: scale)
    }
    out.append(Double(heads[..<7].compactMap { $0 }.count))
    out.append(Double(heads[8...].compactMap { $0 }.count))
    for k in 4..<11 {
      guard let h = heads[k] else {
        out += Array(repeating: 0, count: 6)
        continue
      }
      let p = (h.point - anchor.point) / r
      let rr = r * r
      out += [p.x, p.y, h.mass / rr, h.xx / rr, h.xy / rr, h.yy / rr]
    }
    guard out.count == width, out.allSatisfy(\.isFinite) else { return nil }
    return out.map(Float.init)
  }
}
